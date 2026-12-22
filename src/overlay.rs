//! Click-through, never-focused window that draws the hint badges. Created once and reused.

use crate::hints::place_badges;
use crate::model::{Action, Rect};
use crate::scanner::window_rect;
use std::cell::RefCell;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("wJumpOverlay");
/// Pixels of this colour are fully transparent.
const KEY: COLORREF = rgb(1, 2, 3);

const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    COLORREF(r | g << 8 | b << 16)
}

#[derive(Default)]
struct Scene {
    /// Badge area in window coordinates, and its label.
    badges: Vec<(RECT, Vec<u16>)>,
    typed: usize,
    prefix: Vec<u16>,
    fill: COLORREF,
    font: HFONT,
}

thread_local!(static SCENE: RefCell<Scene> = RefCell::default());

pub struct Overlay {
    pub hwnd: HWND,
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

    /// Shows a label on each target (screen coordinates).
    pub fn show(&self, target: HWND, targets: &[Rect], labels: &[String]) -> Result<()> {
        let Some(area) = targets.iter().copied().reduce(|a, b| a.union(&b)) else { return Ok(()) };
        let (font, sizes) = measure(target, labels);
        self.present(area, &place_badges(targets, &sizes, area), labels, font)
    }

    /// Shows a short text in the middle of the target window.
    pub fn message(&self, target: HWND, text: &str) -> Result<()> {
        let text = [text.to_string()];
        let (font, sizes) = measure(target, &text);
        let (x, y) = window_rect(target)?.center();
        let (w, h) = sizes[0];
        let area = Rect::new(x - w / 2, y - h / 2, x - w / 2 + w, y - h / 2 + h);
        self.present(area, &[area], &text, font)
    }

    fn present(&self, area: Rect, badges: &[Rect], labels: &[String], font: HFONT) -> Result<()> {
        let badges = badges
            .iter()
            .zip(labels)
            .map(|(r, l)| {
                let r = RECT {
                    left: r.left - area.left,
                    top: r.top - area.top,
                    right: r.right - area.left,
                    bottom: r.bottom - area.top,
                };
                (r, wide(l))
            })
            .collect();
        SCENE.with_borrow_mut(|s| {
            let _ = unsafe { DeleteObject(s.font.into()) };
            *s = Scene { badges, font, ..Default::default() };
        });
        self.update("", Action::Click);
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                area.left,
                area.top,
                area.width(),
                area.height(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
            let _ = UpdateWindow(self.hwnd);
        }
        Ok(())
    }

    /// Redraws after a keystroke.
    pub fn update(&self, typed: &str, action: Action) {
        SCENE.with_borrow_mut(|s| {
            s.prefix = wide(typed);
            s.typed = s.prefix.len();
            s.fill = match action {
                Action::Click => rgb(255, 221, 87),
                Action::DoubleClick => rgb(134, 239, 172),
                Action::RightClick => rgb(147, 197, 253),
            };
        });
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
    }

    pub fn hide(&self) {
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }
}

/// The badge font for the target's display scaling, and the badge size of each text.
fn measure(target: HWND, texts: &[String]) -> (HFONT, Vec<(i32, i32)>) {
    unsafe {
        let px = |v: i32| v * GetDpiForWindow(target).max(96) as i32 / 96;
        let font = CreateFontW(
            -px(13), 0, 0, 0, FW_BOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Consolas"),
        );
        let dc = GetDC(None);
        let old = SelectObject(dc, font.into());
        let sizes = texts
            .iter()
            .map(|t| {
                let mut s = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &wide(t), &mut s);
                (s.cx + px(6), s.cy + px(2))
            })
            .collect();
        SelectObject(dc, old);
        ReleaseDC(None, dc);
        (font, sizes)
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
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
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe fn paint(dc: HDC, client: &RECT, s: &Scene) {
    let clear = CreateSolidBrush(KEY);
    let fill = CreateSolidBrush(s.fill);
    let border = CreateSolidBrush(rgb(70, 60, 20));
    FillRect(dc, client, clear);
    let old = SelectObject(dc, s.font.into());
    SetBkMode(dc, TRANSPARENT);
    for (rect, label) in s.badges.iter().filter(|(_, l)| l.starts_with(&s.prefix)) {
        FillRect(dc, rect, fill);
        FrameRect(dc, rect, border);
        // Typed letters are dimmed, the rest is what is left to press.
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, label, &mut size);
        let x = rect.left + (rect.right - rect.left - size.cx) / 2;
        let y = rect.top + (rect.bottom - rect.top - size.cy) / 2;
        SetTextColor(dc, rgb(20, 20, 20));
        let _ = TextOutW(dc, x, y, label);
        if s.typed > 0 {
            SetTextColor(dc, rgb(160, 130, 60));
            let _ = TextOutW(dc, x, y, &label[..s.typed]);
        }
    }
    SelectObject(dc, old);
    for b in [clear, fill, border] {
        let _ = DeleteObject(b.into());
    }
}
