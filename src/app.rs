//! The resident process: hotkey -> scan on a worker thread -> hints -> action.

use crate::hints::{HintMode, Key, Mods, Outcome};
use crate::keyboard::{self, Keyboard};
use crate::model::Element;
use crate::overlay::Overlay;
use crate::{action, scanner::Scanner};
use std::fs::File;
use std::io::Write;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MSG_SCANNED: u32 = WM_APP + 10;
const SCAN_TIMEOUT: Duration = Duration::from_secs(4);
const WATCH_TIMER: usize = 1;
const WATCH_MS: u32 = 100;
const MESSAGE_TIMER: usize = 2;
const MESSAGE_MS: u32 = 1200;

struct Request {
    session: u32,
    target: isize,
}

struct Scanned {
    session: u32,
    elements: Result<Vec<Element>>,
}

struct Session {
    id: u32,
    target: HWND,
    started: Instant,
    elements: Vec<Element>,
    /// None while the scan is running; keys typed meanwhile wait in `pending`.
    mode: Option<HintMode>,
    pending: Vec<(Key, Mods)>,
}

struct App {
    overlay: Overlay,
    keyboard: Keyboard,
    requests: Sender<Request>,
    results: Receiver<Scanned>,
    session: Option<Session>,
    next_id: u32,
    log: Option<File>,
}

pub fn run(log: Option<&str>) -> Result<()> {
    let log = log.map(|p| File::create(p).expect("cannot create the log file"));
    let (requests, work) = channel();
    let (done, results) = channel();
    let ui_thread = unsafe { GetCurrentThreadId() };
    std::thread::spawn(move || scan_worker(work, done, ui_thread));

    let mut app = App {
        overlay: Overlay::new()?,
        keyboard: Keyboard::default(),
        requests,
        results,
        session: None,
        next_id: 0,
        log,
    };
    unsafe {
        if let Err(e) = RegisterHotKey(None, 1, MOD_CONTROL | MOD_NOREPEAT, VK_OEM_1.0 as u32) {
            let text = windows::core::w!("Ctrl+; is already used by another program.");
            MessageBoxW(None, text, windows::core::w!("wJump"), MB_ICONERROR);
            return Err(e);
        }
        app.log("ready");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            app.handle(&msg);
            DispatchMessageW(&msg);
        }
    }
    app.end();
    Ok(())
}

fn scan_worker(work: Receiver<Request>, done: Sender<Scanned>, ui_thread: u32) {
    let mut scanner = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().and_then(|_| Scanner::new());
    while let Ok(mut req) = work.recv() {
        // Only the newest request matters.
        while let Ok(newer) = work.try_recv() {
            req = newer;
        }
        let elements = match &mut scanner {
            Ok(s) => s.scan(HWND(req.target as _)),
            Err(e) => Err(e.clone()),
        };
        if done.send(Scanned { session: req.session, elements }).is_err() {
            return;
        }
        let _ = unsafe { PostThreadMessageW(ui_thread, MSG_SCANNED, WPARAM(0), LPARAM(0)) };
    }
}

impl App {
    fn handle(&mut self, msg: &MSG) {
        match msg.message {
            WM_HOTKEY => self.start(),
            MSG_SCANNED => self.scanned(),
            keyboard::MSG_KEY => {
                let (key, mods) = keyboard::decode(msg.wParam, msg.lParam);
                self.key(key, mods);
            }
            keyboard::MSG_CANCEL => self.end(),
            keyboard::MSG_UNHOOK => self.keyboard.unhook_if_idle(),
            WM_TIMER if msg.wParam.0 == MESSAGE_TIMER => self.hide_message(),
            WM_TIMER => self.watch(),
            _ => {}
        }
    }

    fn start(&mut self) {
        if self.session.is_some() {
            return self.end();
        }
        self.hide_message();
        let target = unsafe { GetForegroundWindow() };
        if target.is_invalid() {
            return;
        }
        if let Err(e) = self.keyboard.capture() {
            return self.log(&format!("keyboard hook failed: {e}"));
        }
        self.next_id += 1;
        self.session = Some(Session {
            id: self.next_id,
            target,
            started: Instant::now(),
            elements: Vec::new(),
            mode: None,
            pending: Vec::new(),
        });
        let _ = self.requests.send(Request { session: self.next_id, target: target.0 as isize });
        unsafe { SetTimer(Some(self.overlay.hwnd), WATCH_TIMER, WATCH_MS, None) };
    }

    fn scanned(&mut self) {
        while let Ok(result) = self.results.try_recv() {
            let Some(s) = self.session.as_mut().filter(|s| s.id == result.session) else { continue };
            let elements = match result.elements {
                Ok(e) if !e.is_empty() => e,
                other => {
                    let target = s.target;
                    let (text, why) = match other {
                        Ok(_) => ("Nothing to click here", "nothing clickable".into()),
                        Err(e) => ("This window can't be read", e.to_string()),
                    };
                    self.log(&format!("no hints: {why}"));
                    self.end();
                    return self.message(target, text);
                }
            };
            let scan_ms = s.started.elapsed().as_secs_f64() * 1000.0;
            let mode = HintMode::new(elements.len());
            let rects: Vec<_> = elements.iter().map(|e| e.rect).collect();
            let shown = self.overlay.show(s.target, &rects, mode.labels());
            let total_ms = s.started.elapsed().as_secs_f64() * 1000.0;
            let count = elements.len();
            s.elements = elements;
            s.mode = Some(mode);
            let pending = std::mem::take(&mut s.pending);
            if let Err(e) = shown {
                self.log(&format!("overlay failed: {e}"));
                return self.end();
            }
            self.log(&format!("shown elements={count} scan_ms={scan_ms:.1} total_ms={total_ms:.1}"));
            for (key, mods) in pending {
                self.key(key, mods);
            }
        }
    }

    fn key(&mut self, key: Key, mods: Mods) {
        let Some(s) = self.session.as_mut() else { return };
        let Some(mode) = s.mode.as_mut() else {
            if key == Key::Escape {
                return self.end();
            }
            return s.pending.push((key, mods));
        };
        match mode.key(key, mods) {
            Outcome::Ignore => {}
            Outcome::Redraw => self.overlay.update(mode.typed(), mode.action()),
            Outcome::Cancel => self.end(),
            Outcome::Run { index, action } => {
                let point = s.elements[index].rect.center();
                self.end();
                let result = action::perform(action, point);
                self.log(&format!("{action:?} at {point:?}: {result:?}"));
            }
        }
    }

    /// Drops the hints when the user switches windows or a scan hangs.
    fn watch(&mut self) {
        let Some(s) = &self.session else { return };
        let moved_on = unsafe { GetForegroundWindow() } != s.target;
        let stuck = s.mode.is_none() && s.started.elapsed() > SCAN_TIMEOUT;
        let target = s.target;
        if moved_on {
            self.log("window changed");
            self.end();
        } else if stuck {
            self.log("scan timed out");
            self.end();
            self.message(target, "This window is not responding");
        }
    }

    /// Tells the user why there are no hints. Does not capture keys.
    fn message(&mut self, target: HWND, text: &str) {
        if let Err(e) = self.overlay.message(target, text) {
            return self.log(&format!("message failed: {e}"));
        }
        unsafe { SetTimer(Some(self.overlay.hwnd), MESSAGE_TIMER, MESSAGE_MS, None) };
    }

    fn hide_message(&mut self) {
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), MESSAGE_TIMER) };
        if self.session.is_none() {
            self.overlay.hide();
        }
    }

    fn end(&mut self) {
        self.session = None;
        self.overlay.hide();
        self.keyboard.release();
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), WATCH_TIMER) };
    }

    fn log(&mut self, line: &str) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{line}");
        }
    }
}
