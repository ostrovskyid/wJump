//! Hides the taskbar of Windows, and surely brings it back: when wJump quits, when it crashes, and when Windows shuts down.

use crate::{desktop, overlay};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{GetCurrentThreadId, OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

/// How our own process is called that waits for a crash.
pub const GUARD: &str = "--guard-taskbar";

/// Where it is written how the taskbar was before, for as long as it is hidden.
static NOTE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Windows shows the taskbar again.
pub const MSG_BAR: u32 = WM_APP + 75;

/// Lent, and nobody sees it.
static UNSEEN: AtomicBool = AtomicBool::new(false);

/// So long the taskbar may need to slide in once it has the focus.
const SLIDE: Duration = Duration::from_millis(600);

/// So long its list of icons gets for closing.
const CLOSE: Duration = Duration::from_millis(1500);

/// While this is there, the taskbar is hidden.
pub struct Hidden {
    /// It is there for a moment, see `lend`.
    lent: Cell<bool>,
    /// The user wants to see it, until they say otherwise.
    wanted: Cell<bool>,
    /// Tells when Windows shows it again.
    hook: Cell<HWINEVENTHOOK>,
    /// The window that was active before the taskbar was lent.
    before: Cell<HWND>,
    /// Since when we wait for its list of icons to close.
    closing: Cell<Option<Instant>>,
}

impl Hidden {
    pub fn new(config: &Path) -> std::io::Result<Self> {
        let note = note(config);
        // One that is there already is of a wJump that crashed, and knows better.
        if !note.exists() {
            std::fs::write(&note, if state() & ABS_AUTOHIDE != 0 { "hides itself" } else { "stays" })?;
        }
        let exe = std::env::current_exe()?;
        let ours = std::process::id().to_string();
        let guard = Command::new(exe).arg(GUARD).arg(ours).arg(&note).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if let Err(e) = guard {
            let _ = std::fs::remove_file(&note);
            return Err(e);
        }
        *NOTE.lock().unwrap() = Some(note);
        let hidden = Self { lent: Cell::new(false), wanted: Cell::new(false), hook: Cell::default(), before: Cell::default(), closing: Cell::default() };
        hidden.start();
        Ok(hidden)
    }

    /// Also when Explorer was started again.
    pub fn start(&self) {
        // One that hides itself takes no strip of the screen.
        self.wanted.set(false);
        set_state(state() | ABS_AUTOHIDE);
        self.watch();
        self.look();
    }

    fn watch(&self) {
        self.unwatch();
        let Ok(bar) = desktop::main_taskbar() else { return };
        // Only its own thread, or everything that Explorer shows would wake us.
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(bar, Some(&mut process)) };
        self.hook.set(unsafe { SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), process, thread, WINEVENT_OUTOFCONTEXT) });
    }

    fn unwatch(&self) {
        let hook = self.hook.take();
        if !hook.is_invalid() {
            let _ = unsafe { UnhookWinEvent(hook) };
        }
    }

    /// Shows it until this is called again. Returns whether it is there now.
    pub fn toggle(&self) -> bool {
        let wanted = !self.wanted.get();
        self.wanted.set(wanted);
        if wanted {
            UNSEEN.store(false, Relaxed);
            self.lent.set(true);
            set_state(state() & !ABS_AUTOHIDE);
            for bar in bars() {
                see_through(bar, false);
                show(bar, SW_SHOWNA);
            }
        } else {
            self.look();
        }
        wanted
    }

    pub fn is_lent(&self) -> bool {
        self.lent.get()
    }

    /// Windows shows it again now and then. This only looks, so it can be done often.
    pub fn look(&self) {
        if self.wanted.get() {
            return;
        }
        if self.lent.get() {
            // Without the taskbar its list of icons would freeze half closed, and the next click there would miss.
            let list = desktop::hidden_icons().filter(|_| is_unseen());
            match self.closing.get() {
                None => {
                    if let Some(list) = list {
                        self.close(list);
                        return self.closing.set(Some(Instant::now()));
                    }
                }
                Some(since) if list.is_some() && since.elapsed() < CLOSE => return,
                Some(_) => {}
            }
            self.closing.set(None);
            let before = self.before.take();
            if !before.is_invalid() && has_focus(list.unwrap_or_default()) {
                let _ = desktop::focus(before);
            }
            self.lent.set(false);
            UNSEEN.store(false, Relaxed);
            set_state(state() | ABS_AUTOHIDE);
        }
        for bar in bars() {
            // Windows can show it at any time, and until we know nobody should see it.
            see_through(bar, true);
            if unsafe { IsWindowVisible(bar) }.as_bool() {
                show(bar, SW_HIDE);
            }
        }
    }

    /// Closes its list of icons. That it loses the focus is not always enough.
    fn close(&self, list: HWND) {
        let active = desktop::active();
        if !has_focus(list) {
            self.before.set(active); // the click opened something
        }
        if active != list {
            let _ = desktop::focus(list);
        }
        // No other window may get this key.
        if desktop::active() == list {
            let _ = crate::action::press_escape();
        }
    }

    /// For its icons, which only a taskbar that is there has: one that slid off the screen has none. Nobody sees it, unless
    /// the user wants to. `come_in` does the rest, `look` ends it.
    pub fn lend(&self) {
        if self.wanted.get() {
            return;
        }
        self.lent.set(true);
        self.closing.set(None);
        self.before.set(desktop::active());
        UNSEEN.store(true, Relaxed);
        bars().into_iter().for_each(|b| show(b, SW_SHOWNA));
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        self.unwatch();
        come_back();
    }
}

/// True while the taskbar is there without being seen.
pub fn is_unseen() -> bool {
    UNSEEN.load(Relaxed)
}

/// True if the taskbar or its list of icons is active.
pub fn has_focus(list: HWND) -> bool {
    let active = desktop::active();
    active == list || bars().contains(&active)
}

/// Makes the unseen taskbar slide in. `since` is how long that is tried already. Not for the UI thread.
pub fn come_in(bar: HWND, since: Duration) {
    if !is_unseen() {
        return;
    }
    if since > SLIDE {
        // This way it surely comes, but windows make room for it.
        set_state(state() & !ABS_AUTOHIDE);
    } else if desktop::active() != bar && unsafe { IsWindowVisible(bar) }.as_bool() {
        // It slides in for the focus, and takes no strip of the screen.
        let _ = desktop::focus(bar);
    }
}

unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && bars().contains(&window) {
        let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_BAR, WPARAM(0), LPARAM(0));
    }
}

/// Not quite, as Windows gives clicks on something that is not there at all to what is behind it.
fn see_through(bar: HWND, on: bool) {
    unsafe {
        let style = GetWindowLongPtrW(bar, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED.0 as isize;
        if on && style & layered == 0 {
            SetWindowLongPtrW(bar, GWL_EXSTYLE, style | layered);
            let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 1, LWA_ALPHA);
        } else if !on && style & layered != 0 {
            let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(bar, GWL_EXSTYLE, style & !layered);
        }
    }
}

/// Brings the taskbar back if we hid it.
pub fn come_back() {
    if let Some(note) = NOTE.lock().unwrap().take() {
        restore(&note);
    }
}

/// Brings it back if a wJump with these settings crashed and nobody else did.
pub fn repair(config: &Path) {
    restore(&note(config));
}

/// Waits until that wJump is gone. A process of its own, as nothing in one that crashes can be relied on.
pub fn guard(process: u32, note: &Path) {
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) {
            WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
        }
        // If wJump was started again meanwhile, it looks after the taskbar.
        if FindWindowW(overlay::CLASS, None).is_err() {
            restore(note);
        }
    }
}

fn note(config: &Path) -> PathBuf {
    config.with_extension("taskbar")
}

fn restore(note: &Path) {
    let Ok(before) = std::fs::read_to_string(note) else { return };
    if before == "stays" {
        set_state(state() & !ABS_AUTOHIDE);
    }
    for bar in bars() {
        see_through(bar, false);
        show(bar, SW_SHOWNA);
    }
    let _ = std::fs::remove_file(note);
}

/// The one of each screen, also while they are hidden.
fn bars() -> Vec<HWND> {
    let mut found = vec![];
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut last = None;
        while let Ok(bar) = unsafe { FindWindowExW(None, last, class, None) } {
            found.push(bar);
            last = Some(bar);
        }
    }
    found
}

/// Never waits for Explorer.
fn show(bar: HWND, how: SHOW_WINDOW_CMD) {
    let _ = unsafe { ShowWindowAsync(bar, how) };
}

fn data() -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() }
}

fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data()) as u32 }
}

fn set_state(state: u32) {
    let mut data = APPBARDATA { lParam: LPARAM(state as isize), ..data() };
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}
