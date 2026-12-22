//! Low-level keyboard hook, installed only while hints are showing.
//! It keeps focus in the target app, so open menus stay open.

use crate::action::is_down;
use crate::hints::{Key, Mods};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::core::Result;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// wparam = virtual key, lparam = bit 0 ctrl, bit 1 shift.
pub const MSG_KEY: u32 = WM_APP + 1;
/// Alt/Win combination pressed: the user is going elsewhere.
pub const MSG_CANCEL: u32 = WM_APP + 2;
/// Capture is over and every swallowed key is released, so the hook can go.
pub const MSG_UNHOOK: u32 = WM_APP + 3;

static THREAD: AtomicU32 = AtomicU32::new(0);
static CAPTURING: AtomicBool = AtomicBool::new(false);
/// Ctrl may still be held from the hotkey; it only counts once it was released.
static CTRL_ARMED: AtomicBool = AtomicBool::new(false);
static SWALLOWED: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

#[derive(Default)]
pub struct Keyboard {
    hook: Option<HHOOK>,
}

impl Keyboard {
    pub fn capture(&mut self) -> Result<()> {
        THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
        CTRL_ARMED.store(!is_down(VK_CONTROL), Relaxed);
        if self.hook.is_none() {
            SWALLOWED.iter().for_each(|k| k.store(false, Relaxed));
            self.hook = Some(unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0)? });
        }
        CAPTURING.store(true, Relaxed);
        Ok(())
    }

    /// Stops capturing. The hook stays until held keys are up, so they don't leak into the app.
    pub fn release(&mut self) {
        CAPTURING.store(false, Relaxed);
        self.unhook_if_idle();
    }

    pub fn unhook_if_idle(&mut self) {
        if !CAPTURING.load(Relaxed) && !any_swallowed() {
            if let Some(h) = self.hook.take() {
                let _ = unsafe { UnhookWindowsHookEx(h) };
            }
        }
    }
}

fn any_swallowed() -> bool {
    SWALLOWED.iter().any(|k| k.load(Relaxed))
}

fn post(msg: u32, w: usize, l: isize) {
    let _ = unsafe { PostThreadMessageW(THREAD.load(Relaxed), msg, WPARAM(w), LPARAM(l)) };
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
        if swallow(VIRTUAL_KEY(kb.vkCode as u16), up, kb.flags.contains(LLKHF_ALTDOWN)) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn swallow(vk: VIRTUAL_KEY, up: bool, alt: bool) -> bool {
    match vk {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => {
            if up {
                CTRL_ARMED.store(true, Relaxed);
            }
            return false;
        }
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN => {
            return false
        }
        _ => {}
    }
    let Some(slot) = SWALLOWED.get(vk.0 as usize) else { return false };
    if up {
        let ours = slot.swap(false, Relaxed);
        if ours && !CAPTURING.load(Relaxed) && !any_swallowed() {
            post(MSG_UNHOOK, 0, 0);
        }
        return ours;
    }
    if !CAPTURING.load(Relaxed) {
        return slot.load(Relaxed); // auto-repeat of a key we already took
    }
    if alt || is_down(VK_LWIN) || is_down(VK_RWIN) {
        post(MSG_CANCEL, 0, 0);
        return false;
    }
    if !slot.swap(true, Relaxed) {
        let ctrl = CTRL_ARMED.load(Relaxed) && is_down(VK_CONTROL);
        post(MSG_KEY, vk.0 as usize, ctrl as isize | (is_down(VK_SHIFT) as isize) << 1);
    }
    true
}

pub fn decode(wparam: WPARAM, lparam: LPARAM) -> (Key, Mods) {
    let key = match VIRTUAL_KEY(wparam.0 as u16) {
        VK_ESCAPE => Key::Escape,
        VK_BACK => Key::Backspace,
        VK_TAB => Key::Tab,
        // Letter key codes are the same in every layout, so Cyrillic etc. work too.
        VIRTUAL_KEY(v @ 0x41..=0x5A) => Key::Char(v as u8 as char),
        _ => Key::Other,
    };
    (key, Mods { ctrl: lparam.0 & 1 != 0, shift: lparam.0 & 2 != 0 })
}
