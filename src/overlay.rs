//! Click-through, never-focused window that draws badges, outlines and panels.
//! Created once and reused.

use crate::hints::place_badges;
use crate::model::Rect;
use crate::scanner::window_rect;
use crate::tray;
use std::cell::RefCell;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("wJumpOverlay");
/// Pixels of this colour are fully transparent.
const KEY: COLORREF = COLORREF(0x030201);
const BORDER: u32 = 0x463C14;
const PANEL: u32 = 0x1E2230;
const PANEL_SELECTED: u32 = 0x3B4A78;
const PANEL_TEXT: u32 = 0xE8ECF8;
const PANEL_DIM: u32 = 0x9AA3BD;

/// Something to draw, in screen coordinates. Colours are 0xRRGGBB.
pub enum Item {
    Badge { rect: Rect, text: String, typed: usize, fill: u32, ink: u32 },
    Outline { rect: Rect, color: u32, thick: bool },
    Panel { rect: Rect, rows: Vec<Row> },
}

pub struct Row {
    pub text: String,
    pub selected: bool,
    pub dim: bool,
}

#[derive(Default)]
struct Scene {
    origin: (i32, i32),
    items: Vec<Item>,
    badge_font: HFONT,
    panel_font: HFONT,
    /// What the fonts were made for: scaling and size.
    font_key: (i32, i32),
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

fn scale(target: HWND, v: i32) -> i32 {
    v * unsafe { GetDpiForWindow(target) }.max(96) as i32 / 96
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
            SetLayeredWindowAttributes(hwnd, KEY, 0, LWA_COLORKEY)?;
            Ok(Self { hwnd })
        }
    }

    /// Where the label of each target goes.
    pub fn layout(&self, target: HWND, targets: &[Rect], labels: &[String], font_size: i32) -> Vec<Rect> {
        let Some(area) = targets.iter().copied().reduce(|a, b| a.union(&b)) else { return vec![] };
        let sizes = self.measure(target, labels, font_size);
        place_badges(targets, &sizes, area)
    }

    fn measure(&self, target: HWND, texts: &[String], font_size: i32) -> Vec<(i32, i32)> {
        prepare_fonts(target, font_size);
        SCENE.with_borrow(|s| unsafe {
            let dc = GetDC(None);
            let old = SelectObject(dc, s.badge_font.into());
            let sizes = texts
                .iter()
                .map(|t| {
                    let size = text_size(dc, &wide(t));
                    (size.cx + scale(target, 6), size.cy + scale(target, 2))
                })
                .collect();
            SelectObject(dc, old);
            ReleaseDC(None, dc);
            sizes
        })
    }

    /// Replaces everything on the overlay and shows it.
    pub fn draw(&self, target: HWND, font_size: i32, items: Vec<Item>) -> Result<()> {
        prepare_fonts(target, font_size);
        let rect = |i: &Item| match i {
            Item::Badge { rect, .. } | Item::Outline { rect, .. } | Item::Panel { rect, .. } => *rect,
        };
        let Some(area) = items.iter().map(rect).reduce(|a, b| a.union(&b)) else {
            self.hide();
            return Ok(());
        };
        SCENE.with_borrow_mut(|s| {
            s.origin = (area.left, area.top);
            s.items = items;
        });
        unsafe {
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS;
            let (w, h) = (area.width(), area.height());
            SetWindowPos(self.hwnd, Some(HWND_TOPMOST), area.left, area.top, w, h, flags)?;
            let _ = InvalidateRect(Some(self.hwnd), None, false);
            let _ = UpdateWindow(self.hwnd);
        }
        Ok(())
    }

    /// A panel with one line per row, centred near the bottom of the target window.
    pub fn panel(&self, target: HWND, rows: Vec<Row>, width: i32) -> Result<Item> {
        let window = window_rect(target)?;
        let w = scale(target, width).min(window.width().max(scale(target, 200)));
        let h = scale(target, ROW_HEIGHT) * rows.len() as i32 + scale(target, 8);
        let left = window.center().0 - w / 2;
        let bottom = window.bottom - scale(target, 40);
        Ok(Item::Panel { rect: Rect::new(left, bottom - h, left + w, bottom), rows })
    }

    /// Shows a short text on its own.
    pub fn message(&self, target: HWND, text: &str) -> Result<()> {
        let row = Row { text: text.into(), selected: false, dim: false };
        let panel = self.panel(target, vec![row], 360)?;
        self.draw(target, 13, vec![panel])
    }

    pub fn hide(&self) {
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }
}

const ROW_HEIGHT: i32 = 26;

fn prepare_fonts(target: HWND, size: i32) {
    let dpi = scale(target, 96);
    SCENE.with_borrow_mut(|s| {
        if s.font_key == (dpi, size) {
            return;
        }
        let font = |size: i32, weight: FONT_WEIGHT, name: PCWSTR| unsafe {
            CreateFontW(
                -(size * dpi / 96), 0, 0, 0, weight.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, name,
            )
        };
        unsafe {
            let _ = DeleteObject(s.badge_font.into());
            let _ = DeleteObject(s.panel_font.into());
        }
        s.badge_font = font(size, FW_BOLD, w!("Consolas"));
        s.panel_font = font(14, FW_NORMAL, w!("Segoe UI"));
        s.font_key = (dpi, size);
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

/// The halfway mix of two colours, used to dim letters already typed.
fn blend(a: u32, b: u32) -> u32 {
    ((a >> 1) & 0x7F7F7F) + ((b >> 1) & 0x7F7F7F)
}

unsafe fn paint(dc: HDC, client: &RECT, s: &Scene) {
    let dpi = s.font_key.0.max(96);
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
            Item::Badge { rect, text, typed, fill: back, ink } => {
                let (r, text) = (local(rect), wide(text));
                fill(dc, &r, color(*back));
                frame(dc, r, BORDER, 1);
                let size = text_size(dc, &text);
                let x = r.left + (r.right - r.left - size.cx) / 2;
                let y = r.top + (r.bottom - r.top - size.cy) / 2;
                SetTextColor(dc, color(*ink));
                let _ = TextOutW(dc, x, y, &text);
                if let Some(done) = text.get(..*typed).filter(|t| !t.is_empty()) {
                    SetTextColor(dc, color(blend(*ink, *back)));
                    let _ = TextOutW(dc, x, y, done);
                }
            }
            Item::Outline { rect, color, thick } => {
                frame(dc, local(rect), *color, if *thick { px(3) } else { px(1) });
            }
            Item::Panel { rect, rows } => {
                let r = local(rect);
                fill(dc, &r, color(PANEL));
                frame(dc, r, PANEL_SELECTED, 1);
                SelectObject(dc, s.panel_font.into());
                for (i, row) in rows.iter().enumerate() {
                    let top = r.top + px(4) + px(ROW_HEIGHT) * i as i32;
                    let mut line =
                        RECT { left: r.left + px(4), top, right: r.right - px(4), bottom: top + px(ROW_HEIGHT) };
                    if row.selected {
                        fill(dc, &line, color(PANEL_SELECTED));
                    }
                    line.left += px(8);
                    line.right -= px(8);
                    SetTextColor(dc, color(if row.dim { PANEL_DIM } else { PANEL_TEXT }));
                    let format = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
                    DrawTextW(dc, &mut wide(&row.text), &mut line, format);
                }
                SelectObject(dc, s.badge_font.into());
            }
        }
    }
    SelectObject(dc, old);
}
