//! Click-through, never-focused window that draws badges, outlines and panels.
//! Created once and reused.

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
/// Pixels of this colour are fully transparent.
const KEY: COLORREF = COLORREF(0x030201);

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
            let round = s.look.hint_corners / 2;
            let measure = |font: HFONT, sides: i32, ends: i32| {
                let old = SelectObject(dc, font.into());
                let (sides, ends) = (scale(target, sides), scale(target, ends));
                let size = |t: &String| {
                    let size = text_size(dc, &wide(t));
                    (size.cx + sides, size.cy + ends)
                };
                let sizes: Vec<_> = texts.iter().map(size).collect();
                SelectObject(dc, old);
                sizes
            };
            let small = measure(s.small_font, 3 + round / 2, 0);
            let sizes = measure(s.badge_font, 6 + round, 2).into_iter().zip(small).map(|(a, b)| [a, b]).collect();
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
        let has_panel = items.iter().any(|i| matches!(i, Item::Panel { .. }));
        let opacity = SCENE.with_borrow_mut(|s| {
            s.origin = (area.left, area.top);
            s.items = items;
            if has_panel { s.look.bar_opacity } else { s.look.hint_opacity }
        });
        unsafe {
            SetLayeredWindowAttributes(self.hwnd, KEY, (opacity * 255 / 100) as u8, LWA_COLORKEY | LWA_ALPHA)?;
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS;
            let (w, h) = (area.width(), area.height());
            SetWindowPos(self.hwnd, Some(HWND_TOPMOST), area.left, area.top, w, h, flags)?;
            let _ = InvalidateRect(Some(self.hwnd), None, false);
            let _ = UpdateWindow(self.hwnd);
        }
        Ok(())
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
            let gap = scale(target, 12);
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

fn row_height(look: &Config) -> i32 {
    look.bar_font_size + 12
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
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            // Draw off-screen first so keystrokes don't flicker.
            let mem = CreateCompatibleDC(Some(dc));
            let bitmap = CreateCompatibleBitmap(dc, client.right, client.bottom);
            let old = SelectObject(mem, bitmap.into());
            SCENE.with_borrow(|s| paint(mem, &client, s));
            let _ = BitBlt(dc, 0, 0, client.right, client.bottom, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ if tray::forward(hwnd, msg, l) => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe fn fill(dc: HDC, rect: &RECT, rgb: COLORREF) {
    let brush = CreateSolidBrush(rgb);
    FillRect(dc, rect, brush);
    let _ = DeleteObject(brush.into());
}

unsafe fn frame(dc: HDC, mut rect: RECT, rgb: u32, width: i32) {
    let brush = CreateSolidBrush(color(rgb));
    for _ in 0..width {
        FrameRect(dc, &rect, brush);
        rect = RECT { left: rect.left + 1, top: rect.top + 1, right: rect.right - 1, bottom: rect.bottom - 1 };
    }
    let _ = DeleteObject(brush.into());
}

/// A filled box with a thin border and round corners.
unsafe fn card(dc: HDC, r: &RECT, back: u32, border: u32, corners: i32) {
    if corners == 0 {
        fill(dc, r, color(back));
        return frame(dc, *r, border, 1);
    }
    let (brush, pen) = (CreateSolidBrush(color(back)), CreatePen(PS_SOLID, 1, color(border)));
    let (old_brush, old_pen) = (SelectObject(dc, brush.into()), SelectObject(dc, pen.into()));
    let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, 2 * corners, 2 * corners);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    let _ = DeleteObject(brush.into());
    let _ = DeleteObject(pen.into());
}

/// The halfway mix of two colours, used to dim letters already typed.
fn blend(a: u32, b: u32) -> u32 {
    ((a >> 1) & 0x7F7F7F) + ((b >> 1) & 0x7F7F7F)
}

unsafe fn paint(dc: HDC, client: &RECT, s: &Scene) {
    let (dpi, look) = (s.dpi.max(96), &s.look);
    let px = |v: i32| v * dpi / 96;
    let local = |r: &Rect| RECT {
        left: r.left - s.origin.0,
        top: r.top - s.origin.1,
        right: r.right - s.origin.0,
        bottom: r.bottom - s.origin.1,
    };
    fill(dc, client, KEY);
    SetBkMode(dc, TRANSPARENT);
    let old = SelectObject(dc, s.badge_font.into());
    for item in &s.items {
        match item {
            Item::Badge { spot, text, typed, fill: back } => {
                let (r, text) = (local(&spot.rect), wide(text));
                let corners = if spot.small { look.hint_corners / 2 } else { look.hint_corners };
                card(dc, &r, *back, look.border_color, px(corners));
                let font = SelectObject(dc, if spot.small { s.small_font } else { s.badge_font }.into());
                let size = text_size(dc, &text);
                let x = r.left + (r.right - r.left - size.cx) / 2;
                let y = r.top + (r.bottom - r.top - size.cy) / 2;
                SetTextColor(dc, color(look.text_color));
                let _ = TextOutW(dc, x, y, &text);
                if let Some(done) = text.get(..*typed).filter(|t| !t.is_empty()) {
                    SetTextColor(dc, color(blend(look.text_color, *back)));
                    let _ = TextOutW(dc, x, y, done);
                }
                SelectObject(dc, font);
            }
            Item::Outline { rect, color, thick } => {
                frame(dc, local(rect), *color, if *thick { px(3) } else { px(1) });
            }
            Item::Panel { rect, rows, keys } => {
                let r = local(rect);
                card(dc, &r, look.bar_color, look.bar_selected_color, px(look.bar_corners));
                let height = px(row_height(look));
                SelectObject(dc, s.panel_font.into());
                for (i, row) in rows.iter().enumerate() {
                    let top = r.top + px(EDGE) + height * i as i32;
                    let mut line =
                        RECT { left: r.left + px(EDGE), top, right: r.right - px(EDGE), bottom: top + height };
                    if row.selected {
                        let back = look.bar_selected_color;
                        card(dc, &line, back, back, px((look.bar_corners - EDGE).max(0)));
                    }
                    line.left += px(INDENT);
                    line.right -= px(INDENT);
                    SetTextColor(dc, color(if row.dim { blend(look.bar_text_color, look.bar_color) } else { look.bar_text_color }));
                    if !row.key.is_empty() {
                        SetTextColor(dc, color(look.outline_color));
                        DrawTextW(dc, &mut wide(&row.key), &mut line, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
                        SetTextColor(dc, color(look.bar_text_color));
                        line.left += keys;
                    }
                    // Windows crashes on a text without any characters.
                    if !row.text.is_empty() {
                        let format = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
                        DrawTextW(dc, &mut wide(&row.text), &mut line, format);
                    }
                }
                SelectObject(dc, s.badge_font.into());
            }
        }
    }
    SelectObject(dc, old);
}
