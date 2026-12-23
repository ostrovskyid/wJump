//! Real mouse input: clicks, drags and scrolling.

use crate::model::Action;
use std::time::Duration;
use windows::core::{Error, Result};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SetCursorPos, SM_SWAPBUTTON, WHEEL_DELTA};

type Point = (i32, i32);

/// Down and up events of the main or the other button. Windows applies the "swap mouse buttons"
/// setting to injected clicks too, so it has to be undone here.
fn button(main: bool) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    if main != swapped {
        (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
    } else {
        (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
    }
}

pub fn click(action: Action, (x, y): Point) -> Result<()> {
    let (down, up) = button(action != Action::RightClick);
    let times = if action == Action::DoubleClick { 2 } else { 1 };
    let mut inputs = release_modifiers();
    for _ in 0..times {
        inputs.push(mouse(down, 0));
        inputs.push(mouse(up, 0));
    }
    unsafe { SetCursorPos(x, y)? };
    send(&inputs)
}

/// Drags on its own thread: apps only notice a drag that takes some time.
pub fn drag(from: Point, to: Point) {
    const STEPS: i32 = 12;
    std::thread::spawn(move || -> Result<()> {
        let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
        let (down, up) = button(true);
        unsafe { SetCursorPos(from.0, from.1)? };
        let mut press = release_modifiers();
        press.push(mouse(down, 0));
        send(&press)?;
        pause(60);
        for i in 1..=STEPS {
            let at = |a: i32, b: i32| a + (b - a) * i / STEPS;
            // Never return early here, or the button would stay pressed.
            let _ = unsafe { SetCursorPos(at(from.0, to.0), at(from.1, to.1)) };
            let _ = send(&[mouse(MOUSEEVENTF_MOVE, 0)]);
            pause(12);
        }
        pause(60);
        send(&[mouse(up, 0)])
    });
}

pub fn move_to((x, y): Point) -> Result<()> {
    unsafe { SetCursorPos(x, y) }
}

/// Scrolls whatever is under the cursor. Positive is down / right.
pub fn scroll(notches: i32, horizontal: bool) -> Result<()> {
    let one = WHEEL_DELTA as i32 * notches.signum();
    let event = if horizontal { mouse(MOUSEEVENTF_HWHEEL, one) } else { mouse(MOUSEEVENTF_WHEEL, -one) };
    // Shift held for "G" would turn this into sideways scrolling.
    let mut inputs = release_modifiers();
    inputs.extend(std::iter::repeat_n(event, notches.unsigned_abs() as usize));
    send(&inputs)
}

pub fn is_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// A held Shift or Ctrl was meant for wJump; the app must not see Shift+click.
fn release_modifiers() -> Vec<INPUT> {
    let keys = [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL];
    keys.into_iter().filter(|&vk| is_down(vk)).map(key_up).collect()
}

fn send(inputs: &[INPUT]) -> Result<()> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(Error::from_thread())
    }
}

fn key_up(vk: VIRTUAL_KEY) -> INPUT {
    let mut flags = KEYEVENTF_KEYUP;
    if vk == VK_RCONTROL {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let ki = KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    let mi = MOUSEINPUT { dwFlags: flags, mouseData: data as u32, ..Default::default() };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}
