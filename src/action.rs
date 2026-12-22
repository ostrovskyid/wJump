//! Performs an action on the screen with real mouse input.

use crate::model::Action;
use windows::core::{Error, Result};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;

pub fn perform(action: Action, (x, y): (i32, i32)) -> Result<()> {
    let mut inputs = Vec::new();
    // A held Shift/Ctrl picked the action; the target app must not see it as Shift+click.
    for vk in [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL] {
        if is_down(vk) {
            inputs.push(key_up(vk));
        }
    }
    let (down, up, times) = match action {
        Action::Click => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 1),
        Action::DoubleClick => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 2),
        Action::RightClick => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 1),
    };
    for _ in 0..times {
        inputs.push(mouse(down));
        inputs.push(mouse(up));
    }
    unsafe {
        SetCursorPos(x, y)?;
        let sent = SendInput(&inputs, size_of::<INPUT>() as i32);
        if sent as usize != inputs.len() {
            return Err(Error::from_thread());
        }
    }
    Ok(())
}

pub fn is_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

fn key_up(vk: VIRTUAL_KEY) -> INPUT {
    let mut flags = KEYEVENTF_KEYUP;
    if vk == VK_RCONTROL {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let ki = KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn mouse(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    let mi = MOUSEINPUT { dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}
