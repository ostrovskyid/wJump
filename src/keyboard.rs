//! Low-level keyboard hook, installed only while hints are showing.
//! It keeps focus in the target app, so open menus stay open.

use crate::action::{self, is_down, OURS};
use crate::input::{Key, Mods, Press};
use crate::{alt_tab, layer_hook};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// wparam = virtual key, lparam = bit 0 ctrl, bit 1 shift, bit 2 auto-repeat, bit 3 AltGr.
pub const MSG_KEY: u32 = WM_APP + 1;
/// Alt/Win combination pressed: the user is going elsewhere.
pub const MSG_CANCEL: u32 = WM_APP + 2;
/// Capture is over and every swallowed key is released, so the hook can go.
pub const MSG_UNHOOK: u32 = WM_APP + 3;

/// Alt was let go of, after `with_alt`.
pub const MSG_ALT_UP: u32 = WM_APP + 4;

/// The key that hides the hints while it is held was let go of.
pub const MSG_PEEKED: u32 = WM_APP + 5;

static THREAD: AtomicU32 = AtomicU32::new(0);
static CAPTURING: AtomicBool = AtomicBool::new(false);
/// Ctrl may still be held from the hotkey; it only counts once it was released.
static CTRL_ARMED: AtomicBool = AtomicBool::new(false);
/// Alt is held since Alt+Tab, so with Alt a key means the same as without.
static WITH_ALT: AtomicBool = AtomicBool::new(false);
/// Pressed while capturing. The app never saw them go down, so it must not see them go up either.
static SWALLOWED: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];
/// Down since before capturing. Windows saw them go down, so it must see them go up: otherwise it
/// takes the next press for auto-repeat, and a hotkey would work only once.
static HELD: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

/// When a swallowed key last sent anything, in ms.
static SEEN: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
/// Longer than any wait for the auto-repeat. A swallowed key that comes down after this was up
/// meanwhile, but Windows didn't say so: a window that runs as administrator had the focus.
const LOST_MS: u32 = 1200;
/// Left and right Shift as the user holds them. Windows forgets them when we send "Shift up" before a
/// click or the wheel, and a held key doesn't repeat once another one was pressed.
static SHIFT: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

#[derive(Default)]
pub struct Keyboard {
    hook: Option<HHOOK>,
}

impl Keyboard {
    /// `hotkeys` are the keys that may still be held from starting this.
    pub fn capture(&mut self, hotkeys: &[u16]) -> Result<()> {
        THREAD.store(unsafe { GetCurrentThreadId() }, Relaxed);
        CTRL_ARMED.store(!is_down(VK_CONTROL), Relaxed);
        SHIFT[0].store(is_down(VK_LSHIFT), Relaxed);
        SHIFT[1].store(is_down(VK_RSHIFT), Relaxed);
        // Their auto-repeat must not count as pressing them again. Noted before the hook is there,
        // because Windows may call it for a key going up while it is still being installed.
        // A key going up just before that is missed; `swallow` notices when it is pressed again.
        HELD.iter().for_each(|k| k.store(false, Relaxed));
        let held = |vk: u16| &HELD[vk as usize & 0xFF];
        hotkeys.iter().for_each(|&vk| held(vk).store(is_down(VIRTUAL_KEY(vk)), Relaxed));
        if self.hook.is_none() {
            SWALLOWED.iter().for_each(|k| k.store(false, Relaxed));
            self.hook = Some(unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0)? });
        }
        WITH_ALT.store(false, Relaxed);
        CAPTURING.store(true, Relaxed);
        Ok(())
    }

    /// Alt is held and does not count, until it is let go of. False if that has happened already.
    pub fn with_alt(&self) -> bool {
        WITH_ALT.store(true, Relaxed);
        is_down(VK_MENU)
    }

    /// Stops capturing. The hook stays until held keys are up, so they don't leak into the app.
    pub fn release(&mut self) {
        CAPTURING.store(false, Relaxed);
        self.unhook_if_idle();
    }

    /// After `release`: gives a key we took to the app after all. If it is still held, the app gets
    /// everything that follows from the key itself, such as its auto-repeat.
    pub fn hand_over(&mut self, key: Key) -> Result<()> {
        let Some(VIRTUAL_KEY(vk)) = arrow(key) else { return Ok(()) };
        let sent = action::press(vk, false);
        // Asked only now: it may go up while we send, and the hook still takes that.
        let still_held = SWALLOWED[vk as usize].swap(false, Relaxed);
        let sent = if still_held { sent } else { sent.and(action::press(vk, true)) };
        self.unhook_if_idle();
        sent
    }

    pub fn unhook_if_idle(&mut self) {
        if !CAPTURING.load(Relaxed) && !any_swallowed() {
            if let Some(h) = self.hook.take() {
                let _ = unsafe { UnhookWindowsHookEx(h) };
            }
        }
    }
}

/// Those that `hand_over` can give to an app.
pub fn arrow(key: Key) -> Option<VIRTUAL_KEY> {
    Some(match key {
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Enter => VK_RETURN,
        _ => return None,
    })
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
        let vk = VIRTUAL_KEY(kb.vkCode as u16);
        // Windows updates this only after the hook, so it still tells about the time before this event.
        let was_down = is_down(vk);
        // After the hints, keys we send are for the app, also while the user still holds the same key.
        // While hints show they are for the hints: Esc and arrows of the CapsLock layer.
        let ours = kb.dwExtraInfo == OURS;
        // With Win they are for Windows. They can come here later than they were sent.
        let for_app = ours && (!CAPTURING.load(Relaxed) || is_down(VK_LWIN));
        if !for_app && !layer_hook::claims(kb) {
            if !ours && matches!(vk, VK_SHIFT | VK_LSHIFT | VK_RSHIFT) {
                SHIFT[(vk == VK_RSHIFT) as usize].store(!up, Relaxed);
            }
            let shift = if ours { is_down(VK_SHIFT) } else { SHIFT.iter().any(|s| s.load(Relaxed)) };
            if swallow(vk, up, kb.flags.contains(LLKHF_ALTDOWN), shift, was_down, kb.time) {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn swallow(vk: VIRTUAL_KEY, up: bool, alt: bool, shift: bool, was_down: bool, time: u32) -> bool {
    // Volume and music work at any time, whether pressed or sent by us.
    if (VK_VOLUME_MUTE.0..=VK_MEDIA_PLAY_PAUSE.0).contains(&vk.0) {
        return false;
    }
    match vk {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => {
            if up {
                CTRL_ARMED.store(true, Relaxed);
            }
            return false;
        }
        VK_MENU | VK_LMENU | VK_RMENU if up && WITH_ALT.swap(false, Relaxed) => {
            if CAPTURING.load(Relaxed) {
                post(MSG_ALT_UP, 0, 0);
            }
            return false;
        }
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN => {
            return false
        }
        _ => {}
    }
    let Some(slot) = SWALLOWED.get(vk.0 as usize) else { return false };
    let held = &HELD[vk.0 as usize];
    if up {
        held.store(false, Relaxed);
        let ours = slot.swap(false, Relaxed);
        if ours && vk == VK_TAB {
            alt_tab::let_go();
        }
        if ours && vk == VK_OEM_7 && CAPTURING.load(Relaxed) {
            post(MSG_PEEKED, 0, 0);
        }
        if ours && !CAPTURING.load(Relaxed) && !any_swallowed() {
            post(MSG_UNHOOK, 0, 0);
        }
        return ours;
    }
    let last = SEEN[vk.0 as usize].swap(time, Relaxed);
    let lost = time.wrapping_sub(last) > LOST_MS && slot.swap(false, Relaxed);
    if !CAPTURING.load(Relaxed) {
        if lost && !any_swallowed() {
            post(MSG_UNHOOK, 0, 0);
        }
        return slot.load(Relaxed); // auto-repeat of a key we already took
    }
    let win = is_down(VK_LWIN) || is_down(VK_RWIN);
    if win && vk == VK_SPACE {
        return false; // switching the keyboard layout, useful while searching
    }
    // AltGr is how some layouts type letters. Windows reports it as Ctrl with the right Alt.
    let altgr = is_down(VK_RMENU) && is_down(VK_CONTROL);
    if (alt && !altgr && !WITH_ALT.load(Relaxed)) || win {
        post(MSG_CANCEL, 0, 0);
        return false;
    }
    let repeat = (held.load(Relaxed) && was_down) || slot.swap(true, Relaxed);
    let ctrl = !altgr && CTRL_ARMED.load(Relaxed) && is_down(VK_CONTROL);
    let flags = ctrl as isize | (shift as isize) << 1 | (repeat as isize) << 2 | (altgr as isize) << 3;
    post(MSG_KEY, vk.0 as usize, flags);
    true
}

/// True for keys that are for the hints, not for an app.
pub fn takes(vk: VIRTUAL_KEY) -> bool {
    CAPTURING.load(Relaxed) || SWALLOWED.get(vk.0 as usize).is_some_and(|s| s.load(Relaxed))
}

/// Shift and Ctrl as they count for a click of the mouse.
pub fn mods() -> Mods {
    Mods {
        ctrl: CTRL_ARMED.load(Relaxed) && is_down(VK_CONTROL),
        shift: SHIFT.iter().any(|s| s.load(Relaxed)),
    }
}

/// Turns a posted key into what the modes work with. `target` decides the keyboard layout.
pub fn decode(wparam: WPARAM, lparam: LPARAM, target: HWND) -> Press {
    let vk = VIRTUAL_KEY(wparam.0 as u16);
    let mods = Mods { ctrl: lparam.0 & 1 != 0, shift: lparam.0 & 2 != 0 };
    let altgr = lparam.0 & 8 != 0;
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(target, None)) };
    let text = if mods.ctrl { None } else { typed_text(vk, mods.shift, altgr, is_capslock_on(), layout) };
    let key = match vk {
        _ if altgr && text != Some('/') => Key::Other, // it counts for its character only
        VK_ESCAPE => Key::Escape,
        VK_BACK => Key::Backspace,
        VK_TAB => Key::Tab,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Space,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        // Letter key codes are the same in every layout, so Cyrillic etc. work too.
        VIRTUAL_KEY(v @ 0x41..=0x5A) => Key::Letter(v as u8 as char),
        VIRTUAL_KEY(v @ (0x31..=0x39 | 0x61..=0x69)) => Key::Digit(v as u8 & 0x0F),
        VK_OEM_7 => Key::Quote,
        VK_OEM_PERIOD => Key::Period,
        VK_OEM_2 | VK_DIVIDE => Key::Slash,
        _ if text == Some('/') => Key::Slash,
        _ => Key::Other,
    };
    Press { key, text, mods, repeat: lparam.0 & 4 != 0 }
}

pub fn is_capslock_on() -> bool {
    unsafe { GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 }
}

/// The character a key types in a keyboard layout.
pub fn typed_text(vk: VIRTUAL_KEY, shift: bool, altgr: bool, capslock: bool, layout: HKL) -> Option<char> {
    /// Leaves the system's dead-key state alone.
    const NO_SIDE_EFFECTS: u32 = 4;
    unsafe {
        let mut state = [0u8; 256];
        if shift {
            state[VK_SHIFT.0 as usize] = 0x80;
        }
        if altgr {
            state[VK_CONTROL.0 as usize] = 0x80;
            state[VK_MENU.0 as usize] = 0x80;
        }
        state[VK_CAPITAL.0 as usize] = capslock as u8;
        let scan = MapVirtualKeyExW(vk.0 as u32, MAPVK_VK_TO_VSC, Some(layout));
        let mut out = [0u16; 8];
        let n = ToUnicodeEx(vk.0 as u32, scan, &state, &mut out, NO_SIDE_EFFECTS, Some(layout));
        let text = out.get(..usize::try_from(n).ok()?)?;
        char::decode_utf16(text.iter().copied()).next()?.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the layouts installed here, so it depends on the computer how much this covers.
    #[test]
    fn characters_behind_altgr_are_typed() {
        const ALTGR: i16 = 6; // Ctrl and Alt
        let mut layouts = [HKL::default(); 32];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) } as usize;
        for &layout in &layouts[..n] {
            for c in ['ґ', 'ą', 'ł', '@', '€', '{'] {
                let found = unsafe { VkKeyScanExW(c as u16, layout) };
                if found != -1 && found >> 8 == ALTGR {
                    let vk = VIRTUAL_KEY(found as u16 & 0xFF);
                    assert_eq!(typed_text(vk, false, true, false, layout), Some(c));
                    println!("{layout:?} types {c} with AltGr");
                }
            }
        }
    }

    #[test]
    fn only_keys_taken_from_the_app_are_kept_from_going_up() {
        const HOTKEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE9); // no keyboard has these two
        const OTHER: VIRTUAL_KEY = VIRTUAL_KEY(0xEA);
        CAPTURING.store(true, Relaxed);
        HELD[HOTKEY.0 as usize].store(true, Relaxed);
        assert!(swallow(HOTKEY, false, false, false, true, 5000), "its auto-repeat is taken");
        assert!(!swallow(HOTKEY, true, false, false, true, 5000), "Windows must see the hotkey go up");
        assert!(swallow(HOTKEY, false, false, false, false, 5000) && swallow(HOTKEY, true, false, false, false, 5000), "now it is ours");
        assert!(swallow(OTHER, false, false, false, false, 5000) && swallow(OTHER, true, false, false, false, 5000));
        // Going up was missed: the next press is a new one all the same.
        HELD[HOTKEY.0 as usize].store(true, Relaxed);
        assert!(swallow(HOTKEY, false, false, false, false, 5000) && swallow(HOTKEY, true, false, false, false, 5000));
        // The hints are gone while a key is held: its auto-repeat is still taken, but not a new press
        // after Windows kept its release from us.
        assert!(swallow(OTHER, false, false, false, false, 6000));
        CAPTURING.store(false, Relaxed);
        assert!(swallow(OTHER, false, false, false, true, 7000), "auto-repeat, after the longest wait");
        assert!(!swallow(OTHER, false, false, false, false, 9000) && !swallow(OTHER, true, false, false, true, 9050));
    }
}
