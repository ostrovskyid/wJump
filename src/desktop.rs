//! Which windows are on the screen, and what covers what.

use crate::arrange::{self, Change, Side};
use crate::commands::Command;
use crate::model::{shows, Rect};
use crate::scanner::{class_name, window_rect};
use crate::scenes::{self, Open, Placed};
use crate::virtual_desktop::{self, Locator, To};
use std::ffi::c_void;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use windows::core::{w, Result, BOOL, GUID, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HWND, LPARAM, POINT, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWM_CLOAKED_SHELL,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_OTHER_WINDOWS: usize = 6;
/// Under this, Windows keeps the id of the app of a window.
const APP_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

/// Windows that are not hidden, topmost first. Minimized ones are included.
fn open_windows() -> Vec<HWND> {
    windows_with(0)
}

/// `cloak` says why Windows hides them. The shell does it to windows on other desktops.
fn windows_with(cloak: u32) -> Vec<HWND> {
    struct Search {
        cloak: u32,
        found: Vec<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        let s = &mut *(param.0 as *mut Search);
        if IsWindowVisible(hwnd).as_bool() && cloak_of(hwnd) == s.cloak {
            s.found.push(hwnd);
        }
        true.into()
    }
    let mut s = Search { cloak, found: Vec::new() };
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut s as *mut _ as isize)) };
    s.found
}

fn cloak_of(hwnd: HWND) -> u32 {
    let mut cloaked = 0u32;
    let out = &mut cloaked as *mut _ as *mut c_void;
    let _ = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, out, 4) };
    cloaked
}

/// True on another virtual desktop, among others.
pub fn is_cloaked(hwnd: HWND) -> bool {
    cloak_of(hwnd) != 0
}

/// The windows of notifications that are showing. `EnumWindows` leaves them out.
pub fn notifications() -> Vec<HWND> {
    let mut found = notification_windows();
    found.retain(|&h| !is_history(h));
    found
}

/// Windows' list of the last notifications, if it is open.
pub fn history() -> Option<HWND> {
    notification_windows().into_iter().find(|&h| is_history(h))
}

/// It takes the whole height of the screen, single ones are small.
fn is_history(hwnd: HWND) -> bool {
    let tall = |r: Rect| screen_of(hwnd).is_ok_and(|s| r.height() > s.height() * 3 / 4);
    window_rect(hwnd).is_ok_and(tall)
}

fn notification_windows() -> Vec<HWND> {
    let mut found = vec![];
    let mut last = None;
    while let Ok(hwnd) = unsafe { FindWindowExW(None, last, w!("Windows.UI.Core.CoreWindow"), None) } {
        last = Some(hwnd);
        let shown = unsafe { IsWindowVisible(hwnd) }.as_bool() && cloak_of(hwnd) == 0;
        let has_room = || window_rect(hwnd).is_ok_and(|r| r.width() > 1 && r.height() > 1);
        if shown && has_room() && app_name(hwnd) == "shellexperiencehost" {
            found.push(hwnd);
        }
    }
    found
}

/// The list of icons that the taskbar hides, if it is open.
pub fn hidden_icons() -> Option<HWND> {
    let list = unsafe { FindWindowExW(None, None, w!("TopLevelWindowForOverflowXamlIsland"), None) };
    list.ok().filter(|&h| unsafe { IsWindowVisible(h) }.as_bool() && cloak_of(h) == 0)
}

pub fn main_taskbar() -> Result<HWND> {
    unsafe { FindWindowExW(None, None, w!("Shell_TrayWnd"), None) }
}

/// Asks a window to close, as its X button does. It may ask its user something first. Returns why it can't.
pub fn close(hwnd: HWND) -> Result<Option<&'static str>> {
    if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        return Ok(Some("This window is not responding"));
    }
    if is_out_of_reach(hwnd) {
        return Ok(Some("This app runs as administrator. Start wJump the same way"));
    }
    unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))? };
    Ok(None)
}

/// False once a window was closed, or hidden as some apps do instead.
pub fn is_shown(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

fn on_screen() -> Vec<HWND> {
    let mut found = open_windows();
    found.retain(|&h| !unsafe { IsIconic(h) }.as_bool());
    found
}

/// Windows that came since then, also menus. Not ours.
pub fn new_windows(before: &[isize]) -> Vec<HWND> {
    let ours = std::process::id();
    let mut found = open_windows();
    found.retain(|&h| !before.contains(&(h.0 as isize)) && process_id(h) != ours || class_name(h) == "#32768");
    found
}

pub fn all_windows() -> Vec<isize> {
    open_windows().into_iter().map(|h| h.0 as isize).collect()
}

/// True for application windows, false for invisible helpers and overlays.
pub fn is_app_window(h: HWND) -> bool {
    unsafe {
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let helper = [WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE];
        GetWindowTextLengthW(h) > 0 && !helper.iter().any(|&x| style.contains(x)) && class_name(h) != "Progman"
    }
}

pub fn taskbars() -> Vec<HWND> {
    let is_taskbar = |h: &HWND| {
        matches!(class_name(*h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    };
    on_screen().into_iter().filter(is_taskbar).collect()
}

/// The topmost application windows besides `target`, without invisible helpers and overlays, and without those
/// that others cover completely: reading them takes time, and nothing there can be clicked.
pub fn app_windows(target: HWND) -> Vec<HWND> {
    let mut in_front = vec![];
    let mut found = vec![];
    for h in on_screen().into_iter().filter(|&h| is_app_window(h)) {
        let Ok(area) = visible_rect(h) else { continue };
        if h != target && shows(area, &in_front) {
            found.push(h);
            if found.len() == MAX_OTHER_WINDOWS {
                break;
            }
        }
        // Layered windows can be see-through.
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32);
        if !style.contains(WS_EX_LAYERED) {
            in_front.push(area);
        }
    }
    found
}

/// An open application window.
pub struct Window {
    pub hwnd: HWND,
    pub app: String,
    pub title: String,
    /// See `is_out_of_reach`.
    pub out_of_reach: bool,
}

impl Window {
    fn new(hwnd: HWND) -> Self {
        let (app, out_of_reach) = with_process(hwnd, |p| (name_of(p), is_above_us(p))).unwrap_or_default();
        Self { hwnd, app, title: title(hwnd), out_of_reach }
    }

    pub fn name(&self) -> String {
        // In front, because the end of a long title is cut off.
        let mark = if self.out_of_reach { "Admin:  " } else { "" };
        format!("{mark}{}   ({})", self.title, self.app)
    }
}

/// All application windows of this desktop, the last used first.
pub fn window_list() -> Vec<HWND> {
    open_windows().into_iter().filter(|&h| is_app_window(h)).collect()
}

/// All application windows besides `target`, the last used first. Never waits for an app.
pub fn windows(target: HWND) -> Vec<Window> {
    open_windows().into_iter().filter(|&h| h != target && is_app_window(h)).map(Window::new).collect()
}

/// Windows on other desktops, with the name of their desktop. Asks the shell, so not for the UI
/// thread. COM must be initialised.
pub fn windows_elsewhere() -> Vec<(Window, String)> {
    let hidden = windows_with(DWM_CLOAKED_SHELL);
    let Ok(place) = Locator::new() else { return vec![] };
    if place.all.count() < 2 {
        return vec![];
    }
    let found = hidden.into_iter().filter(|&h| is_app_window(h)).filter_map(|hwnd| {
        let desktop = place.desktop_of(hwnd).filter(|&d| d != place.all.current)?;
        Some((Window::new(hwnd), place.all.name(desktop)))
    });
    found.collect()
}

/// Moves a window to another virtual desktop, and stays. Windows leaves it the focus although nobody sees it any more, so
/// the next window here gets that, or the desktop itself.
pub fn send_away(hwnd: HWND, to: To) -> Result<Option<&'static str>> {
    if is_shell(hwnd) {
        return Ok(Some("No window is active"));
    }
    let all = virtual_desktop::Desktops::read();
    if all.find(to) == Some(all.current) {
        return Ok(Some("The window is on this desktop"));
    }
    let had_focus = is_active(hwnd);
    let result = virtual_desktop::move_window(hwnd, to)?;
    if result.is_none() && had_focus {
        let belongs = |h: HWND| unsafe { GetAncestor(h, GA_ROOTOWNER) } == hwnd;
        let next = on_screen().into_iter().find(|&h| is_app_window(h) && !is_shell(h) && !belongs(h));
        focus(next.unwrap_or_else(|| unsafe { GetShellWindow() }))?;
    }
    Ok(result)
}

/// Moves a window to another virtual desktop and goes there with it.
pub fn take_along(hwnd: HWND, to: To) -> Result<Option<&'static str>> {
    if is_shell(hwnd) {
        return Ok(Some("No window is active"));
    }
    match virtual_desktop::move_window(hwnd, to)? {
        // It is still the topmost window, so it mostly gets the focus there. Focusing it here would do
        // nothing: it has the focus already.
        None => {
            let done = virtual_desktop::go(to)?;
            keep_focus(hwnd);
            Ok(done)
        }
        why => Ok(why),
    }
}

/// Windows sometimes gives the focus to its hidden search window instead of one that came along. Looks for a moment,
/// on a thread of its own, and gives it back. If the user went to another app meanwhile, that one keeps it.
fn keep_focus(hwnd: HWND) {
    const LOOK: std::time::Duration = std::time::Duration::from_millis(50);
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        let hwnd = HWND(window as _);
        for _ in 0..16 {
            std::thread::sleep(LOOK);
            if !is_cloaked(hwnd) && !is_active(hwnd) && !window_list().contains(&active()) {
                let _ = focus(hwnd);
            }
        }
    });
}

pub fn is_shell(hwnd: HWND) -> bool {
    hwnd == unsafe { GetShellWindow() } || matches!(class_name(hwnd).as_str(), "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// True if nothing the user works with has the focus, only the taskbar and the like.
pub fn is_nothing_active() -> bool {
    let active = unsafe { GetForegroundWindow() };
    active.is_invalid()
        || is_shell(active)
        || (!is_app_window(active) && matches!(app_name(active).as_str(), "explorer" | "shellexperiencehost"))
}

/// Windows keeps a copy of the title, so this never waits for the app.
pub fn title(hwnd: HWND) -> String {
    let mut text = [0u16; 200];
    let n = unsafe { GetWindowTextW(hwnd, &mut text) } as usize;
    String::from_utf16_lossy(&text[..n])
}

/// The program a window belongs to, as "chrome" for chrome.exe.
pub fn app_name(hwnd: HWND) -> String {
    with_process(hwnd, name_of).unwrap_or_default()
}

/// Asks something about the process of a window. None if Windows refuses.
fn with_process<T>(hwnd: HWND, ask: impl FnOnce(HANDLE) -> T) -> Option<T> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let answer = ask(process);
        let _ = CloseHandle(process);
        Some(answer)
    }
}

/// The program a window belongs to, with its folder.
pub fn program(hwnd: HWND) -> Option<String> {
    with_process(hwnd, path_of).filter(|p| !p.is_empty())
}

pub fn process_id(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// The ids under which Windows may know the app of a window: that of the window, then that of its program.
/// COM must be initialised.
pub fn app_ids(hwnd: HWND) -> Vec<String> {
    let of_window = || unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        Some(store.GetValue(&APP_ID).ok()?.to_string())
    };
    let of_program = |process: HANDLE| {
        let mut id = [0u16; 256];
        let mut n = id.len() as u32;
        let found = unsafe { GetApplicationUserModelId(process, &mut n, Some(PWSTR(id.as_mut_ptr()))) };
        // The length has the zero at the end.
        (found == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&id[..(n as usize).saturating_sub(1)]))
    };
    let ids = [of_window(), with_process(hwnd, of_program).flatten()];
    ids.into_iter().flatten().filter(|id| !id.is_empty()).collect()
}

/// The program of a process, as `app_name`.
pub fn program_name(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let name = name_of(process);
        let _ = CloseHandle(process);
        Some(name)
    }
}

fn name_of(process: HANDLE) -> String {
    let path = path_of(process).to_lowercase();
    let file = path.rsplit('\\').next().unwrap_or_default();
    file.strip_suffix(".exe").unwrap_or(file).to_string()
}

fn path_of(process: HANDLE) -> String {
    let mut path = [0u16; 520];
    let mut n = path.len() as u32;
    let read = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n) };
    if read.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&path[..n as usize])
}

/// True for a window of the user's that is still there, also on another desktop. Not for the UI thread,
/// and COM must be initialised.
pub fn can_go_to(hwnd: HWND) -> bool {
    let is_here = || match cloak_of(hwnd) {
        0 => true,
        // The shell hides closed windows of its own like this, too.
        DWM_CLOAKED_SHELL => Locator::new().is_ok_and(|p| p.desktop_of(hwnd).is_some_and(|d| d != p.all.current)),
        _ => false,
    };
    unsafe { IsWindowVisible(hwnd) }.as_bool() && is_app_window(hwnd) && !is_shell(hwnd) && is_here()
}

pub fn exists(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

/// The window keys go to, or the desktop when there is none.
pub fn active() -> HWND {
    unsafe {
        let active = GetForegroundWindow();
        if active.is_invalid() { GetShellWindow() } else { active }
    }
}

pub fn is_maximized(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd) }.as_bool()
}

pub fn is_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd) }.as_bool()
}

/// What is known of a wheel message that is handled now. None if it is from a mouse. True if the touchpad moves pages along with the
/// fingers, as Windows does unless it is told otherwise: then fingers that go up turn the wheel down.
pub fn follows_fingers(turned: i16) -> Option<bool> {
    let mut source = INPUT_MESSAGE_SOURCE::default();
    let said = unsafe { GetCurrentInputMessageSource(&mut source) }.is_ok() && source.deviceType == IMDT_TOUCHPAD;
    // Not every touchpad says so, but a wheel has whole steps.
    if !said && turned % WHEEL_DELTA as i16 == 0 {
        return None;
    }
    let (mut other, mut size) = (0u32, 4u32);
    let (key, to) = (w!(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad"), Some((&raw mut other).cast()));
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("ScrollDirection"), RRF_RT_REG_DWORD, None, to, Some(&mut size)) };
    Some(other == 0)
}

/// Date and time, as "2026-12-28 09:55".
pub fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// Brings a window to the front. No keys may be captured any more.
pub fn focus(hwnd: HWND) -> Result<()> {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        // Windows gives focus only to the program behind the latest input. On a busy PC it can still be handling
        // that input when we ask, and refuse.
        let mut result = Ok(());
        for wait in [0, 5, 10, 20, 40] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            crate::action::touch_keyboard()?;
            result = SetForegroundWindow(hwnd).ok();
            if result.is_ok() {
                break;
            }
        }
        if result.is_ok() && is_cloaked(hwnd) {
            follow(hwnd);
        }
        result
    }
}

/// Windows mostly goes to the desktop of a window that gets the focus, but not if the desktop it leaves is empty. So this looks a
/// moment later, on a thread of its own, and goes there if nobody did.
fn follow(hwnd: HWND) {
    let window = hwnd.0 as isize;
    std::thread::spawn(move || unsafe {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let hwnd = HWND(window as _);
        if !is_cloaked(hwnd) || CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        // Dropped before COM ends.
        let to = Locator::new().ok().and_then(|l| l.desktop_of(hwnd).filter(|&d| d != l.all.current));
        CoUninitialize();
        if to.is_some_and(|to| virtual_desktop::go(To::Number(to)).is_ok()) {
            keep_focus(hwnd);
        }
    });
}

/// Carries out a command about windows. Returns what to tell the user if it can't.
pub fn command(target: HWND, command: Command) -> Result<Option<&'static str>> {
    let side = match command {
        Command::FocusLeft => Side::Left,
        Command::FocusDown => Side::Down,
        Command::FocusUp => Side::Up,
        Command::FocusRight => Side::Right,
        _ => return change(target, command),
    };
    let others: Vec<_> = on_screen()
        .into_iter()
        .filter(|&h| h != target && is_app_window(h))
        .filter_map(|h| window_rect(h).ok().filter(|r| can_be_seen(h, r)).map(|r| (h, r)))
        .collect();
    let rects: Vec<_> = others.iter().map(|o| o.1).collect();
    match arrange::neighbour(window_rect(target)?, &rects, side) {
        Some(i) => focus(others[i].0).map(|_| None),
        None => Ok(Some("No window on that side")),
    }
}

const ONE_SCREEN: &str = "There is only one screen";

/// The topmost window on this screen that can be seen.
fn top_window(screen: Rect, not: HWND) -> Option<HWND> {
    let is_there = |h: HWND| screen_of(h).is_ok_and(|s| s == screen) && window_rect(h).is_ok_and(|r| can_be_seen(h, &r));
    on_screen().into_iter().find(|&h| h != not && is_app_window(h) && !is_shell(h) && is_there(h))
}

/// False if other windows cover the middle and all four quarters.
fn can_be_seen(hwnd: HWND, r: &Rect) -> bool {
    let (w, h) = (r.width() / 4, r.height() / 4);
    let (x, y) = r.center();
    [(0, 0), (-w, -h), (w, -h), (-w, h), (w, h)].iter().any(|(dx, dy)| is_on_top(hwnd, (x + dx, y + dy)))
}

fn change(target: HWND, command: Command) -> Result<Option<&'static str>> {
    unsafe {
        // Changing the size waits for the app, and a hanging one would block us.
        if IsHungAppWindow(target).as_bool() {
            return Ok(Some("This window is not responding"));
        }
        // With the desktop active one can still go to the other screen.
        if is_shell(target) && command != Command::FocusScreen {
            return Ok(Some("No window is active"));
        }
        let style = WINDOW_STYLE(GetWindowLongPtrW(target, GWL_STYLE) as u32);
        match command {
            Command::Maximize if IsZoomed(target).as_bool() => _ = ShowWindowAsync(target, SW_RESTORE),
            Command::Maximize if !style.contains(WS_MAXIMIZEBOX) => {
                return Ok(Some("This window can't be maximized"));
            }
            Command::Maximize => _ = ShowWindowAsync(target, SW_MAXIMIZE),
            Command::Minimize => _ = ShowWindowAsync(target, SW_MINIMIZE),
            Command::Close => return close(target),
            Command::OnTop => return keep_on_top(target),
            // It would not open, or do nothing.
            Command::SnapLayouts if !is_resizable(target) => return Ok(Some("This window has a fixed size")),
            Command::SnapLayouts => return crate::action::with_win(windows::Win32::UI::Input::KeyboardAndMouse::VK_Z).map(|_| None),
            Command::FocusScreen | Command::SwapScreens => {
                let Some(next) = arrange::next_screen(screen_of(target)?, &screens()) else {
                    return Ok(Some(ONE_SCREEN));
                };
                let Some(other) = top_window(next, target) else {
                    return Ok(Some("There is no window on the other screen"));
                };
                return if command == Command::SwapScreens { swap(target, other) } else { focus(other).map(|_| None) };
            }
            Command::FillNextScreen if !style.contains(WS_MAXIMIZEBOX) => {
                return Ok(Some("This window can't be maximized"));
            }
            _ => return arrange_window(target, command, is_resizable(target)),
        }
    }
    Ok(None)
}

/// Tells `window` with `WM_INPUT` what the mouse does, also outside of it. Only used while hints show.
pub fn watch_mouse(window: HWND, on: bool) -> Result<()> {
    let (flags, window) = if on { (RIDEV_INPUTSINK, window) } else { (RIDEV_REMOVE, HWND::default()) };
    let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: flags, hwndTarget: window };
    unsafe { RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) }
}

/// What the user did with the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseInput {
    Moved,
    Wheel,
    Pressed,
}

/// Reads a `WM_INPUT` message.
pub fn mouse_input(input: LPARAM) -> Option<MouseInput> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let header = size_of::<RAWINPUTHEADER>() as u32;
    let read = unsafe {
        GetRawInputData(HRAWINPUT(input.0 as _), RID_INPUT, Some((&raw mut raw).cast()), &mut size, header)
    };
    if read == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return None;
    }
    let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags } as u32;
    let has = |any: u32| flags & any != 0;
    Some(if has(RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) {
        MouseInput::Wheel
    } else if has(RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN) {
        MouseInput::Pressed
    } else {
        MouseInput::Moved
    })
}

/// Where the mouse is.
pub fn mouse() -> (i32, i32) {
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

/// All screens together.
pub fn whole_screen() -> Rect {
    let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN]
        .map(|m| unsafe { GetSystemMetrics(m) });
    Rect::new(x, y, x + w, y + h)
}

/// The usable part of the screen a window is on.
pub fn screen_of(hwnd: HWND) -> Result<Rect> {
    work_area(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

pub fn work_area(screen: HMONITOR) -> Result<Rect> {
    Ok(screen_info(screen)?.1)
}

/// A screen with the taskbar and other bars.
pub fn whole_area(screen: HMONITOR) -> Result<Rect> {
    Ok(screen_info(screen)?.0)
}

fn screen_info(screen: HMONITOR) -> Result<(Rect, Rect)> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(screen, &mut info).ok()? };
    let rect = |r: RECT| Rect::new(r.left, r.top, r.right, r.bottom);
    Ok((rect(info.rcMonitor), rect(info.rcWork)))
}

/// All of the screen at this place.
pub fn screen_at((x, y): (i32, i32)) -> Result<Rect> {
    whole_area(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

/// The usable parts of all screens.
pub fn screens() -> Vec<Rect> {
    monitors().into_iter().filter_map(|m| work_area(m).ok()).collect()
}

pub fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn visit(screen: HMONITOR, _: HDC, _: *mut RECT, param: LPARAM) -> BOOL {
        (*(param.0 as *mut Vec<HMONITOR>)).push(screen);
        true.into()
    }
    let mut found: Vec<HMONITOR> = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(visit), LPARAM(&mut found as *mut _ as isize)) };
    found
}

/// Without the invisible border.
pub fn visible_rect(hwnd: HWND) -> Result<Rect> {
    let mut frame = RECT::default();
    let out = &mut frame as *mut _ as *mut c_void;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, out, size_of::<RECT>() as u32)? };
    Ok(Rect::new(frame.left, frame.top, frame.right, frame.bottom))
}

fn is_resizable(hwnd: HWND) -> bool {
    WINDOW_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32).contains(WS_THICKFRAME)
}

/// Whether a window that can be moved can change its size too, or why it can't be moved.
pub fn can_adjust(hwnd: HWND) -> std::result::Result<bool, &'static str> {
    if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        return Err("This window is not responding");
    }
    if is_shell(hwnd) {
        return Err("No window is active");
    }
    Ok(is_resizable(hwnd))
}

/// Moves a window or changes its size by one step.
pub fn adjust(hwnd: HWND, change: Change) -> Result<()> {
    unsafe {
        if IsHungAppWindow(hwnd).as_bool() {
            return Ok(()); // it would block us
        }
        if IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let visible = visible_rect(hwnd)?;
        let to = arrange::stepped(visible, change, screen_of(hwnd)?, &screens());
        let to = arrange::with_border(to, window_rect(hwnd)?, visible);
        let keep = if matches!(change, Change::Move(..)) { SWP_NOSIZE } else { SET_WINDOW_POS_FLAGS(0) };
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | keep;
        SetWindowPos(hwnd, None, to.left, to.top, to.width(), to.height(), flags)
    }
}

/// Keeps a window above all others, or no longer. Returns what to tell the user.
fn keep_on_top(hwnd: HWND) -> Result<Option<&'static str>> {
    let on = !is_kept_on_top(hwnd);
    let place = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe { SetWindowPos(hwnd, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)? };
    Ok(Some(if on { "This window stays on top now" } else { "This window no longer stays on top" }))
}

pub fn is_kept_on_top(hwnd: HWND) -> bool {
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32).contains(WS_EX_TOPMOST)
}

/// Puts two windows side by side on the screen of the first one, which keeps the focus.
/// Returns why it can't.
pub fn side_by_side(left: HWND, right: HWND) -> Result<Option<&'static str>> {
    if is_shell(left) {
        return Ok(Some("No window is active"));
    }
    if is_out_of_reach(right) {
        return Ok(Some("That app runs as administrator. Start wJump the same way"));
    }
    if [left, right].iter().any(|&h| unsafe { IsHungAppWindow(h) }.as_bool()) {
        return Ok(Some("That window is not responding"));
    }
    if !is_resizable(left) || !is_resizable(right) {
        return Ok(Some("One of the windows has a fixed size"));
    }
    let screen = screen_of(left)?;
    for (hwnd, command) in [(right, Command::SnapRight), (left, Command::SnapLeft)] {
        let Some(part) = arrange::part(command, screen) else { continue };
        unsafe { fill(hwnd, screen, hwnd == left, |_| part)? };
    }
    Ok(None)
}

/// Puts a window on top of the others at the place on `screen` that `to` gives for where it is once restored.
unsafe fn fill(hwnd: HWND, screen: Rect, active: bool, to: impl Fn(Rect) -> Rect) -> Result<()> {
    for _ in 0..2 {
        // One that was maximized before it was minimized gets maximized first.
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, if active { SW_RESTORE } else { SW_SHOWNOACTIVATE });
        }
    }
    // An app may change its size when it arrives on a screen with another scaling, so say it twice.
    for _ in 0..if screen_of(hwnd)? == screen { 1 } else { 2 } {
        let visible = visible_rect(hwnd)?;
        let to = arrange::with_border(to(visible), window_rect(hwnd)?, visible);
        let size = if is_resizable(hwnd) { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE };
        SetWindowPos(hwnd, Some(HWND_TOP), to.left, to.top, to.width(), to.height(), SWP_NOACTIVATE | size)?;
    }
    Ok(())
}

/// Two windows on different screens change places. `active` keeps the focus. Returns why they can't.
unsafe fn swap(active: HWND, other: HWND) -> Result<Option<&'static str>> {
    if is_out_of_reach(other) {
        return Ok(Some("The other window runs as administrator. Start wJump the same way"));
    }
    if IsHungAppWindow(other).as_bool() {
        return Ok(Some("The other window is not responding"));
    }
    // Both before anything moves.
    let place = |h| Ok::<_, windows::core::Error>((screen_of(h)?, visible_rect(h)?, IsZoomed(h).as_bool()));
    let (here, there) = (place(active)?, place(other)?);
    for (hwnd, (screen, rect, maximized)) in [(other, here), (active, there)] {
        // A maximized one gets a size of its own too, for when it is restored.
        let keeps_size = maximized || !is_resizable(hwnd);
        fill(hwnd, screen, hwnd == active, |now| if keeps_size { arrange::centered(now, screen) } else { rect })?;
        if maximized && WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32).contains(WS_MAXIMIZEBOX) {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
    focus(active).map(|_| None)
}

/// Puts a window somewhere else on the screens.
unsafe fn arrange_window(hwnd: HWND, command: Command, resizable: bool) -> Result<Option<&'static str>> {
    let screen = screen_of(hwnd)?;
    let part = arrange::part(command, screen);
    if part.is_some() && !resizable {
        return Ok(Some("This window has a fixed size"));
    }
    let to_next = matches!(command, Command::NextScreen | Command::FillNextScreen);
    let next = arrange::next_screen(screen, &screens()).filter(|_| to_next);
    if to_next && next.is_none() {
        return Ok(Some(ONE_SCREEN));
    }
    let maximized = IsZoomed(hwnd).as_bool();
    if maximized {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    }
    let visible = visible_rect(hwnd)?;
    let to = match (part, next) {
        (Some(part), _) => part,
        (_, Some(next)) if resizable => arrange::transferred(visible, screen, next),
        (_, Some(next)) => arrange::centered(visible, next),
        _ => arrange::centered(visible, screen),
    };
    let to = arrange::with_border(to, window_rect(hwnd)?, visible);
    let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    if !resizable {
        flags |= SWP_NOSIZE;
    }
    // An app may change its size when it arrives on a screen with another scaling, so say it twice.
    for _ in 0..if to_next { 2 } else { 1 } {
        SetWindowPos(hwnd, None, to.left, to.top, to.width(), to.height(), flags)?;
    }
    if command == Command::FillNextScreen || (maximized && to_next) {
        let _ = ShowWindowAsync(hwnd, SW_MAXIMIZE);
    }
    Ok(None)
}

/// Where all windows of this desktop are, the topmost first. Without minimized ones, and those that
/// can't be moved.
pub fn placed() -> Vec<Placed> {
    let windows = on_screen().into_iter().filter(|&h| is_app_window(h) && !is_shell(h)).map(Window::new);
    let placed = windows.filter(|w| !w.out_of_reach).filter_map(|w| {
        let rect = window_rect(w.hwnd).ok()?;
        let maximized = unsafe { IsZoomed(w.hwnd) }.as_bool();
        Some(Placed::new(Open { id: w.hwnd.0 as isize, app: w.app, title: w.title }, rect, maximized))
    });
    placed.collect()
}

/// Puts windows back where they were, and the topmost one in front. Returns how many could not be.
/// Others stay as they are. It waits for the apps, or a slow one would end up above the others. So it is
/// not for the UI thread.
pub fn put_back(saved: &[Placed]) -> usize {
    /// After that the user is doing something else.
    const LATE: Duration = Duration::from_secs(3);
    let started = Instant::now();
    let open = open_windows().into_iter().filter(|&h| is_app_window(h) && !is_shell(h)).map(Window::new);
    let open: Vec<_> = open.filter(|w| !w.out_of_reach).map(|w| Open { id: w.hwnd.0 as isize, app: w.app, title: w.title }).collect();
    let screens = screens();
    let mut top = None;
    let mut missing = 0;
    // The topmost one last, so it ends above the others.
    for (window, found) in saved.iter().zip(scenes::find(saved, &open, |id| exists(HWND(id as _)))).rev() {
        let hwnd = found.map(|i| HWND(open[i].id as _));
        match hwnd.filter(|&h| unsafe { put(h, window, &screens) }.is_ok_and(|done| done)) {
            Some(hwnd) => top = Some(hwnd),
            None => missing += 1,
        }
    }
    if started.elapsed() < LATE {
        let _ = top.map(focus);
    }
    missing
}

/// False if the app does not respond.
unsafe fn put(hwnd: HWND, wanted: &Placed, screens: &[Rect]) -> Result<bool> {
    // Without activating it, or every window would flash and get the focus for a moment.
    let restore = || {
        for _ in 0..2 {
            // One that was maximized before it was minimized gets maximized first.
            if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
    };
    // Windows itself takes seconds to notice that one hangs.
    const PATIENCE_MS: u32 = 500;
    if SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, PATIENCE_MS, None).0 == 0 {
        return Ok(false);
    }
    let raise = SWP_NOACTIVATE;
    let screen = scenes::screen_for(wanted.rect, screens);
    if wanted.maximized && IsZoomed(hwnd).as_bool() && screen == screen_of(hwnd).ok() {
        SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, raise | SWP_NOMOVE | SWP_NOSIZE)?;
        return Ok(true);
    }
    restore();
    let to = match screen {
        Some(screen) if wanted.maximized => arrange::centered(window_rect(hwnd)?, screen),
        _ => scenes::fit(wanted.rect, screens),
    };
    let size = if is_resizable(hwnd) { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE };
    // An app may change its size when it arrives on a screen with another scaling, so say it twice.
    for _ in 0..if screen == screen_of(hwnd).ok() { 1 } else { 2 } {
        SetWindowPos(hwnd, Some(HWND_TOP), to.left, to.top, to.width(), to.height(), raise | size)?;
    }
    if wanted.maximized {
        let _ = ShowWindow(hwnd, SW_MAXIMIZE);
    }
    Ok(true)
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
        active == hwnd
            || (active.is_invalid() && hwnd == GetShellWindow())
            || (!active.is_invalid() && GetAncestor(active, GA_ROOTOWNER) == hwnd)
    }
}

/// True if the window's app runs as administrator and wJump does not. Windows then blocks our clicks,
/// and doesn't show us its keys, so letters typed for a hint would land in the app.
pub fn is_out_of_reach(hwnd: HWND) -> bool {
    with_process(hwnd, is_above_us).unwrap_or(false)
}

fn is_above_us(process: HANDLE) -> bool {
    static WE_ARE: LazyLock<bool> = LazyLock::new(|| unsafe { is_elevated(GetCurrentProcess()) }.unwrap_or(false));
    // Being refused the token is itself a sign of higher rights.
    !*WE_ARE && unsafe { is_elevated(process) }.unwrap_or(true)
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
