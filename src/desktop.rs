//! Which windows are on the screen, and what covers what.

use crate::scanner::class_name;
use std::ffi::c_void;
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_OTHER_WINDOWS: usize = 6;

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

/// The topmost application windows besides `target`, without invisible helpers and overlays.
pub fn app_windows(target: HWND) -> Vec<HWND> {
    on_screen()
        .into_iter()
        .filter(|&h| unsafe {
            let style = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
            let helper = [WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE];
            h != target
                && GetWindowTextLengthW(h) > 0
                && !helper.iter().any(|&x| style.contains(x))
                && class_name(h) != "Progman"
        })
        .take(MAX_OTHER_WINDOWS)
        .collect()
}

/// True if a click at the point reaches this window, not one covering it (a full-screen app hides
/// the taskbar, but the taskbar still counts as visible).
pub fn is_on_top(hwnd: HWND, (x, y): (i32, i32)) -> bool {
    unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) == hwnd }
}

/// True if the user is still in this window, or in a menu or dialog that belongs to it.
pub fn is_active(hwnd: HWND) -> bool {
    unsafe {
        let active = GetForegroundWindow();
        active == hwnd || (!active.is_invalid() && GetAncestor(active, GA_ROOTOWNER) == hwnd)
    }
}

/// True if the window's app runs as administrator and wJump does not. Windows then blocks our clicks,
/// and doesn't show us its keys, so letters typed for a hint would land in the app.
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
