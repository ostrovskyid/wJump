//! A tap on the Win key opens the launcher, if the user wants that. Windows lets no hotkey be set on Win alone, so
//! this needs a keyboard hook. It has its own thread, and is there only while this is on.

use crate::action::{self, is_down, OURS};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Mutex, PoisonError};
use std::thread::JoinHandle;
use windows::core::Result;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the UI thread.
pub const MSG_WIN_TAP: u32 = WM_APP + 41;
/// Held for longer, the Win key does what it always does.
const TAP_MS: u32 = 400;

static UI_THREAD: AtomicU32 = AtomicU32::new(0);
static TAP: Mutex<Tap> = Mutex::new(Tap { down: None, since: 0 });

/// Tells a tap on Win from Win and another key.
#[derive(Default)]
struct Tap {
    /// The Win key that is down, with nothing pressed since.
    down: Option<u16>,
    since: u32,
}

impl Tap {
    /// True if this ends a tap. `modifiers`: Ctrl, Alt or Shift is held.
    fn key(&mut self, vk: u16, up: bool, modifiers: bool, time: u32) -> bool {
        if up {
            // Another key that goes up was pressed before Win, by someone who types fast.
            return self.down.take_if(|d| *d == vk).is_some() && !modifiers && time.wrapping_sub(self.since) <= TAP_MS;
        }
        if vk != VK_LWIN.0 && vk != VK_RWIN.0 {
            self.down = None;
        } else if self.down != Some(vk) {
            // Not both, and not the repeats of a key that is held.
            let other = self.down.is_some();
            self.down = (!modifiers && !other).then_some(vk);
            self.since = time;
        }
        false
    }
}

/// Runs until dropped.
pub struct Running {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

/// Call it on the UI thread.
pub fn start() -> Result<Running> {
    UI_THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
    *TAP.lock().unwrap_or_else(PoisonError::into_inner) = Tap::default();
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
        if kb.dwExtraInfo != OURS {
            let modifiers = [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(is_down);
            let up = kb.flags.contains(LLKHF_UP);
            // Unlocked again before keys are sent, as Windows calls the hook for those.
            let tapped = TAP.lock().unwrap_or_else(PoisonError::into_inner).key(kb.vkCode as u16, up, modifiers, kb.time);
            // The Start menu opens when Win goes up with no key in between, so there is one now.
            if tapped && action::release_win(VIRTUAL_KEY(kb.vkCode as u16)).is_ok() {
                let _ = PostThreadMessageW(UI_THREAD.load(Relaxed), MSG_WIN_TAP, WPARAM(0), LPARAM(0));
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: u16 = VK_LWIN.0;
    const R: u16 = VK_RWIN.0;
    const E: u16 = 0x45;

    /// Key, up, Ctrl or so held, time.
    fn last(keys: &[(u16, bool, bool, u32)]) -> bool {
        let mut tap = Tap::default();
        keys.iter().map(|&(vk, up, modifiers, time)| tap.key(vk, up, modifiers, time)).last().unwrap()
    }

    #[test]
    fn only_a_short_tap_alone_counts() {
        assert!(last(&[(L, false, false, 0), (L, true, false, 90)]));
        assert!(last(&[(R, false, false, u32::MAX - 20), (R, false, false, 10), (R, true, false, 90)]), "also repeated");
        assert!(!last(&[(L, false, false, 0), (L, false, false, 500), (L, true, false, 520)]), "held");
        assert!(!last(&[(L, false, false, 0), (E, false, false, 40), (E, true, false, 60), (L, true, false, 90)]));
        assert!(!last(&[(L, false, false, 0), (E, false, false, 40), (L, false, false, 50), (E, true, false, 60)]));
        assert!(!last(&[(L, false, true, 0), (L, true, false, 90)]), "Ctrl was held");
        assert!(!last(&[(L, false, false, 0), (L, true, true, 90)]));
        assert!(!last(&[(L, false, false, 0), (R, false, false, 10), (R, true, false, 20), (L, true, false, 90)]));
        assert!(last(&[(E, false, false, 0), (L, false, false, 10), (E, true, false, 20), (L, true, false, 90)]), "typing fast");
        assert!(!last(&[(L, true, false, 90)]));
    }

    #[test]
    fn a_tap_after_a_combination_counts_again() {
        assert!(last(&[(L, false, false, 0), (E, false, false, 9), (L, true, false, 20), (L, false, false, 100), (L, true, false, 150)]));
    }
}
