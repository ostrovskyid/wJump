//! Takes Alt+Tab from Windows, if the user wants wJump's own list there. Windows lets no hotkey be set
//! on it, so this needs a keyboard hook. It has its own thread, and is there only while this is on.

use crate::action::{is_down, OURS};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc;
use std::thread::JoinHandle;
use windows::core::Result;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the UI thread. wparam 1 = with Shift.
pub const MSG_ALT_TAB: u32 = WM_APP + 36;

static UI_THREAD: AtomicU32 = AtomicU32::new(0);
/// Windows never saw Tab go down, so it must not see it go up either.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// Tab went up, and the hook for hints took that.
pub fn let_go() {
    TAKEN.store(false, Relaxed);
}

/// Runs until dropped.
pub struct Running {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

/// Call it on the UI thread.
pub fn start() -> Result<Running> {
    UI_THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
    TAKEN.store(false, Relaxed);
    let (tell, told) = mpsc::channel();
    let join = std::thread::spawn(move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        let _ = tell.send(hook.as_ref().map(|_| GetCurrentThreadId()).map_err(|e| e.clone()));
        let Ok(hook) = hook else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(hook);
    });
    let thread = told.recv().expect("the thread always answers")?;
    Ok(Running { thread, join: Some(join) })
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.join.take().map(JoinHandle::join);
    }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if kb.vkCode == VK_TAB.0 as u32 && kb.dwExtraInfo != OURS {
            if kb.flags.contains(LLKHF_UP) {
                if TAKEN.swap(false, Relaxed) {
                    return LRESULT(1);
                }
            } else if kb.flags.contains(LLKHF_ALTDOWN) && ![VK_CONTROL, VK_LWIN, VK_RWIN].into_iter().any(is_down) {
                // A held key must not open and close the list all the time.
                if !TAKEN.swap(true, Relaxed) {
                    let shift = is_down(VK_SHIFT) as usize;
                    let _ = PostThreadMessageW(UI_THREAD.load(Relaxed), MSG_ALT_TAB, WPARAM(shift), LPARAM(0));
                }
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}
