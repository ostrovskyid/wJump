//! The resident process: hotkey -> scan in the background -> a mode -> an action.

use crate::config::{Config, Hotkey};
use crate::keyboard::{self, Keyboard};
use crate::model::{Action, Element, Find, Rect};
use crate::overlay::{Item, Overlay, Row};
use crate::scanner::window_rect;
use crate::session::{Effect, Mode, Session};
use crate::tray::{self, Choice, Tray};
use crate::worker::{self, MenuClick, Reply, Request, MSG_SCANNED};
use crate::{action, desktop, files, menus, settings};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Sent by the settings window: read the config file again.
pub const MSG_RELOAD: u32 = WM_APP + 30;
/// Sent by the settings window while it records a hotkey: wparam 1 = let go of ours, 0 = take back.
pub const MSG_PAUSE: u32 = WM_APP + 31;

const HOTKEY_HINTS: i32 = 1;
const HOTKEY_SCROLL: i32 = 2;
const SCAN_TIMEOUT: Duration = Duration::from_secs(5);
const WATCH_TIMER: usize = 1;
const WATCH_MS: u32 = 100;
const MESSAGE_TIMER: usize = 2;
const MESSAGE_MS: u32 = 1500;
const PAUSE_TIMER: usize = 3;
const PAUSE_CHECK_MS: u32 = 500;
const SEARCH_ROWS: usize = 8;

/// What belongs to a session on the Windows side.
struct Running {
    session: Session,
    target: HWND,
    started: Instant,
    badges: Vec<Rect>,
    /// What was on the screen before the menu opened that these hints are for.
    behind: Vec<Element>,
}

/// Waiting for a menu after a click. Nothing is shown and no keys are taken meanwhile.
struct Opening {
    scan: u32,
    target: HWND,
    window: Rect,
    started: Instant,
    before: Vec<Element>,
}

struct App {
    config_path: PathBuf,
    config: Config,
    overlay: Overlay,
    keyboard: Keyboard,
    tray: Tray,
    requests: Sender<Request>,
    replies: Receiver<Reply>,
    running: Option<Running>,
    opening: Option<Opening>,
    /// The settings window is recording a hotkey, so ours are off.
    paused: bool,
    next_scan: u32,
    log: Option<File>,
}

pub fn run(config_path: PathBuf, log: Option<&str>) -> Result<()> {
    let log = log.map(|p| File::create(p).expect("cannot create the log file"));
    let (requests, replies) = worker::start(unsafe { GetCurrentThreadId() });
    let overlay = Overlay::new()?;
    let tray = Tray::new(overlay.hwnd)?;
    let mut app = App {
        config_path,
        config: Config::default(),
        overlay,
        keyboard: Keyboard::default(),
        tray,
        requests,
        replies,
        running: None,
        opening: None,
        paused: false,
        next_scan: 0,
        log,
    };
    app.reload();
    app.log("ready");
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            app.handle(&msg);
            DispatchMessageW(&msg);
        }
    }
    app.end();
    Ok(())
}

fn alert(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("wJump"), MB_ICONWARNING | MB_SETFOREGROUND) };
}

impl App {
    fn handle(&mut self, msg: &MSG) {
        match msg.message {
            WM_HOTKEY if msg.wParam.0 as i32 == HOTKEY_SCROLL => self.start(Find::ScrollAreas),
            WM_HOTKEY => self.start(Find::Clickable),
            MSG_SCANNED => self.scanned(),
            keyboard::MSG_KEY => {
                if let Some(r) = &mut self.running {
                    let press = keyboard::decode(msg.wParam, msg.lParam, r.target);
                    if let Some(effect) = r.session.key(press, self.config.scroll_step) {
                        self.apply(effect);
                    }
                }
            }
            keyboard::MSG_CANCEL => self.end(),
            keyboard::MSG_UNHOOK => self.keyboard.unhook_if_idle(),
            WM_TIMER if msg.wParam.0 == MESSAGE_TIMER => self.hide_message(),
            WM_TIMER if msg.wParam.0 == WATCH_TIMER => self.watch(),
            tray::MSG_TRAY => self.tray_event(msg.lParam.0 as u32),
            tray::MSG_TRAY_LOST => self.tray.add(),
            MSG_RELOAD => self.reload(),
            MSG_PAUSE if msg.wParam.0 == 1 => self.pause(),
            MSG_PAUSE => self.resume(),
            WM_TIMER if msg.wParam.0 == PAUSE_TIMER && !settings::is_open() => self.resume(),
            _ => {}
        }
    }

    // --- settings -----------------------------------------------------------------------------

    fn reload(&mut self) {
        self.end();
        let (config, problems) = files::load(&self.config_path);
        self.config = config;
        self.log("settings loaded");
        if let Err(e) = files::apply_start_with_windows(&self.config_path, &self.config) {
            self.log(&format!("start with Windows: {e}"));
        }
        self.take_hotkeys();
        if !problems.is_empty() {
            alert(&format!("Some settings were ignored:\n\n{}", problems.join("\n")));
        }
    }

    fn take_hotkeys(&mut self) {
        self.paused = false;
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), PAUSE_TIMER) };
        self.release_hotkeys();
        let wanted = [(HOTKEY_HINTS, Some(self.config.hotkey)), (HOTKEY_SCROLL, self.config.scroll_hotkey)];
        let mut taken = Vec::new();
        for (id, key) in wanted {
            let Some(key) = key else { continue };
            if register(id, key).is_err() {
                taken.push(key.to_string());
            }
        }
        self.log(&format!("hotkeys on, {} refused", taken.len()));
        if !taken.is_empty() {
            alert(&format!(
                "Another program already uses {}.\n\nChoose a different key: right-click the wJump icon next to the clock, then Settings.",
                taken.join(" and ")
            ));
        }
    }

    fn pause(&mut self) {
        self.release_hotkeys();
        self.paused = true;
        // If the settings window dies meanwhile, nobody else would give the hotkeys back.
        unsafe { SetTimer(Some(self.overlay.hwnd), PAUSE_TIMER, PAUSE_CHECK_MS, None) };
    }

    fn resume(&mut self) {
        if self.paused {
            self.take_hotkeys();
        }
    }

    fn release_hotkeys(&self) {
        for id in [HOTKEY_HINTS, HOTKEY_SCROLL] {
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
    }

    fn tray_event(&mut self, mouse: u32) {
        let choice = match mouse {
            WM_LBUTTONUP => Some(Choice::Settings),
            WM_RBUTTONUP => self.tray.menu(),
            _ => None,
        };
        match choice {
            Some(Choice::Settings) => self.open_settings(),
            Some(Choice::Quit) => unsafe { PostQuitMessage(0) },
            None => {}
        }
    }

    fn open_settings(&mut self) {
        let Ok(exe) = std::env::current_exe() else { return };
        let started =
            std::process::Command::new(exe).arg("--settings").arg("--config").arg(&self.config_path).spawn();
        if let Err(e) = started {
            self.log(&format!("settings window: {e}"));
        }
    }

    // --- session ------------------------------------------------------------------------------

    fn start(&mut self, find: Find) {
        if self.running.is_some() {
            return self.end();
        }
        self.hide_message();
        self.opening = None;
        let target = unsafe { GetForegroundWindow() };
        let Ok(window) = window_rect(target) else { return };
        if desktop::is_out_of_reach(target) {
            self.log("no hints: runs as administrator");
            return self.message(target, "This app runs as administrator. Start wJump the same way");
        }
        if let Err(e) = self.keyboard.capture() {
            return self.log(&format!("keyboard hook failed: {e}"));
        }
        let session = Session::new(window);
        self.running = Some(Running { session, target, started: Instant::now(), badges: vec![], behind: vec![] });
        self.request(find);
        unsafe { SetTimer(Some(self.overlay.hwnd), WATCH_TIMER, WATCH_MS, None) };
    }

    /// Asks the worker for targets; the session waits meanwhile.
    fn request(&mut self, find: Find) {
        let Some(r) = &mut self.running else { return };
        r.session.wait_for(self.next_scan + 1);
        r.started = Instant::now();
        let target = r.target;
        self.send(target, find, None);
    }

    fn send(&mut self, target: HWND, find: Find, click: Option<MenuClick>) {
        self.next_scan += 1;
        let _ = self.requests.send(Request {
            session: self.next_scan,
            target: target.0 as isize,
            find,
            click,
            taskbar: self.config.taskbar,
            other_windows: self.config.other_windows,
            menus: self.config.menus_in_search,
            ocr_when_empty: self.config.ocr_when_empty,
        });
    }

    /// Clicks, then has the worker look for the menu this opens.
    fn open_menu(&mut self, action: Action, at: (i32, i32)) {
        let Some(mut r) = self.running.take() else { return };
        self.end();
        let result = action::click(action, at);
        self.log(&format!("{action:?} {result:?}"));
        let Ok(window) = window_rect(r.target) else { return };
        if result.is_err() || !self.config.menu_hints {
            return;
        }
        let mut before = r.behind;
        before.append(&mut r.session.elements);
        let click = MenuClick { at, before: before.clone(), strict: action == Action::RightClick };
        self.send(r.target, Find::Opened, Some(click));
        self.opening =
            Some(Opening { scan: self.next_scan, target: r.target, window, started: Instant::now(), before });
    }

    /// The menu is open: starts a session for its items.
    fn opened(&mut self, scan: u32, empty: bool) {
        let Some(o) = self.opening.take_if(|o| o.scan == scan) else { return };
        if empty || self.running.is_some() || !desktop::is_active(o.target) {
            return;
        }
        if let Err(e) = self.keyboard.capture() {
            return self.log(&format!("keyboard hook failed: {e}"));
        }
        let mut session = Session::new(o.window);
        session.wait_for(scan);
        self.running =
            Some(Running { session, target: o.target, started: o.started, badges: vec![], behind: o.before });
        unsafe { SetTimer(Some(self.overlay.hwnd), WATCH_TIMER, WATCH_MS, None) };
    }

    fn scanned(&mut self) {
        while let Ok(Reply { session: scan, find, found }) = self.replies.try_recv() {
            if let Err(e) = &found {
                self.log(&format!("scan failed: {e}"));
            }
            if find == Find::Opened {
                self.opened(scan, found.as_ref().map_or(true, |f| f.elements.is_empty()));
            }
            let Some(r) = &mut self.running else { continue };
            let started = r.started;
            let scan_ms = started.elapsed().as_secs_f64() * 1000.0;
            let effects =
                r.session.scanned(scan, find, found.ok(), &self.config.letters, self.config.scroll_step);
            let (count, menu) = (r.session.elements.len(), r.session.menu.len());
            for (i, effect) in effects.into_iter().enumerate() {
                let shown = i == 0 && !matches!(effect, Effect::Fail(_));
                self.apply(effect);
                if shown {
                    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
                    self.log(&format!(
                        "shown {find:?} elements={count} menu={menu} scan_ms={scan_ms:.1} total_ms={total_ms:.1}"
                    ));
                }
            }
        }
    }

    fn apply(&mut self, effect: Effect) {
        let Some(target) = self.running.as_ref().map(|r| r.target) else { return };
        // Never log an item's name: it can be private.
        match effect {
            Effect::PlaceHints => self.place_hints(),
            Effect::Redraw => self.redraw(),
            Effect::End => self.end(),
            Effect::Fail(why) => {
                self.log(&format!("no hints: {why}"));
                self.end();
                self.message(target, why);
            }
            Effect::Click(action, at) => {
                self.end();
                let result = action::click(action, at);
                self.log(&format!("{action:?} {result:?}"));
            }
            Effect::OpenMenu(action, at) => self.open_menu(action, at),
            Effect::Drag(from, to) => {
                self.end();
                action::drag(from, to);
                self.log("Drag");
            }
            Effect::RunMenu(command) => {
                self.end();
                let result = menus::run(target, command);
                self.log(&format!("menu {result:?}"));
            }
            Effect::StartScroll(at) => {
                self.report("cursor", action::move_to(at));
                self.redraw();
            }
            Effect::ScrollVertical(n) => self.report("scroll", action::scroll(n, false)),
            Effect::ScrollHorizontal(n) => self.report("scroll", action::scroll(n, true)),
            Effect::ReadText => {
                self.overlay.hide(); // or our own hints would be read
                self.request(Find::Text);
            }
        }
    }

    fn report(&mut self, what: &str, result: Result<()>) {
        if let Err(e) = result {
            self.log(&format!("{what} failed: {e}"));
        }
    }

    fn place_hints(&mut self) {
        let Some(r) = &mut self.running else { return };
        if let Mode::Hints { mode, .. } = &r.session.mode {
            let rects: Vec<_> = r.session.elements.iter().map(|e| e.rect).collect();
            r.badges = self.overlay.layout(r.target, &rects, mode.labels(), self.config.font_size);
        }
        self.redraw();
    }

    fn redraw(&mut self) {
        let Some(r) = &self.running else { return };
        let (s, target) = (&r.session, r.target);
        let (c, font) = (&self.config, self.config.font_size);
        let items = match &s.mode {
            Mode::Scanning(..) => return,
            Mode::Hints { mode, .. } => {
                let fill = match mode.action() {
                    Action::Click => c.click_color,
                    Action::DoubleClick => c.double_color,
                    Action::RightClick => c.right_color,
                    Action::Drag => c.drag_color,
                };
                let mut items = Vec::new();
                if let Some(from) = mode.drag_from() {
                    items.push(Item::Outline { rect: s.elements[from].rect, color: fill, thick: true });
                }
                let open = mode.labels().iter().zip(&r.badges).filter(|(l, _)| l.starts_with(mode.typed()));
                items.extend(open.map(|(label, &rect)| Item::Badge {
                    rect,
                    text: label.clone(),
                    typed: mode.typed().len(),
                    fill,
                    ink: c.text_color,
                }));
                items
            }
            Mode::Search(search) => {
                let mut items = Vec::new();
                let (matches, selected) = (search.matches(), search.selected());
                for (i, &m) in matches.iter().enumerate() {
                    if let Some(e) = s.elements.get(m) {
                        let thick = i == selected;
                        items.push(Item::Outline { rect: e.rect, color: c.click_color, thick });
                    }
                }
                let first = selected.saturating_sub(SEARCH_ROWS - 1);
                let mut rows: Vec<_> = matches
                    .iter()
                    .enumerate()
                    .skip(first)
                    .take(SEARCH_ROWS)
                    .map(|(i, &m)| Row {
                        text: s.item_name(m).to_string(),
                        selected: i == selected,
                        dim: false,
                    })
                    .collect();
                let prompt = match (search.query(), matches.len()) {
                    ("", _) => "/  type a name, Enter to click".to_string(),
                    (q, 0) => format!("/{q}   (no match)"),
                    (q, n) => format!("/{q}   ({n})"),
                };
                rows.push(Row { text: prompt, selected: false, dim: search.query().is_empty() });
                items.extend(self.overlay.panel(target, rows, 460));
                items
            }
            Mode::Scroll(area) => {
                let text = "Scroll:  J K  lines    D U  pages    G  top    Shift+G  end    Esc".to_string();
                let mut items = vec![Item::Outline { rect: *area, color: c.click_color, thick: true }];
                items.extend(self.overlay.panel(target, vec![Row { text, selected: false, dim: false }], 460));
                items
            }
        };
        if let Err(e) = self.overlay.draw(target, font, items) {
            self.log(&format!("overlay failed: {e}"));
            self.end();
        }
    }

    /// Drops the hints when the user switches windows or a scan hangs.
    fn watch(&mut self) {
        let Some(r) = &self.running else { return };
        let moved_on = !desktop::is_active(r.target);
        let stuck = matches!(r.session.mode, Mode::Scanning(_)) && r.started.elapsed() > SCAN_TIMEOUT;
        if moved_on {
            self.log("window changed");
            self.end();
        } else if stuck {
            self.apply(Effect::Fail("This window is not responding"));
        }
    }

    fn end(&mut self) {
        self.running = None;
        self.opening = None;
        self.overlay.hide();
        self.keyboard.release();
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), WATCH_TIMER) };
    }

    /// Shows a text for a moment. Does not capture keys.
    fn message(&mut self, target: HWND, text: &str) {
        if let Err(e) = self.overlay.message(target, text) {
            return self.log(&format!("message failed: {e}"));
        }
        unsafe { SetTimer(Some(self.overlay.hwnd), MESSAGE_TIMER, MESSAGE_MS, None) };
    }

    fn hide_message(&mut self) {
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), MESSAGE_TIMER) };
        if self.running.is_none() {
            self.overlay.hide();
        }
    }

    fn log(&mut self, line: &str) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{line}");
        }
    }
}

fn register(id: i32, key: Hotkey) -> Result<()> {
    let mut mods = MOD_NOREPEAT;
    for (on, flag) in [(key.ctrl, MOD_CONTROL), (key.alt, MOD_ALT), (key.shift, MOD_SHIFT), (key.win, MOD_WIN)] {
        if on {
            mods |= flag;
        }
    }
    unsafe { RegisterHotKey(None, id, mods, key.vk as u32) }
}
