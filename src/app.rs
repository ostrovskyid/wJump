//! The resident process: hotkey -> scan in the background -> a mode -> an action.

use crate::config::{Config, Hotkey};
use crate::hints::{self, HintMode};
use crate::input::{Key, Press};
use crate::keyboard::{self, Keyboard};
use crate::model::{Action, Element, MenuItem, Rect};
use crate::overlay::{Item, Overlay, Row};
use crate::scanner::window_rect;
use crate::search::{self, Search};
use crate::tray::{self, Choice, Tray};
use crate::worker::{self, Find, Reply, Request, MSG_SCANNED};
use crate::{action, desktop, files, menus, scroll};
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
const SEARCH_ROWS: usize = 8;

enum Mode {
    /// Waiting for a scan; keys typed meanwhile are kept.
    Scanning(Vec<Press>),
    /// Hints on clickable things, or on scroll areas to choose one.
    Hints { mode: HintMode, badges: Vec<Rect>, purpose: Find },
    Search(Search),
    Scroll,
}

struct Session {
    id: u32,
    target: HWND,
    started: Instant,
    elements: Vec<Element>,
    menu: Vec<MenuItem>,
    mode: Mode,
}

struct App {
    config_path: PathBuf,
    config: Config,
    overlay: Overlay,
    keyboard: Keyboard,
    tray: Tray,
    requests: Sender<Request>,
    replies: Receiver<Reply>,
    session: Option<Session>,
    next_id: u32,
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
        session: None,
        next_id: 0,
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
                if let Some(target) = self.session.as_ref().map(|s| s.target) {
                    self.key(keyboard::decode(msg.wParam, msg.lParam, target));
                }
            }
            keyboard::MSG_CANCEL => self.end(),
            keyboard::MSG_UNHOOK => self.keyboard.unhook_if_idle(),
            WM_TIMER if msg.wParam.0 == MESSAGE_TIMER => self.hide_message(),
            WM_TIMER if msg.wParam.0 == WATCH_TIMER => self.watch(),
            tray::MSG_TRAY => self.tray_event(msg.lParam.0 as u32),
            tray::MSG_TRAY_LOST => self.tray.add(),
            MSG_RELOAD => self.reload(),
            MSG_PAUSE if msg.wParam.0 == 1 => self.release_hotkeys(),
            MSG_PAUSE => self.take_hotkeys(),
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
        self.release_hotkeys();
        let wanted = [(HOTKEY_HINTS, Some(self.config.hotkey)), (HOTKEY_SCROLL, self.config.scroll_hotkey)];
        let mut taken = Vec::new();
        for (id, key) in wanted {
            let Some(key) = key else { continue };
            if register(id, key).is_err() {
                taken.push(key.to_string());
            }
        }
        if !taken.is_empty() {
            self.log("hotkey taken");
            alert(&format!(
                "Another program already uses {}.\n\nChoose a different key: right-click the wJump icon next to the clock, then Settings.",
                taken.join(" and ")
            ));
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
        self.session = Some(Session {
            id: 0,
            target,
            started: Instant::now(),
            elements: Vec::new(),
            menu: Vec::new(),
            mode: Mode::Scanning(Vec::new()),
        });
        self.request(find);
        unsafe { SetTimer(Some(self.overlay.hwnd), WATCH_TIMER, WATCH_MS, None) };
    }

    /// Asks the worker for targets; the session waits in `Mode::Scanning`.
    fn request(&mut self, find: Find) {
        let Some(s) = &mut self.session else { return };
        self.next_id += 1;
        s.id = self.next_id;
        s.started = Instant::now();
        s.mode = Mode::Scanning(Vec::new());
        let _ = self.requests.send(Request {
            session: s.id,
            target: s.target.0 as isize,
            find,
            taskbar: self.config.taskbar,
            other_windows: self.config.other_windows,
            menus: self.config.menus_in_search,
            ocr_when_empty: self.config.ocr_when_empty,
        });
    }

    fn scanned(&mut self) {
        while let Ok(reply) = self.replies.try_recv() {
            let Some(s) = self.session.as_mut().filter(|s| s.id == reply.session) else { continue };
            let Mode::Scanning(pending) = &mut s.mode else { continue };
            let pending = std::mem::take(pending);
            let scan_ms = s.started.elapsed().as_secs_f64() * 1000.0;
            let target = s.target;
            let found = match reply.found {
                Ok(f) => f,
                Err(e) => {
                    self.log(&format!("no hints: {e}"));
                    return self.fail("This window can't be read");
                }
            };
            let (count, menu) = (found.elements.len(), found.menu.len());
            s.elements = found.elements;
            s.menu = found.menu;
            match reply.find {
                Find::ScrollAreas if count <= 1 => self.start_scrolling(0),
                _ if count == 0 && menu == 0 => {
                    self.log("no hints: nothing clickable");
                    let out_of_reach = desktop::is_out_of_reach(target);
                    return self.fail(match reply.find {
                        Find::Text => "No text found here",
                        _ if out_of_reach => "This app runs as administrator. Start wJump the same way",
                        _ => "Nothing to click here",
                    });
                }
                // Only a closed menu to offer: that needs search.
                _ if count == 0 => {
                    let paths = s.menu.iter().map(|m| m.path.clone());
                    s.mode = Mode::Search(Search::new(paths, Action::Click));
                    self.redraw();
                }
                purpose => self.show_hints(purpose),
            }
            let total_ms = self.session.as_ref().map_or(0.0, |s| s.started.elapsed().as_secs_f64() * 1000.0);
            self.log(&format!(
                "shown {:?} elements={count} menu={menu} scan_ms={scan_ms:.1} total_ms={total_ms:.1}",
                reply.find
            ));
            for press in pending {
                self.key(press);
            }
        }
    }

    fn show_hints(&mut self, purpose: Find) {
        let Some(s) = &mut self.session else { return };
        let mode = HintMode::new(s.elements.len(), &self.config.letters);
        let rects: Vec<_> = s.elements.iter().map(|e| e.rect).collect();
        let badges = self.overlay.layout(s.target, &rects, mode.labels(), self.config.font_size);
        s.mode = Mode::Hints { mode, badges, purpose };
        self.redraw();
    }

    fn start_scrolling(&mut self, area: usize) {
        let Some(s) = &mut self.session else { return };
        // Apps that don't say what can be scrolled usually scroll in the middle.
        let rect = s.elements.get(area).map(|e| e.rect).or_else(|| window_rect(s.target).ok());
        let Some(rect) = rect else { return self.end() };
        s.elements = vec![Element { rect, name: String::new(), kind: 0, invokable: false }];
        s.mode = Mode::Scroll;
        if let Err(e) = action::move_to(rect.center()) {
            self.log(&format!("cursor: {e}"));
        }
        self.redraw();
    }

    fn key(&mut self, press: Press) {
        let Some(s) = self.session.as_mut() else { return };
        match &mut s.mode {
            Mode::Scanning(..) if press.key == Key::Escape => self.end(),
            Mode::Scanning(pending) => pending.push(press),
            Mode::Hints { mode, purpose, .. } => match (mode.key(press), *purpose) {
                (hints::Outcome::Ignore, _) => {}
                (hints::Outcome::Redraw, _) => self.redraw(),
                (hints::Outcome::Cancel, _) => self.end(),
                (hints::Outcome::Run { index, .. }, Find::ScrollAreas) => self.start_scrolling(index),
                (_, Find::ScrollAreas) => {}
                (hints::Outcome::Run { index, action }, _) => self.act(index, action),
                (hints::Outcome::Drag { from, to }, _) => {
                    let (from, to) = (s.elements[from].rect.center(), s.elements[to].rect.center());
                    self.end();
                    action::drag(from, to);
                    self.log("Drag");
                }
                (hints::Outcome::Search, _) => {
                    let action = match mode.action() {
                        Action::Drag => Action::Click,
                        a => a,
                    };
                    let names = s.elements.iter().map(|e| e.name.clone());
                    let paths = s.menu.iter().map(|m| m.path.clone());
                    s.mode = Mode::Search(Search::new(names.chain(paths), action));
                    self.redraw();
                }
                (hints::Outcome::ReadText, _) => {
                    self.overlay.hide(); // or our own hints would be read
                    self.request(Find::Text);
                }
            },
            Mode::Search(search) => match search.key(press) {
                search::Outcome::Ignore => {}
                search::Outcome::Redraw => self.redraw(),
                search::Outcome::Cancel => self.end(),
                search::Outcome::Run { index, action } => self.act(index, action),
            },
            Mode::Scroll => {
                let result = match scroll::key(press, self.config.scroll_step) {
                    scroll::Outcome::Ignore => return,
                    scroll::Outcome::Cancel => return self.end(),
                    scroll::Outcome::Vertical(n) => action::scroll(n, false),
                    scroll::Outcome::Horizontal(n) => action::scroll(n, true),
                };
                if let Err(e) = result {
                    self.log(&format!("scroll: {e}"));
                }
            }
        }
    }

    /// Runs the picked item: an element on the screen, or an entry of a closed menu.
    fn act(&mut self, index: usize, action: Action) {
        let Some(s) = &self.session else { return };
        let point = s.elements.get(index).map(|e| e.rect.center());
        let command = s.menu.get(index.wrapping_sub(s.elements.len())).map(|m| m.command);
        let target = s.target;
        self.end();
        let result = match (point, command) {
            (Some(point), _) => action::click(action, point),
            (None, Some(command)) => menus::run(target, command),
            (None, None) => return,
        };
        // Never the item's name: it can be private.
        self.log(&format!("{action:?} menu={} {result:?}", point.is_none()));
    }

    fn redraw(&mut self) {
        let Some(s) = &self.session else { return };
        let (c, font) = (&self.config, self.config.font_size);
        let items = match &s.mode {
            Mode::Scanning(..) => return,
            Mode::Hints { mode, badges, .. } => {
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
                let open = mode.labels().iter().zip(badges).filter(|(l, _)| l.starts_with(mode.typed()));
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
                        text: match s.elements.get(m) {
                            Some(e) => e.name.clone(),
                            None => s.menu[m - s.elements.len()].path.clone(),
                        },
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
                items.extend(self.overlay.panel(s.target, rows, 460));
                items
            }
            Mode::Scroll => {
                let text = "Scroll:  J K  lines    D U  pages    G  top    Shift+G  end    Esc".to_string();
                let mut items = vec![Item::Outline { rect: s.elements[0].rect, color: c.click_color, thick: true }];
                items.extend(self.overlay.panel(s.target, vec![Row { text, selected: false, dim: false }], 460));
                items
            }
        };
        if let Err(e) = self.overlay.draw(s.target, font, items) {
            self.log(&format!("overlay failed: {e}"));
            self.end();
        }
    }

    /// Drops the hints when the user switches windows or a scan hangs.
    fn watch(&mut self) {
        let Some(s) = &self.session else { return };
        let moved_on = unsafe { GetForegroundWindow() } != s.target;
        let stuck = matches!(s.mode, Mode::Scanning(..)) && s.started.elapsed() > SCAN_TIMEOUT;
        if moved_on {
            self.log("window changed");
            self.end();
        } else if stuck {
            self.log("scan timed out");
            self.fail("This window is not responding");
        }
    }

    fn end(&mut self) {
        self.session = None;
        self.overlay.hide();
        self.keyboard.release();
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), WATCH_TIMER) };
    }

    /// Ends the session and tells the user why. Does not capture keys.
    fn fail(&mut self, text: &str) {
        let Some(target) = self.session.as_ref().map(|s| s.target) else { return };
        self.end();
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
