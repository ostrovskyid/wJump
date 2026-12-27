//! Real mouse input: clicks, drags and scrolling.

use crate::commands::Command;
use crate::config::Hotkey;
use crate::desktop;
use crate::model::Action;
use std::time::Duration;
use windows::core::{Error, Result};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, POINT};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SetCursorPos, SM_SWAPBUTTON, WHEEL_DELTA,
};

type Point = (i32, i32);

/// Marks keys sent by wJump, so the CapsLock layer leaves them alone.
pub const OURS: usize = 0x774A_756D;
/// 10 ms apart. This is on the UI thread, so not for long.
const CLIPBOARD_TRIES: u32 = 20;
/// A key that no app uses.
const UNUSED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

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

pub fn click(action: Action, at: Point) -> Result<()> {
    move_to(at)?;
    if action == Action::Hover { Ok(()) } else { click_here(action) }
}

pub fn click_here(action: Action) -> Result<()> {
    let (down, up) = match action {
        Action::MiddleClick => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => button(action != Action::RightClick),
    };
    let times = if action == Action::DoubleClick { 2 } else { 1 };
    let mut inputs = release_modifiers();
    for _ in 0..times {
        inputs.push(mouse(down, 0));
        inputs.push(mouse(up, 0));
    }
    send(&inputs)
}

/// Presses the main button and keeps it down, or lets go of it.
pub fn hold(on: bool) -> Result<()> {
    let (down, up) = button(true);
    let mut inputs = if on { release_modifiers() } else { vec![] };
    inputs.push(mouse(if on { down } else { up }, 0));
    send(&inputs)
}

/// Drags on its own thread: apps only notice a drag that takes some time.
pub fn drag(from: Point, to: Point) {
    std::thread::spawn(move || drag_now(from, to));
}

/// Selects text by dragging over it, then does something with it.
pub fn select(from: Point, to: Point, then: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        if select_now(from, to).is_ok() {
            then();
        }
    });
}

/// Not for the UI thread, it takes a moment.
pub fn select_now(from: Point, to: Point) -> Result<()> {
    drag_now(from, to)?;
    std::thread::sleep(Duration::from_millis(60));
    Ok(())
}

pub fn copy_selection() -> Result<()> {
    // Not Ctrl+C: if nothing is selected in a terminal, that would stop the running program.
    combination(Hotkey { ctrl: true, alt: false, shift: false, win: false, vk: VK_INSERT.0 })
}

/// Types text whatever the keyboard layout is.
pub fn type_text(text: &str) -> Result<()> {
    let event = |unit: u16, up: bool| {
        let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
        let ki = KEYBDINPUT { wScan: unit, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
    };
    let keys: Vec<_> = text.encode_utf16().flat_map(|unit| [event(unit, false), event(unit, true)]).collect();
    if keys.is_empty() { Ok(()) } else { send(&keys) }
}

/// Selects this many characters before the cursor.
pub fn select_back(characters: usize) -> Result<()> {
    let mut keys = release_modifiers();
    keys.push(key(VK_LSHIFT, false));
    keys.extend(std::iter::repeat_n([key(VK_LEFT, false), key(VK_LEFT, true)], characters).flatten());
    keys.push(key(VK_LSHIFT, true));
    send(&keys)
}

/// One key down or up. What is held with it counts.
pub fn press(vk: u16, up: bool) -> Result<()> {
    send(&[key(VIRTUAL_KEY(vk), up)])
}

/// Exactly these keys: others that are held are let go of meanwhile.
pub fn combination(k: Hotkey) -> Result<()> {
    const ALL: [VIRTUAL_KEY; 8] =
        [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
    let held: Vec<_> = ALL.into_iter().filter(|&vk| is_down(vk)).collect();
    let wanted = [(k.ctrl, VK_LCONTROL), (k.alt, VK_LMENU), (k.shift, VK_LSHIFT), (k.win, VK_LWIN)];
    let wanted: Vec<_> = wanted.into_iter().filter(|w| w.0).map(|w| w.1).collect();
    // Alt or Win going up without another key in between would open a menu.
    let unused = [key(UNUSED, false), key(UNUSED, true)];
    let mut keys = vec![];
    if !held.is_empty() {
        keys.extend(unused);
    }
    keys.extend(held.iter().map(|&vk| key(vk, true)));
    keys.extend(wanted.iter().map(|&vk| key(vk, false)));
    keys.extend([key(VIRTUAL_KEY(k.vk), false), key(VIRTUAL_KEY(k.vk), true)]);
    keys.extend(wanted.iter().rev().map(|&vk| key(vk, true)));
    keys.extend(held.iter().map(|&vk| key(vk, false)));
    if !held.is_empty() {
        keys.extend(unused);
    }
    send(&keys)
}

/// Win and this key. Shift and Ctrl that are still held from the command are let go of for good:
/// if they went up just now, pressing them again would leave them down.
pub fn with_win(vk: VIRTUAL_KEY) -> Result<()> {
    let mut keys = release_modifiers();
    keys.extend([key(VK_LWIN, false), key(vk, false), key(vk, true), key(VK_LWIN, true)]);
    send(&keys)
}

pub fn toggle_capslock() -> Result<()> {
    send(&[key(VK_CAPITAL, false), key(VK_CAPITAL, true)])
}

fn drag_now(from: Point, to: Point) -> Result<()> {
    const STEPS: i32 = 12;
    {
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
    }
}

/// Drags something from one window into another, which may cover it. Not for the UI thread.
/// Returns false if the first window could not be reached any more.
pub fn carry(source: HWND, from: Point, window: HWND, to: Point) -> Result<bool> {
    const STEPS: i32 = 10;
    let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
    // Brings a window to the front and waits until it is there.
    let front = |hwnd: HWND, at: Point| {
        let _ = desktop::focus(hwnd);
        (0..50).any(|_| {
            pause(20);
            desktop::is_on_top(hwnd, at)
        })
    };
    if !front(source, from) {
        return Ok(false);
    }
    pause(80);
    let (down, up) = button(true);
    move_to(from)?;
    pause(40);
    let mut press = release_modifiers();
    press.push(mouse(down, 0));
    send(&press)?;
    // Never return early from here on, or the button would stay pressed.
    let go = |(ax, ay): Point, (bx, by): Point| {
        for i in 1..=STEPS {
            let _ = move_to((ax + (bx - ax) * i / STEPS, ay + (by - ay) * i / STEPS));
            pause(12);
        }
    };
    pause(60);
    // A drag only starts after some pixels. By then the other window may come.
    let near = (from.0 + 24, from.1 + 12);
    go(from, near);
    pause(60);
    let arrived = front(window, to);
    if arrived {
        go(near, to);
        pause(150); // many apps show first that something can be dropped there
        let _ = move_to((to.0 + 1, to.1));
        pause(60);
    } else {
        // Nothing is dropped.
        let _ = press_escape();
    }
    send(&[mouse(up, 0)])?;
    Ok(arrived)
}

pub fn press_escape() -> Result<()> {
    send(&[key(VK_ESCAPE, false), key(VK_ESCAPE, true)])
}

pub fn move_to((x, y): Point) -> Result<()> {
    unsafe { SetCursorPos(x, y)? };
    // Some apps only notice real movement.
    send(&[mouse(MOUSEEVENTF_MOVE, 0)])
}

pub fn move_by(x: i32, y: i32) -> Result<()> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at)? };
    move_to((at.x + x, at.y + y))
}

/// Sends a key that no app uses.
pub fn touch_keyboard() -> Result<()> {
    send(&[key(UNUSED, false), key(UNUSED, true)])
}

/// Goes some desktops to the right, or to the left if negative.
pub fn switch_desktop(steps: i32) -> Result<()> {
    let arrow = if steps < 0 { VK_LEFT } else { VK_RIGHT };
    desktop_key(arrow, steps.unsigned_abs() as usize)
}

pub fn add_desktop() -> Result<()> {
    desktop_key(VK_D, 1)
}

/// Its windows go to the desktop next to it.
pub fn close_desktop() -> Result<()> {
    desktop_key(VK_F4, 1)
}

/// Windows' own shortcuts for desktops all start with Win+Ctrl.
fn desktop_key(vk: VIRTUAL_KEY, times: usize) -> Result<()> {
    if times == 0 {
        return Ok(());
    }
    let mut keys = release_modifiers();
    keys.extend([key(VK_LWIN, false), key(VK_LCONTROL, false)]);
    for _ in 0..times {
        keys.extend([key(vk, false), key(vk, true)]);
    }
    keys.extend([key(VK_LCONTROL, true), key(VK_LWIN, true)]);
    send(&keys)
}

/// The volume or the music, as with the keys that some keyboards have for it.
pub fn sound(command: Command) -> Result<()> {
    let vk = match command {
        Command::VolumeDown => VK_VOLUME_DOWN,
        Command::VolumeUp => VK_VOLUME_UP,
        Command::PreviousTrack => VK_MEDIA_PREV_TRACK,
        Command::NextTrack => VK_MEDIA_NEXT_TRACK,
        Command::Mute => VK_VOLUME_MUTE,
        _ => VK_MEDIA_PLAY_PAUSE,
    };
    send(&[key(vk, false), key(vk, true)])
}

/// Puts text on the clipboard. Windows wants a window as its owner.
pub fn copy(owner: HWND, text: &str) -> Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        // Other programs have it open for a moment after every change.
        let mut tries = 0;
        while let Err(e) = OpenClipboard(Some(owner)) {
            tries += 1;
            if tries == CLIPBOARD_TRIES {
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let done = (|| {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2)?;
            let to = GlobalLock(memory).cast::<u16>();
            if to.is_null() {
                return Err(Error::from_thread());
            }
            to.copy_from_nonoverlapping(text.as_ptr(), text.len());
            let _ = GlobalUnlock(memory);
            // From here on the memory belongs to Windows, unless this fails.
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0)))
                .inspect_err(|_| _ = GlobalFree(Some(memory)))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        done
    }
}

/// Scrolls whatever is under the cursor. Positive is down / right.
pub fn scroll(notches: i32, horizontal: bool) -> Result<()> {
    /// More than this takes a while. The keyboard hook runs on the calling thread, so keys would be lost.
    const MANY: usize = 20;
    let turn = move |count| {
        let one = WHEEL_DELTA as i32 * notches.signum();
        let event = if horizontal { mouse(MOUSEEVENTF_HWHEEL, one) } else { mouse(MOUSEEVENTF_WHEEL, -one) };
        std::iter::repeat_n(event, count)
    };
    let count = notches.unsigned_abs() as usize;
    // Shift held for "G" would turn this into sideways scrolling.
    let mut inputs = release_modifiers();
    if count <= MANY {
        inputs.extend(turn(count));
    } else {
        std::thread::spawn(move || send(&turn(count).collect::<Vec<_>>()));
    }
    if inputs.is_empty() { Ok(()) } else { send(&inputs) }
}

/// The same at another place. The mouse comes back once the window there had time to notice.
pub fn scroll_at(notches: i32, horizontal: bool, there: Point) -> Result<()> {
    const TIME: Duration = Duration::from_millis(60);
    let back = desktop::mouse();
    move_to(there)?;
    let one = WHEEL_DELTA as i32 * notches.signum();
    let turn = if horizontal { mouse(MOUSEEVENTF_HWHEEL, one) } else { mouse(MOUSEEVENTF_WHEEL, -one) };
    let mut inputs = release_modifiers();
    inputs.extend(std::iter::repeat_n(turn, notches.unsigned_abs() as usize));
    std::thread::spawn(move || {
        let _ = send(&inputs);
        std::thread::sleep(TIME);
        // Unless the user has moved it meanwhile.
        if desktop::mouse() == there {
            let _ = move_to(back);
        }
    });
    Ok(())
}

pub fn is_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

pub fn is_modifier_held() -> bool {
    is_down(VK_SHIFT) || is_down(VK_CONTROL)
}

/// A held Shift or Ctrl was meant for wJump; the app must not see Shift+click.
fn release_modifiers() -> Vec<INPUT> {
    let keys = [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL];
    keys.into_iter().filter(|&vk| is_down(vk)).map(|vk| key(vk, true)).collect()
}

fn send(inputs: &[INPUT]) -> Result<()> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(Error::from_thread())
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    // Not Insert: with this flag Ctrl+Insert didn't copy from a plain Windows text box.
    if matches!(vk, VK_RCONTROL | VK_RMENU | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_LWIN | VK_RWIN | VK_APPS)
        || matches!(vk, VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_DELETE)
    {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    // Some apps look at the place of the key instead of its code.
    let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    let ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    let mi = MOUSEINPUT { dwFlags: flags, mouseData: data as u32, ..Default::default() };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}
