//! Never-focused window that draws badges, outlines and panels, and tells what the mouse clicked on them.
//! Its see-through parts let the mouse through to what is behind.
//! Created once and reused.

use crate::canvas::{shadow_reach, Canvas, Image};
use crate::config::Config;
use crate::board::{self, Grid, Shape, Tile};
use crate::hints::{place_badges, Sizes, Spot};
use crate::dock::{Edge, Shown};
use crate::model::{BarPlace, ListPlace, Place, Rect};
use std::borrow::Cow;
use crate::picture::Picture;
use crate::pointer::{self, Under};
use crate::desktop;
use crate::scanner::window_rect;
use crate::tray;
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("wJumpOverlay");
/// Something of ours was clicked, see `take_click`.
pub const MSG_CLICKED: u32 = WM_APP + 60;
/// The wheel was turned over something of ours. wparam = 1 if down, lparam = 1 if fingers on a touchpad went the other way: see
/// `desktop::follows_fingers`.
pub const MSG_TURNED: u32 = WM_APP + 61;
/// In the wparam of a mouse message: the left button is down.
const MK_LBUTTON: usize = 1;
/// How soft shadows are.
const HINT_BLUR: i32 = 4;
const BAR_BLUR: i32 = 15;

/// Something to draw, in screen coordinates. Colours are 0xRRGGBB.
pub enum Item {
    /// `pick` is what a click on it means.
    Badge { spot: Spot, text: String, typed: usize, fill: u32, pick: Under },
    Outline { rect: Rect, color: u32, thick: bool },
    /// `keys` is the width of the column for keys.
    Panel { rect: Rect, rows: Vec<Row>, keys: i32 },
    /// The control panel, with lines of text below it.
    Board { rect: Rect, cells: Vec<Tile>, foot: Vec<String> },
}

/// The icon before a text.
#[derive(Default)]
pub enum Icon {
    #[default]
    None,
    /// Its place is kept free: it is still to come, or other lines have one.
    Blank,
    Shown(Arc<Image>),
}

impl Icon {
    pub fn or_blank(image: Option<Arc<Image>>) -> Self {
        image.map_or(Self::Blank, Self::Shown)
    }

    /// The room it takes, at 100%.
    fn room(&self, look: &Config) -> i32 {
        if matches!(self, Self::None) { 0 } else { icon_size(look) + indent(look) }
    }
}

#[derive(Default)]
pub struct Row {
    /// Shown in a column of its own before the text.
    pub key: String,
    pub icon: Icon,
    pub text: String,
    /// Shown dim at the end of the line.
    pub note: Cow<'static, str>,
    /// A bar before the note, in percent. False if it has no effect now.
    pub level: Option<(u8, bool)>,
    pub selected: bool,
    pub dim: bool,
    /// A line below it, before other rows.
    pub line: bool,
    /// What a click on it means. Without this, and without a key, it is help that can name keys.
    pub pick: Option<Under>,
}

/// A click on something of ours.
#[derive(Clone, Copy, Debug, Default)]
pub struct Click {
    pub pick: Option<Under>,
    /// False if it was only on a shadow or a line.
    pub inside: bool,
    /// With the other button.
    pub other: bool,
    /// It is a hint that was dragged: what it was let go on, and where.
    pub dropped: Option<(Option<Under>, (i32, i32))>,
}

/// What is at a place.
#[derive(Clone, Copy, Default)]
struct Hit {
    pick: Option<Under>,
    inside: bool,
    /// What to highlight.
    rect: Option<Rect>,
}

#[derive(Default)]
struct Scene {
    origin: (i32, i32),
    items: Vec<Item>,
    badge_font: HFONT,
    /// For badges in crowded places.
    small_font: HFONT,
    panel_font: HFONT,
    /// Smaller, for what is below a name.
    note_font: HFONT,
    sign_font: HFONT,
    /// For the time.
    large_font: HFONT,
    /// The scaling the fonts were made for. 0 = none yet.
    dpi: i32,
    look: Config,
    size: (i32, i32),
    /// The row or key under the mouse, once the mouse has moved.
    hover: Option<Rect>,
    /// What the mouse button went down on.
    pressed: Option<Under>,
    /// That is a hint, and the mouse took it away from its place.
    dragging: bool,
    click: Click,
}

thread_local!(static SCENE: RefCell<Scene> = RefCell::default());
thread_local!(static WHEEL: RefCell<pointer::Wheel> = RefCell::default());

pub struct Overlay {
    pub hwnd: HWND,
    takes_mouse: Cell<bool>,
}

pub fn color(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xFF) << 16 | (rgb & 0xFF00) | rgb >> 16)
}

/// A hint as it is shown.
fn shown(label: &str, look: &Config) -> Vec<u16> {
    wide(&if look.hint_lowercase { label.to_lowercase() } else { label.into() })
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Sizes are for a screen at 100%. This asks about the screen, because old programs that Windows
/// enlarges itself always say 100%.
pub fn scale(target: HWND, v: i32) -> i32 {
    v * screen_dpi(target) as i32 / 96
}

/// The scaling of the screen a window is on, 96 at 100%.
pub fn screen_dpi(window: HWND) -> u32 {
    let (mut x, mut y) = (0, 0);
    let screen = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let _ = unsafe { GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    x.max(96)
}

impl Overlay {
    pub fn new() -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                CLASS,
                w!("wJump"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?;
            Ok(Self { hwnd, takes_mouse: Cell::new(false) })
        }
    }

    /// Whether the mouse can click what is showing, or goes through to what is behind.
    pub fn take_mouse(&self, takes: bool) {
        if self.takes_mouse.replace(takes) == takes {
            return;
        }
        unsafe {
            let through = WS_EX_TRANSPARENT.0 as isize;
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if takes { style & !through } else { style | through });
        }
    }

    pub fn is_shown(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    /// True if a click at this place would be on something of ours.
    pub fn is_at(&self, (x, y): (i32, i32)) -> bool {
        self.takes_mouse.get() && unsafe { WindowFromPoint(POINT { x, y }) } == self.hwnd
    }

    /// The last click, after `MSG_CLICKED`.
    pub fn take_click(&self) -> Click {
        SCENE.with_borrow_mut(|s| std::mem::take(&mut s.click))
    }

    /// Uses the fonts, colours and sizes of these settings from now on.
    pub fn set_look(&self, look: &Config) {
        SCENE.with_borrow_mut(|s| {
            s.look = look.clone();
            s.dpi = 0;
        });
    }

    /// Where the label of each target goes. `picture` is of the screen without our hints, and only needed
    /// for `Place::Beside`.
    pub fn layout(&self, target: HWND, targets: &[Rect], labels: &[String], picture: Option<Picture>) -> Vec<Spot> {
        let place = SCENE.with_borrow(|s| s.look.hint_place);
        self.place(target, targets, labels, place, &|r| picture.as_ref().is_some_and(|p| p.is_plain(r)))
    }

    /// The same for one position, where `is_empty` tells what must not be covered.
    pub fn place(&self, target: HWND, targets: &[Rect], labels: &[String], place: Place, is_empty: &dyn Fn(&Rect) -> bool) -> Vec<Spot> {
        // Not on other windows, where a hint would seem to belong to them.
        let screen = desktop::whole_screen();
        let area = targets.iter().copied().chain(window_rect(target)).reduce(|a, b| a.union(&b)).unwrap_or(screen);
        let bounds = area.intersect(&screen).unwrap_or(screen);
        place_badges(targets, &self.measure(target, labels), bounds, place, is_empty)
    }

    /// The same, but in the middle of each target. None if one of them is too small for that.
    pub fn centered(&self, target: HWND, targets: &[Rect], labels: &[String]) -> Option<Vec<Spot>> {
        let sizes = self.measure(target, labels);
        let fits = |(t, &[(w, h), _]): (&Rect, &Sizes)| {
            let ((x, y), (left, top)) = (t.center(), (w / 2, h / 2));
            let room = t.width() > 2 * w && t.height() > h + h / 2;
            room.then(|| Spot { rect: Rect::new(x - left, y - top, x - left + w, y - top + h), small: false })
        };
        targets.iter().zip(&sizes).map(fits).collect()
    }

    fn measure(&self, target: HWND, texts: &[String]) -> Vec<Sizes> {
        prepare_fonts(target);
        SCENE.with_borrow(|s| unsafe {
            let dc = GetDC(None);
            // Round corners would touch the letters without more room at the sides.
            let round = s.look.hint_corners / 2 + 2 * (s.look.hint_border - 1).max(0);
            let padding = s.look.hint_padding;
            let measure = |font: HFONT, sides: i32, ends: i32| {
                let old = SelectObject(dc, font.into());
                let (sides, ends) = (scale(target, sides), scale(target, ends));
                let size = |t: &String| {
                    let size = text_size(dc, &shown(t, &s.look));
                    (size.cx + sides, size.cy + ends)
                };
                let sizes: Vec<_> = texts.iter().map(size).collect();
                SelectObject(dc, old);
                sizes
            };
            let small = measure(s.small_font, padding + round / 2, 0);
            let sizes = measure(s.badge_font, 2 * padding + round, 2 * padding / 3).into_iter().zip(small).map(|(a, b)| [a, b]).collect();
            ReleaseDC(None, dc);
            sizes
        })
    }

    /// Replaces everything on the overlay and shows it.
    pub fn draw(&self, target: HWND, items: Vec<Item>) -> Result<()> {
        prepare_fonts(target);
        let rect = |i: &Item| match i {
            Item::Badge { spot: Spot { rect, .. }, .. } | Item::Outline { rect, .. } | Item::Panel { rect, .. } | Item::Board { rect, .. } => *rect,
        };
        let Some(area) = items.iter().map(rect).reduce(|a, b| a.union(&b)) else {
            self.hide();
            return Ok(());
        };
        SCENE.with_borrow_mut(|s| unsafe {
            let around = scale(target, items.iter().map(|i| shadow_reach(blur(i, &s.look))).max().unwrap_or(0));
            let area = Rect::new(area.left - around, area.top - around, area.right + around, area.bottom + around);
            s.origin = (area.left, area.top);
            s.items = items;
            s.size = (area.width(), area.height());
            // The list may have changed under the mouse.
            if s.hover.is_some() {
                s.hover = hit(s, desktop::mouse()).rect;
            }
            show(self.hwnd, s)
        })
    }

    /// The size in pixels of an icon in a list for this window.
    pub fn icon_size(&self, target: HWND) -> i32 {
        SCENE.with_borrow(|s| scale(target, icon_size(&s.look)))
    }

    /// The search bar: one line per row.
    pub fn bar(&self, target: HWND, rows: Vec<Row>) -> Result<Item> {
        let width = SCENE.with_borrow(|s| s.look.bar_width);
        self.panel(target, rows, scale(target, width), 0, false)
    }

    /// The launcher and the palette: a search bar in the middle of the screen, wherever the window is. It has room for `most` rows, so
    /// the first line stays in place while the list below it grows and shrinks.
    pub fn finder(&self, target: HWND, rows: Vec<Row>, most: usize) -> Result<Item> {
        let (width, row) = SCENE.with_borrow(|s| (s.look.bar_width, row_height(&s.look)));
        let screen = desktop::screen_of(target)?;
        let height = |rows: usize| scale(target, row) * rows as i32 + scale(target, 2 * SCENE.with_borrow(|s| edge(&s.look)));
        let w = scale(target, width).min(screen.width());
        let left = screen.center().0 - w / 2;
        let top = list_top(target, &screen, height(rows.len()), height(most.max(rows.len())));
        Ok(Item::Panel { rect: Rect::new(left, top, left + w, top + height(rows.len())), rows, keys: 0 })
    }

    /// How many rows fit on the screen below each other.
    pub fn rows_that_fit(&self, target: HWND) -> usize {
        let row = SCENE.with_borrow(|s| row_height(&s.look));
        let room = desktop::screen_of(target).map_or(0, |s| s.height()) - scale(target, 2 * SCENE.with_borrow(|s| edge(&s.look)));
        (room / scale(target, row).max(1)).max(1) as usize
    }

    /// One line of text, as wide as it needs.
    pub fn line(&self, target: HWND, text: &str) -> Result<Item> {
        self.list(target, vec![Row { text: text.into(), ..Default::default() }])
    }

    /// Lines of text, as wide as they need.
    pub fn list(&self, target: HWND, rows: Vec<Row>) -> Result<Item> {
        // A line of help must be there to its end, where it says how to leave.
        let whole = rows.len() == 1;
        self.sized(target, rows, whole)
    }

    /// `whole` ones can be wider than the window.
    fn sized(&self, target: HWND, rows: Vec<Row>, whole: bool) -> Result<Item> {
        prepare_fonts(target);
        let (width, keys) = SCENE.with_borrow(|s| unsafe {
            let dc = GetDC(None);
            let old = SelectObject(dc, s.panel_font.into());
            let gap = scale(target, 12 + if s.look.bar_key_caps { 2 * CAP } else { 0 });
            let keys = rows.iter().filter(|r| !r.key.is_empty()).map(|r| text_size(dc, &wide(&r.key)).cx + gap);
            let keys = keys.max().unwrap_or(0).max(scale(target, s.look.bar_font_size * 2));
            let widths = rows.iter().map(|r| {
                let note = if r.note.is_empty() { 0 } else { note_width(dc, r) + scale(target, 2 * indent(&s.look)) };
                let bar = if r.level.is_some() { scale(target, BAR + 2 * indent(&s.look)) } else { 0 };
                text_size(dc, &wide(&r.text)).cx + note + bar + scale(target, r.icon.room(&s.look)) + if r.key.is_empty() { 0 } else { keys }
            });
            let width = widths.max().unwrap_or(0);
            SelectObject(dc, old);
            ReleaseDC(None, dc);
            (width, keys)
        });
        let sides = SCENE.with_borrow(|s| edge(&s.look) + indent(&s.look));
        self.panel(target, rows, width + scale(target, 2 * sides + 8), keys, whole)
    }

    /// Something to choose from, in the middle of the screen. In several columns if the lines don't fit below each other.
    pub fn columns(&self, target: HWND, mut rows: Vec<Row>) -> Result<Vec<Item>> {
        let most = self.rows_that_fit(target);
        if rows.len() <= most {
            return self.sheet(target, vec![rows]);
        }
        let each = rows.len().div_ceil(rows.len().div_ceil(most));
        let mut columns = vec![];
        while rows.len() > each {
            let rest = rows.split_off(each);
            columns.push(std::mem::replace(&mut rows, rest));
        }
        columns.push(rows);
        self.sheet(target, columns)
    }

    /// Something to choose from, next to this place at the edge of a screen.
    pub fn beside(&self, target: HWND, rows: Vec<Row>, place: Rect) -> Result<Vec<Item>> {
        let mut item = self.sized(target, rows, true)?;
        // The whole screen, as the dock is not in the part that other windows use.
        if let (Item::Panel { rect, .. }, Ok(screen)) = (&mut item, desktop::screen_at(place.center())) {
            *rect = at_edge((rect.width(), rect.height()), &place, &screen, scale(target, 6));
        }
        Ok(vec![item])
    }

    /// Lists side by side in the middle of the screen, all of the same height.
    pub fn sheet(&self, target: HWND, columns: Vec<Vec<Row>>) -> Result<Vec<Item>> {
        let mut items = columns.into_iter().map(|rows| self.sized(target, rows, true)).collect::<Result<Vec<_>>>()?;
        let sizes = items.iter().filter_map(|i| match i {
            Item::Panel { rect, .. } => Some((rect.width(), rect.height())),
            _ => None,
        });
        // Round corners that touch look wrong.
        let gap = if SCENE.with_borrow(|s| s.look.bar_corners) > 0 { scale(target, 8) } else { 0 };
        let (width, height) = sizes.fold((-gap, 0), |(w, h), size| (w + size.0 + gap, h.max(size.1)));
        let screen = desktop::screen_of(target)?;
        let mut left = (screen.center().0 - width / 2).max(screen.left);
        let top = list_top(target, &screen, height, height);
        for item in &mut items {
            if let Item::Panel { rect, .. } = item {
                *rect = Rect::new(left, top, left + rect.width(), top + height);
                left = rect.right + gap;
            }
        }
        Ok(items)
    }

    /// A panel of tiles and lines: next to the place at the edge of a screen that was clicked for it, or else where lists open. False if
    /// there is not enough room for all of it.
    pub fn board(&self, target: HWND, rows: Vec<Vec<Tile>>, foot: Vec<String>, clicked: Option<Rect>) -> Result<(Item, bool)> {
        prepare_fonts(target);
        let px = |v: i32| scale(target, v);
        let text = SCENE.with_borrow(|s| unsafe {
            let dc = GetDC(None);
            let old = SelectObject(dc, s.panel_font.into());
            let widest = foot.iter().map(|f| text_size(dc, &wide(f)).cx).max().unwrap_or(0);
            SelectObject(dc, old);
            ReleaseDC(None, dc);
            widest + px(2 * indent(&s.look))
        });
        let (font, row, side) = SCENE.with_borrow(|s| (s.look.bar_font_size, row_height(&s.look), board_edge(&s.look)));
        let screen = desktop::screen_of(target)?;
        let width = px(font * 30).max(text).min(screen.width() - 2 * px(side));
        let grid = Grid { width, gap: px(6), tall: tile_height(target, font), slim: px(font * 9 / 4), row: px(font * 2 - 2) };
        let shapes: Vec<Vec<_>> = rows.iter().map(|r| r.iter().map(|t| t.shape).collect()).collect();
        let (places, high) = board::places(&shapes, &grid);
        let (w, h) = (width + 2 * px(side), high + px(row) * foot.len() as i32 + 2 * px(side));
        let (mut left, mut top) = (screen.center().0 - w / 2, list_top(target, &screen, h, h));
        let mut fits = h <= screen.height();
        if let Some((place, screen)) = clicked.and_then(|p| Some((p, desktop::screen_at(p.center()).ok()?))) {
            let rect = at_edge((w, h), &place, &screen, px(6));
            fits = rect.top >= screen.top && rect.bottom <= screen.bottom;
            (left, top) = (rect.left, rect.top.min(screen.bottom - h).max(screen.top));
        }
        let mut cells = rows.concat();
        for (cell, p) in cells.iter_mut().zip(places) {
            let (x, y) = (left + px(side), top + px(side));
            cell.place = Rect::new(x + p.left, y + p.top, x + p.right, y + p.bottom);
        }
        Ok((Item::Board { rect: Rect::new(left, top, left + w, top + h), cells, foot }, fits))
    }

    /// How large the cover of music is there, in pixels.
    pub fn cover_size(&self, target: HWND) -> i32 {
        tile_height(target, SCENE.with_borrow(|s| s.look.bar_font_size)) - 2 * scale(target, COVER_EDGE)
    }

    /// What the mouse is on.
    pub fn under_mouse(&self) -> Option<Under> {
        SCENE.with_borrow(|s| hit(s, desktop::mouse()).pick)
    }

    fn panel(&self, target: HWND, rows: Vec<Row>, width: i32, keys: i32, whole: bool) -> Result<Item> {
        let window = window_rect(target)?;
        let (place, row) = SCENE.with_borrow(|s| (s.look.bar_place, row_height(&s.look)));
        // In a small window the panel may stick out, but it always stays on the screen.
        let screen = desktop::screen_of(target)?;
        let most = if whole { screen.width() } else { window.width().max(scale(target, 560)) };
        let w = width.min(most).min(screen.width());
        let h = scale(target, row) * rows.len() as i32 + scale(target, 2 * SCENE.with_borrow(|s| edge(&s.look)));
        let left = (window.center().0 - w / 2).min(screen.right - w).max(screen.left);
        let gap = scale(target, 40);
        let top = match place {
            BarPlace::Top => window.top + gap,
            // The first line stays in place while the list below it grows and shrinks.
            BarPlace::Center => window.top + (window.height() / 3).min((window.height() - h) / 2).max(0),
            BarPlace::Bottom => window.bottom - gap - h,
        };
        let top = top.min(screen.bottom - h).max(screen.top);
        Ok(Item::Panel { rect: Rect::new(left, top, left + w, top + h), rows, keys })
    }

    /// Shows a short text on its own.
    pub fn message(&self, target: HWND, text: &str) -> Result<()> {
        let panel = self.line(target, text)?;
        self.draw(target, vec![panel])
    }

    pub fn hide(&self) {
        SCENE.with_borrow_mut(|s| (s.hover, s.pressed, s.dragging) = (None, None, false));
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }
}

/// How long the bar of a level is.
const BAR: i32 = 110;
/// Space around the text of a key that is drawn as a key cap.
const CAP: i32 = 5;

/// Space between the edge of a panel and its rows. Round corners need more of it.
fn edge(look: &Config) -> i32 {
    if look.bar_corners >= 8 { 7 } else { 4 }
}

/// Space around the cover of music.
const COVER_EDGE: i32 = 6;

fn tile_height(target: HWND, font: i32) -> i32 {
    scale(target, font * 18 / 5)
}

/// The same for the control panel.
fn board_edge(look: &Config) -> i32 {
    edge(look) + 5
}

/// Space between a row and its text.
fn indent(look: &Config) -> i32 {
    if look.bar_corners >= 8 { 10 } else { 8 }
}

fn row_height(look: &Config) -> i32 {
    look.bar_font_size + look.bar_spacing
}

/// A little larger than the letters, at 100%.
fn icon_size(look: &Config) -> i32 {
    (look.bar_font_size + 4).min(row_height(look) - 2)
}

fn prepare_fonts(target: HWND) {
    let dpi = scale(target, 96);
    SCENE.with_borrow_mut(|s| {
        if s.dpi == dpi {
            return;
        }
        let font = |size: i32, weight: FONT_WEIGHT, name: &str| unsafe {
            CreateFontW(
                -(size * dpi / 96), 0, 0, 0, weight.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(name),
            )
        };
        unsafe {
            let _ = DeleteObject(s.badge_font.into());
            let _ = DeleteObject(s.small_font.into());
            let _ = DeleteObject(s.panel_font.into());
            let _ = DeleteObject(s.note_font.into());
            let _ = DeleteObject(s.sign_font.into());
            let _ = DeleteObject(s.large_font.into());
        }
        let weight = if s.look.hint_bold { FW_BOLD } else { FW_NORMAL };
        s.badge_font = font(s.look.font_size, weight, &s.look.hint_font);
        s.small_font = font((s.look.font_size * 3 / 4).max(8), weight, &s.look.hint_font);
        s.panel_font = font(s.look.bar_font_size, FW_NORMAL, &s.look.bar_font);
        s.note_font = font((s.look.bar_font_size * 6 / 7).max(9), FW_NORMAL, &s.look.bar_font);
        s.large_font = font(s.look.bar_font_size * 2, FW_NORMAL, &s.look.bar_font);
        s.sign_font = unsafe { sign_font((s.look.bar_font_size + 3) * dpi / 96) };
        s.dpi = dpi;
    });
}

pub fn text_size(dc: HDC, text: &[u16]) -> SIZE {
    let mut size = SIZE::default();
    let _ = unsafe { GetTextExtentPoint32W(dc, text, &mut size) };
    size
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        // Windows shuts down, and ends us without another word.
        WM_ENDSESSION if w.0 != 0 => {
            crate::taskbar::come_back();
            LRESULT(0)
        }
        // The app keeps the focus, or its menus would close.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let on_something = SCENE.with(|s| s.try_borrow().is_ok_and(|s| hit(&s, desktop::mouse()).pick.is_some()));
            if let Ok(cursor) = LoadCursorW(None, if on_something { IDC_HAND } else { IDC_ARROW }) {
                SetCursor(Some(cursor));
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut track);
            hover(hwnd, true);
            if w.0 & MK_LBUTTON != 0 {
                slide();
            }
            let dragging = SCENE.with(|s| {
                let Ok(mut s) = s.try_borrow_mut() else { return false };
                let is_hint = matches!(s.pressed, Some(Under::Hint(_)));
                s.dragging |= is_hint && w.0 & MK_LBUTTON != 0 && hit(&s, event_place()).pick != s.pressed;
                s.dragging
            });
            if dragging {
                if let Ok(cursor) = LoadCursorW(None, IDC_SIZEALL) {
                    SetCursor(Some(cursor));
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            hover(hwnd, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            SetCapture(hwnd);
            SCENE.with_borrow_mut(|s| (s.pressed, s.dragging) = (hit(s, event_place()).pick, false));
            // A slider goes there at once, and then follows the mouse.
            if let (WM_LBUTTONDOWN, Some(pick @ Under::Level(..))) = (msg, SCENE.with_borrow(|s| s.pressed)) {
                set_slider(pick);
            }
            LRESULT(0)
        }
        // Only now: the click that follows from this one must not come while the button is still down.
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let _ = ReleaseCapture();
            let is_click = SCENE.with_borrow_mut(|s| {
                let hit = hit(s, event_place());
                let pressed = s.pressed.take();
                if matches!(pressed, Some(Under::Level(..))) {
                    return false;
                }
                let dropped = std::mem::take(&mut s.dragging) && hit.pick != pressed;
                let pick = if dropped { pressed } else { hit.pick };
                let dropped = dropped.then(|| (hit.pick, event_place()));
                s.click = Click { pick, inside: hit.inside, other: msg == WM_RBUTTONUP, dropped };
                pick == pressed
            });
            if is_click {
                let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_CLICKED, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let (turned, flips) = ((w.0 >> 16) as i16, desktop::follows_fingers((w.0 >> 16) as i16));
            for _ in 0..WHEEL.with_borrow_mut(|wheel| wheel.turn(turned, flips.is_some())).abs() {
                let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_TURNED, WPARAM((turned <= 0) as usize), LPARAM((flips == Some(true)) as isize));
            }
            LRESULT(0)
        }
        _ if tray::forward(hwnd, msg, l) => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe fn show(hwnd: HWND, s: &Scene) -> Result<()> {
    present(hwnd, s.origin, s.size, |dc, bits| paint(dc, bits, s.size, s))?;
    let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE;
    SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)
}

/// Has something drawn in memory and hands it to Windows, which mixes it with what is below the window.
pub unsafe fn present(hwnd: HWND, at: (i32, i32), (width, height): (i32, i32), paint: impl FnOnce(HDC, *mut u32)) -> Result<()> {
    let mut bits = std::ptr::null_mut();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // the first row is the top one
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // Windows fills it with zeros, which is see-through.
    let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
    let dc = CreateCompatibleDC(None);
    let old = SelectObject(dc, bitmap.into());
    paint(dc, bits.cast());
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let (at, size) = (POINT { x: at.0, y: at.1 }, SIZE { cx: width, cy: height });
    let from = POINT::default();
    let result = UpdateLayeredWindow(
        hwnd, None, Some(&at), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA,
    );
    SelectObject(dc, old);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bitmap.into());
    result
}

/// Follows the mouse with the slider it went down on.
fn slide() {
    let new = SCENE.with(|s| {
        let s = s.try_borrow().ok()?;
        let Some(Under::Level(what, before)) = s.pressed else { return None };
        let cell = s.items.iter().find_map(|i| match i {
            Item::Board { cells, .. } => cells.iter().find(|c| c.pick == Some(Under::Tile(what))),
            _ => None,
        })?;
        let at = level_at(&cell.place, event_place().0);
        (at != before).then_some(Under::Level(what, at))
    });
    new.into_iter().for_each(set_slider);
}

fn set_slider(pick: Under) {
    let waits = SCENE.with_borrow_mut(|s| {
        let waits = matches!(s.click.pick, Some(Under::Level(..)));
        (s.pressed, s.click) = (Some(pick), Click { pick: Some(pick), inside: true, ..Default::default() });
        waits
    });
    // One message for each click that is taken: without one it would be a click next to the panel.
    if !waits {
        let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), MSG_CLICKED, WPARAM(0), LPARAM(0)) };
    }
}

/// Highlights what is under the mouse.
unsafe fn hover(hwnd: HWND, over: bool) {
    SCENE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        let now = if over { hit(&s, desktop::mouse()).rect } else { None };
        if s.hover != now && IsWindowVisible(hwnd).as_bool() {
            s.hover = now;
            let _ = show(hwnd, &s);
        }
    });
}

fn has(r: &Rect, (x, y): (i32, i32)) -> bool {
    (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
}

/// Where the mouse was when this message was sent. By now it can be somewhere else, when a drag starts quickly.
fn event_place() -> (i32, i32) {
    let at = unsafe { GetMessagePos() };
    (at as i16 as i32, (at >> 16) as i16 as i32)
}

/// What is at this place of the screen.
fn hit(s: &Scene, at: (i32, i32)) -> Hit {
    let px = |v: i32| v * s.dpi.max(96) / 96;
    for item in s.items.iter().rev() {
        match item {
            Item::Badge { spot, pick, .. } if has(&spot.rect, at) => {
                return Hit { pick: Some(*pick), inside: true, rect: None };
            }
            Item::Panel { rect, rows, .. } if has(rect, at) => {
                let row = (at.1 - rect.top - px(edge(&s.look))).div_euclid(px(row_height(&s.look)).max(1));
                let row = usize::try_from(row).ok().and_then(|i| rows.get(i).map(|r| (r, row_rect(rect, i, s))));
                let (pick, area) = match row {
                    Some((Row { pick: Some(pick), .. }, line)) => (Some(*pick), Some(line)),
                    Some((row, line)) if row.key.is_empty() => key_at(s, &row.text, &line, at.0).unzip(),
                    _ => (None, None),
                };
                return Hit { pick, inside: true, rect: area };
            }
            Item::Board { rect, cells, foot } if has(rect, at) => {
                let cell = cells.iter().find(|c| c.pick.is_some() && has(&c.place, at));
                if let Some((c, pick)) = cell.and_then(|c| Some((c, c.pick?))) {
                    let pick = match pick {
                        Under::Tile(what) if c.shape == Shape::Slider => Under::Level(what, level_at(&c.place, at.0)),
                        pick => pick,
                    };
                    return Hit { pick: Some(pick), inside: true, rect: Some(c.place) };
                }
                let line = (0..foot.len()).map(|i| (i, foot_rect(rect, i, foot.len(), s))).find(|l| has(&l.1, at));
                let (pick, area) = line.and_then(|(i, line)| key_at(s, &foot[i], &line, at.0)).unzip();
                return Hit { pick, inside: true, rect: area };
            }
            _ => {}
        }
    }
    Hit::default()
}

fn row_rect(panel: &Rect, index: usize, s: &Scene) -> Rect {
    let px = |v: i32| v * s.dpi.max(96) / 96;
    let height = px(row_height(&s.look));
    let top = panel.top + px(edge(&s.look)) + height * index as i32;
    Rect::new(panel.left + px(edge(&s.look)), top, panel.right - px(edge(&s.look)), top + height)
}

/// A line of text below the control panel.
fn foot_rect(board: &Rect, index: usize, count: usize, s: &Scene) -> Rect {
    let px = |v: i32| v * s.dpi.max(96) / 96;
    let (side, height) = (px(board_edge(&s.look)), px(row_height(&s.look)));
    // A little lower, so the text isn't too close to the tiles.
    let top = board.bottom - side + px(4) - height * (count - index) as i32;
    Rect::new(board.left + side, top, board.right - side, top + height)
}

/// The place on a slider in percent.
fn level_at(place: &Rect, x: i32) -> u8 {
    ((x - place.left) * 100 / (place.width() - 1).max(1)).clamp(0, 100) as u8
}

/// The key that a line of help names at this place, and where it is.
fn key_at(s: &Scene, text: &str, line: &Rect, x: i32) -> Option<(Under, Rect)> {
    let keys = pointer::keys_in(text);
    if keys.is_empty() {
        return None;
    }
    let px = |v: i32| v * s.dpi.max(96) / 96;
    unsafe {
        let dc = GetDC(None);
        let old = SelectObject(dc, s.panel_font.into());
        let width = |count: usize| text_size(dc, &wide(&text.chars().take(count).collect::<String>())).cx;
        let found = keys.into_iter().find_map(|(place, key, shift)| {
            let left = line.left + px(indent(&s.look));
            let (from, to) = (left + width(place.start) - px(3), left + width(place.end) + px(3));
            (from..to).contains(&x).then(|| (Under::Key(key, shift), Rect::new(from.max(line.left), line.top, to.min(line.right), line.bottom)))
        });
        SelectObject(dc, old);
        ReleaseDC(None, dc);
        found
    }
}

/// Where something of this size goes next to a place at the top or bottom of a screen.
fn at_edge((w, h): (i32, i32), place: &Rect, screen: &Rect, gap: i32) -> Rect {
    let left = place.left.min(screen.right - w - gap).max(screen.left);
    let top = if place.center().1 < screen.center().1 { place.bottom + gap } else { place.top - gap - h };
    Rect::new(left, top, left + w, top + h)
}

/// The top of a list to choose from that is as high as this. In the middle of the screen it keeps room for `most`, at the dock it
/// starts there.
fn list_top(target: HWND, screen: &Rect, height: i32, most: i32) -> i32 {
    SCENE.with_borrow(|s| {
        let look = &s.look;
        if look.list_place == ListPlace::Center || look.dock == Shown::Never {
            return (screen.center().1 - most / 2).max(screen.top);
        }
        // Other windows make room only for a dock that is always there.
        let gap = scale(target, if look.dock == Shown::Always { 6 } else { look.dock_height + 6 });
        let top = if look.dock_place == Edge::Top { screen.top + gap } else { screen.bottom - gap - height };
        top.min(screen.bottom - height).max(screen.top)
    })
}

/// The last column of a note that has two (with a tab between them), and the space before it.
unsafe fn column_width(dc: HDC) -> i32 {
    text_size(dc, &wide("   8888 MB")).cx
}

/// Next to a bar all notes are equally wide, so the bars are below each other.
unsafe fn note_width(dc: HDC, row: &Row) -> i32 {
    if let Some((first, _)) = row.note.split_once('\t') {
        return text_size(dc, &wide(first)).cx + column_width(dc);
    }
    let widest = if row.level.is_some() { "muted" } else { "" };
    text_size(dc, &wide(&row.note)).cx.max(if widest.is_empty() { 0 } else { text_size(dc, &wide(widest)).cx })
}

/// The font Windows has for its own signs. Windows 11 has a newer one.
pub unsafe fn sign_font(size: i32) -> HFONT {
    let make = |name| CreateFontW(-size, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, name);
    let (new, dc) = (make(w!("Segoe Fluent Icons")), GetDC(None));
    let old = SelectObject(dc, new.into());
    let mut name = [0u16; 32];
    GetTextFaceW(dc, Some(&mut name));
    SelectObject(dc, old);
    ReleaseDC(None, dc);
    if String::from_utf16_lossy(&name).starts_with("Segoe Fluent Icons") {
        return new;
    }
    let _ = DeleteObject(new.into());
    make(w!("Segoe MDL2 Assets"))
}

/// The halfway mix of two colours, used to dim letters already typed.
pub fn blend(a: u32, b: u32) -> u32 {
    ((a >> 1) & 0x7F7F7F) + ((b >> 1) & 0x7F7F7F)
}

/// A little of one colour in another.
pub fn hint_of(of: u32, on: u32) -> u32 {
    blend(blend(blend(of, on), on), on)
}

pub fn to_windows(r: &Rect) -> RECT {
    RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// The softness of the shadow around an item. 0 = it has none.
fn blur(item: &Item, look: &Config) -> i32 {
    match item {
        Item::Badge { .. } if look.hint_shadow => HINT_BLUR,
        Item::Panel { .. } | Item::Board { .. } if look.bar_shadow => BAR_BLUR,
        _ => 0,
    }
}

unsafe fn paint(dc: HDC, bits: *mut u32, (width, height): (i32, i32), s: &Scene) {
    let (dpi, look) = (s.dpi.max(96), &s.look);
    let px = |v: i32| v * dpi / 96;
    // Lines stay visible at any scaling.
    let line_px = |v: i32| if v == 0 { 0 } else { px(v).max(1) };
    let local = |r: &Rect| {
        Rect::new(r.left - s.origin.0, r.top - s.origin.1, r.right - s.origin.0, r.bottom - s.origin.1)
    };
    // Taken anew after Windows has drawn, as it uses the same memory.
    let canvas = || {
        let _ = GdiFlush();
        Canvas::new(std::slice::from_raw_parts_mut(bits, width as usize * height as usize), width, height)
    };
    let badge_corners = |spot: &Spot| px(if spot.small { look.hint_corners / 2 } else { look.hint_corners });
    SetBkMode(dc, TRANSPARENT);
    let old = SelectObject(dc, s.badge_font.into());
    // All shadows first, so that none falls on a hint or list next to it.
    for item in &s.items {
        let (rect, corners) = match item {
            Item::Badge { spot, .. } => (&spot.rect, badge_corners(spot)),
            Item::Outline { rect, .. } | Item::Panel { rect, .. } | Item::Board { rect, .. } => (rect, px(look.bar_corners)),
        };
        let blur = px(blur(item, look));
        if blur > 0 {
            canvas().shadow(&local(rect), corners, blur);
        }
    }
    for item in &s.items {
        match item {
            Item::Badge { spot, text, typed, fill: back, .. } => {
                let (r, text, corners) = (local(&spot.rect), shown(text, look), badge_corners(spot));
                canvas().card(&r, corners, *back, look.border_color, line_px(look.hint_border));
                let before = canvas().copy(&r);
                SelectObject(dc, if spot.small { s.small_font } else { s.badge_font }.into());
                let size = text_size(dc, &text);
                let x = r.left + (r.width() - size.cx) / 2;
                let y = r.top + (r.height() - size.cy) / 2;
                SetTextColor(dc, color(look.text_color));
                let _ = TextOutW(dc, x, y, &text);
                if let Some(done) = text.get(..*typed).filter(|t| !t.is_empty()) {
                    SetTextColor(dc, color(blend(look.text_color, *back)));
                    let _ = TextOutW(dc, x, y, done);
                }
                canvas().finish(&r, &before, look.hint_opacity as u32);
            }
            Item::Outline { rect, color, thick } => {
                let width = look.outline_width + if *thick { 2 } else { 0 };
                canvas().outline(&local(rect), px(look.outline_corners), *color, line_px(width));
            }
            Item::Panel { rect, rows, keys } => {
                let r = local(rect);
                let corners = px(look.bar_corners);
                canvas().card(&r, corners, look.bar_color, look.bar_border_color, line_px(look.bar_border));
                let height = px(row_height(look));
                SelectObject(dc, s.panel_font.into());
                // The boxes first, then all text.
                let lines: Vec<_> = (0..rows.len()).map(|i| row_rect(&r, i, s)).collect();
                let caps: Vec<_> = rows.iter().zip(&lines).map(|(row, line)| {
                    let has_cap = look.bar_key_caps && !row.key.is_empty();
                    has_cap.then(|| {
                        let size = text_size(dc, &wide(&row.key));
                        let tall = (size.cy + px(2)).min(height - px(2));
                        let (left, top) = (line.left + px(indent(look)), line.top + (height - tall) / 2);
                        Rect::new(left, top, left + (size.cx + 2 * px(CAP)).max(tall), top + tall)
                    })
                }).collect();
                if let Some(under) = s.hover.filter(|h| rect.intersect(h) == Some(*h)) {
                    canvas().fill(&local(&under), px((look.bar_corners - edge(look)).max(0)), hint_of(look.bar_text_color, look.bar_color));
                }
                for ((row, line), cap) in rows.iter().zip(&lines).zip(&caps) {
                    if row.selected {
                        canvas().fill(line, px((look.bar_corners - edge(look)).max(0)), look.bar_selected_color);
                    }
                    if row.line {
                        let rule = Rect::new(line.left + px(indent(look)), line.bottom - px(1).max(1), line.right - px(indent(look)), line.bottom);
                        canvas().fill(&rule, 0, hint_of(look.bar_text_color, look.bar_color));
                    }
                    if let Some(cap) = cap {
                        let below = if row.selected { look.bar_selected_color } else { look.bar_color };
                        canvas().fill(cap, px(look.bar_corners.min(5)), hint_of(look.bar_text_color, below));
                    }
                }
                for (row, line) in rows.iter().zip(&lines) {
                    if let Some((at, counts)) = row.level {
                        let below = if row.selected { look.bar_selected_color } else { look.bar_color };
                        let right = line.right - px(3 * indent(look)) - note_width(dc, row);
                        let (middle, half) = (line.center().1, px(2).max(1));
                        let whole = Rect::new(right - px(BAR), middle - half, right, middle + half);
                        canvas().fill(&whole, half, hint_of(look.bar_text_color, below));
                        let filled = Rect { right: whole.left + px(BAR) * at as i32 / 100, ..whole };
                        if filled.width() >= 2 * half {
                            canvas().fill(&filled, half, if counts { look.outline_color } else { blend(look.bar_text_color, below) });
                        }
                    }
                }
                let before = canvas().copy(&r);
                let single = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
                let mut icons = vec![];
                for ((row, line), cap) in rows.iter().zip(&lines).zip(&caps) {
                    let mut text = to_windows(line);
                    text.left += px(indent(look));
                    text.right -= px(indent(look));
                    if !row.key.is_empty() {
                        SetTextColor(dc, color(look.outline_color));
                        let (mut place, format) = cap.map_or((text, single), |c| (to_windows(&c), single | DT_CENTER));
                        DrawTextW(dc, &mut wide(&row.key), &mut place, format);
                        text.left += keys;
                    }
                    if let Icon::Shown(image) = &row.icon {
                        let place = Rect::new(text.left, line.top, text.left + px(icon_size(look)), line.bottom);
                        icons.push((place, image, if row.dim { 50 } else { 100 }));
                    }
                    text.left += px(row.icon.room(look));
                    SetTextColor(dc, color(if row.dim { blend(look.bar_text_color, look.bar_color) } else { look.bar_text_color }));
                    if !row.note.is_empty() {
                        let (mut note, below) = (wide(&row.note), if row.selected { look.bar_selected_color } else { look.bar_color });
                        let named = SetTextColor(dc, color(blend(look.bar_text_color, below)));
                        if let Some((first, last)) = row.note.split_once('\t') {
                            note = wide(first);
                            DrawTextW(dc, &mut wide(last), &mut text, single | DT_RIGHT);
                            text.right -= column_width(dc);
                        }
                        DrawTextW(dc, &mut note, &mut text, single | DT_RIGHT);
                        SetTextColor(dc, named);
                        text.right -= text_size(dc, &note).cx + px(2 * indent(look));
                    }
                    // Windows crashes on a text without any characters.
                    if !row.text.is_empty() {
                        DrawTextW(dc, &mut wide(&row.text), &mut text, single | DT_END_ELLIPSIS);
                    }
                }
                canvas().finish(&r, &before, look.bar_opacity as u32);
                // Last, so they stay solid like the text.
                icons.into_iter().for_each(|(place, image, opacity)| canvas().image(&place, image, opacity));
            }
            Item::Board { rect, cells, foot } => {
                let r = local(rect);
                canvas().card(&r, px(look.bar_corners), look.bar_color, look.bar_border_color, line_px(look.bar_border));
                let (ink, back, accent) = (look.bar_text_color, look.bar_color, look.outline_color);
                let (track, lit, quiet) = (hint_of(ink, back), blend(blend(accent, back), back), blend(ink, back));
                let round = px((look.bar_corners - edge(look)).clamp(0, 10));
                // The part of a slider that is filled, and the circle of a tile.
                let filled = |c: &Tile| c.level.filter(|_| c.shape == Shape::Slider).map(|(at, _)| {
                    let p = local(&c.place);
                    Rect { right: p.left + p.width() * at as i32 / 100, ..p }
                });
                let circle = |c: &Tile| {
                    let (p, size) = (local(&c.place), px(look.bar_font_size * 2 + 2));
                    Rect::new(p.left + px(9), p.center().1 - size / 2, p.left + px(9) + size, p.center().1 - size / 2 + size)
                };
                for c in cells {
                    let p = local(&c.place);
                    let back_of = match c.shape {
                        Shape::Head => None,
                        // The name of the month is only a title.
                        Shape::Button if c.pick.is_none() => None,
                        Shape::Day | Shape::Button if c.on => Some(accent),
                        Shape::Day => None,
                        Shape::Line => c.on.then_some(track),
                        _ => Some(if c.on { lit } else { track }),
                    };
                    if let Some(rgb) = back_of {
                        canvas().fill(&p, round, rgb);
                    }
                    if let (Shape::Music, Some((at, plays))) = (c.shape, c.level) {
                        let left = p.left + if c.image.is_some() { p.height() } else { px(10) };
                        let bar = Rect::new(left, p.bottom - px(8), p.right - px(10), p.bottom - px(5));
                        canvas().fill(&bar, px(1), hint_of(ink, track));
                        canvas().fill(&Rect { right: bar.left + bar.width() * at as i32 / 100, ..bar }, px(1), if plays { accent } else { quiet });
                    }
                    if let (Some(f), Some((_, counts))) = (filled(c), c.level) {
                        canvas().fill(&f, round, if counts { accent } else { quiet });
                    } else if c.shape == Shape::Tile {
                        let o = circle(c);
                        canvas().fill(&o, o.height() / 2, if c.on { accent } else { hint_of(ink, track) });
                    }
                    if c.selected || s.hover == Some(c.place) {
                        canvas().outline(&p, round, if c.selected { ink } else { quiet }, px(if c.selected { 2 } else { 1 }).max(1));
                    }
                }
                if let Some(under) = s.hover.filter(|h| cells.iter().all(|c| c.place != *h) && rect.intersect(h) == Some(*h)) {
                    canvas().fill(&local(&under), round, track);
                }
                let before = canvas().copy(&r);
                let single = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
                let write = |text: &str, place: Rect, font: HFONT, rgb: u32, format: DRAW_TEXT_FORMAT| {
                    // Windows crashes on a text without any characters.
                    if !text.is_empty() {
                        SelectObject(dc, font.into());
                        SetTextColor(dc, color(rgb));
                        DrawTextW(dc, &mut wide(text), &mut to_windows(&place), single | format);
                    }
                };
                let width_of = |text: &str| { SelectObject(dc, s.panel_font.into()); text_size(dc, &wide(text)).cx };
                for c in cells {
                    let p = local(&c.place);
                    let (picture, key) = (c.picture.map(String::from).unwrap_or_default(), c.key.map(String::from).unwrap_or_default());
                    let inner = Rect { left: p.left + px(10), right: p.right - px(10), ..p };
                    match (c.shape, filled(c)) {
                        (_, Some(f)) => {
                            let after_key = Rect { right: inner.right - width_of("W") - px(8), ..inner };
                            let name = Rect {
                                left: inner.left + if picture.is_empty() { 0 } else { px(look.bar_font_size + 12) },
                                right: after_key.right - width_of(if c.note.len() > 4 { &c.note } else { "100%" }) - px(8),
                                ..inner
                            };
                            // Twice: on the filled part in the color of the panel.
                            for (from, to, rgb) in [(p.left, f.right, back), (f.right, p.right, ink)] {
                                let saved = SaveDC(dc);
                                IntersectClipRect(dc, from, p.top, to, p.bottom);
                                write(&picture, inner, s.sign_font, rgb, DT_LEFT);
                                write(&c.name, name, s.panel_font, rgb, DT_LEFT);
                                write(&c.note, after_key, s.panel_font, rgb, DT_RIGHT);
                                write(&key, inner, s.panel_font, if rgb == back { back } else { accent }, DT_RIGHT);
                                let _ = RestoreDC(dc, saved);
                            }
                        }
                        (Shape::Small, _) => {
                            let middle = p.top + p.height() * 3 / 5;
                            write(&picture, Rect { top: p.top + px(3), bottom: middle, ..p }, s.sign_font, if c.on { accent } else { ink }, DT_CENTER);
                            write(&c.name, Rect { left: p.left + px(3), right: p.right - px(3), top: middle - px(2), bottom: p.bottom - px(3) }, s.note_font, ink, DT_CENTER);
                            write(&key, Rect { top: p.top + px(3), bottom: middle, right: p.right - px(7), ..p }, s.note_font, accent, DT_RIGHT);
                        }
                        (Shape::Head, _) => {
                            let inner = Rect { left: p.left + px(indent(look)), right: p.right - px(indent(look)), ..p };
                            write(&c.name, inner, s.panel_font, ink, DT_LEFT);
                            write(&c.note, inner, s.large_font, ink, DT_RIGHT);
                        }
                        (Shape::Day, _) => write(&c.name, p, s.note_font, if c.on { back } else if c.dim { quiet } else { ink }, DT_CENTER),
                        (Shape::Music, _) => {
                            let middle = p.center().1 - px(2);
                            let inner = Rect { left: p.left + if c.image.is_some() { p.height() } else { px(10) }, right: p.right - px(10), ..p };
                            let (artist, times) = c.note.split_once('\t').unwrap_or((&c.note, ""));
                            write(&c.name, Rect { top: p.top + px(3), bottom: middle + px(1), ..inner }, s.panel_font, ink, DT_LEFT);
                            let below = Rect { top: middle - px(1), bottom: p.bottom - px(9), ..inner };
                            let dim = blend(ink, track);
                            write(times, below, s.note_font, dim, DT_RIGHT);
                            let room = if times.is_empty() { 0 } else { text_size(dc, &wide(times)).cx + px(8) };
                            write(artist, Rect { right: below.right - room, ..below }, s.note_font, dim, DT_LEFT);
                        }
                        (Shape::Button, _) => {
                            let (rgb, letter) = if c.on { (back, back) } else { (ink, accent) };
                            let room = if key.is_empty() { 0 } else { width_of("W") + px(8) };
                            write(&key, Rect { right: p.right - px(8), ..p }, s.note_font, letter, DT_RIGHT);
                            let sign = if picture.is_empty() { 0 } else if c.name.is_empty() { p.width() } else { px(look.bar_font_size + 8) };
                            SelectObject(dc, s.note_font.into());
                            let text = text_size(dc, &wide(&c.name)).cx + px(1);
                            let left = p.left + ((p.width() - room - sign - text) / 2).max(px(6));
                            write(&picture, Rect { left: if c.name.is_empty() { p.left } else { left }, right: left + sign, ..p }, s.sign_font, rgb, if c.name.is_empty() { DT_CENTER } else { DT_LEFT });
                            write(&c.name, Rect { left: left + sign, right: p.right - room, ..p }, s.note_font, rgb, DT_LEFT);
                        }
                        (Shape::Line, _) => {
                            let inner = Rect { left: p.left + px(indent(look)), right: p.right - px(10), ..p };
                            let rgb = if c.dim { quiet } else { ink };
                            write(&picture, inner, s.sign_font, rgb, DT_LEFT);
                            write(&key, inner, s.panel_font, accent, DT_RIGHT);
                            let text = Rect { left: inner.left + px(look.bar_font_size + 12), right: inner.right - width_of("W") - px(8), ..inner };
                            write(&c.note, text, s.note_font, quiet, DT_RIGHT);
                            let room = if c.note.is_empty() { 0 } else { text_size(dc, &wide(&c.note)).cx + px(8) };
                            write(&c.name, Rect { right: text.right - room, ..text }, s.panel_font, rgb, DT_LEFT);
                        }
                        (Shape::Tile | Shape::Slider, _) => {
                            let (o, middle) = (circle(c), p.center().1);
                            write(&picture, o, s.sign_font, if c.on { back } else { ink }, DT_CENTER);
                            let text = Rect { left: o.right + px(9), right: inner.right - width_of("W") - px(4), ..p };
                            write(&c.name, Rect { top: p.top + px(5), bottom: middle + px(2), ..text }, s.panel_font, ink, DT_LEFT);
                            write(&c.note, Rect { top: middle, bottom: p.bottom - px(5), ..text }, s.note_font, blend(ink, if c.on { lit } else { track }), DT_LEFT);
                            write(&key, inner, s.panel_font, accent, DT_RIGHT);
                        }
                    }
                }
                for (i, text) in foot.iter().enumerate() {
                    let line = foot_rect(&r, i, foot.len(), s);
                    write(text, Rect { left: line.left + px(indent(look)), ..line }, s.panel_font, quiet, DT_LEFT);
                }
                canvas().finish(&r, &before, look.bar_opacity as u32);
                for (c, image) in cells.iter().filter_map(|c| Some((c, c.image.as_ref()?))) {
                    let p = local(&c.place);
                    canvas().image(&Rect { right: p.left + p.height(), ..p }, image, 100);
                }
            }
        }
    }
    SelectObject(dc, old);
}
