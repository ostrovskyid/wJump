//! Hides the taskbar of Windows, and surely brings it back: when wJump quits, when it crashes, and when Windows shuts down.

use crate::overlay;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, IsWindowVisible, ShowWindowAsync, SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNA};

/// How our own process is called that waits for a crash.
pub const GUARD: &str = "--guard-taskbar";

/// Where it is written how the taskbar was before, for as long as it is hidden.
static NOTE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// While this is there, the taskbar is hidden.
pub struct Hidden {
    /// It is there for a moment, see `lend`.
    lent: Cell<bool>,
    /// The user wants to see it, until they say otherwise.
    wanted: Cell<bool>,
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
        let hidden = Self { lent: Cell::new(false), wanted: Cell::new(false) };
        hidden.start();
        Ok(hidden)
    }

    /// Also when Explorer was started again.
    pub fn start(&self) {
        // One that hides itself takes no strip of the screen.
        self.wanted.set(false);
        set_state(state() | ABS_AUTOHIDE);
        self.look();
    }

    /// Shows it until this is called again. Returns whether it is there now.
    pub fn toggle(&self) -> bool {
        let wanted = !self.wanted.get();
        self.wanted.set(wanted);
        if wanted { self.lend() } else { self.look() }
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
        if self.lent.take() {
            set_state(state() | ABS_AUTOHIDE);
        }
        for bar in bars().into_iter().filter(|&b| unsafe { IsWindowVisible(b) }.as_bool()) {
            show(bar, SW_HIDE);
        }
    }

    /// For its hidden icons, which only a taskbar that is there can open: one that slid off the screen has no icons.
    /// `look` ends it.
    pub fn lend(&self) {
        self.lent.set(true);
        set_state(state() & !ABS_AUTOHIDE);
        bars().into_iter().for_each(|b| show(b, SW_SHOWNA));
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        come_back();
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
    bars().into_iter().for_each(|b| show(b, SW_SHOWNA));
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
