//! Icon in the notification area, with a small menu.

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Sent by Windows to the overlay window when the icon is used.
const MSG_ICON: u32 = WM_APP + 20;
/// Posted to the message loop: lparam is the mouse message.
pub const MSG_TRAY: u32 = WM_APP + 21;
/// Posted to the message loop when Explorer restarted and lost the icon.
pub const MSG_TRAY_LOST: u32 = WM_APP + 22;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Settings,
    Quit,
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
}

/// Passes icon events from the window procedure to the message loop.
pub fn forward(hwnd: HWND, msg: u32, l: LPARAM) -> bool {
    use std::sync::OnceLock;
    static RESTARTED: OnceLock<u32> = OnceLock::new();
    let restarted = *RESTARTED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    let forwarded = match msg {
        MSG_ICON => MSG_TRAY,
        m if m == restarted && m != 0 => MSG_TRAY_LOST,
        _ => return false,
    };
    let _ = unsafe { PostMessageW(Some(hwnd), forwarded, WPARAM(0), l) };
    true
}

impl Tray {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let tray = Self { hwnd, icon: draw_icon()? };
        tray.add();
        Ok(tray)
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: MSG_ICON,
            hIcon: self.icon,
            ..Default::default()
        };
        "wJump".encode_utf16().enumerate().for_each(|(i, c)| d.szTip[i] = c);
        d
    }

    pub fn add(&self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data()) };
    }

    /// Shows the menu at the cursor and waits for a choice.
    pub fn menu(&self) -> Option<Choice> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let add = |id: usize, text: PCWSTR| AppendMenuW(menu, MF_STRING, id, text);
            let _ = add(1, w!("Settings"));
            let _ = add(2, w!("Quit wJump"));
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // Without this the menu would not close when clicking elsewhere.
            let _ = SetForegroundWindow(self.hwnd);
            let picked =
                TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, self.hwnd, None);
            let _ = DestroyMenu(menu);
            match picked.0 {
                1 => Some(Choice::Settings),
                2 => Some(Choice::Quit),
                _ => None,
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// A yellow hint badge with a "w".
pub fn draw_icon() -> Result<HICON> {
    const SIZE: i32 = 32;
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let picture = CreateCompatibleBitmap(screen, SIZE, SIZE);
        let mask = CreateBitmap(SIZE, SIZE, 1, 1, None);
        let mut all = RECT { left: 0, top: 0, right: SIZE, bottom: SIZE };

        // White in the mask is transparent; the badge itself is black.
        let old = SelectObject(dc, mask.into());
        FillRect(dc, &all, HBRUSH(GetStockObject(WHITE_BRUSH).0));
        SelectObject(dc, GetStockObject(BLACK_BRUSH));
        let _ = RoundRect(dc, 0, 2, SIZE, SIZE - 2, 10, 10);

        SelectObject(dc, picture.into());
        FillRect(dc, &all, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        let yellow = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x57DDFF));
        SelectObject(dc, yellow.into());
        let _ = RoundRect(dc, 0, 2, SIZE, SIZE - 2, 10, 10);
        let font = CreateFontW(
            -26, 0, 0, 0, FW_BOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY, 0, w!("Segoe UI"),
        );
        let old_font = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        all.bottom -= 5;
        DrawTextW(dc, &mut [b'w' as u16], &mut all, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

        SelectObject(dc, old_font);
        SelectObject(dc, old);
        let info = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: picture, ..Default::default() };
        let icon = CreateIconIndirect(&info);
        for o in [HGDIOBJ::from(picture), mask.into(), yellow.into(), font.into()] {
            let _ = DeleteObject(o);
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        icon
    }
}
