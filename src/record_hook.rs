//! Sees the keys and clicks that apps get while the user records a sequence. The hooks have a thread of their own
//! and only pass on what happened; another one asks what was clicked. Nothing is taken from the apps.

use crate::action::{is_down, OURS};
use crate::config::Hotkey;
use crate::layer::Step as LayerStep;
use crate::model::Action;
use crate::record::{Recorded, Recorder};
use crate::scanner::Scanner;
use crate::{desktop, keyboard, layer_hook};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the UI thread: the steps are ready, see `Running::finish`.
pub const MSG_RECORDED: u32 = WM_APP + 39;
/// Posted to the UI thread: there are too many steps.
pub const MSG_FULL: u32 = WM_APP + 40;

const ESCAPE: u16 = 0x1B;
const BACKSPACE: u16 = 0x08;
/// Moving further with the button down is dragging.
const DRAG: i32 = 10;
/// While text is typed without a pause, it goes to the same field.
const SAME_FIELD_MS: u32 = 300;

enum Event {
    Typed(char, u32),
    Pressed(Hotkey, u32),
    /// With what is there, if that is known already.
    Clicked { action: Action, name: Option<String>, at: (i32, i32), time: u32 },
    ClickedAt { action: Action, at: (i32, i32), time: u32 },
    Dragged,
    Window(u32),
    LeftOut(&'static str),
    Stop,
}

static ON: AtomicBool = AtomicBool::new(false);
static EVENTS: Mutex<Option<Sender<Event>>> = Mutex::new(None);
/// Our own hotkeys. They come here before Windows makes hotkeys of them.
static SKIP: Mutex<Vec<Hotkey>> = Mutex::new(vec![]);
static OVERLAY: AtomicIsize = AtomicIsize::new(0);
/// Win is down, and no other key was pressed with it. That opens the start menu.
static WIN_ALONE: AtomicBool = AtomicBool::new(false);
static PRESSED_AT: Mutex<Option<(i32, i32)>> = Mutex::new(None);

fn tell(event: Event) {
    if let Some(events) = EVENTS.lock().unwrap().as_ref() {
        let _ = events.send(event);
    }
}

/// Records until dropped.
pub struct Running {
    thread: u32,
    join: Option<JoinHandle<()>>,
    done: Option<Receiver<Recorded>>,
}

/// Call it on the UI thread.
pub fn start(overlay: HWND, hotkeys: Vec<Hotkey>) -> Result<Running> {
    let ui_thread = unsafe { GetCurrentThreadId() };
    let (events, incoming) = mpsc::channel();
    let (result, done) = mpsc::channel();
    let (told, hooked) = mpsc::channel();
    let join = std::thread::spawn(move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let hooks = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0).and_then(|keys| {
            SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0).map(|mouse| [keys, mouse]).inspect_err(|_| {
                let _ = UnhookWindowsHookEx(keys);
            })
        });
        let _ = told.send(hooks.as_ref().map(|_| GetCurrentThreadId()).map_err(|e| e.clone()));
        let Ok(hooks) = hooks else { return };
        let (event, flags) = (EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT);
        let windows = SetWinEventHook(event, event, None, Some(on_window), 0, 0, flags);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        let _ = UnhookWinEvent(windows);
        hooks.into_iter().for_each(|h| {
            let _ = UnhookWindowsHookEx(h);
        });
    });
    let thread = hooked.recv().expect("the thread always answers")?;
    std::thread::spawn(move || {
        let _ = result.send(collect(incoming, ui_thread));
        post(ui_thread, MSG_RECORDED);
    });
    *SKIP.lock().unwrap() = hotkeys;
    *PRESSED_AT.lock().unwrap() = None;
    OVERLAY.store(overlay.0 as isize, Relaxed);
    WIN_ALONE.store(false, Relaxed);
    *EVENTS.lock().unwrap() = Some(events);
    ON.store(true, Relaxed);
    Ok(Running { thread, join: Some(join), done: Some(done) })
}

impl Running {
    /// The steps come later, with `MSG_RECORDED`: an app may still have to say what was clicked.
    pub fn finish(mut self) -> Option<Receiver<Recorded>> {
        self.done.take()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        ON.store(false, Relaxed);
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.join.take().map(JoinHandle::join);
        tell(Event::Stop);
        *EVENTS.lock().unwrap() = None;
    }
}

fn post(thread: u32, msg: u32) {
    let _ = unsafe { PostThreadMessageW(thread, msg, WPARAM(0), LPARAM(0)) };
}

fn collect(events: Receiver<Event>, ui_thread: u32) -> Recorded {
    let scanner = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().and_then(|_| Scanner::new()).ok();
    let mut recorder = Recorder::default();
    // Whether text goes to a password field, and when that was asked.
    let mut field: Option<(bool, u32)> = None;
    for event in events {
        let secret = match event {
            Event::Typed(_, time) | Event::Pressed(Hotkey { vk: BACKSPACE, .. }, time) => {
                field = field.filter(|f| time.wrapping_sub(f.1) <= SAME_FIELD_MS);
                field.get_or_insert_with(|| (scanner.as_ref().is_some_and(Scanner::is_in_password), time)).0
            }
            _ => {
                field = None;
                false
            }
        };
        match event {
            _ if secret => recorder.leave_out("a password"),
            Event::Typed(c, time) => recorder.typed(c, time),
            Event::Pressed(key, time) => recorder.pressed(key, time),
            Event::Clicked { action, name, at, time } => recorder.clicked(action, name.as_deref(), at, time),
            Event::ClickedAt { action, at, time } => {
                let name = scanner.as_ref().and_then(|s| s.name_at(at).ok().flatten());
                recorder.clicked(action, name.as_deref(), at, time);
            }
            Event::Dragged => recorder.dragged(),
            Event::Window(time) => recorder.window_changed(time),
            Event::LeftOut(what) => recorder.leave_out(what),
            Event::Stop => break,
        }
        if recorder.is_full() {
            post(ui_thread, MSG_FULL);
            break;
        }
    }
    recorder.finish()
}

pub fn now() -> u32 {
    unsafe { GetTickCount() }
}

/// wJump clicks an item. `name` is None if only that one name would not lead there.
pub fn clicked(action: Action, name: Option<&str>, at: (i32, i32)) {
    tell(Event::Clicked { action, name: name.map(Into::into), at, time: now() });
}

/// wJump clicks a place, and doesn't know what is there.
pub fn clicked_at(action: Action, at: (i32, i32)) {
    tell(Event::ClickedAt { action, at, time: now() });
}

pub fn leave_out(what: &'static str) {
    tell(Event::LeftOut(what));
}

/// What the CapsLock layer did. The keys it sends are ours, so the hook leaves them out.
pub fn layer_step(step: &LayerStep) {
    if !ON.load(Relaxed) {
        return;
    }
    match *step {
        LayerStep::Down(vk) => key(vk, now()),
        LayerStep::Press(keys) => tell(Event::Pressed(keys, now())),
        LayerStep::Google | LayerStep::Layout => leave_out("other wJump keys"),
        LayerStep::Up(_) | LayerStep::ToggleCapsLock => {}
    }
}

/// An app gets this key, with whatever is held now.
pub fn key(vk: u16, time: u32) {
    let code = VIRTUAL_KEY(vk);
    let is_modifier = matches!(code, VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN | VK_CAPITAL);
    // Volume and music don't belong to what is done in an app.
    if is_modifier || (VK_VOLUME_MUTE.0..=VK_MEDIA_PLAY_PAUSE.0).contains(&vk) {
        return;
    }
    // Text sent by other programs, such as Windows' list of emoji.
    if code == VK_PACKET {
        return leave_out("text from another program");
    }
    let altgr = is_down(VK_RMENU) && is_down(VK_CONTROL);
    let keys = Hotkey {
        ctrl: is_down(VK_CONTROL) && !altgr,
        alt: is_down(VK_MENU) && !altgr,
        shift: is_down(VK_SHIFT),
        win: is_down(VK_LWIN) || is_down(VK_RWIN),
        vk,
    };
    if SKIP.lock().unwrap().contains(&keys) {
        return;
    }
    if !(keys.ctrl || keys.alt || keys.win) {
        let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) };
        let text = keyboard::typed_text(code, keys.shift, altgr, keyboard::is_capslock_on(), layout);
        if let Some(c) = text.filter(|c| !c.is_control()) {
            return tell(Event::Typed(c, time));
        }
    }
    tell(Event::Pressed(keys, time));
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = VIRTUAL_KEY(kb.vkCode as u16);
        let up = kb.flags.contains(LLKHF_UP);
        if kb.dwExtraInfo != OURS && !keyboard::takes(vk) && !layer_hook::claims(kb) {
            if matches!(vk, VK_LWIN | VK_RWIN) {
                if !up {
                    WIN_ALONE.store(true, Relaxed);
                } else if WIN_ALONE.swap(false, Relaxed) {
                    // The same, but a key with a name.
                    tell(Event::Pressed(Hotkey { ctrl: true, alt: false, shift: false, win: false, vk: ESCAPE }, kb.time));
                }
            } else if !up {
                WIN_ALONE.store(false, Relaxed);
                key(vk.0, kb.time);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let msg = wparam.0 as u32;
    if code == HC_ACTION as i32 && msg != WM_MOUSEMOVE {
        let m = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        let at = (m.pt.x, m.pt.y);
        let action = match msg {
            WM_LBUTTONDOWN => Some(Action::Click),
            WM_RBUTTONDOWN => Some(Action::RightClick),
            WM_MBUTTONDOWN => Some(Action::MiddleClick),
            _ => None,
        };
        if m.dwExtraInfo == OURS {
        } else if let Some(action) = action {
            let ours = desktop::is_on_top(HWND(OVERLAY.load(Relaxed) as _), at);
            *PRESSED_AT.lock().unwrap() = (!ours).then_some(at);
            if !ours {
                tell(Event::ClickedAt { action, at, time: m.time });
            }
        } else if matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
            let from = PRESSED_AT.lock().unwrap().take();
            if from.is_some_and(|(x, y)| (x - at.0).abs() > DRAG || (y - at.1).abs() > DRAG) {
                tell(Event::Dragged);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn on_window(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, time: u32) {
    tell(Event::Window(time));
}
