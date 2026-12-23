//! Which windows are on the screen, and what covers what.

use crate::model::Rect;
use crate::scanner::{class_name, window_rect};
use std::ffi::c_void;
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_OTHER_WINDOWS: usize = 6;

pub struct Window {
    pub hwnd: HWND,
    pub rect: Rect,
}

/// Visible windows, topmost first.
fn on_screen() -> Vec<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4);
        if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && cloaked == 0 {
            (*(param.0 as *mut Vec<HWND>)).push(hwnd);
        }
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut found as *mut _ as isize)) };
    found
}

pub fn taskbars() -> Vec<HWND> {
    let is_taskbar = |h: &HWND| {
        matches!(class_name(*h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    };
    on_screen().into_iter().filter(is_taskbar).collect()
}

/// Normal application windows, topmost first. Leaves out invisible helpers and floating overlays.
pub fn app_windows() -> Vec<Window> {
    on_screen()
        .into_iter()
        .filter(|&h| unsafe {
            let style = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
            GetWindowTextLengthW(h) > 0
                && ![WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE].iter().any(|&x| style.contains(x))
                && class_name(h) != "Progman"
        })
        .filter_map(|hwnd| Some(Window { hwnd, rect: window_rect(hwnd).ok()? }))
        .filter(|w| w.rect.width() > 60 && w.rect.height() > 60)
        .collect()
}

/// Other application windows worth scanning besides `target`.
pub fn others(windows: &[Window], target: HWND) -> Vec<HWND> {
    windows.iter().map(|w| w.hwnd).filter(|&h| h != target).take(MAX_OTHER_WINDOWS).collect()
}

/// True if a window above `hwnd` covers the point.
pub fn is_covered(windows: &[Window], hwnd: HWND, point: (i32, i32)) -> bool {
    windows.iter().take_while(|w| w.hwnd != hwnd).any(|w| w.rect.contains(point))
}

/// True if the window's app runs as administrator and wJump does not: Windows then blocks clicks.
pub fn is_out_of_reach(hwnd: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let theirs = is_elevated(process);
        let _ = CloseHandle(process);
        // Being refused the token is itself a sign of higher rights.
        theirs.unwrap_or(true) && !is_elevated(GetCurrentProcess()).unwrap_or(false)
    }
}

unsafe fn is_elevated(process: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
    let mut info = TOKEN_ELEVATION::default();
    let mut size = 0;
    let read = GetTokenInformation(
        token,
        TokenElevation,
        Some(&mut info as *mut _ as *mut c_void),
        size_of::<TOKEN_ELEVATION>() as u32,
        &mut size,
    );
    let _ = CloseHandle(token);
    read.ok().map(|_| info.TokenIsElevated != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_above_cover_a_point() {
        let win = |id: isize, rect| Window { hwnd: HWND(id as _), rect };
        let stack = [win(1, Rect::new(0, 0, 50, 50)), win(2, Rect::new(0, 0, 200, 200)), win(3, Rect::new(0, 0, 300, 300))];
        assert!(is_covered(&stack, HWND(2 as _), (10, 10)));
        assert!(!is_covered(&stack, HWND(2 as _), (100, 100)));
        assert!(!is_covered(&stack, HWND(1 as _), (10, 10)));
        assert!(is_covered(&stack, HWND(3 as _), (100, 100)));
    }
}
