//! Watches what `now.rs` is about, only while the dock has a place for it. Windows tells about all of it, so
//! nothing runs in between. Codes, and who plays or listens, never go to the log.

use crate::now::{program, Now, Signs};
use crate::scanner::Scanner;
use crate::{action, codes, desktop, keyboard};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING, PCWSTR, PWSTR};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, EVENT_OBJECT_UNCLOAKED, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT};

static RECORDING: AtomicBool = AtomicBool::new(false);
static OFF: AtomicBool = AtomicBool::new(false);
/// Something watches.
static WATCHED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct State {
    code: Option<(String, Instant)>,
    /// The program that listens, or the id of the app's package.
    microphone: Option<String>,
    playing: Option<Session>,
    paused: Option<(Session, Instant)>,
}

/// When the timer is done, and what it is for. It works without the dock, too. Never logged.
static TIMER: Mutex<Option<(Instant, String)>> = Mutex::new(None);

static STATE: Mutex<State> = Mutex::new(State { code: None, microphone: None, playing: None, paused: None });

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn set_recording(on: bool) {
    RECORDING.store(on, Relaxed);
}

pub fn set_off(on: bool) {
    OFF.store(on, Relaxed);
}

fn timer() -> MutexGuard<'static, Option<(Instant, String)>> {
    TIMER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Returns whether there was another one.
pub fn set_timer(new: Option<(Instant, String)>) -> bool {
    std::mem::replace(&mut *timer(), new).is_some_and(|t| t.0 > Instant::now())
}

/// How long it still runs, zero once it is done, and what it is for.
pub fn timer_left() -> Option<(Duration, String)> {
    timer().as_ref().map(|t| (t.0.saturating_duration_since(Instant::now()), t.1.clone()))
}

pub fn current() -> Option<Now> {
    if !WATCHED.load(Relaxed) {
        return None;
    }
    let ends = timer().as_ref().map(|t| t.0);
    let now = Instant::now();
    let s = state();
    let signs = Signs {
        recording: RECORDING.load(Relaxed),
        off: OFF.load(Relaxed),
        code: s.code.as_ref().map(|c| c.1.elapsed()),
        capslock: keyboard::is_capslock_on(),
        timer: ends.is_some_and(|e| e > now),
        time_up: ends.filter(|e| *e <= now).map(|e| now - e),
        microphone: s.microphone.is_some(),
        playing: s.playing.is_some(),
        paused: s.paused.as_ref().map(|p| p.1.elapsed()),
    };
    signs.first()
}

/// The window of the app that listens. Asks Windows about each window, so not for a scan.
pub fn listener() -> Option<HWND> {
    let who = state().microphone.clone()?;
    let path = program(&who);
    // Apps from the Store are noted by their family, which their folder has in two pieces: "Name_1.0_x64__id".
    let family = who.split_once('_').map(|(name, id)| (format!("\\{name}_").to_lowercase(), format!("__{id}\\").to_lowercase()));
    desktop::window_list().into_iter().find(|&h| {
        desktop::program(h).is_some_and(|p| {
            let lower = p.to_lowercase();
            p.eq_ignore_ascii_case(&path) || family.as_ref().is_some_and(|(name, id)| lower.contains(name) && lower.contains(id))
        })
    })
}

/// Pauses what plays, or goes on. The app is asked on a thread.
pub fn play_or_pause() {
    let mut s = state();
    if let Some(session) = s.playing.take() {
        s.paused = Some((session.clone(), Instant::now()));
        std::thread::spawn(move || session.TryPauseAsync().and_then(|a| a.join()));
    } else if let Some((session, _)) = s.paused.take() {
        std::thread::spawn(move || session.TryPlayAsync().and_then(|a| a.join()));
    }
}

/// Watches until it is dropped. Belongs to the UI thread, which gets the messages about windows.
pub struct Watch {
    stop: Event,
    hook: HWINEVENTHOOK,
}

/// An event of Windows, by its number, so threads can share it. Never closed: a late message may still set it.
#[derive(Clone, Copy)]
struct Event(isize);

impl Event {
    fn new() -> Result<Self> {
        Ok(Self(unsafe { CreateEventW(None, false, false, None)? }.0 as isize))
    }

    fn handle(self) -> HANDLE {
        HANDLE(self.0 as _)
    }

    fn set(self) {
        let _ = unsafe { SetEvent(self.handle()) };
    }
}

impl Watch {
    pub fn new() -> Result<Self> {
        let (stop, changed) = (Event::new()?, Event::new()?);
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            watch(stop, changed);
            CoUninitialize();
        });
        WATCHED.store(true, Relaxed);
        let (event, flags) = (EVENT_OBJECT_UNCLOAKED, WINEVENT_OUTOFCONTEXT);
        Ok(Self { stop, hook: unsafe { SetWinEventHook(event, event, None, Some(uncloaked), 0, 0, flags) } })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.hook) };
        WATCHED.store(false, Relaxed);
        self.stop.set();
        *state() = State::default();
    }
}

/// Waits for the microphone and the players. Each works without the other.
fn watch(stop: Event, changed: Event) {
    let microphone = Microphone::new();
    let mut players = Players::new(changed);
    let mut wait = vec![stop.handle(), changed.handle()];
    wait.extend(microphone.as_ref().map(|m| m.changed.handle()));
    loop {
        // Asked to tell before looking, so nothing is missed in between.
        let who = microphone.as_ref().and_then(|m| {
            m.tell();
            m.who()
        });
        let playing = players.as_mut().and_then(Players::playing);
        {
            let mut s = state();
            if playing.is_some() {
                s.paused = None;
            }
            (s.microphone, s.playing) = (who, playing);
        }
        let woken = unsafe { WaitForMultipleObjects(&wait, false, INFINITE) };
        if woken == WAIT_OBJECT_0 || woken == WAIT_FAILED {
            break;
        }
        // Players often tell several things at once.
        std::thread::sleep(Duration::from_millis(100));
    }
    *state() = State::default();
}

/// Where Windows notes which apps use it, for its own sign on the taskbar.
struct Microphone {
    list: HKEY,
    changed: Event,
}

impl Microphone {
    fn new() -> Option<Self> {
        let path = w!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone");
        let mut list = HKEY::default();
        let changed = Event::new().ok()?;
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_READ, &mut list) }.ok().ok()?;
        Some(Self { list, changed })
    }

    fn tell(&self) {
        let what = REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET;
        let _ = unsafe { RegNotifyChangeKeyValue(self.list, true, what, Some(self.changed.handle()), true) };
    }

    fn who(&self) -> Option<String> {
        let apps = names(self.list).into_iter().filter(|n| n != "NonPackaged").map(|n| (n.clone(), n));
        let mut others = HKEY::default();
        let opened = unsafe { RegOpenKeyExW(self.list, w!("NonPackaged"), None, KEY_READ, &mut others) }.is_ok();
        let programs = if opened { names(others) } else { vec![] };
        if opened {
            let _ = unsafe { RegCloseKey(others) };
        }
        let programs = programs.into_iter().map(|n| (format!("NonPackaged\\{n}"), n));
        apps.chain(programs).find(|(key, _)| self.is_used_by(key)).map(|(_, name)| name)
    }

    fn is_used_by(&self, key: &str) -> bool {
        let time = |value: PCWSTR| {
            let (mut time, mut size) = (0u64, 8u32);
            let to = Some((&raw mut time).cast());
            let read = unsafe { RegGetValueW(self.list, &HSTRING::from(key), value, RRF_RT_REG_QWORD, None, to, Some(&mut size)) };
            read.is_ok().then_some(time)
        };
        time(w!("LastUsedTimeStart")).is_some_and(|t| t > 0) && time(w!("LastUsedTimeStop")) == Some(0)
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.list) };
    }
}

fn names(list: HKEY) -> Vec<String> {
    let mut found = vec![];
    for i in 0.. {
        let mut name = [0u16; 256];
        let mut n = name.len() as u32;
        if unsafe { RegEnumKeyExW(list, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) }.is_err() {
            break;
        }
        found.push(String::from_utf16_lossy(&name[..n as usize]));
    }
    found
}

/// All apps that play something, as Windows shows them with its volume.
struct Players {
    all: Sessions,
    changed: Event,
    token: i64,
    asked: Vec<(Session, i64)>,
}

impl Players {
    fn new(changed: Event) -> Option<Self> {
        let all = Sessions::RequestAsync().and_then(|a| a.join()).ok()?;
        let token = all.SessionsChanged(&TypedEventHandler::new(move |_, _| { changed.set(); Ok(()) })).ok()?;
        Some(Self { all, changed, token, asked: vec![] })
    }

    fn playing(&mut self) -> Option<Session> {
        let sessions: Vec<Session> = self.all.GetSessions().map(|all| all.into_iter().collect()).unwrap_or_default();
        self.forget();
        let changed = self.changed;
        for s in &sessions {
            let token = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { changed.set(); Ok(()) }));
            self.asked.extend(token.ok().map(|t| (s.clone(), t)));
        }
        let plays = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Playback::Playing);
        sessions.into_iter().find(plays)
    }

    fn forget(&mut self) {
        for (session, token) in self.asked.drain(..) {
            let _ = session.RemovePlaybackInfoChanged(token);
        }
    }
}

impl Drop for Players {
    fn drop(&mut self) {
        self.forget();
        let _ = self.all.RemoveSessionsChanged(self.token);
    }
}

/// A window can be seen again. Also many at once when the desktop changes, so this only looks if it can be a notification.
unsafe extern "system" fn uncloaked(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    let mut class = [0u16; 40];
    let n = GetClassNameW(hwnd, &mut class) as usize;
    if object == OBJID_WINDOW.0 && String::from_utf16_lossy(&class[..n]) == "Windows.UI.Core.CoreWindow" && desktop::app_name(hwnd) == "shellexperiencehost" {
        std::thread::spawn(look_for_code);
    }
}

/// The window gets its size and its texts a moment later.
fn look_for_code() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(scanner) = Scanner::new() {
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(250));
                let found = desktop::notifications().into_iter().filter_map(|h| scanner.texts(h).ok()).find_map(|t| codes::find(&t));
                if let Some(code) = found {
                    state().code = Some((code, Instant::now()));
                    break;
                }
            }
        }
        CoUninitialize();
    }
}

/// It can be copied once and doesn't stay in memory. The clipboard needs a window as its owner.
pub fn copy_code(owner: HWND) -> Result<()> {
    let code = state().code.take();
    code.map_or(Ok(()), |c| action::copy(owner, &c.0))
}
