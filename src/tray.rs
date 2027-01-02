//! Icon in the notification area, with a small menu.

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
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
    Tutor,
    Controls,
    Today,
    Quit,
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    /// A red dot while a sequence is recorded.
    recording: Option<HICON>,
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
        let tray = Self { hwnd, icon: load_icon(true)?, recording: None };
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
            hIcon: self.recording.unwrap_or(self.icon),
            ..Default::default()
        };
        let tip = if self.recording.is_some() { "wJump is recording" } else { "wJump" };
        tip.encode_utf16().enumerate().for_each(|(i, c)| d.szTip[i] = c);
        d
    }

    pub fn add(&self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data()) };
    }

    pub fn set_recording(&mut self, on: bool) {
        let before = self.recording.take();
        self.recording = if on { red_dot().ok() } else { None };
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.data()) };
        if let Some(icon) = before {
            let _ = unsafe { DestroyIcon(icon) };
        }
    }

    /// Shows a notification.
    pub fn notify(&self, title: &str, text: &str) {
        let mut d = NOTIFYICONDATAW { uFlags: NIF_INFO, dwInfoFlags: NIIF_NOSOUND, ..self.data() };
        title.encode_utf16().take(63).enumerate().for_each(|(i, c)| d.szInfoTitle[i] = c);
        text.encode_utf16().take(255).enumerate().for_each(|(i, c)| d.szInfo[i] = c);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }

    /// Shows the menu at the cursor and waits for a choice.
    pub fn menu(&self) -> Option<Choice> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let add = |id: usize, text: PCWSTR| AppendMenuW(menu, MF_STRING, id, text);
            let _ = add(4, w!("Control panel"));
            let _ = add(5, w!("Today"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = add(1, w!("Settings"));
            let _ = add(3, w!("Practise the keys"));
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
                3 => Some(Choice::Tutor),
                4 => Some(Choice::Controls),
                5 => Some(Choice::Today),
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

fn red_dot() -> Result<HICON> {
    const SIZE: i32 = 32;
    // Twice the distance from the middle, which is between two pixels.
    let is_in = |i: i32| (2 * (i % SIZE) - SIZE + 1).pow(2) + (2 * (i / SIZE) - SIZE + 1).pow(2) <= 26 * 26;
    let pixels: Vec<u8> = (0..SIZE * SIZE).flat_map(|i| if is_in(i) { [0x3C, 0x3C, 0xF0, 0xFF] } else { [0; 4] }).collect();
    let mask = [0u8; (SIZE * SIZE / 8) as usize];
    unsafe { CreateIcon(None, SIZE, SIZE, 1, 32, mask.as_ptr(), pixels.as_ptr()) }
}

/// The icon that `build.rs` put into the exe, in the small or the normal size.
pub fn load_icon(small: bool) -> Result<HICON> {
    let (x, y) = if small { (SM_CXSMICON, SM_CYSMICON) } else { (SM_CXICON, SM_CYICON) };
    unsafe {
        let exe = GetModuleHandleW(None)?.into();
        let id = PCWSTR(1 as _);
        let (w, h) = (GetSystemMetrics(x), GetSystemMetrics(y));
        Ok(HICON(LoadImageW(Some(exe), id, IMAGE_ICON, w, h, LR_DEFAULTCOLOR)?.0))
    }
}
