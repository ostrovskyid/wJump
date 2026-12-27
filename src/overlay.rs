//! Click-through, never-focused window that draws badges, outlines and panels.
//! Created once and reused.

use crate::canvas::{shadow_reach, Canvas};
use crate::config::Config;
use crate::hints::{place_badges, Sizes, Spot};
use crate::model::{BarPlace, Place, Rect};
use crate::picture::Picture;
use crate::desktop;
use crate::scanner::window_rect;
use crate::tray;
use std::cell::RefCell;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("wJumpOverlay");
/// How soft shadows are.
const HINT_BLUR: i32 = 4;
const BAR_BLUR: i32 = 15;

/// Something to draw, in screen coordinates. Colours are 0xRRGGBB.
pub enum Item {
    Badge { spot: Spot, text: String, typed: usize, fill: u32 },
    Outline { rect: Rect, color: u32, thick: bool },
    /// `keys` is the width of the column for keys.
    Panel { rect: Rect, rows: Vec<Row>, keys: i32 },
}

#[derive(Default)]
pub struct Row {
    /// Shown in a column of its own before the text.
    pub key: String,
    pub text: String,
    pub selected: bool,
    pub dim: bool,
}

#[derive(Default)]
struct Scene {
    origin: (i32, i32),
    items: Vec<Item>,
    badge_font: HFONT,
    /// For badges in crowded places.
    small_font: HFONT,
    panel_font: HFONT,
    /// The scaling the fonts were made for. 0 = none yet.
    dpi: i32,
    look: Config,
}

thread_local!(static SCENE: RefCell<Scene> = RefCell::default());

pub struct Overlay {
    pub hwnd: HWND,
}

fn color(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xFF) << 16 | (rgb & 0xFF00) | rgb >> 16)
}

/// A hint as it is shown.
fn shown(label: &str, look: &Config) -> Vec<u16> {
    wide(&if look.hint_lowercase { label.to_lowercase() } else { label.into() })
}

fn wide(s: &str) -> Vec<u16> {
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
            Ok(Self { hwnd })
        }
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
            Item::Badge { spot: Spot { rect, .. }, .. } | Item::Outline { rect, .. } | Item::Panel { rect, .. } => *rect,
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
            self.show(s, area.width(), area.height())
        })
    }

    /// Draws the scene in memory and hands it to Windows, which mixes it with what is below.
    unsafe fn show(&self, s: &Scene, width: i32, height: i32) -> Result<()> {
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
        paint(dc, bits.cast(), (width, height), s);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let (at, size) = (POINT { x: s.origin.0, y: s.origin.1 }, SIZE { cx: width, cy: height });
        let from = POINT::default();
        let result = UpdateLayeredWindow(
            self.hwnd, None, Some(&at), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA,
        );
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bitmap.into());
        result?;
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE;
        SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)
    }

    /// The search bar: one line per row.
    pub fn bar(&self, target: HWND, rows: Vec<Row>) -> Result<Item> {
        let width = SCENE.with_borrow(|s| s.look.bar_width);
        self.panel(target, rows, scale(target, width), 0)
    }

    /// One line of text, as wide as it needs.
    pub fn line(&self, target: HWND, text: &str) -> Result<Item> {
        self.list(target, vec![Row { text: text.into(), ..Default::default() }])
    }

    /// Lines of text, as wide as they need.
    pub fn list(&self, target: HWND, rows: Vec<Row>) -> Result<Item> {
        prepare_fonts(target);
        let (width, keys) = SCENE.with_borrow(|s| unsafe {
            let dc = GetDC(None);
            let old = SelectObject(dc, s.panel_font.into());
            let gap = scale(target, 12 + if s.look.bar_key_caps { 2 * CAP } else { 0 });
            let keys = rows.iter().filter(|r| !r.key.is_empty()).map(|r| text_size(dc, &wide(&r.key)).cx + gap);
            let keys = keys.max().unwrap_or(0).max(scale(target, s.look.bar_font_size * 2));
            let widths = rows.iter().map(|r| {
                text_size(dc, &wide(&r.text)).cx + if r.key.is_empty() { 0 } else { keys }
            });
            let width = widths.max().unwrap_or(0);
            SelectObject(dc, old);
            ReleaseDC(None, dc);
            (width, keys)
        });
        self.panel(target, rows, width + scale(target, 2 * (EDGE + INDENT) + 8), keys)
    }

    /// Lists side by side in the middle of the screen, all of the same height.
    pub fn sheet(&self, target: HWND, columns: Vec<Vec<Row>>) -> Result<Vec<Item>> {
        let mut items = columns.into_iter().map(|rows| self.list(target, rows)).collect::<Result<Vec<_>>>()?;
        let sizes = items.iter().filter_map(|i| match i {
            Item::Panel { rect, .. } => Some((rect.width(), rect.height())),
            _ => None,
        });
        let (width, height) = sizes.fold((0, 0), |(w, h), size| (w + size.0, h.max(size.1)));
        let screen = desktop::screen_of(target)?;
        let mut left = (screen.center().0 - width / 2).max(screen.left);
        let top = (screen.center().1 - height / 2).max(screen.top);
        for item in &mut items {
            if let Item::Panel { rect, .. } = item {
                *rect = Rect::new(left, top, left + rect.width(), top + height);
                left = rect.right;
            }
        }
        Ok(items)
    }

    fn panel(&self, target: HWND, rows: Vec<Row>, width: i32, keys: i32) -> Result<Item> {
        let window = window_rect(target)?;
        let (place, row) = SCENE.with_borrow(|s| (s.look.bar_place, row_height(&s.look)));
        // In a small window the panel may stick out, but it always stays on the screen.
        let screen = desktop::screen_of(target)?;
        let w = width.min(window.width().max(scale(target, 560))).min(screen.width());
        let h = scale(target, row) * rows.len() as i32 + scale(target, 2 * EDGE);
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
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }
}

/// Space between the edge of a panel and its rows, and between a row and its text.
const EDGE: i32 = 4;
const INDENT: i32 = 8;
/// Space around the text of a key that is drawn as a key cap.
const CAP: i32 = 5;

fn row_height(look: &Config) -> i32 {
    look.bar_font_size + look.bar_spacing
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
        }
        let weight = if s.look.hint_bold { FW_BOLD } else { FW_NORMAL };
        s.badge_font = font(s.look.font_size, weight, &s.look.hint_font);
        s.small_font = font((s.look.font_size * 3 / 4).max(8), weight, &s.look.hint_font);
        s.panel_font = font(s.look.bar_font_size, FW_NORMAL, &s.look.bar_font);
        s.dpi = dpi;
    });
}

fn text_size(dc: HDC, text: &[u16]) -> SIZE {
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
        _ if tray::forward(hwnd, msg, l) => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

/// The halfway mix of two colours, used to dim letters already typed.
fn blend(a: u32, b: u32) -> u32 {
    ((a >> 1) & 0x7F7F7F) + ((b >> 1) & 0x7F7F7F)
}

/// A little of one colour in another.
fn hint_of(of: u32, on: u32) -> u32 {
    blend(blend(blend(of, on), on), on)
}

fn to_windows(r: &Rect) -> RECT {
    RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// The softness of the shadow around an item. 0 = it has none.
fn blur(item: &Item, look: &Config) -> i32 {
    match item {
        Item::Badge { .. } if look.hint_shadow => HINT_BLUR,
        Item::Panel { .. } if look.bar_shadow => BAR_BLUR,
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
            Item::Outline { rect, .. } | Item::Panel { rect, .. } => (rect, px(look.bar_corners)),
        };
        let blur = px(blur(item, look));
        if blur > 0 {
            canvas().shadow(&local(rect), corners, blur);
        }
    }
    for item in &s.items {
        match item {
            Item::Badge { spot, text, typed, fill: back } => {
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
                let lines: Vec<_> = (0..rows.len() as i32)
                    .map(|i| r.top + px(EDGE) + height * i)
                    .map(|top| Rect::new(r.left + px(EDGE), top, r.right - px(EDGE), top + height))
                    .collect();
                let caps: Vec<_> = rows.iter().zip(&lines).map(|(row, line)| {
                    let has_cap = look.bar_key_caps && !row.key.is_empty();
                    has_cap.then(|| {
                        let size = text_size(dc, &wide(&row.key));
                        let tall = (size.cy + px(2)).min(height - px(2));
                        let (left, top) = (line.left + px(INDENT), line.top + (height - tall) / 2);
                        Rect::new(left, top, left + (size.cx + 2 * px(CAP)).max(tall), top + tall)
                    })
                }).collect();
                for ((row, line), cap) in rows.iter().zip(&lines).zip(&caps) {
                    if row.selected {
                        canvas().fill(line, px((look.bar_corners - EDGE).max(0)), look.bar_selected_color);
                    }
                    if let Some(cap) = cap {
                        let below = if row.selected { look.bar_selected_color } else { look.bar_color };
                        canvas().fill(cap, px(look.bar_corners.min(5)), hint_of(look.bar_text_color, below));
                    }
                }
                let before = canvas().copy(&r);
                let single = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
                for ((row, line), cap) in rows.iter().zip(&lines).zip(&caps) {
                    let mut text = to_windows(line);
                    text.left += px(INDENT);
                    text.right -= px(INDENT);
                    if !row.key.is_empty() {
                        SetTextColor(dc, color(look.outline_color));
                        let (mut place, format) = cap.map_or((text, single), |c| (to_windows(&c), single | DT_CENTER));
                        DrawTextW(dc, &mut wide(&row.key), &mut place, format);
                        text.left += keys;
                    }
                    SetTextColor(dc, color(if row.dim { blend(look.bar_text_color, look.bar_color) } else { look.bar_text_color }));
                    // Windows crashes on a text without any characters.
                    if !row.text.is_empty() {
                        DrawTextW(dc, &mut wide(&row.text), &mut text, single | DT_END_ELLIPSIS);
                    }
                }
                canvas().finish(&r, &before, look.bar_opacity as u32);
            }
        }
    }
    SelectObject(dc, old);
}
