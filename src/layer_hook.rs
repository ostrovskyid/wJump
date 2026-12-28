//! The keyboard hook of the CapsLock layer. Unlike the one for hints it is always there, but only
//! when the layer is on. It has its own thread, so nothing wJump does can slow down typing.

use crate::action::{self, is_down};
use crate::layer::{Event, Layer, Map, Step, CAPSLOCK, RIGHT_SHIFT};
use crate::{google, record_hook, retype};
use std::sync::mpsc;
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows::core::Result;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Never locked while sending keys: Windows calls the hook again for those.
static LAYER: Mutex<Option<Layer>> = Mutex::new(None);

/// Runs until dropped.
pub struct Running {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

pub fn start(map: Map) -> Result<Running> {
    *LAYER.lock().unwrap() = Some(Layer::new(map));
    let (tell, told) = mpsc::channel();
    let join = std::thread::spawn(move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        let _ = tell.send(hook.as_ref().map(|_| GetCurrentThreadId()).map_err(|e| e.clone()));
        let Ok(hook) = hook else { return };
        // The key no longer turns it off, so don't leave it on.
        if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
            let _ = action::toggle_capslock();
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(hook);
    });
    match told.recv().expect("the thread always answers") {
        Ok(thread) => Ok(Running { thread, join: Some(join) }),
        Err(e) => {
            *LAYER.lock().unwrap() = None;
            Err(e)
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.join.take().map(JoinHandle::join);
        let layer = LAYER.lock().unwrap().take();
        carry_out(layer.map_or(vec![], |mut l| l.reset()));
    }
}

fn event(kb: &KBDLLHOOKSTRUCT) -> Option<Event> {
    let vk = VIRTUAL_KEY(kb.vkCode as u16);
    // Our own keys, and text sent as characters: those have no place on the keyboard.
    if kb.dwExtraInfo == action::OURS || vk == VK_PACKET {
        return None;
    }
    let key = match vk {
        VK_CAPITAL => CAPSLOCK,
        VK_RSHIFT => RIGHT_SHIFT,
        _ if kb.scanCode == 0 => unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as u16 },
        _ if kb.flags.contains(LLKHF_EXTENDED) => kb.scanCode as u16 | 0xE000,
        _ => kb.scanCode as u16,
    };
    Some(Event {
        key,
        up: kb.flags.contains(LLKHF_UP),
        // Windows updates this only after the hook, and never for keys that were taken.
        was_down: is_down(vk),
        modifiers: [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(is_down),
        insert: is_down(VK_INSERT),
        time: kb.time,
    })
}

/// True if the layer is going to take this key, so the hook for hints leaves it alone.
pub fn claims(kb: &KBDLLHOOKSTRUCT) -> bool {
    let layer = LAYER.lock().unwrap();
    layer.as_ref().is_some_and(|l| event(kb).is_some_and(|e| l.claims(&e)))
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        if let Some(e) = event(&*(lparam.0 as *const KBDLLHOOKSTRUCT)) {
            let answer = LAYER.lock().unwrap().as_mut().map(|l| l.key(e)).unwrap_or_default();
            carry_out(answer.steps);
            if answer.take {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn carry_out(steps: Vec<Step>) {
    for step in steps {
        record_hook::layer_step(&step);
        // Nothing sensible can be done if Windows refuses a key.
        let _ = match step {
            Step::Down(vk) => action::press(vk, false),
            Step::Up(vk) => action::press(vk, true),
            Step::Press(combination) => action::combination(combination),
            Step::ToggleCapsLock => action::toggle_capslock(),
            Step::Google => {
                google::search_selection();
                Ok(())
            }
            Step::Layout => {
                retype::fix_selection();
                Ok(())
            }
        };
    }
}
