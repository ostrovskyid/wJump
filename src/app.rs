//! The resident process: hotkey -> scan in the background -> a mode -> an action.

use crate::arrange::Change;
use crate::clipboard::{self, Problem, MSG_PROBLEM};
use crate::copied::Limits;
use crate::copied_host;
use crate::commands::{Command, Group, COMMANDS};
use crate::config::{Config, DesktopKeys, Hotkey};
use crate::keyboard::{self, Keyboard};
use crate::habits::{Habits, Known};
use crate::letters::Letters;
use crate::model::{Action, BarPlace, Element, FileHow, MenuItem, PutHow, Find, Found, ListPlace, Place, Rect, Run, BUTTON};
use crate::picture::Picture;
use crate::now::Now;
use crate::now_host::{self, Watch};
use crate::overlay::{scale, Icon, Item, Overlay, Row, MSG_CLICKED, MSG_TURNED};
use crate::pointer::{self, Under};
use crate::desktop::MouseInput;
use crate::input::{Key, Mods, Press};
use crate::scanner::{is_browser, window_rect};
use crate::places::Places;
use crate::repeat::Done;
use crate::retype;
use crate::scenes::Scenes;
use crate::search::Search;
use crate::select::{Purpose, Select, Target};
use crate::sequence::{pick, Pick, Sequence, Step};
use crate::session::{Effect, Mode, Session, Slot};
use crate::dock::{self, Edge, Does, Go, Part, Shown};
use crate::controls::{self, Panel as Controls, What};
use crate::controls_host::{self, Host, MSG_CONTROLS};
use crate::dock_menu::{self, About, Menu};
use crate::find_files::{self, Finder, MSG_FILES};
use crate::load_host::{self, MSG_LOAD};
use crate::today::{Tasks, Today};
use crate::today_host::{self, MSG_TODAY};
use crate::signs_host::MSG_SIGNS;
use crate::dock_window::{self, Dock, MSG_DOCK_CLICKED, MSG_DOCK_DRAGGED, MSG_DOCK_NAMES, MSG_DOCK_TOUCHED};
use crate::switcher::{self, Switcher, Wanted};
use crate::taskbar::{self, Hidden};
use crate::virtual_desktop::{self, Desktops};
use crate::extension::{self, Extension, Input, Shows};
use crate::extension_host::{self, Event, MSG_EXTENSION};
use crate::icons::{Icons, Of, MSG_ICONS};
use crate::tabs::{Tabs, MSG_TABS};
use crate::usage::Usage;
use crate::tray::{self, Choice, Tray};
use crate::worker::{self, MenuClick, Reply, Request, MSG_SCANNED};
use crate::record::Recorded;
use crate::{action, adjust, alt_tab, apps, arrange, desktop, files, google, grid, help, hints, launcher, layer_hook, menus, mouse, record_hook, scroll, settings, tutor, win_tap, load, timer};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Sent by the settings window: read the config file again.
pub const MSG_RELOAD: u32 = WM_APP + 30;
/// Sent by the settings window while it records a hotkey: wparam 1 = let go of ours, 0 = take back.
pub const MSG_PAUSE: u32 = WM_APP + 31;
/// A window layout was put back: how many windows were missing, of how many.
/// From the tutor: the window layout of this letter was only for practice.
pub const MSG_FORGET: u32 = WM_APP + 35;
/// From the tutor: show a notification to practise with.
pub const MSG_NOTIFY: u32 = WM_APP + 37;
/// Something was dragged to another window; wparam 0 = that did not work.
const MSG_CARRIED: u32 = WM_APP + 38;
const MSG_PUT_BACK: u32 = WM_APP + 34;
/// Another window became active.
const MSG_ACTIVE: u32 = WM_APP + 32;

const HOTKEY_HINTS: i32 = 1;
const HOTKEY_SCROLL: i32 = 2;
const HOTKEY_LEADER: i32 = 3;
const HOTKEY_SWITCH: i32 = 4;
const HOTKEY_LAUNCH: i32 = 5;
/// And the number of a desktop, 1 to 9.
const HOTKEY_DESKTOP: i32 = 10;
/// Bits of a key message, see `keyboard::MSG_KEY`.
const CTRL: isize = 1;
const SHIFT: isize = 2;
const REPEAT: isize = 4;
const SCAN_TIMEOUT: Duration = Duration::from_secs(5);
const WATCH_TIMER: usize = 1;
const WATCH_MS: u32 = 100;
const MESSAGE_TIMER: usize = 2;
const MESSAGE_MS: u32 = 1500;
/// The timer of the user is done.
const RING_TIMER: usize = 23;
/// Something to do has a time.
const TASK_TIMER: usize = 24;
/// The PC can sleep in between, which stops timers.
const TASK_MS: u128 = 5 * 60_000;
const RING_MS: u32 = 15_000;
/// How long clicks and the wheel that we send may take to get to the window behind us.
const ASIDE: Duration = Duration::from_millis(80);
const PAUSE_TIMER: usize = 3;
const PAUSE_CHECK_MS: u32 = 500;
const AGAIN_TIMER: usize = 4;
/// Hints are never further from their item than this.
const NEAR: i32 = 100;
/// Time for a window to react to a click before its hints are shown again.
const AGAIN_MS: u32 = 200;

/// Letters are written to the file a moment after the hints are gone, not while a click is waiting.
const SAVE_TIMER: usize = 5;
const SAVE_MS: u32 = 300;
const PLAY_TIMER: usize = 6;
const RETURN_TIMER: usize = 7;
const RETURN_MS: u32 = 100;
const COME_BACK_TIMER: usize = 8;
/// Time for a window to take a click before the user goes back to the one before.
const COME_BACK_MS: u32 = 200;
/// Nobody records for so long, so it was forgotten.
const RECORD_TIMER: usize = 9;
/// How long a hidden taskbar stays after a click on one of its icons.
const LENT_TIMER: usize = 10;
const LENT_MS: u32 = 250;
const LENT: Duration = Duration::from_millis(1000);
const RECORD_MS: u32 = 5 * 60 * 1000;
/// How long to wait for a notification to close after its button was clicked.
const RETURN_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a window may take to come to the front.
const ARRIVE_TIMEOUT: Duration = Duration::from_secs(2);
/// Between the steps of a sequence, so apps can keep up.
const STEP_MS: u32 = 40;
/// How long a sequence looks for an item, and the pause before each look.
const FIND_TIMEOUT: Duration = Duration::from_secs(3);
const FIND_MS: u32 = 100;

/// How long a sequence waits for Shift and Ctrl to be let go of, and the pause before each look.
const LET_GO_TIMEOUT: Duration = Duration::from_millis(500);
const LET_GO_MS: u32 = 10;

const GONE: &str = "The notification has gone. Win+N opens the last ones";

/// One of the user's own sequences, while it runs.
struct Playing {
    /// Set until the first step: the key that started it may still be held with Shift.
    waiting: Option<Instant>,
    /// What is left to do.
    steps: VecDeque<Step>,
    /// The scan for the next item to click, and its window.
    scan: u32,
    target: HWND,
    /// Since when the item is being looked for.
    looking: Option<Instant>,
}

/// What belongs to a session on the Windows side.
struct Running {
    session: Session,
    target: HWND,
    started: Instant,
    badges: Vec<hints::Spot>,
    /// The screen without our hints, if they are placed by it.
    picture: Option<JoinHandle<Option<Picture>>>,
    /// What was on the screen before the menu opened that these hints are for.
    behind: Vec<Element>,
    /// The panel of Windows that was opened for these hints.
    panel: Option<Panel>,
    /// The window that something is dragged from. The target is the one it goes to.
    source: Option<HWND>,
    /// Since when that one is on its way to the front, and what is dragged.
    arriving: Option<(Instant, (i32, i32))>,
}

/// These take the focus when they open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Icons,
    History,
}

impl Panel {
    fn is_open(self) -> bool {
        match self {
            Panel::Icons => desktop::hidden_icons().is_some(),
            Panel::History => desktop::history().is_some(),
        }
    }
}

impl Running {
    fn new(session: Session, target: HWND, started: Instant, behind: Vec<Element>) -> Self {
        Self { session, target, started, badges: vec![], picture: None, behind, panel: None, source: None, arriving: None }
    }
}

/// Waiting for a menu after a click. Nothing is shown and no keys are taken meanwhile.
struct Opening {
    scan: u32,
    /// None if it can be any window.
    target: Option<HWND>,
    window: Rect,
    started: Instant,
    before: Vec<Element>,
}

struct App {
    config_path: PathBuf,
    /// As in the file.
    base: Config,
    /// With the rules of the app that is being used.
    config: Config,
    overlay: Overlay,
    /// If the user wants one.
    dock: Option<Dock>,
    keyboard: Keyboard,
    tray: Tray,
    requests: Sender<Request>,
    replies: Receiver<Reply>,
    tabs: Tabs,
    icons: Icons,
    running: Option<Running>,
    opening: Option<Opening>,
    playing: Option<Playing>,
    /// The user records a sequence.
    recording: Option<record_hook::Running>,
    /// Only while the dock has a place for the status.
    watch: Option<Watch>,
    /// It ended, and its steps are on their way.
    recorded: Option<Receiver<Recorded>>,
    /// Which hint letters items had before.
    hint_letters: Letters,
    /// How often commands were used.
    usage: Usage,
    /// The pinned apps have another order than in the file.
    sorted: bool,
    taskbar: Option<Hidden>,
    /// When one of its icons was clicked while it is hidden otherwise.
    /// The timer made its sound, but its text has to wait.
    rang: bool,
    lent: Cell<Option<Instant>>,
    /// How many desktops have a shortcut.
    desktop_hotkeys: Cell<usize>,
    /// What was started in the launcher.
    habits: Rc<Habits>,
    /// The one whose list was opened last.
    extension: Option<Arc<Extension>>,
    /// While the control panel is showing.
    controls: Option<Host>,
    /// While the launcher is open and files are wanted.
    finder: Option<Finder>,
    /// While what is copied is kept.
    copied: Option<copied_host::Host>,
    /// While the panel for the day is showing.
    today: Option<today_host::Host>,
    /// What was clicked to open the panel that is showing, which then opens next to it.
    clicked: Option<Rect>,
    /// The panel that a click next to it closed, and when.
    closed: Option<(Command, Instant)>,
    tasks: Tasks,
    /// Until when things to do were looked at: the day, and the minute.
    reminded: (i32, u16),
    /// While that list is showing.
    load: Option<load_host::Host>,
    /// The settings window is recording a hotkey, so ours are off.
    paused: bool,
    /// The active app is one where wJump is off, so our hotkeys are off too.
    off: bool,
    active_hook: Option<HWINEVENTHOOK>,
    /// Where the user was before.
    places: Places,
    /// Saved window layouts.
    scenes: Scenes,
    layer: Option<layer_hook::Running>,
    alt_tab: Option<alt_tab::Running>,
    win_tap: Option<win_tap::Running>,
    /// Mouse mode keeps the button down.
    holding: bool,
    /// Windows marked with a letter. Forgotten when wJump quits.
    marks: HashMap<char, isize>,
    /// The letter of each window in the switcher.
    letters: HashMap<isize, char>,
    /// The last action and its window, for repeating it. In memory only: it has the name of an item.
    last: Option<(isize, Done)>,
    /// The window to go back to after a click in a notification, and since when.
    leaving: Option<(HWND, Instant)>,
    /// Where the mouse was before a click that the user comes back from, and where it clicked.
    coming_back: Option<((i32, i32), (i32, i32))>,
    /// What the keys type in each keyboard layout.
    layouts: retype::Installed,
    /// Windows tells us when the wheel is turned.
    watching_mouse: bool,
    /// Where the mouse was when the hints came, or where our keys put it.
    left_at: (i32, i32),
    /// `Session::leaves_mouse` of what was drawn last.
    leaves_mouse: bool,
    /// Since when the mouse goes through what is showing, for a click of ours.
    aside: Option<Instant>,
    next_scan: u32,
    log: Option<File>,
}

/// Lines get their hint beside them. Words get it above, so that the open line can be read.
fn place_words(overlay: &Overlay, target: HWND, select: &Select, usual: Place) -> Vec<hints::Spot> {
    let (words, lines): (Vec<_>, Vec<_>) = select.hints().iter().partition(|h| matches!(h.target, Target::Word(_)));
    let split = |hints: &[&crate::select::Hint]| -> (Vec<Rect>, Vec<String>) {
        hints.iter().map(|h| (select.rect(h.target), h.label.clone())).unzip()
    };
    let is_empty = |r: &Rect| select.is_free(r);
    let place = if select.open_line().is_some() || usual == Place::Beside { Place::Above } else { usual };
    let (mut rects, labels) = split(&words);
    if let Some(line) = select.open_line() {
        // At one height, also above words without tall letters.
        rects.iter_mut().for_each(|r| (r.top, r.bottom) = (line.top, line.bottom));
    }
    let mut badges = overlay.place(target, &rects, &labels, place, &is_empty);
    // Those of the lines next to the open one must not be on its words' hints.
    let (rects, labels) = split(&lines);
    let taken = badges.clone();
    let is_free = |r: &Rect| is_empty(r) && taken.iter().all(|b| b.rect.intersect(r).is_none());
    badges.extend(overlay.place(target, &rects, &labels, Place::Beside, &is_free));
    badges
}

pub fn run(config_path: PathBuf, log: Option<&str>) -> Result<()> {
    let log = log.map(|p| File::create(p).expect("cannot create the log file"));
    let (requests, replies) = worker::start(unsafe { GetCurrentThreadId() });
    let overlay = Overlay::new()?;
    let tray = Tray::new(overlay.hwnd)?;
    let mut app = App {
        hint_letters: files::load_letters(&config_path),
        sorted: false,
        taskbar: None,
        rang: false,
        lent: Cell::new(None),
        desktop_hotkeys: Cell::new(0),
        scenes: files::load_scenes(&config_path),
        usage: files::load_usage(&config_path),
        habits: Rc::new(files::load_habits(&config_path)),
        extension: None,
        controls: None,
        load: None,
        finder: None,
        copied: None,
        today: None,
        clicked: None,
        closed: None,
        tasks: files::load_tasks(&config_path),
        reminded: { let now = today_host::clock(); (now.day, now.minute) },
        config_path,
        base: Config::default(),
        config: Config::default(),
        overlay,
        dock: None,
        keyboard: Keyboard::default(),
        tray,
        requests,
        replies,
        tabs: Tabs::start(unsafe { GetCurrentThreadId() }),
        icons: Icons::start(unsafe { GetCurrentThreadId() }),
        running: None,
        opening: None,
        playing: None,
        recording: None,
        watch: None,
        recorded: None,
        paused: false,
        off: false,
        active_hook: None,
        places: Places::start(),
        layer: None,
        alt_tab: None,
        win_tap: None,
        holding: false,
        marks: HashMap::new(),
        letters: HashMap::new(),
        last: None,
        leaving: None,
        coming_back: None,
        layouts: retype::Installed::default(),
        watching_mouse: false,
        left_at: (0, 0),
        leaves_mouse: false,
        aside: None,
        next_scan: 0,
        log,
    };
    app.reload();
    app.layouts.get(); // so the first search does not wait for it
    app.read_icons();
    apps::prepare();
    app.remind();
    app.log("ready");
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            app.handle(&msg);
            DispatchMessageW(&msg);
        }
    }
    app.end();
    controls_host::focus(false).into_iter().for_each(|t| _ = t.join());
    app.copied = None;
    app.save_letters();
    Ok(())
}

fn look_at_clock(panel: &mut Today) {
    panel.now = today_host::clock();
    panel.clock = crate::dock_window::time();
    panel.timer = now_host::timer_left().filter(|t| !t.0.is_zero()).map(|t| timer::left(t.0));
}

fn seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether an extension gets what was typed for it.
fn takes_input(e: &Extension) -> bool {
    e.input != Input::Nothing
}

/// Under which name the launcher remembers something. None if it does not.
fn habit_name(run: Run) -> Option<String> {
    match run {
        Run::App { index, .. } => apps::get(index).map(|a| format!("app:{}", a.id)),
        Run::Page(index) => launcher::PAGES.get(index).map(|p| format!("page:{}", p.1)),
        Run::Command(command) => COMMANDS.iter().find(|i| i.command == command).map(|i| format!("do:{}", i.setting)),
        Run::Extension(index) => extension_host::get(index).map(|e| format!("extension:{}", e.id)),
        Run::Menu(_) | Run::Window(_) | Run::Tab { .. } | Run::Sequence(_) | Run::Power(_) | Run::Line(_) | Run::Timer | Run::Sum | Run::Link(_) | Run::File(_) | Run::Copied(_) | Run::Snippet(_) => None,
    }
}

/// On a thread of its own: while a box is open, its thread drops the messages meant for us, such as
/// the one that tells about new settings.
fn alert(text: &str) {
    let text = HSTRING::from(text);
    std::thread::spawn(move || unsafe {
        MessageBoxW(None, &text, w!("wJump"), MB_ICONWARNING | MB_SETFOREGROUND);
    });
}

impl App {
    fn handle(&mut self, msg: &MSG) {
        match msg.message {
            WM_HOTKEY if msg.wParam.0 as i32 == HOTKEY_SCROLL => self.start(Find::ScrollAreas, Command::Scroll),
            WM_HOTKEY if msg.wParam.0 as i32 == HOTKEY_LEADER => self.start_leader(),
            WM_HOTKEY if msg.wParam.0 as i32 == HOTKEY_SWITCH => match self.base.switch_hotkey {
                Some(key) if key.alt => self.hold_alt(false),
                _ => self.start_switcher(),
            },
            WM_HOTKEY if msg.wParam.0 as i32 == HOTKEY_LAUNCH => {
                if self.base.launch_hotkey.is_some_and(|k| k.alt) {
                    // Alt going up without another key in between would open a menu of the app.
                    self.report("key", action::touch_keyboard());
                }
                self.start(Find::Launcher, Command::Launcher);
            }
            WM_HOTKEY if msg.wParam.0 as i32 > HOTKEY_DESKTOP => {
                // As for the launcher: no menu of the app when Alt goes up.
                self.report("key", action::touch_keyboard());
                self.end();
                self.open_dock_item(Go::Desktop((msg.wParam.0 as i32 - HOTKEY_DESKTOP - 1) as usize));
            }
            WM_HOTKEY => self.start(Find::Clickable, Command::Hints),
            WM_TIMER if msg.wParam.0 == LENT_TIMER => {
                self.look_at_taskbar();
                if !self.taskbar.as_ref().is_some_and(Hidden::is_lent) {
                    let _ = unsafe { KillTimer(Some(self.overlay.hwnd), LENT_TIMER) };
                }
            }
            WM_TIMER if msg.wParam.0 == AGAIN_TIMER => self.again(),
            WM_TIMER if msg.wParam.0 == SAVE_TIMER => self.save_letters(),
            WM_TIMER if msg.wParam.0 == PLAY_TIMER => self.next_step(),
            WM_TIMER if msg.wParam.0 == RETURN_TIMER => self.go_back(),
            WM_TIMER if msg.wParam.0 == COME_BACK_TIMER => self.come_back(),
            MSG_PROBLEM => {
                self.log(if msg.wParam.0 == Problem::NowhereToGo as usize { "nowhere to go" } else { "selected text: nothing done" });
                // It comes up to a second later, and must not replace hints that are showing by then.
                let why = Problem::text(msg.wParam.0).filter(|_| self.running.is_none());
                if let Some(why) = why {
                    self.message(desktop::active(), why);
                }
            }
            MSG_ACTIVE => self.active_changed(),
            taskbar::MSG_BAR => self.look_at_taskbar(),
            MSG_PUT_BACK => {
                let (missing, count) = (msg.wParam.0, msg.lParam.0);
                self.log(&format!("layout of {count} windows, {missing} missing"));
                if missing > 0 && self.running.is_none() {
                    self.message(desktop::active(), &format!("{missing} of {count} windows can't be put back"));
                }
            }
            MSG_SCANNED => self.scanned(),
            MSG_TABS => self.tabs_found(),
            MSG_LOAD => self.load_found(),
            MSG_FILES => self.files_found(),
            WM_CLIPBOARDUPDATE => self.copied.iter().for_each(copied_host::Host::look),
            MSG_CONTROLS => self.controls_found(),
            MSG_TODAY => self.today_found(),
            MSG_ICONS => self.icons_found(),
            MSG_EXTENSION => self.extension_told(),
            // While keys are captured, our own hotkeys arrive here. Pressed again, they close the hints.
            keyboard::MSG_KEY if self.switch_again(msg) => {}
            keyboard::MSG_KEY if self.is_hotkey(msg) && !self.is_grid_click(msg) => self.end(),
            keyboard::MSG_KEY => {
                if let Some(r) = &mut self.running {
                    let press = keyboard::decode(msg.wParam, msg.lParam, r.target);
                    if let Some(effect) = r.session.key(press, self.config.scroll_step) {
                        self.apply(effect);
                    }
                }
            }
            keyboard::MSG_CANCEL => self.end(),
            keyboard::MSG_PEEKED => {
                if let Some(effect) = self.running.as_mut().and_then(|r| r.session.stop_peeking()) {
                    self.apply(effect);
                }
            }
            // Alt+Tab goes to the chosen window once Alt is up. Something else may be showing by then.
            keyboard::MSG_ALT_UP => {
                if let Some(effect) = self.running.as_mut().and_then(|r| r.session.switch_now()) {
                    self.apply(effect);
                }
            }
            win_tap::MSG_WIN_TAP => self.start(Find::Launcher, Command::Launcher),
            alt_tab::MSG_ALT_TAB => self.hold_alt(msg.wParam.0 == 1),
            MSG_NOTIFY => self.tray.notify("wJump", "Your practice code is 482913"),
            MSG_CARRIED => {
                self.log(&format!("carried {}", msg.wParam.0));
                if msg.wParam.0 == 0 && self.running.is_none() {
                    self.message(desktop::active(), "That could not be dragged there");
                }
            }
            record_hook::MSG_RECORDED => self.show_recorded(),
            record_hook::MSG_FULL => self.stop_recording(),
            WM_TIMER if msg.wParam.0 == RECORD_TIMER => self.stop_recording(),
            keyboard::MSG_UNHOOK => self.keyboard.unhook_if_idle(),
            WM_TIMER if msg.wParam.0 == RING_TIMER => self.ring(),
            WM_TIMER if msg.wParam.0 == TASK_TIMER => self.remind(),
            WM_TIMER if msg.wParam.0 == MESSAGE_TIMER => self.hide_message(),
            WM_TIMER if msg.wParam.0 == WATCH_TIMER => self.watch(),
            WM_INPUT => match desktop::mouse_input(msg.lParam) {
                Some(MouseInput::Moved) => self.mouse_moved(),
                // On our own lists it means something else.
                _ if self.overlay.is_at(desktop::mouse()) => {}
                Some(MouseInput::Wheel) => self.scrolled(),
                Some(MouseInput::Pressed) => self.clicked_elsewhere(),
                None => {}
            },
            MSG_CLICKED => self.clicked(),
            MSG_DOCK_NAMES => self.look_at_dock(true),
            MSG_SIGNS => self.look_at_dock(false),
            MSG_DOCK_TOUCHED => {
                let start = Instant::now();
                if self.dock.as_mut().is_some_and(Dock::peek) {
                    self.log(&format!("dock came in {:.1} ms", start.elapsed().as_secs_f64() * 1000.0));
                    self.look_at_dock(true);
                }
            }
            WM_TIMER if msg.wParam.0 == dock_window::LEFT_TIMER => self.dock.iter_mut().for_each(|d| d.left(&self.icons)),
            WM_TIMER if msg.wParam.0 == dock_window::SOON_TIMER => self.look_at_dock(true),
            WM_TIMER if msg.wParam.0 == dock_window::TICK_TIMER => self.look_at_dock(false),
            MSG_DOCK_DRAGGED => {
                let apps = self.dock.as_mut().and_then(|d| d.drag(&self.icons));
                self.pins_sorted(apps);
            }
            MSG_DOCK_CLICKED => {
                if let Some(go) = self.dock.as_ref().and_then(Dock::take_click) {
                    // The same click can have closed it already, when the button went down.
                    let before = self.closed.take().filter(|c| c.1.elapsed() < Duration::from_secs(1)).map(|c| c.0);
                    let showing = self.panel_showing().or(before);
                    let showing = showing.is_some() && showing == crate::dock::panel_of(go);
                    self.end();
                    if msg.wParam.0 == 1 && crate::dock::has_windows_own(go) {
                        let key = if matches!(go, Go::Clock | Go::Date) { VK_N } else { VK_A };
                        self.report("panel of Windows", action::with_win(key));
                    } else if msg.wParam.0 == 1 {
                        self.after_leader(|_| Effect::DockMenu(go));
                    } else if showing {
                        // A second click only closes it.
                    } else {
                        self.clicked = self.dock.as_ref().and_then(|d| d.place_of(go));
                        self.open_dock_item(go);
                        if self.running.is_none() {
                            self.clicked = None;
                        }
                    }
                }
            }
            MSG_TURNED => self.turned(msg.wParam.0 == 1, msg.lParam.0 == 1),
            tray::MSG_TRAY => self.tray_event(msg.lParam.0 as u32),
            tray::MSG_TRAY_LOST => {
                self.tray.add();
                self.taskbar.iter().for_each(|t| t.start());
            }
            MSG_FORGET => {
                if let Some(letter) = char::from_u32(msg.wParam.0 as u32) {
                    self.scenes.remove(letter);
                    let saved = files::save_scenes(&self.config_path, &self.scenes);
                    self.log(&format!("practice layout removed {saved:?}"));
                }
            }
            MSG_RELOAD => self.reload(),
            MSG_PAUSE if msg.wParam.0 == 1 => self.pause(),
            MSG_PAUSE => self.resume(),
            WM_TIMER if msg.wParam.0 == PAUSE_TIMER && !settings::is_open(&self.config_path) && !tutor::is_open(&self.config_path) => self.resume(),
            _ => {}
        }
    }

    // --- settings -----------------------------------------------------------------------------

    fn reload(&mut self) {
        self.end();
        // What the user just saved counts.
        self.sorted = false;
        let read = files::read(&self.config_path);
        let problems = match &read {
            Ok((config, problems)) => {
                self.base = config.clone();
                problems.clone()
            }
            Err(e) => {
                alert(&format!("The settings could not be read, so nothing was changed.\n\n{}: {e}", self.config_path.display()));
                vec![]
            }
        };
        self.config = self.base.clone();
        self.overlay.set_look(&self.config);
        self.watch_active();
        self.set_up_taskbar();
        self.set_up_dock();
        self.load_extensions();
        self.set_up_copied(read.is_ok());
        self.log("settings loaded");
        // Not knowing the settings is no reason to stop starting with Windows.
        if read.is_ok() {
            if let Err(e) = files::apply_start_with_windows(&self.config_path, &self.config) {
                self.log(&format!("start with Windows: {e}"));
            }
        }
        self.layer = None; // its keys may be different now
        self.take_hotkeys();
        if !problems.is_empty() {
            alert(&format!("Please check your settings:\n\n{}", problems.join("\n")));
        }
    }

    fn set_up_copied(&mut self, sure: bool) {
        let c = &self.base;
        let limits = Limits { most: c.clipboard_most as usize, days: c.clipboard_days as u64 };
        if !c.clipboard_history {
            // Turned off, nothing stays. Not if the settings could only not be read.
            if let Some(host) = self.copied.take_if(|_| sure) {
                host.end_and_forget(&self.config_path);
            }
            self.copied = None;
        } else if self.copied.as_ref().is_none_or(|h| h.limits != limits || h.not_in != c.clipboard_not_in) {
            self.copied = None; // it writes its file before the next one reads that
            match copied_host::Host::new(self.overlay.hwnd, &self.config_path, limits, self.base.clipboard_not_in.clone()) {
                Ok(host) => self.copied = Some(host),
                Err(e) => self.log(&format!("clipboard history: {e}")),
            }
        }
    }

    /// The list of what was copied before, and the snippets.
    fn open_copied(&mut self, query: &str) {
        let entries = self.copied.as_ref().map(copied_host::Host::entries);
        if entries.is_none() && self.config.snippets.is_empty() {
            return self.message(desktop::active(), "The clipboard history is off. You can turn it on in the settings, under Behavior");
        }
        let copied: Vec<_> = entries.into_iter().flatten().map(|e| MenuItem { path: e.title(), run: Run::Copied(e.id) }).collect();
        let layouts = self.layouts.get();
        let begun = self.begin(|window, c| {
            let snippets = c.snippets.iter().enumerate().map(|(i, s)| MenuItem { path: s.name.clone(), run: Run::Snippet(i) });
            Session::copied(window, copied.iter().cloned().chain(snippets).collect(), query, layouts.clone())
        });
        if begun {
            self.redraw();
        }
    }

    fn set_up_taskbar(&mut self) {
        if !self.base.hide_taskbar {
            self.taskbar = None;
            taskbar::repair(&self.config_path);
        } else if self.taskbar.is_none() {
            match Hidden::new(&self.config_path) {
                Ok(hidden) => self.taskbar = Some(hidden),
                Err(e) => self.log(&format!("taskbar: {e}")),
            }
        }
    }

    /// Before a click on an icon next to the clock: the taskbar must not go before that arrives.
    fn end_for_click(&self) {
        if self.taskbar.is_some() && self.running.as_ref().is_some_and(|r| r.session.find() == Find::HiddenIcons) {
            self.lent.set(Some(Instant::now()));
        }
    }

    /// Hides it again if Windows showed it, but not while the user is at its hidden icons.
    fn look_at_taskbar(&self) {
        if self.lent.get().is_some_and(|since| since.elapsed() < LENT) {
            return;
        }
        self.lent.set(None);
        // Also while they are still being read.
        let at_icons = self.running.as_ref().is_some_and(|r| matches!(r.panel, Some(Panel::Icons)));
        // That list can stay open when nobody needs it any more, so being open is not enough to wait for it.
        let over = |list| {
            let focus = taskbar::has_focus(list);
            if !taskbar::is_unseen() {
                return !focus;
            }
            // The menu of an icon belongs to a window that is none of an app.
            self.running.is_none() && self.opening.is_none() && (focus || desktop::is_app_window(desktop::active()))
        };
        if self.taskbar.is_some() && !at_icons && desktop::hidden_icons().is_none_or(over) {
            self.taskbar.iter().for_each(Hidden::look);
        }
    }

    /// Asks for files with what is typed in the launcher now. The answer comes later.
    fn look_for_files(&mut self) {
        let Some(Mode::Search(search)) = self.running.as_ref().filter(|r| r.session.find() == Find::Launcher).map(|r| &r.session.mode) else { return };
        if !self.config.find_files || self.finder.is_none() && search.query().is_empty() {
            return;
        }
        let ui_thread = unsafe { GetCurrentThreadId() };
        self.finder.get_or_insert_with(|| Finder::new(ui_thread)).look_for(search.readings());
    }

    fn files_found(&mut self) {
        let Some(files) = self.finder.as_ref().and_then(Finder::found) else { return };
        let Some(r) = &mut self.running else { return };
        let Mode::Search(search) = &r.session.mode else { return };
        // Those are found by that word, not by their names.
        let before = if find_files::wants_downloads(&search.readings()) { "downloads " } else { "" };
        let count = files.len();
        let files = files.into_iter().map(|f| {
            let name = f.file_name().unwrap_or(f.as_os_str()).to_string_lossy();
            (format!("{before}{name}"), find_files::shown(&f), f.to_string_lossy().into_owned())
        });
        if let Some(effect) = r.session.set_files(files.collect()) {
            self.apply(effect);
        }
        self.log(&format!("files={count}"));
    }

    fn load_found(&mut self) {
        let Some((lines, apps)) = self.load.as_ref().and_then(load_host::Host::found) else { return };
        let Some(Mode::Load(panel)) = self.running.as_mut().map(|r| &mut r.session.mode) else { return };
        if panel.update(lines, apps) {
            self.redraw();
        }
    }

    /// Starts the timer, or stops the one that runs if no time was typed.
    fn set_timer(&mut self, target: HWND, text: &str) {
        let hwnd = Some(self.overlay.hwnd);
        match timer::parse(text) {
            Some((time, label)) => {
                controls_host::focus(label == "focus");
                now_host::set_timer(Some((Instant::now() + time, label)));
                unsafe { SetTimer(hwnd, RING_TIMER, time.as_millis() as u32, None) };
                self.log("timer");
                self.message(target, &format!("Timer: {}", timer::left(time)));
            }
            None if text.trim().is_empty() && now_host::set_timer(None) => {
                let _ = unsafe { KillTimer(hwnd, RING_TIMER) };
                controls_host::focus(false);
                self.log("timer stopped");
                self.message(target, "The timer is stopped");
            }
            None => self.message(target, timer::HELP),
        }
        self.look_at_dock(true);
    }

    fn ring(&mut self) {
        let hwnd = Some(self.overlay.hwnd);
        let Some((left, label)) = now_host::timer_left() else {
            let _ = unsafe { KillTimer(hwnd, RING_TIMER) };
            return;
        };
        // It can come a little early.
        if !left.is_zero() {
            unsafe { SetTimer(hwnd, RING_TIMER, left.as_millis() as u32 + 1, None) };
            return;
        }
        if !std::mem::replace(&mut self.rang, true) {
            let _ = unsafe { windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK) };
            self.log("time is up");
            controls_host::focus(false);
        }
        // The text waits until hints are done, as it would take their place.
        if self.running.is_some() {
            unsafe { SetTimer(hwnd, RING_TIMER, 500, None) };
            return;
        }
        let _ = unsafe { KillTimer(hwnd, RING_TIMER) };
        self.rang = false;
        self.message(desktop::active(), &if label.is_empty() { "Time is up".into() } else { format!("Time is up:  {label}") });
        unsafe { SetTimer(hwnd, MESSAGE_TIMER, RING_MS, None) };
        self.look_at_dock(true);
    }

    /// Shows what is to do once its time has come.
    fn remind(&mut self) {
        let hwnd = Some(self.overlay.hwnd);
        let now = today_host::clock();
        let after = (self.reminded.0 == now.day).then_some(self.reminded.1);
        let due = self.tasks.due(now.day, after, now.minute);
        // The text waits until hints are done, as with the timer.
        if !due.is_empty() && self.running.is_some() {
            unsafe { SetTimer(hwnd, TASK_TIMER, 500, None) };
            return;
        }
        self.reminded = (now.day, now.minute);
        if !due.is_empty() {
            let _ = unsafe { windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK) };
            self.log("reminded");
            self.message(desktop::active(), &due.join("    "));
            unsafe { SetTimer(hwnd, MESSAGE_TIMER, RING_MS, None) };
        }
        self.wait_for_task(now);
    }

    /// Without anything that has a time, no timer runs.
    fn wait_for_task(&mut self, now: crate::today::Clock) {
        let hwnd = Some(self.overlay.hwnd);
        match self.tasks.next(now) {
            Some(left) => unsafe { _ = SetTimer(hwnd, TASK_TIMER, (left.as_millis() + 50).min(TASK_MS) as u32, None) },
            None => unsafe { _ = KillTimer(hwnd, TASK_TIMER) },
        }
    }

    fn open_today(&mut self, target: HWND) {
        let now = today_host::clock();
        // The user can have changed the file.
        self.tasks = files::load_tasks(&self.config_path);
        self.tasks.tidy(now.day);
        let copied = self.copied.as_ref().map(|c| c.entries().iter().take(3).map(|e| (e.id, e.title(), c.age(e.id))).collect());
        let mut panel = Today { copied, tasks: self.tasks.clone(), week_starts: today_host::week_starts(), ..Default::default() };
        look_at_clock(&mut panel);
        let host = today_host::Host::new(unsafe { GetCurrentThreadId() }, self.overlay.cover_size(target));
        if let Some(r) = &mut self.running {
            r.session.mode = Mode::Today(Box::new(panel));
            self.today = Some(host);
        }
        self.log("today");
        self.redraw();
    }

    fn today_found(&mut self) {
        let Some(music) = self.today.as_ref().and_then(today_host::Host::found) else { return };
        let Some(Mode::Today(panel)) = self.running.as_mut().map(|r| &mut r.session.mode) else { return };
        panel.music = music;
        look_at_clock(panel);
        self.redraw();
    }

    fn controls_found(&mut self) {
        let found = self.controls.as_ref().map(Host::found).unwrap_or_default();
        let Some(Mode::Controls(panel)) = self.running.as_mut().map(|r| &mut r.session.mode) else { return };
        if !found.is_empty() {
            let count = found.len();
            panel.add(found);
            let early = panel.take_early();
            self.log(&format!("{count} controls"));
            self.redraw();
            for press in early {
                if let Some(effect) = self.running.as_mut().and_then(|r| r.session.key(press, self.config.scroll_step)) {
                    self.apply(effect);
                }
            }
        }
    }

    fn load_extensions(&self) {
        let c = &self.base;
        let on_dock = c.dock != Shown::Never && [&c.dock_left, &c.dock_middle, &c.dock_right].iter().any(|p| p.contains(&Part::Extensions));
        extension_host::load(&self.config_path, on_dock, unsafe { GetCurrentThreadId() });
    }

    fn set_up_dock(&mut self) {
        let c = &self.base;
        let has_status = c.dock != Shown::Never && [&c.dock_left, &c.dock_middle, &c.dock_right].iter().any(|p| p.contains(&Part::Status));
        if !has_status {
            self.watch = None;
        } else if self.watch.is_none() {
            self.watch = Watch::new().ok();
        }
        match &mut self.dock {
            _ if self.base.dock == Shown::Never => self.dock = None,
            Some(dock) => dock.set_look(&self.base),
            None => match Dock::new(&self.base) {
                Ok(dock) => self.dock = Some(dock),
                Err(e) => self.log(&format!("dock: {e}")),
            },
        }
        self.look_at_dock(true);
    }

    /// `all` if something surely changed.
    fn look_at_dock(&mut self, all: bool) {
        let Some(dock) = &mut self.dock else { return };
        if all { dock.refresh(&self.icons) } else { dock.tick(&self.icons) }
        // A window can close while the user walks along it.
        if let Some(r) = &mut self.running {
            r.session.dock = dock.choices();
        }
    }

    /// Keeps the new order of the pinned apps, if there is one.
    fn pins_sorted(&mut self, apps: Option<Vec<String>>) {
        if let Some(r) = &mut self.running {
            r.session.dock = self.dock.as_ref().map(Dock::choices).unwrap_or_default();
        }
        if let Some(apps) = apps {
            self.config.dock_apps.clone_from(&apps);
            self.base.dock_apps = apps;
            // A moment later, as it mostly goes on.
            self.sorted = true;
            unsafe { SetTimer(Some(self.overlay.hwnd), SAVE_TIMER, SAVE_MS, None) };
        }
    }

    /// For ours the taskbar isn't needed.
    fn is_own_icon(&self, number: usize) -> bool {
        self.base.dock_tray.get(number).is_some_and(|name| name.trim().eq_ignore_ascii_case("wJump"))
    }

    fn open_dock_item(&mut self, go: Go) {
        match go {
            Go::Window(window) => {
                let result = desktop::focus(HWND(window as _));
                self.log(&format!("dock window {result:?}"));
            }
            Go::More => self.start_switcher(),
            Go::Load => self.after_leader(|s| s.command(Command::Load)),
            Go::AllIcons => self.after_leader(|s| s.command(Command::HiddenIcons)),
            Go::Tray(number) if self.is_own_icon(number) => self.tray_event(WM_LBUTTONUP),
            Go::Tray(number) => {
                if let Some(name) = self.base.dock_tray.get(number).cloned() {
                    self.after_leader(|s| s.click_icon(name, Action::Click));
                }
            }
            Go::Extension(index) => {
                if !extension_host::go_on(index) {
                    self.extension(index, String::new());
                }
            }
            Go::App(pin) => match self.base.dock_apps.get(pin).and_then(|name| apps::find(name)) {
                Some(app) => {
                    apps::start(app, crate::model::How::Usual);
                    self.log("start an app");
                }
                None => self.message(desktop::active(), "This app was not found"),
            },
            Go::Button(number) => {
                let Some(does) = self.base.dock_buttons.get(number).map(|b| b.does) else { return };
                match does {
                    Does::Sequence(key) => {
                        if let Some(index) = self.config.sequences.iter().position(|s| s.key == key) {
                            self.play(index);
                        }
                    }
                    Does::Layout(letter) => self.after_leader(|_| Effect::PutScene(letter)),
                    Does::Command(command) => self.after_leader(|s| s.command(command)),
                }
            }
            Go::Desktop(number) => self.desktop_done(desktop::active(), virtual_desktop::go(virtual_desktop::To::Number(number))),
            Go::Now => self.act_on_now(desktop::active()),
            Go::Language => self.report("language", action::with_win(VK_SPACE)),
            Go::Network | Go::Volume | Go::Battery => self.after_leader(|s| s.command(Command::Controls)),
            Go::Clock => self.after_leader(|s| s.command(Command::Today)),
            Go::Date => self.report("calendar", action::with_win(VK_N)),
        }
    }

    /// What the status on the dock is for: stop, copy, turn off, go there or pause.
    fn act_on_now(&mut self, target: HWND) {
        let now = now_host::current();
        self.log(&format!("status {now:?}"));
        match now {
            Some(Now::Recording) => self.stop_recording(),
            Some(Now::TimeUp) => _ = now_host::set_timer(None),
            Some(Now::Timer) => self.set_timer(target, ""),
            Some(Now::Off) => self.message(target, "wJump is off in this app, as the settings say"),
            Some(Now::Code) => {
                let result = now_host::copy_code();
                self.message(target, if result.is_ok() { "Copied" } else { "The clipboard is in use" });
            }
            Some(Now::CapsLock) => self.report("capslock", action::toggle_capslock()),
            Some(Now::Microphone) => match now_host::listener() {
                Some(window) => self.report("listener", desktop::focus(window)),
                None => self.message(target, "The app that listens has no window here"),
            },
            Some(Now::Playing | Now::Paused) => now_host::play_or_pause(),
            None if self.watch.is_none() => self.message(target, "The dock has no place for the status. Add it in the settings"),
            None => self.message(target, "Nothing needs you right now"),
        }
        self.look_at_dock(true);
    }

    /// The name of the app of something on the dock, empty if it is not known, and its windows here.
    fn app_on_dock(&self, go: Go) -> (String, Vec<isize>) {
        match go {
            Go::Window(window) => self.dock.as_ref().map(|d| d.app_and_windows(window)).unwrap_or_default(),
            Go::App(pin) => (self.base.dock_apps.get(pin).cloned().unwrap_or_default(), vec![]),
            _ => Default::default(),
        }
    }

    fn dock_menu(&self, go: Go) -> Menu {
        let (app, windows) = self.app_on_dock(go);
        let installed = apps::find(&app).and_then(apps::get);
        let c = &self.base;
        let mut about = About {
            installed: installed.is_some(),
            has_folder: installed.as_ref().is_some_and(|a| a.program.is_some()),
            pinned: c.dock_apps.iter().any(|a| a.eq_ignore_ascii_case(&app)),
            // A comma ends the name in the file.
            can_pin: !app.contains(',') && [&c.dock_left, &c.dock_middle, &c.dock_right].iter().any(|p| p.contains(&Part::Apps)),
            windows: windows.len(),
            ..Default::default()
        };
        let mut name = app;
        if let Go::Window(window) = go {
            let (hwnd, desktops) = (HWND(window as _), Desktops::read());
            (about.minimized, about.maximized) = (desktop::is_minimized(hwnd), desktop::is_maximized(hwnd));
            about.desktops = (desktops.count(), desktops.current);
            name = desktop::title(hwnd);
        }
        Menu::new(go, name, about)
    }

    fn run_dock_menu(&mut self, go: Go, does: dock_menu::Does) {
        use crate::model::How;
        use dock_menu::Does as D;
        let (app, windows) = self.app_on_dock(go);
        let start = |how| {
            apps::find(&app).into_iter().for_each(|a| apps::start(a, how));
            Ok(None)
        };
        let hwnd = if let Go::Window(window) = go { HWND(window as _) } else { HWND::default() };
        let result = match does {
            D::Start => start(How::Usual),
            D::StartAsAdmin => start(How::Admin),
            D::ShowFolder => start(How::Folder),
            D::Minimize if desktop::is_minimized(hwnd) => desktop::focus(hwnd).map(|_| None),
            D::Minimize => desktop::command(hwnd, Command::Minimize),
            D::Maximize => desktop::command(hwnd, Command::Maximize),
            D::Send(number) => desktop::send_away(hwnd, virtual_desktop::To::Number(number)),
            D::Close => desktop::close(hwnd),
            // Each can ask to save first.
            D::CloseAll => windows.iter().map(|&w| desktop::close(HWND(w as _))).try_fold(None, |why, one| Ok(why.or(one?))),
            D::Pin => {
                let mut pins = self.base.dock_apps.clone();
                let before = pins.len();
                pins.retain(|p| !p.eq_ignore_ascii_case(&app));
                if pins.len() == before {
                    pins.push(app);
                }
                self.pins_sorted(Some(pins));
                self.dock.iter_mut().for_each(|d| d.set_look(&self.base));
                Ok(None)
            }
        };
        self.log(&format!("dock menu {does:?} {result:?}"));
        if let Ok(Some(why)) = result {
            self.message(desktop::active(), why);
        }
        self.look_at_dock(true);
    }

    fn take_hotkeys(&mut self) {
        self.paused = false;
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), PAUSE_TIMER) };
        let taken = self.register_hotkeys();
        self.switch_layer();
        self.log(&format!("hotkeys on, {} refused", taken.len()));
        if !taken.is_empty() {
            alert(&format!(
                "Another program already uses {}.\n\nChoose a different key: right-click the wJump icon next to the clock, then Settings.",
                taken.join(" and ")
            ));
        }
    }

    /// The CapsLock layer and the other hooks are on wherever our hotkeys are.
    fn switch_layer(&mut self) {
        if !self.base.launch_win || self.off || self.paused {
            self.win_tap = None;
        } else if self.win_tap.is_none() {
            match win_tap::start() {
                Ok(running) => self.win_tap = Some(running),
                Err(e) => self.log(&format!("Win key: {e}")),
            }
        }
        if !self.base.alt_tab || self.off || self.paused {
            self.alt_tab = None;
        } else if self.alt_tab.is_none() {
            match alt_tab::start() {
                Ok(running) => self.alt_tab = Some(running),
                Err(e) => self.log(&format!("Alt+Tab: {e}")),
            }
        }
        if !self.base.layer || self.off || self.paused {
            self.layer = None;
        } else if self.layer.is_none() {
            match layer_hook::start(self.base.layer_keys.clone()) {
                Ok(running) => self.layer = Some(running),
                Err(e) => self.log(&format!("CapsLock layer: {e}")),
            }
        }
    }

    /// Ctrl+Space double-clicks in the grid, but it is also the usual leader key.
    fn is_grid_click(&self, msg: &MSG) -> bool {
        self.running.as_ref().is_some_and(|r| {
            let press = keyboard::decode(msg.wParam, msg.lParam, r.target);
            matches!(r.session.mode, Mode::Grid(_)) && grid::clicks(press.key)
        })
    }

    fn is_hotkey(&self, msg: &MSG) -> bool {
        let (vk, ctrl, shift) = (msg.wParam.0 as u16, msg.lParam.0 & 1 != 0, msg.lParam.0 & 2 != 0);
        let c = &self.base;
        // Combinations with Alt or Win end the capture by themselves.
        let same = |k: Hotkey| k.vk == vk && k.ctrl && ctrl && k.shift == shift && !k.alt && !k.win;
        [Some(c.hotkey), c.scroll_hotkey, c.leader, c.switch_hotkey, c.launch_hotkey].into_iter().flatten().any(same)
    }

    /// Returns the ones another program already has.
    fn register_hotkeys(&self) -> Vec<String> {
        self.release_hotkeys();
        if self.off {
            return vec![];
        }
        let c = &self.base;
        let wanted = [
            (HOTKEY_HINTS, Some(c.hotkey)),
            (HOTKEY_SCROLL, c.scroll_hotkey),
            (HOTKEY_LEADER, c.leader),
            (HOTKEY_SWITCH, c.switch_hotkey),
            (HOTKEY_LAUNCH, c.launch_hotkey),
        ];
        // Only for desktops that are there: apps use these keys, too.
        self.desktop_hotkeys.set(Desktops::read().count().min(9));
        let desktops = (1..=self.desktop_hotkeys.get() as u8).map(|n| (HOTKEY_DESKTOP + n as i32, c.desktop_keys.hotkey(n)));
        let wanted = wanted.into_iter().chain(desktops).filter_map(|(id, key)| Some((id, key?)));
        wanted.filter(|&(id, key)| register(id, key).is_err()).map(|(_, key)| key.to_string()).collect()
    }

    /// Follows which window is active, to go back to it and to be off in some apps.
    fn watch_active(&mut self) {
        if self.active_hook.is_none() {
            let (event, flags) = (EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT);
            let hook = unsafe { SetWinEventHook(event, event, None, Some(active_changed), 0, 0, flags) };
            self.active_hook = (!hook.is_invalid()).then_some(hook);
            self.places.arrived(desktop::active());
        }
        self.off = self.is_off_here();
        now_host::set_off(self.off);
    }

    fn is_off_here(&self) -> bool {
        !self.base.off_in.is_empty() && self.base.off_in.contains(&desktop::app_name(desktop::active()))
    }

    fn active_changed(&mut self) {
        self.places.arrived(desktop::active());
        self.look_at_taskbar();
        self.look_at_dock(true);
        let off = self.is_off_here();
        // A new desktop always gets another active window.
        let wants = self.base.desktop_keys != DesktopKeys::Never && !off && !self.off && !self.paused;
        if wants && Desktops::read().count().min(9) != self.desktop_hotkeys.get() {
            self.register_hotkeys();
        }
        if off != self.off {
            self.off = off;
            now_host::set_off(off);
            self.look_at_dock(true);
            self.log(if off { "off in this app" } else { "on again" });
            if !self.paused {
                self.register_hotkeys();
                self.switch_layer();
            }
        }
    }

    fn pause(&mut self) {
        self.release_hotkeys();
        self.paused = true;
        self.switch_layer();
        // If the settings window dies meanwhile, nobody else would give the hotkeys back.
        unsafe { SetTimer(Some(self.overlay.hwnd), PAUSE_TIMER, PAUSE_CHECK_MS, None) };
    }

    fn resume(&mut self) {
        if self.paused {
            self.take_hotkeys();
        }
    }

    fn release_hotkeys(&self) {
        let desktops = HOTKEY_DESKTOP + 1..=HOTKEY_DESKTOP + 9;
        for id in [HOTKEY_HINTS, HOTKEY_SCROLL, HOTKEY_LEADER, HOTKEY_SWITCH, HOTKEY_LAUNCH].into_iter().chain(desktops) {
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
    }

    fn tray_event(&mut self, mouse: u32) {
        let choice = match mouse {
            WM_LBUTTONUP => Some(Choice::Settings),
            WM_RBUTTONUP => {
                self.end(); // or the hints would keep the keys from the menu
                let (x, y) = desktop::mouse();
                let choice = self.tray.menu();
                if matches!(choice, Some(Choice::Controls | Choice::Today)) {
                    self.clicked = Some(Rect::new(x, y, x, y));
                }
                // The message for this may have come while the menu was open, which drops it.
                self.keyboard.unhook_if_idle();
                choice
            }
            _ => None,
        };
        match choice {
            Some(Choice::Settings) => self.open("--settings"),
            Some(Choice::Tutor) => self.open("--tutor"),
            Some(Choice::Controls) => self.after_leader(|s| s.command(Command::Controls)),
            Some(Choice::Today) => self.after_leader(|s| s.command(Command::Today)),
            Some(Choice::Quit) => unsafe { PostQuitMessage(0) },
            None => {}
        }
        if self.running.is_none() {
            self.clicked = None;
        }
    }

    /// Opens a window of ours, which is a process of its own.
    fn open(&mut self, window: &str) {
        let Ok(exe) = std::env::current_exe() else { return };
        let started =
            std::process::Command::new(exe).arg(window).arg("--config").arg(&self.config_path).spawn();
        if let Err(e) = started {
            self.log(&format!("{window}: {e}"));
        }
    }

    // --- session ------------------------------------------------------------------------------

    /// Its own hotkey started this command.
    fn start(&mut self, find: Find, command: Command) {
        if self.begin(|window, _| Session::new(window)) {
            self.usage.add_hotkey(command);
            self.request(find, false);
        }
    }

    /// Does what a command does after the leader key.
    fn after_leader(&mut self, what: impl FnOnce(&mut Session) -> Effect) {
        if !self.begin(|window, config| Session::leader(window, config.keys.clone(), vec![])) {
            return;
        }
        self.note_field();
        if let Some(r) = &mut self.running {
            let effect = what(&mut r.session);
            self.apply(effect);
        }
    }

    fn start_leader(&mut self) {
        if self.running.is_none() {
            self.dock.iter_mut().for_each(|d| d.raise(&self.icons));
        }
        let usage = std::mem::take(&mut self.usage);
        let began = self.begin(|window, config| {
            let own = config.sequences.iter().map(|s| s.key).collect();
            let first = usage.top(config.leader_first as usize);
            Session::leader(window, config.keys.clone().starting_with(first), own)
        });
        self.usage = usage;
        if began {
            self.note_field();
            self.redraw();
        } else {
            self.dock.iter_mut().for_each(|d| d.settle(&self.icons));
        }
    }

    /// To come back to it later. Not at the same time as a scan: the app would answer that one later.
    fn note_field(&self) {
        self.running.iter().for_each(|r| self.places.note(r.target));
    }

    fn start_switcher(&mut self) {
        if self.begin(|window, _| Session::new(window)) {
            self.usage.add_hotkey(Command::Switch);
            self.note_field();
            self.list_windows(Wanted::Go);
        }
    }

    /// Our list as with Alt+Tab, also for a hotkey of its own with Alt. It stays while Alt is held.
    fn hold_alt(&mut self, back: bool) {
        // Alt going up without another key in between would open a menu of the app.
        self.report("key", action::touch_keyboard());
        self.end();
        self.start_switcher();
        let Some(Mode::Switch(switcher)) = self.running.as_mut().map(|r| &mut r.session.mode) else { return };
        if back {
            switcher.selected = switcher.windows.len() - 1;
        }
        if self.keyboard.with_alt() {
            self.redraw();
        } else if let Some(effect) = self.running.as_mut().and_then(|r| r.session.switch_now()) {
            self.apply(effect);
        }
    }

    fn list_windows(&mut self, wanted: Wanted) {
        let Some(r) = &mut self.running else { return };
        let started = Instant::now();
        let windows = desktop::windows(r.target);
        // The active window is not listed, but it keeps its letter too.
        let active = desktop::app_name(r.target);
        let mut ids: Vec<_> = windows.iter().map(|w| (w.hwnd.0 as isize, w.app.as_str())).collect();
        ids.push((r.target.0 as isize, &active));
        switcher::assign_letters(&ids, &self.marks, &mut self.letters);
        let windows: Vec<_> = windows
            .iter()
            .map(|w| {
                let id = w.hwnd.0 as isize;
                switcher::Window { id, letter: self.letters.get(&id).copied(), name: w.name(), closing: false }
            })
            .collect();
        if windows.is_empty() {
            return self.apply(Effect::Fail("No other window is open"));
        }
        let count = windows.len();
        let desktops = Desktops::read();
        let switcher = Switcher::new(windows, wanted, (desktops.count().min(9), desktops.current));
        let effects = r.session.list_windows(switcher, self.config.scroll_step);
        effects.into_iter().for_each(|e| self.apply(e));
        self.log(&format!("shown Windows count={count} total_ms={:.1}", started.elapsed().as_secs_f64() * 1000.0));
    }

    /// The switcher's own hotkey, pressed while its list is open. With Alt it goes on in the list, with Shift back.
    /// Others go to the previous window. Ctrl may still be held from the first time and is not needed.
    fn switch_again(&mut self, msg: &MSG) -> bool {
        let Some(key) = self.base.switch_hotkey else { return false };
        let is_letter = (0x41..=0x5A).contains(&key.vk);
        if msg.wParam.0 as u16 != key.vk || (is_letter && !key.alt && msg.lParam.0 & CTRL == 0) {
            return false;
        }
        let Some(r) = &mut self.running else { return false };
        if !matches!(r.session.mode, Mode::Switch(_)) {
            return false;
        }
        if key.alt {
            let shift = (msg.lParam.0 & SHIFT != 0) != key.shift;
            let press = Press { key: Key::Tab, text: None, mods: Mods { ctrl: false, shift }, repeat: msg.lParam.0 & REPEAT != 0 };
            if let Some(effect) = r.session.key(press, self.config.scroll_step) {
                self.apply(effect);
            }
        } else if msg.lParam.0 & REPEAT == 0 {
            if let Some(effect) = r.session.switch_now() {
                self.apply(effect);
            }
        }
        true
    }

    /// Takes over the keyboard for the active window. False if that is not possible.
    fn begin(&mut self, session: impl Fn(Rect, &Config) -> Session) -> bool {
        self.stop_playing();
        if self.running.is_some() {
            self.end();
            return false;
        }
        self.hide_message();
        self.stop_going_back();
        self.opening = None;
        let target = desktop::active();
        let Ok(window) = window_rect(target) else { return false };
        if desktop::is_out_of_reach(target) {
            self.log("no hints: runs as administrator");
            self.message(target, "This app runs as administrator. Start wJump the same way");
            return false;
        }
        let c = &self.base;
        let held: Vec<_> = [Some(c.hotkey), c.scroll_hotkey, c.leader, c.switch_hotkey, c.launch_hotkey]
            .into_iter()
            .flatten()
            .map(|k| k.vk)
            .collect();
        if let Err(e) = self.keyboard.capture(&held) {
            self.log(&format!("keyboard hook failed: {e}"));
            return false;
        }
        if !self.base.apps.is_empty() {
            let config = self.base.for_app(&desktop::app_name(target));
            if config != self.config {
                self.config = config;
                self.overlay.set_look(&self.config);
            }
        }
        let mut session = session(window, &self.config);
        let last = self.last.as_ref().filter(|(w, _)| *w == target.0 as isize);
        session.repeat = last.map(|(_, done)| done.clone());
        self.set_up(&mut session, target);
        session.desktops = Desktops::read().count().min(9);
        session.marks = self.existing_marks().into_iter().map(|(letter, _)| letter).collect();
        session.scenes = self.scenes.letters();
        session.dock = self.dock.as_ref().map(Dock::choices).unwrap_or_default();
        session.screen = desktop::screen_of(target).unwrap_or(window);
        self.running = Some(Running::new(session, target, Instant::now(), vec![]));
        unsafe { SetTimer(Some(self.overlay.hwnd), WATCH_TIMER, WATCH_MS, None) };
        true
    }

    /// What every session needs to know.
    fn set_up(&mut self, session: &mut Session, target: HWND) {
        session.type_names = self.config.type_names;
        session.browser = is_browser(target);
        session.select_by = self.config.select_by;
        session.letters = self.config.letters.clone();
        session.layouts = self.layouts.get();
        let (habits, now, active) = (self.habits.clone(), seconds(), target.0 as isize);
        let links: Vec<_> = self.config.links.iter().map(|l| l.word.clone()).collect();
        session.habits = Rc::new(move |run| {
            let known = habit_name(run).map(|id| habits.known(&id, now)).unwrap_or_default();
            let word = match run {
                Run::Extension(i) => extension_host::get(i).and_then(|e| e.word.clone()),
                Run::Timer => Some(timer::WORD.into()),
                Run::Link(i) => links.get(i).cloned(),
                _ => None,
            };
            Known { is_active: matches!(run, Run::App { window: Some(w), .. } if w == active), word, ..known }
        });
    }

    fn existing_marks(&self) -> Vec<(char, HWND)> {
        let marks = self.marks.iter().map(|(&letter, &window)| (letter, HWND(window as _)));
        let mut marks: Vec<_> = marks.filter(|m| desktop::exists(m.1)).collect();
        marks.sort_by_key(|m| m.0);
        marks
    }

    /// Asks the worker for targets; the session waits meanwhile. `hidden` means something of ours was
    /// showing until just now.
    fn request(&mut self, find: Find, hidden: bool) {
        // While it looks what is on top, nothing of ours counts.
        self.overlay.take_mouse(false);
        let Some(r) = &mut self.running else { return };
        // That list of Windows is above ours, and hints on it would not be seen.
        let on_history = matches!(find, Find::Clickable | Find::Notifications) && desktop::history() == Some(r.target);
        let find = if on_history { Find::History } else { find };
        // It has the focus while it is open. Without that it is just closing.
        let opens = matches!(find, Find::History | Find::OldCode) && !desktop::history().is_some_and(desktop::is_active);
        if opens {
            // Our own keys would be taken for hints.
            self.keyboard.release();
            let opened = action::with_win(VK_N);
            let captured = self.keyboard.capture(&[]);
            if let Err(e) = opened.and(captured) {
                self.log(&format!("notifications: {e}"));
                return self.end();
            }
        }
        let Some(r) = &mut self.running else { return };
        r.session.wait_for(self.next_scan + 1);
        r.started = Instant::now();
        // Taking it needs as long as a frame, so it is done while the scan is under way.
        let needed = self.config.hint_place == Place::Beside && !matches!(find, Find::Palette | Find::Launcher | Find::Extension | Find::Words | Find::ScrollAreas | Find::HiddenIcons | Find::Code | Find::History | Find::OldCode | Find::Area(_) | Find::Place(..));
        if find == Find::HiddenIcons {
            self.taskbar.iter().for_each(|t| {
                t.lend();
                // Nobody tells when its list closes, so that is looked at until the taskbar can go.
                unsafe { SetTimer(Some(self.overlay.hwnd), LENT_TIMER, LENT_MS, None) };
            });
        }
        r.panel = match find {
            Find::HiddenIcons => Some(Panel::Icons),
            _ if opens => Some(Panel::History),
            Find::History => Some(Panel::History),
            _ => None,
        };
        r.picture = needed.then(|| std::thread::spawn(move || {
            let take = if hidden { Picture::without_hints } else { Picture::take };
            take(desktop::whole_screen()).ok()
        }));
        let target = r.target;
        if r.session.come_back && find == Find::Clickable {
            self.places.keep(target);
        }
        self.send(target, find, None);
    }

    fn send(&mut self, target: HWND, find: Find, click: Option<Box<MenuClick>>) {
        self.next_scan += 1;
        if matches!(find, Find::Palette | Find::Launcher) {
            self.tabs.find(self.next_scan, target);
            apps::look_for_new(self.next_scan, self.tabs.more.clone(), unsafe { GetCurrentThreadId() }, MSG_TABS);
        }
        let come_back = click.is_none() && self.running.as_ref().is_some_and(|r| r.session.come_back);
        let _ = self.requests.send(Request {
            session: self.next_scan,
            target: target.0 as isize,
            find,
            click,
            taskbar: self.config.taskbar,
            other_windows: self.config.other_windows || come_back,
            patient: come_back,
            menus: self.config.menus_in_search,
            ocr_when_empty: self.config.ocr_when_empty,
            sequences: self.config.sequences.iter().map(|s| s.name.clone()).collect(),
            links: self.config.links.iter().map(|l| l.name.clone()).collect(),
            snippets: self.config.snippets.iter().map(|s| s.name.clone()).collect(),
        });
    }

    /// Clicks, then has the worker look for the menu this opens.
    fn open_menu(&mut self, action: Action, at: (i32, i32)) {
        // The menu of an icon next to the clock is a window of its app.
        let icon = self.running.as_ref().is_some_and(|r| r.session.find() == Find::HiddenIcons);
        let windows = icon.then(desktop::all_windows);
        self.end_for_click();
        let Some(mut r) = self.running.take() else { return };
        self.end();
        let result = action::click(action, at);
        self.log(&format!("{action:?} {result:?}"));
        let Ok(window) = (if icon { desktop::screen_of(r.target) } else { window_rect(r.target) }) else { return };
        if result.is_err() || !self.config.menu_hints {
            return;
        }
        let mut before = r.behind;
        before.append(&mut r.session.elements);
        let click = MenuClick { at, before: before.clone(), strict: action == Action::RightClick && !icon, windows };
        self.send(r.target, Find::Opened, Some(Box::new(click)));
        self.opening =
            Some(Opening { scan: self.next_scan, target: (!icon).then_some(r.target), window, started: Instant::now(), before });
    }

    /// The menu is open: starts a session for its items.
    fn opened(&mut self, scan: u32, empty: bool) {
        let Some(o) = self.opening.take_if(|o| o.scan == scan) else { return };
        // Such an app mostly gave the focus to a window that nobody sees.
        let target = o.target.unwrap_or_else(desktop::active);
        if empty || self.running.is_some() || !desktop::is_active(target) || desktop::is_out_of_reach(target) {
            return;
        }
        if let Err(e) = self.keyboard.capture(&[]) {
            return self.log(&format!("keyboard hook failed: {e}"));
        }
        let mut session = Session::new(o.window);
        self.set_up(&mut session, target);
        session.wait_for(scan);
        self.running =
            Some(Running::new(session, target, o.started, o.before));
        unsafe { SetTimer(Some(self.overlay.hwnd), WATCH_TIMER, WATCH_MS, None) };
    }

    /// The icon of a window for a list, if the user wants icons.
    fn icon(&self, of: Of, target: HWND) -> Icon {
        if !self.config.bar_icons {
            return Icon::None;
        }
        Icon::or_blank(self.icons.get(of, self.overlay.icon_size(target)))
    }

    /// Reads the icons of all open windows, so the first list has them already.
    fn read_icons(&self) {
        let active = desktop::active();
        self.icon(Of::Ours, active);
        desktop::windows(HWND::default()).iter().for_each(|w| _ = self.icon(Of::window(w.hwnd.0 as isize), active));
    }

    fn icons_found(&mut self) {
        let found = self.icons.take_found();
        let with_icons = |r: &Running| matches!(r.session.mode, Mode::Switch(_) | Mode::Search(_) | Mode::Letter { .. });
        if found && self.running.as_ref().is_some_and(with_icons) {
            self.redraw();
        }
        if found {
            self.look_at_dock(true);
        }
    }

    fn tabs_found(&mut self) {
        while let Ok((scan, tabs)) = self.tabs.found.try_recv() {
            let Some(r) = &mut self.running else { continue };
            let (count, ms) = (tabs.len(), r.started.elapsed().as_secs_f64() * 1000.0);
            if let Some(effect) = r.session.add_tabs(scan, tabs) {
                self.apply(effect);
            }
            self.log(&format!("tabs={count} total_ms={ms:.1}"));
        }
    }

    /// Starts an extension. `input` is what was typed for it.
    fn extension(&mut self, index: usize, input: String) {
        let Some(e) = extension_host::get(index) else { return };
        self.log("extension");
        match e.input {
            Input::Selected => extension_host::take_selection(index),
            _ => self.run_extension(e, input),
        }
    }

    fn run_extension(&mut self, e: Arc<Extension>, input: String) {
        if e.shows == Shows::Nothing {
            let input = if takes_input(&e) { input } else { String::new() };
            return extension_host::start(e, "start", input);
        }
        let scan = self.next_scan + 1;
        // What the program doesn't want to know finds a line in its list.
        let query = if takes_input(&e) { "" } else { &input };
        let layouts = self.layouts.get();
        if !self.begin(|window, _| Session::list(window, scan, query, layouts.clone())) {
            return;
        }
        self.next_scan = scan;
        extension_host::start_list(e.clone(), scan, if takes_input(&e) { input } else { String::new() }, self.tabs.more.clone(), MSG_TABS);
        self.extension = Some(e);
        self.redraw();
    }

    fn extension_told(&mut self) {
        while let Some(event) = extension_host::next_event() {
            match event {
                Event::Say(text) => {
                    // An open list of the one that failed would stay empty.
                    if self.running.as_ref().is_some_and(|r| r.session.find() == Find::Extension && r.session.menu.is_empty()) {
                        self.end();
                    }
                    if self.running.is_none() {
                        self.message(desktop::active(), &text);
                    }
                }
                Event::Selected(index, text) => extension_host::get(index).into_iter().for_each(|e| self.run_extension(e, text.clone())),
            }
        }
        self.look_at_dock(true);
    }

    fn scanned(&mut self) {
        while let Ok(Reply { session: scan, find, found }) = self.replies.try_recv() {
            if let Err(e) = &found {
                self.log(&format!("scan failed: {e}"));
            }
            if find == Find::Opened {
                self.opened(scan, found.as_ref().map_or(true, |f| f.elements.is_empty()));
            }
            if self.playing.as_ref().is_some_and(|p| p.scan == scan) {
                self.click_found(found.ok());
                continue;
            }
            // Before a key that was typed ahead clicks something.
            self.note_field();
            let Some(r) = &mut self.running else { continue };
            let started = r.started;
            let scan_ms = started.elapsed().as_secs_f64() * 1000.0;
            let (known, letters, target) = (&mut self.hint_letters, &self.config.letters, r.target);
            let mut labels = |find, elements: &[Element]| match find {
                // Text comes and goes, there is nothing to get used to.
                Find::Words => vec![], // it makes its own
                Find::Text | Find::ScrollAreas => hints::labels(elements.len(), letters),
                // The same letters from everywhere.
                Find::HiddenIcons | Find::History => known.assign("explorer", find, elements, letters),
                _ => known.assign(&desktop::app_name(target), find, elements, letters),
            };
            let effects = r.session.scanned(scan, find, found.ok(), &mut labels, self.config.scroll_step);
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
        if let Some(done) = self.running.as_mut().and_then(|r| r.session.done.take()) {
            self.last = Some((target.0 as isize, done));
        }
        let picked = self.running.as_mut().and_then(|r| r.session.picked.take());
        if let Some((id, text)) = picked.and_then(|(run, text)| Some((habit_name(run)?, text))) {
            Rc::make_mut(&mut self.habits).add(&id, &text, seconds());
        }
        if let Some(command) = self.running.as_mut().and_then(|r| r.session.used.take()) {
            self.usage.add(command);
        }
        if self.recording.is_some() {
            self.record(&effect);
        }
        // Never log an item's name: it can be private.
        match effect {
            Effect::PlaceHints => self.place_hints(),
            Effect::Redraw => self.redraw(),
            Effect::End => {
                let source = self.running.as_ref().and_then(|r| r.source);
                self.end_with_panel();
                if let Some(source) = source {
                    self.report("window", desktop::focus(source));
                }
            }
            Effect::CloseWindow(window) => {
                match desktop::close(HWND(window as _)) {
                    Ok(None) => self.redraw(),
                    Ok(Some(why)) => self.apply(Effect::Fail(why)),
                    Err(e) => self.log(&format!("close failed: {e}")),
                }
            }
            Effect::Sound { command, ends } => {
                if ends {
                    self.end();
                }
                self.report("sound", action::sound(command));
                self.today.iter().for_each(today_host::Host::look_soon);
            }
            Effect::Fail(why) => {
                self.log(&format!("no hints: {why}"));
                self.end_with_panel();
                self.message(target, why);
            }
            Effect::Click(_, at) if self.is_gone(at) => self.apply(Effect::Fail(GONE)),
            Effect::Click(action, at) => {
                if self.running.as_ref().is_some_and(|r| r.session.several) {
                    return self.click_and_go_on(action, at);
                }
                let is_button = |s: &Session| s.elements.iter().any(|e| e.kind == BUTTON && e.rect.center() == at);
                // Such as the one that takes a notification away: there may be more to do.
                if self.running.as_ref().is_some_and(|r| r.session.find() == Find::History && is_button(&r.session)) {
                    return self.click_and_go_on(action, at);
                }
                let button = self.running.as_ref().is_some_and(|r| {
                    let s = &r.session;
                    s.find() == Find::Notifications && s.elements.iter().any(|e| e.kind == BUTTON && e.rect.center() == at)
                });
                let come_back = self.running.as_ref().is_some_and(|r| r.session.come_back);
                self.end_for_click();
                self.end();
                let mouse = desktop::mouse();
                let result = action::click(action, at);
                self.log(&format!("{action:?} {result:?}"));
                if come_back && matches!(action, Action::Click | Action::DoubleClick) {
                    self.coming_back = Some((mouse, at));
                    unsafe { SetTimer(Some(self.overlay.hwnd), COME_BACK_TIMER, COME_BACK_MS, None) };
                }
                if button {
                    self.leaving = Some((target, Instant::now()));
                    unsafe { SetTimer(Some(self.overlay.hwnd), RETURN_TIMER, RETURN_MS, None) };
                }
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
            Effect::PutMouse(at) => {
                self.report("cursor", action::move_to(at));
                self.left_at = desktop::mouse();
                self.redraw();
            }
            Effect::ScrollVertical(n) => self.scroll(n, false),
            Effect::ScrollHorizontal(n) => self.scroll(n, true),
            Effect::ReadText => self.apply(Effect::Scan(Find::Text)),
            Effect::Scan(find) => {
                self.overlay.hide(); // or our own hints would be read
                self.request(find, true);
            }
            Effect::ListWindows(wanted) => self.list_windows(wanted),
            Effect::SendWindow(window, desktop) => {
                let result = virtual_desktop::move_window(HWND(window as _), virtual_desktop::To::Number(desktop));
                self.log(&format!("send window {result:?}"));
                match result {
                    Ok(None) => self.drop_from_list(|id| id != window),
                    Ok(Some(why)) => self.apply(Effect::Fail(why)),
                    Err(_) => self.apply(Effect::Fail("Windows didn't allow that")),
                }
            }
            Effect::Beside(window) => {
                self.end();
                let result = desktop::side_by_side(target, HWND(window as _));
                self.log(&format!("side by side {result:?}"));
                match result {
                    Ok(None) => {}
                    Ok(Some(why)) => self.message(target, why),
                    Err(_) => self.message(target, "Windows didn't allow that"),
                }
            }
            Effect::AimAt { window, from } => {
                let window = HWND(window as _);
                if desktop::is_out_of_reach(window) {
                    return self.apply(Effect::Fail("That app runs as administrator. Start wJump the same way"));
                }
                self.overlay.hide();
                // Windows lets us change the active window only after a key of ours that it sees.
                self.keyboard.release();
                let result = desktop::focus(window);
                self.log(&format!("window {result:?}"));
                if let Err(e) = self.keyboard.capture(&[]) {
                    self.log(&format!("keyboard hook failed: {e}"));
                    return self.end();
                }
                if let Some(r) = &mut self.running {
                    r.session.wait_for(0);
                    r.started = Instant::now();
                    r.source = Some(target);
                    r.target = window;
                    r.arriving = Some((Instant::now(), from));
                }
                self.watch();
            }
            Effect::Carry { from, to } => {
                let Some(source) = self.running.as_ref().and_then(|r| r.source) else { return };
                self.end();
                let (ui_thread, windows) = (unsafe { GetCurrentThreadId() }, (source.0 as isize, target.0 as isize));
                std::thread::spawn(move || {
                    let done = action::carry(HWND(windows.0 as _), from, HWND(windows.1 as _), to);
                    let done = matches!(done, Ok(true)) as usize;
                    let _ = unsafe { PostThreadMessageW(ui_thread, MSG_CARRIED, WPARAM(done), LPARAM(0)) };
                });
            }
            Effect::Launch(index, how) => {
                self.end();
                apps::start(index, how);
                self.log("start an app");
            }
            Effect::OpenPage(index) => {
                self.end();
                match launcher::PAGES.get(index) {
                    Some((_, launcher::OURS)) => self.open("--settings"),
                    _ => apps::open_page(index),
                }
                self.log("open a page of the settings");
            }
            Effect::OpenLink(index, text) => {
                self.end();
                if let Some(link) = self.config.links.get(index) {
                    apps::open_with_windows(link.with(&text));
                }
                self.log("open a link");
            }
            Effect::File(path, FileHow::CopyPath) => self.apply(Effect::Copy(path)),
            Effect::File(path, how) => {
                self.end();
                apps::open_file(path, how);
                self.log("open a file");
            }
            Effect::Extension(index, input) => {
                self.end();
                self.extension(index, input);
            }
            Effect::Line(index, second) => {
                // Before the list is gone.
                let does = extension_host::line(index).and_then(|l| l.does[second as usize].clone());
                let all = if does == Some(extension::Does::CopyAll) { extension_host::all_lines() } else { String::new() };
                let from = self.extension.clone();
                match (does, from) {
                    (None, _) => return, // such as an empty line of a text
                    (Some(extension::Does::CopyAll), _) => self.apply(Effect::Copy(all)),
                    (Some(extension::Does::Copy(text)), _) => self.apply(Effect::Copy(text)),
                    (Some(extension::Does::Open(what)), _) => {
                        self.end();
                        apps::open_with_windows(what);
                    }
                    (Some(extension::Does::Run(what)), from) => {
                        self.end();
                        from.into_iter().for_each(|e| extension_host::start(e, "run", what.clone()));
                    }
                }
                self.log("line of an extension");
            }
            Effect::Power(power) => {
                self.end();
                self.log(&format!("{power:?}"));
                apps::power(power);
            }
            Effect::Dock(go) => {
                self.end();
                self.open_dock_item(go);
            }
            Effect::OpenTutor => {
                self.end();
                self.open("--tutor");
            }
            Effect::Window(command) => {
                self.end();
                let result = desktop::command(target, command);
                self.log(&format!("{command:?} {result:?}"));
                if let Ok(Some(why)) = result {
                    self.message(target, why);
                }
            }
            Effect::StartAdjusting => match desktop::can_adjust(target) {
                Ok(resizable) => {
                    if let Some(effect) = self.running.as_mut().map(|r| r.session.start_adjusting(resizable)) {
                        self.apply(effect);
                    }
                }
                Err(why) => self.apply(Effect::Fail(why)),
            },
            // The keys that are shown stay where they are, so they can be read.
            Effect::Adjust(change) => {
                let change = match change {
                    Change::Move(x, y) => Change::Move(scale(target, x), scale(target, y)),
                    Change::Size(x, y) => Change::Size(scale(target, x), scale(target, y)),
                };
                self.report("window", desktop::adjust(target, change));
            }
            Effect::DockMenu(Go::Tray(number)) if self.is_own_icon(number) => self.tray_event(WM_RBUTTONUP),
            Effect::DockMenu(Go::Tray(number)) => {
                let name = self.base.dock_tray.get(number).cloned();
                if let Some((r, name)) = self.running.as_mut().zip(name) {
                    let effect = r.session.click_icon(name, Action::RightClick);
                    self.apply(effect);
                }
            }
            Effect::DockMenu(go) => {
                let menu = self.dock_menu(go);
                if let Some(r) = &mut self.running {
                    r.session.mode = Mode::DockMenu(menu);
                }
                self.redraw();
            }
            Effect::RunDockMenu(go, does) => {
                self.end();
                self.run_dock_menu(go, does);
            }
            Effect::MoveOnDock { go, right } => {
                let Some((go, apps)) = self.dock.as_mut().and_then(|d| d.shift(go, right, &self.icons)) else { return };
                if let Some(r) = &mut self.running {
                    r.session.mode = Mode::Dock(go);
                }
                self.pins_sorted(apps);
                self.redraw();
            }
            Effect::GoToDesktop(to) => {
                self.end();
                self.desktop_done(target, virtual_desktop::go(to));
            }
            Effect::TakeToDesktop(to) => {
                self.end();
                self.desktop_done(target, desktop::take_along(target, to));
            }
            Effect::SendToDesktop(to) => {
                self.end();
                self.desktop_done(target, desktop::send_away(target, to));
            }
            Effect::AddDesktop => {
                self.end();
                self.report("new desktop", action::add_desktop());
            }
            Effect::CloseDesktop => {
                self.end();
                self.report("close desktop", action::close_desktop());
            }
            Effect::FocusWindow(window) => {
                self.end();
                let result = desktop::focus(HWND(window as _));
                self.log(&format!("window {result:?}"));
            }
            Effect::GoToTab(window, index) => {
                self.end();
                let result = desktop::focus(HWND(window as _));
                self.tabs.select(index);
                self.log(&format!("tab {result:?}"));
            }
            Effect::SetMark(letter) => {
                self.end();
                self.marks.insert(letter, target.0 as isize);
                self.log("marked");
                self.message(target, &format!("Marked as {letter}"));
            }
            Effect::GoToMark(letter) => {
                self.end();
                match self.marks.get(&letter).map(|&w| HWND(w as _)).filter(|&w| desktop::exists(w)) {
                    Some(window) => {
                        let result = desktop::focus(window);
                        self.log(&format!("mark {result:?}"));
                    }
                    None => self.message(target, &format!("No window is marked as {letter}")),
                }
            }
            Effect::SaveScene(letter) => {
                self.end();
                let windows = desktop::placed();
                if windows.is_empty() {
                    return self.message(target, "No window is open that can be moved");
                }
                let count = windows.len();
                self.scenes.set(letter, windows);
                let saved = files::save_scenes(&self.config_path, &self.scenes);
                self.log(&format!("layout of {count} windows saved {saved:?}"));
                self.message(target, &match saved {
                    Ok(()) => format!("Window layout saved as {letter}"),
                    Err(_) => format!("Window layout {letter} is only kept until wJump quits"),
                });
            }
            Effect::PutScene(letter) => {
                self.end();
                let Some(windows) = self.scenes.get(letter) else {
                    return self.message(target, &format!("No window layout is saved as {letter}"));
                };
                let (windows, ui_thread) = (windows.to_vec(), unsafe { GetCurrentThreadId() });
                std::thread::spawn(move || {
                    let missing = desktop::put_back(&windows);
                    let (missing, count) = (WPARAM(missing), LPARAM(windows.len() as isize));
                    let _ = unsafe { PostThreadMessageW(ui_thread, MSG_PUT_BACK, missing, count) };
                });
            }
            Effect::GoBack => {
                self.end();
                self.places.back(target);
                self.log("back");
            }
            Effect::OpenCopied => {
                self.end();
                self.open_copied("");
            }
            Effect::ForgetCopied => {
                self.end();
                match self.copied.take() {
                    Some(host) => host.end_and_forget(&self.config_path),
                    None => copied_host::forget(&self.config_path),
                }
                self.set_up_copied(false);
                self.message(target, "Everything that was copied is forgotten");
            }
            Effect::Put(Run::Copied(id), PutHow::Forget) => {
                let query = match self.running.as_ref().map(|r| &r.session.mode) {
                    Some(Mode::Search(search)) => search.query().to_string(),
                    _ => String::new(),
                };
                self.end();
                self.copied.iter().for_each(|c| c.remove(id));
                self.open_copied(&query);
            }
            Effect::Put(run, how) => {
                let text = if let Run::Snippet(i) = run { self.config.snippets.get(i).map(|s| s.text.clone()) } else { None };
                self.end();
                let window = (how == PutHow::Paste).then_some(target);
                match run {
                    Run::Copied(id) => self.copied.iter().for_each(|c| c.put(id, window)),
                    _ => text.into_iter().for_each(|t| copied_host::put_text(t, window)),
                }
                if how == PutHow::Copy {
                    self.message(target, "Copied");
                }
                self.log("put on the clipboard");
            }
            Effect::OpenLoad => {
                if let Some(r) = &mut self.running {
                    r.session.mode = Mode::Load(Default::default());
                    self.load = Some(load_host::Host::new(unsafe { GetCurrentThreadId() }));
                }
            }
            Effect::GoToProgram(program) => {
                self.end();
                match load_host::windows_of(&program).first() {
                    Some(&window) => self.report("window", desktop::focus(window)),
                    None => self.message(target, "This app has no window here"),
                }
            }
            Effect::CloseProgram(program) => {
                // Each can ask to save first.
                let why = load_host::windows_of(&program).into_iter().map(desktop::close).fold(None, |_, one| Some(one));
                match why {
                    Some(Ok(None)) => self.redraw(),
                    Some(Ok(Some(why))) => self.apply(Effect::Fail(why)),
                    Some(Err(_)) => self.apply(Effect::Fail("This app can't be closed")),
                    None => self.apply(Effect::Fail("This app has no window here that could be closed")),
                }
            }
            Effect::Timer(text) => {
                self.end();
                self.set_timer(target, &text);
            }
            // Nothing is shown until something was read, which takes a moment.
            Effect::OpenToday => {
                self.controls = None;
                self.open_today(target);
            }
            Effect::SaveTasks => {
                if let Some(Mode::Today(panel)) = self.running.as_ref().map(|r| &r.session.mode) {
                    self.tasks = panel.tasks.clone();
                }
                let saved = files::save_tasks(&self.config_path, &self.tasks);
                self.log(if saved.is_ok() { "to do saved" } else { "to do failed: the file can't be written" });
                self.wait_for_task(today_host::clock());
                self.redraw();
            }
            Effect::Focus => {
                self.end();
                self.set_timer(target, "25 focus");
            }
            Effect::CopyColor => {
                let (x, y) = desktop::mouse();
                // Our own line of help can be at that place.
                self.end();
                let color = crate::picture::color_at(x, y);
                let text = format!("#{color:06X}");
                let result = action::copy(self.overlay.hwnd, &text);
                self.message(target, &if result.is_ok() { format!("{text}  copied") } else { "The clipboard is in use".into() });
                self.report("color", result);
            }
            Effect::OpenControls => {
                self.today = None;
                if let Some(r) = &mut self.running {
                    r.session.mode = Mode::Controls(Controls::new(controls_host::battery()));
                    self.controls = Some(Host::new(unsafe { GetCurrentThreadId() }));
                }
            }
            Effect::SetControl(What::Play, _) => self.report("sound", action::sound(Command::PlayPause)),
            Effect::SetControl(what, value) => {
                self.controls.iter().for_each(|c| c.set(what, value));
                self.redraw();
            }
            Effect::WindowsPage(page) => {
                self.end();
                apps::open_with_windows(page.into());
            }
            Effect::ToggleTaskbar => {
                self.end();
                match self.taskbar.as_ref().map(Hidden::toggle) {
                    Some(shown) => self.log(if shown { "taskbar shown" } else { "taskbar hidden" }),
                    None => self.message(target, "The taskbar is not hidden by wJump. You can choose that in the settings, under Dock"),
                }
            }
            Effect::ActOnNow => {
                self.end();
                self.act_on_now(target);
            }
            Effect::GoToWaiting => {
                self.end();
                match dock_window::waiting() {
                    Some(window) => {
                        let result = desktop::focus(window);
                        self.log(&format!("waiting window {result:?}"));
                    }
                    None if self.dock.is_none() => self.message(target, "Only the dock notices when an app wants you. Turn it on in the settings"),
                    None => self.message(target, "No app wants you right now"),
                }
            }
            Effect::GiveKey(index, key) => {
                let Some(r) = &self.running else { return };
                let (app, letters) = (desktop::app_name(target), &self.config.letters);
                let result = self.hint_letters.fix(&app, Find::Clickable, &r.session.elements, index, key, letters);
                self.end();
                self.log(&format!("key of an item {result:?}"));
                self.message(target, &match (result, key) {
                    (Err(why), _) => why.to_string(),
                    (_, Some(key)) => format!("The hint of this item is always {key} now"),
                    _ => "This item has no key of its own any more".to_string(),
                });
            }
            Effect::Report(line) => {
                self.end();
                let app = desktop::app_name(target);
                let line = format!("{} | {app} {} | {line}", desktop::now(), crate::scanner::class_name(target));
                let saved = files::add_report(&self.config_path, &line);
                self.log(&format!("report {saved:?}"));
                self.message(target, if saved.is_ok() { "Noted, without any names. The list is next to the settings file" } else { "The report could not be saved" });
            }
            Effect::Copy(text) => {
                let find = self.running.as_ref().map(|r| r.session.find());
                let old = find == Some(Find::OldCode);
                let is_code = old || find == Some(Find::Code);
                self.end_with_panel();
                let result = if is_code { clipboard::copy_private(&text) } else { action::copy(self.overlay.hwnd, &text) };
                self.log(&format!("copy {result:?}"));
                self.message(target, if result.is_ok() { if old { "Copied from the last notifications" } else { "Copied" } } else { "The clipboard is in use, try again" });
            }
            Effect::SelectText(from, to, purpose) => {
                self.end();
                action::select(from, to, move || {
                    if purpose == Purpose::Copy {
                        let _ = action::copy_selection_surely();
                    }
                });
                self.log("select");
            }
            Effect::GoogleText(from, to, ends) => {
                self.end();
                action::select(from, to, move || google::search_dragged(from, to, ends));
                self.log("select");
            }
            Effect::FixLayout => {
                self.end();
                retype::fix_selection();
                self.log("fix the layout");
            }
            Effect::Record => {
                self.end();
                self.toggle_recording(target);
            }
            Effect::Play(index) => {
                self.end();
                self.play(index);
            }
            Effect::HandOver(key) => {
                self.end();
                let result = self.keyboard.hand_over(key);
                self.report("key", result);
            }
            Effect::MoveMouse(x, y) => {
                let (x, y) = (scale(target, x), scale(target, y));
                self.report("mouse", action::move_by(x, y));
                self.left_at = desktop::mouse();
                self.mouse_moved();
            }
            Effect::ClickHere(action) => {
                self.let_go();
                self.redraw();
                self.step_aside();
                self.report("mouse click", action::click_here(action));
            }
            Effect::ClickHereAndEnd => {
                self.end();
                self.report("mouse click", action::click_here(Action::Click));
            }
            Effect::ToggleHold => {
                self.holding = !self.holding;
                self.step_aside();
                self.report("mouse hold", action::hold(self.holding));
                self.redraw();
            }
        }
    }

    // --- sequences ----------------------------------------------------------------------------

    fn play(&mut self, index: usize) {
        let Some(sequence) = self.config.sequences.get(index) else { return };
        let steps = sequence.steps.iter().cloned().collect();
        self.playing = Some(Playing { waiting: Some(Instant::now()), steps, scan: 0, target: HWND::default(), looking: None });
        self.log("sequence");
        self.next_step();
    }

    fn stop_playing(&mut self) {
        self.playing = None;
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), PLAY_TIMER) };
    }

    fn next_step(&mut self) {
        let Some(p) = &mut self.playing else { return };
        // Some buttons drop a click if a key goes up in the middle of it.
        if p.waiting.is_some_and(|since| since.elapsed() < LET_GO_TIMEOUT) && action::is_modifier_held() {
            return self.play_after(LET_GO_MS);
        }
        p.waiting = None;
        let Some(step) = p.steps.front().cloned() else { return self.stop_playing() };
        let mut pause = STEP_MS;
        let result = match step {
            Step::Keys(keys) => action::combination(keys),
            Step::Type(text) => action::type_text(&text),
            Step::Run(id) => {
                let Some(index) = extension_host::find(&id) else {
                    return self.give_up(&format!("Stopped: there is no extension \"{id}\", or it isn't allowed"));
                };
                // Further steps would type into its list.
                if extension_host::get(index).is_some_and(|e| e.shows != Shows::Nothing) {
                    self.stop_playing();
                    return self.extension(index, String::new());
                }
                p.steps.pop_front();
                self.extension(index, String::new());
                return self.go_on(Ok(()), pause);
            }
            Step::Wait(ms) => {
                pause = ms;
                Ok(())
            }
            Step::Click(..) => {
                let _ = unsafe { KillTimer(Some(self.overlay.hwnd), PLAY_TIMER) };
                // Earlier steps may have opened another window.
                let target = desktop::active();
                p.scan = self.next_scan + 1;
                p.target = target;
                p.looking.get_or_insert_with(Instant::now);
                return self.send(target, Find::Clickable, None);
            }
        };
        p.steps.pop_front();
        self.go_on(result, pause);
    }

    /// The window was scanned for the item that a sequence clicks next.
    fn click_found(&mut self, found: Option<Found>) {
        let Some(p) = &mut self.playing else { return };
        let Some(Step::Click(action, name)) = p.steps.front() else { return };
        let Found { elements, menu } = found.unwrap_or_default();
        let names = elements.iter().map(|e| e.name.as_str()).chain(menu.iter().map(|m| m.path.as_str()));
        let late = p.looking.is_some_and(|since| since.elapsed() > FIND_TIMEOUT);
        let index = match pick(names, name) {
            Pick::One(index) if desktop::is_active(p.target) => index,
            Pick::Several if late => {
                let why = format!("Stopped: several items are called \"{name}\"");
                return self.give_up(&why);
            }
            _ if late => {
                let why = format!("Stopped: there is no \"{name}\" here");
                return self.give_up(&why);
            }
            // It may still have to appear.
            _ => return self.play_after(FIND_MS),
        };
        let result = match elements.get(index) {
            Some(e) => action::click(*action, e.rect.center()),
            None => match menu[index - elements.len()].run {
                Run::Menu(id) => menus::run(p.target, id),
                _ => Ok(()),
            },
        };
        p.steps.pop_front();
        p.looking = None;
        self.go_on(result, STEP_MS);
    }

    fn go_on(&mut self, result: Result<()>, pause: u32) {
        match result {
            Ok(()) => self.play_after(pause),
            Err(e) => {
                self.log(&format!("sequence failed: {e}"));
                self.give_up("Stopped: Windows didn't allow that");
            }
        }
    }

    fn play_after(&mut self, ms: u32) {
        unsafe { SetTimer(Some(self.overlay.hwnd), PLAY_TIMER, ms, None) };
    }

    /// The name of the item is shown but not logged.
    fn give_up(&mut self, why: &str) {
        self.stop_playing();
        self.log("sequence stopped");
        self.message(desktop::active(), why);
    }

    // --- recording ----------------------------------------------------------------------------

    fn toggle_recording(&mut self, target: HWND) {
        if self.recording.is_some() {
            return self.stop_recording();
        }
        let c = &self.base;
        let alt_tab = |shift| Hotkey { ctrl: false, alt: true, shift, win: false, vk: VK_TAB.0 };
        let mut ours: Vec<_> = [Some(c.hotkey), c.scroll_hotkey, c.leader, c.switch_hotkey, c.launch_hotkey].into_iter().flatten().collect();
        if c.alt_tab {
            ours.extend([alt_tab(false), alt_tab(true)]);
        }
        match record_hook::start(self.overlay.hwnd, ours) {
            Ok(running) => {
                self.recording = Some(running);
                self.tray.set_recording(true);
                now_host::set_recording(true);
                self.look_at_dock(true);
                unsafe { SetTimer(Some(self.overlay.hwnd), RECORD_TIMER, RECORD_MS, None) };
                self.log("recording");
                self.message(target, "Recording. The same keys stop it");
            }
            Err(e) => {
                self.log(&format!("recording failed: {e}"));
                self.message(target, "Windows didn't allow that");
            }
        }
    }

    fn stop_recording(&mut self) {
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), RECORD_TIMER) };
        if let Some(running) = self.recording.take() {
            self.recorded = running.finish();
            self.tray.set_recording(false);
            now_host::set_recording(false);
            self.look_at_dock(true);
        }
    }

    /// The settings window shows the steps, to give them a key and a name. They are never logged.
    fn show_recorded(&mut self) {
        let Some(done) = self.recorded.take().and_then(|r| r.recv().ok()) else { return };
        self.log(&format!("recorded {} steps", done.count));
        if done.count == 0 {
            let why = if done.left_out.is_empty() { "Nothing was recorded".into() } else { format!("Nothing was recorded. Left out: {}", done.left_out) };
            return self.message(desktop::active(), &why);
        }
        match files::save_recorded(&self.config_path, &format!("{}\n{}", done.left_out, done.steps)) {
            Ok(()) => self.open("--settings"),
            Err(e) => {
                self.log(&format!("recorded: {e}"));
                self.message(desktop::active(), "The recording could not be saved");
            }
        }
    }

    /// Clicks of ours go by the name of the item, not by what Windows says is at that place.
    fn record(&self, effect: &Effect) {
        let Some(r) = &self.running else { return };
        let s = &r.session;
        let all = || s.elements.iter().map(|e| e.name.as_str()).chain(s.menu.iter().map(|m| m.path.as_str()));
        // Only if that name alone leads to it.
        let clear = |index: usize| all().nth(index).filter(|n| !n.trim().is_empty() && pick(all(), n) == Pick::One(index));
        match *effect {
            Effect::Click(action, at) | Effect::OpenMenu(action, at) => {
                match s.elements.iter().position(|e| e.rect.center() == at) {
                    Some(index) => record_hook::clicked(action, clear(index), at),
                    None => {
                        self.overlay.hide(); // or our own window would be what is there
                        record_hook::clicked_at(action, at);
                    }
                }
                if s.come_back {
                    record_hook::leave_out("coming back after a click");
                }
            }
            Effect::RunMenu(id) => {
                let index = s.menu.iter().position(|m| m.run == Run::Menu(id));
                record_hook::clicked(Action::Click, index.and_then(|i| clear(s.elements.len() + i)), (0, 0));
            }
            Effect::ClickHere(action) => {
                self.overlay.hide();
                record_hook::clicked_at(action, desktop::mouse());
            }
            Effect::ClickHereAndEnd => record_hook::clicked_at(Action::Click, desktop::mouse()),
            Effect::HandOver(key) => {
                if let Some(vk) = keyboard::arrow(key) {
                    record_hook::key(vk.0, record_hook::now());
                }
            }
            Effect::End | Effect::Fail(_) | Effect::Record | Effect::OpenTutor => {}
            ref other if other.is_final() => record_hook::leave_out("other wJump keys"),
            _ => {}
        }
    }

    fn save_letters(&mut self) {
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), SAVE_TIMER) };
        if std::mem::take(&mut self.sorted) {
            if let Err(e) = files::save_setting(&self.config_path, "dock_apps", &self.base.dock_apps.join(", ")) {
                self.log(&format!("dock: {e}"));
            }
        }
        // While hints show, wait for `end`.
        if self.running.is_none() && self.usage.changed {
            if let Err(e) = files::save_usage(&self.config_path, &mut self.usage) {
                self.log(&format!("usage: {e}"));
            }
        }
        if self.running.is_none() && self.habits.changed {
            if let Err(e) = files::save_habits(&self.config_path, Rc::make_mut(&mut self.habits)) {
                self.log(&format!("launcher: {e}"));
            }
        }
        if self.running.is_none() && self.hint_letters.changed {
            if let Err(e) = files::save_letters(&self.config_path, &mut self.hint_letters) {
                self.log(&format!("letters: {e}"));
            }
        }
    }

    fn desktop_done(&mut self, target: HWND, result: Result<Option<&'static str>>) {
        self.log(&format!("desktop {result:?}"));
        match result {
            Ok(None) => {}
            Ok(Some(why)) => self.message(target, why),
            Err(_) => self.message(target, "Windows didn't allow that"),
        }
    }

    /// Clicks and keeps the keyboard, then shows the hints again.
    fn click_and_go_on(&mut self, action: Action, at: (i32, i32)) {
        self.overlay.hide();
        if let Some(r) = &mut self.running {
            r.session.wait_for(0);
            r.started = Instant::now();
        }
        let result = action::click(action, at);
        self.log(&format!("{action:?} {result:?}, going on"));
        unsafe { SetTimer(Some(self.overlay.hwnd), AGAIN_TIMER, AGAIN_MS, None) };
    }

    fn again(&mut self) {
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), AGAIN_TIMER) };
        self.watch(); // the click may have opened another window
        match self.running.as_ref().map(|r| (r.session.find(), r.session.several)) {
            // Without any it closes by itself.
            Some((Find::History, _)) if !Panel::History.is_open() => self.end(),
            Some((Find::History, _)) => self.request(Find::History, true),
            Some((_, true)) => self.request(Find::Clickable, true),
            _ => {}
        }
    }

    /// Something of ours was clicked.
    fn clicked(&mut self) {
        let click = self.overlay.take_click();
        let Some(r) = &mut self.running else { return self.hide_message() };
        let step = self.config.scroll_step;
        if let (Some(Under::Hint(from)), Some((over, at))) = (click.pick, click.dropped) {
            let effect = r.session.drop_hint(from, over, at);
            self.log("a hint was dragged");
            if let Some(effect) = effect {
                self.apply(effect);
            }
            return;
        }
        let mut mods = keyboard::mods();
        let pick = match (click.pick, &r.session.mode) {
            // As any key does.
            (_, Mode::Help(_)) => Under::Key(Key::Escape, false),
            (Some(pick), _) => pick,
            (None, _) if click.inside => return,
            (None, _) => return self.clicked_elsewhere(),
        };
        if click.other {
            // Of an item. In other lists Shift can mean to close a window.
            if !matches!(pick, Under::Hint(_) | Under::Match(_)) {
                return;
            }
            mods.shift = true;
        }
        // The keys of mouse mode are about the place where the mouse was before it came here.
        if matches!(r.session.mode, Mode::Mouse) {
            let result = action::move_to(self.left_at);
            self.report("mouse", result);
        }
        self.log("clicked with the mouse");
        if let Some(effect) = self.running.as_mut().and_then(|r| r.session.pick(pick, mods, step)) {
            self.apply(effect);
        }
    }

    /// The panel that is showing, if it is one that the dock opens.
    fn panel_showing(&self) -> Option<Command> {
        match self.running.as_ref()?.session.mode {
            Mode::Controls(_) => Some(Command::Controls),
            Mode::Today(_) => Some(Command::Today),
            Mode::Load(_) => Some(Command::Load),
            _ => None,
        }
    }

    /// The user goes on in the window without us.
    fn clicked_elsewhere(&mut self) {
        let Some(r) = &self.running else { return };
        if !r.session.closes_on_click() {
            return;
        }
        if r.session.sticks_to_places() && r.session.several {
            return self.scrolled(); // new hints for what the click leads to
        }
        self.log("clicked elsewhere");
        self.closed = self.panel_showing().map(|p| (p, Instant::now()));
        self.end();
    }

    /// The wheel was turned over something of ours.
    fn turned(&mut self, down: bool, flips: bool) {
        let step = self.config.scroll_step;
        let Some(r) = &mut self.running else { return };
        let effect = match r.session.mode {
            // The mouse goes there, so the next turns reach the window without us.
            Mode::Scroll(_) => {
                if let Some(there) = r.session.scroll_point() {
                    self.apply(Effect::PutMouse(there));
                }
                Some(Effect::ScrollVertical(if down { step } else { -step }))
            }
            Mode::Search(_) | Mode::Switch(_) | Mode::Leader(_) | Mode::Letter { .. } | Mode::SendAway => {
                let key = if down { Key::Down } else { Key::Up };
                r.session.key(Press { key, text: None, mods: Mods::default(), repeat: false }, step)
            }
            Mode::Controls(_) => match self.overlay.under_mouse() {
                Some(Under::Level(what, _)) => r.session.turn(what, down == flips),
                _ => None,
            },
            _ => None,
        };
        if let Some(effect) = effect {
            self.apply(effect);
        }
    }

    /// Decides whether the mouse can click what is showing. Under a mouse that is not moved we would take
    /// it from the app, and a menu that is there only while the mouse is on its button would close.
    fn mouse_moved(&self) {
        let takes = match &self.running {
            None => true,
            Some(_) if self.holding || self.aside.is_some_and(|since| since.elapsed() < ASIDE) => false,
            Some(r) => !r.session.leaves_mouse() || pointer::has_moved(self.left_at, desktop::mouse()),
        };
        self.overlay.take_mouse(takes);
    }

    /// Lets clicks and the wheel through that we are about to send. `watch` ends it.
    fn step_aside(&mut self) {
        self.aside = Some(Instant::now());
        self.overlay.take_mouse(false);
    }

    fn scroll(&mut self, notches: i32, horizontal: bool) {
        let there = self.running.as_ref().and_then(|r| r.session.scroll_point());
        let result = match there.filter(|_| self.overlay.is_at(desktop::mouse())) {
            // The mouse is on our help, and the wheel goes to what is under it.
            Some(there) => {
                // Only if it has to be: the next turn of the wheel comes soon, and is for us again.
                if self.overlay.is_at(there) {
                    self.step_aside();
                }
                action::scroll_at(notches, horizontal, there)
            }
            None => action::scroll(notches, horizontal),
        };
        self.report("scroll", result);
    }

    /// The wheel was turned, so the hints are no longer where their items are.
    fn scrolled(&mut self) {
        let Some(r) = self.running.as_mut().filter(|r| r.session.sticks_to_places()) else { return };
        if r.session.several {
            // Again and again while it turns, so new hints come once it stops. A scan under way is too old.
            r.session.wait_for(0);
            r.started = Instant::now();
            self.overlay.hide();
            unsafe { SetTimer(Some(self.overlay.hwnd), AGAIN_TIMER, AGAIN_MS, None) };
        } else {
            self.log("scrolled");
            self.end();
        }
    }

    /// Never leaves the mouse button pressed.
    fn let_go(&mut self) {
        if std::mem::take(&mut self.holding) {
            self.report("mouse hold", action::hold(false));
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
            r.badges = if r.session.find() == Find::ScrollAreas {
                self.overlay.place(r.target, &rects, mode.labels(), self.config.hint_place.inside(), &|_| true)
            } else {
                let taken = r.picture.take().and_then(|p| p.join().ok()).flatten();
                // The one of a menu that just opened can't be taken before it is there.
                let near = || {
                    let around = scale(r.target, NEAR);
                    let all = rects.iter().copied().reduce(|a, b| a.union(&b))?;
                    let all = Rect::new(all.left - around, all.top - around, all.right + around, all.bottom + around);
                    all.intersect(&desktop::whole_screen())
                };
                let now = || Picture::take(near()?).ok();
                let picture = if self.config.hint_place == Place::Beside { taken.or_else(now) } else { None };
                self.overlay.layout(r.target, &rects, mode.labels(), picture)
            };
        }
        if let Mode::Select(select) = &r.session.mode {
            r.badges = place_words(&self.overlay, r.target, select, self.config.hint_place);
        }
        self.redraw();
    }

    fn watch_mouse(&mut self) {
        self.watching_mouse = self.watching_mouse || desktop::watch_mouse(self.overlay.hwnd, true).is_ok();
    }

    /// The matches of a search: outlines on the screen, and the list with what is typed.
    fn found_items(&self, s: &Session, search: &Search, target: HWND) -> Vec<Item> {
        let c = &self.config;
        let mut items = Vec::new();
        let (matches, selected) = (search.matches(), search.selected());
        for (i, &m) in matches.iter().enumerate() {
            if let Some(e) = s.elements.get(m) {
                let thick = i == selected;
                items.push(Item::Outline { rect: e.rect, color: c.outline_color, thick });
            }
        }
        let launcher = s.find() == Find::Launcher;
        // What is found is not in the window, so the list needs not be there either.
        let centered = matches!(s.find(), Find::Launcher | Find::Palette | Find::Extension | Find::Copied);
        // Besides the results there are what is typed, and two lines of help.
        const OTHER: usize = 3;
        let shown = if centered {
            (c.launch_rows as usize).min(self.overlay.rows_that_fit(target).saturating_sub(OTHER)).max(1)
        } else {
            c.bar_rows as usize
        };
        let from_below = if centered { c.list_place == ListPlace::Dock && c.dock != Shown::Never && c.dock_place == Edge::Bottom } else { c.bar_place == BarPlace::Bottom };
        let first = selected.saturating_sub(shown - 1);
        let mut rows: Vec<_> = matches
            .iter()
            .enumerate()
            .skip(first)
            .take(shown)
            .map(|(i, &m)| Row {
                icon: match s.run_of(m) {
                    None => Icon::None,
                    Some(Run::Window(id) | Run::Tab { window: id, .. }) => self.icon(Of::window(id), target),
                    Some(Run::Menu(_)) => self.icon(Of::window(target.0 as isize), target),
                    Some(Run::Line(_) | Run::Sum | Run::File(_) | Run::Copied(_)) => Icon::None,
                    Some(Run::Command(_) | Run::Sequence(_) | Run::Extension(_) | Run::Timer | Run::Link(_) | Run::Snippet(_)) => self.icon(Of::Ours, target),
                    Some(Run::App { index, .. }) => self.icon(Of::App(index), target),
                    Some(Run::Page(_) | Run::Power(_)) => self.icon(Of::Settings, target),
                },
                note: match s.run_of(m) {
                    Some(Run::Copied(id)) => self.copied.as_ref().map(|c| c.age(id)).unwrap_or_default().into(),
                    _ => s.note(m).into(),
                },
                text: match s.run_of(m) {
                    Some(Run::Sum) => format!("=  {}", search.answer()),
                    _ => s.item_name(m).to_string(),
                },
                pick: Some(Under::Match(i)),
                selected: i == selected,
                ..Default::default()
            })
            .collect();
        let own = self.extension.as_ref().filter(|_| s.find() == Find::Extension).map(|e| e.name.as_str());
        let prompt = match (search.query(), matches.len()) {
            ("", 0) if own.is_some() && !extension_host::is_busy() => format!("/  {}   (nothing found)", own.unwrap_or("")),
            ("", _) if own.is_some() => format!("/  {}{}", own.unwrap_or(""), if extension_host::is_busy() { " …" } else { "" }),
            ("", 0) if s.find() == Find::Copied => "/  nothing was copied yet".to_string(),
            ("", _) if s.find() == Find::Copied => "/  paste something copied before".to_string(),
            ("", _) if launcher => "/  an app, window, file or action, or a sum such as 15% of 80".to_string(),
            ("", _) if search.lists_all() => "/  type the name of a window or action".to_string(),
            ("", _) => "/  type a name, Enter to click".to_string(),
            (q, 0) => format!("/{q}   (no match)"),
            (q, n) => format!("/{q}   ({n})"),
        };
        // What is typed stays at the edge that doesn't move, and the list grows away from it.
        let at = if from_below { rows.len() } else { 0 };
        rows.insert(at, Row { text: prompt, dim: search.query().is_empty(), ..Default::default() });
        let on_app = matches.get(selected).is_some_and(|&m| matches!(s.run_of(m), Some(Run::App { .. })));
        if on_app && launcher {
            rows.extend(launcher::HELP.map(|text| Row { text: text.into(), dim: true, ..Default::default() }));
        }
        if let Some(run @ (Run::Copied(_) | Run::Snippet(_))) = matches.get(selected).and_then(|&m| s.run_of(m)) {
            let lines = if matches!(run, Run::Copied(_)) { 2 } else { 1 };
            rows.extend(launcher::HELP_COPIED.iter().take(lines).map(|&text| Row { text: text.into(), dim: true, ..Default::default() }));
        }
        if let Some(Run::File(_)) = matches.get(selected).and_then(|&m| s.run_of(m)) {
            rows.extend(launcher::HELP_FILE.map(|text| Row { text: text.into(), dim: true, ..Default::default() }));
        }
        if let Some(Run::Line(line)) = matches.get(selected).and_then(|&m| s.run_of(m)) {
            let does = extension_host::line(line).map(|l| l.does).unwrap_or_default();
            let help: Vec<_> = ["Enter", "Shift+Enter"].iter().zip(&does).filter_map(|(key, does)| Some(format!("{key}  {}", does.as_ref()?.label()))).collect();
            if !help.is_empty() {
                rows.push(Row { text: help.join("    "), dim: true, ..Default::default() });
            }
        }
        items.extend(if centered { self.overlay.finder(target, rows, shown + OTHER) } else { self.overlay.bar(target, rows) });
        items
    }

    /// Windows shows notifications above all windows, ours too, so their hints are in a list next to them.
    fn notification_items(&self, s: &Session, target: HWND) -> Vec<Item> {
        let mut items = match &s.mode {
            Mode::Hints { names: Some(search), .. } if !search.query().is_empty() => self.found_items(s, search, target),
            Mode::Search(search) => self.found_items(s, search, target),
            Mode::Hints { mode, .. } => {
                let title = match mode.action() {
                    Action::Click if s.find() == Find::HiddenIcons => "Click an icon next to the clock",
                    Action::Click if s.find() == Find::History => "Click in the last notifications",
                    Action::Click => "Click in the notification",
                    Action::DoubleClick => "Double-click",
                    Action::RightClick => "Right-click",
                    _ => "Drag from one to another",
                };
                let open = mode.labels().iter().zip(&s.elements).enumerate().filter(|(_, (l, _))| l.starts_with(mode.typed()));
                let mut rows = vec![Row { text: title.into(), dim: true, ..Default::default() }];
                rows.extend(open.map(|(i, (label, e))| Row {
                    key: label.clone(),
                    pick: Some(Under::Hint(i)),
                    // Its buttons are below each notification.
                    text: if s.find() == Find::History && e.kind == BUTTON { "      " } else { "" }.chars().chain(e.name.lines().next().unwrap_or_default().chars().take(60)).collect(),
                    ..Default::default()
                }));
                self.overlay.list(target, rows).into_iter().collect()
            }
            _ => vec![],
        };
        if s.find() == Find::History {
            return items; // `clear_of_history` does the rest
        }
        let near = s.elements.iter().map(|e| e.rect).reduce(|a, b| a.union(&b));
        // The list of Windows with the icons that don't fit can be seen, the taskbar can't.
        let (near, of) = match desktop::hidden_icons() {
            Some(list) if s.find() == Find::HiddenIcons => (window_rect(list).ok(), Some(list)),
            _ => (near, desktop::notifications().first().copied()),
        };
        let screen = of.and_then(|h| desktop::screen_of(h).ok());
        if let (Some(near), Some(screen)) = (near, screen) {
            put_beside(&mut items, near, screen, scale(target, 8));
        }
        items
    }

    /// Windows shows its list of notifications above our lists, so those go next to it.
    fn clear_of_history(&self, items: &mut [Item], target: HWND) {
        let Some(panel) = desktop::history() else { return };
        if let (Ok(near), Ok(screen)) = (window_rect(panel), desktop::screen_of(panel)) {
            put_beside(items, near, screen, scale(target, 8));
        }
    }

    fn redraw(&mut self) {
        let Some(leaves) = self.running.as_ref().map(|r| r.session.leaves_mouse()) else { return };
        if !self.overlay.is_shown() || leaves && !self.leaves_mouse {
            self.left_at = desktop::mouse();
        }
        self.leaves_mouse = leaves;
        if self.running.as_ref().is_some_and(|r| r.session.peeking) {
            return self.overlay.hide();
        }
        self.draw_mode();
        let marked = self.running.as_ref().and_then(|r| if let Mode::Dock(go) | Mode::DockMenu(Menu { go, .. }) = r.session.mode { Some(go) } else { None });
        self.dock.iter().for_each(|d| d.select(marked));
        if self.running.is_some() {
            self.watch_mouse();
            self.mouse_moved();
        }
    }

    fn draw_mode(&mut self) {
        self.look_for_files();
        let Some(r) = &self.running else { return };
        let (s, target) = (&r.session, r.target);
        let c = &self.config;
        let mut items = match &s.mode {
            Mode::Scanning(..) => return,
            Mode::Hints { .. } | Mode::Search(_) if matches!(s.find(), Find::Notifications | Find::History) || s.find() == Find::HiddenIcons && taskbar::is_unseen() => self.notification_items(s, target),
            Mode::Hints { mode, names, .. } => {
                let fill = match mode.action() {
                    Action::Click => c.click_color,
                    Action::DoubleClick => c.double_color,
                    Action::RightClick => c.right_color,
                    _ => c.drag_color,
                };
                let mut items = Vec::new();
                if mode.action() == Action::Report {
                    items.extend(self.overlay.line(target, hints::HELP_REPORT));
                }
                if let Some(from) = mode.drag_from() {
                    items.push(Item::Outline { rect: s.elements[from].rect, color: fill, thick: true });
                }
                let search = names.as_ref().filter(|n| !n.query().is_empty());
                if let Some(search) = search {
                    items.extend(self.found_items(s, search, target));
                }
                let mut shown = vec![search.is_none(); r.badges.len()];
                for &m in search.map_or(&[][..], |s| s.matches()) {
                    if let Some(shown) = shown.get_mut(m) {
                        *shown = true;
                    }
                }
                let open = mode.labels().iter().zip(&r.badges).zip(shown).enumerate();
                let open = open.filter(|(_, ((l, _), shown))| *shown && l.starts_with(mode.typed()));
                items.extend(open.map(|(i, ((label, &spot), _))| Item::Badge {
                    pick: Under::Hint(i),
                    spot,
                    text: label.clone(),
                    typed: mode.typed().len(),
                    fill,
                }));
                items
            }
            Mode::Select(select) => {
                let outline = |rect, thick| Item::Outline { rect, color: c.outline_color, thick };
                let mut items: Vec<_> = select.open_line().map(|r| outline(r, false)).into_iter().collect();
                items.extend(select.matches().map(|r| outline(r, false)));
                items.extend(select.from().map(|r| outline(r, true)));
                // The hints are drawn over it, and it keeps off the line that is being read.
                if let Some(Ok(mut help)) = select.help().map(|h| self.overlay.line(target, &h)) {
                    if let (Item::Panel { rect, .. }, Some(line)) = (&mut help, select.open_line()) {
                        let gap = 2 * line.height();
                        let busy = Rect::new(line.left, line.top - gap, line.right, line.bottom + gap);
                        if rect.intersect(&busy).is_some() {
                            let height = rect.height();
                            let top = if busy.top - height > desktop::whole_screen().top { busy.top - height } else { busy.bottom };
                            (rect.top, rect.bottom) = (top, top + height);
                        }
                    }
                    items.push(help);
                }
                let typed = select.typed();
                let open = select.hints().iter().zip(&r.badges).enumerate().filter(|(_, (h, _))| h.label.starts_with(typed));
                items.extend(open.map(|(i, (h, &spot))| Item::Badge { spot, text: h.label.clone(), typed: typed.len(), fill: c.click_color, pick: Under::Hint(i) }));
                items
            }
            Mode::Grid(_) | Mode::Area(_) | Mode::Drop { .. } | Mode::Missing(_) | Mode::Part => {
                let whole = grid::Grid::new(s.window());
                let (grid, help) = match &s.mode {
                    Mode::Part => (&whole, grid::HELP_PART),
                    Mode::Missing(grid) => (grid, grid::HELP_MISSING),
                    Mode::Grid(grid) => (grid, grid::HELP),
                    Mode::Drop { grid, .. } => (grid, grid::HELP_DROP),
                    Mode::Area(area) => (&area.grid, if area.start.is_some() { grid::HELP_AREA_END } else { grid::HELP_AREA }),
                    _ => return,
                };
                /// Smaller parts are not worth a line around them.
                const SMALL: i32 = 8;
                let cells = grid.cells();
                let mut items = vec![];
                if cells[0].width() >= SMALL && cells[0].height() >= SMALL {
                    items.extend(cells.map(|rect| Item::Outline { rect, color: c.outline_color, thick: false }));
                }
                items.push(Item::Outline { rect: grid.area(), color: c.outline_color, thick: true });
                let labels = grid::KEYS.map(String::from);
                let badges = self.overlay.centered(target, &cells, &labels).unwrap_or_default();
                let badge = |(spot, key): (hints::Spot, char)| {
                    Item::Badge { spot, text: key.into(), typed: 0, fill: c.click_color, pick: Under::Key(Key::Letter(key), false) }
                };
                items.extend(badges.into_iter().zip(grid::KEYS).map(badge));
                if let Ok(mut help) = self.overlay.line(target, help) {
                    // It could cover the place that is looked for.
                    if !grid.is_whole() {
                        if let Ok(screen) = desktop::screen_of(target) {
                            put_beside(std::slice::from_mut(&mut help), grid.area(), screen, scale(target, 8));
                        }
                    }
                    items.push(help);
                }
                if let Mode::Area(area) = &s.mode {
                    if area.start.is_some() {
                        items.push(Item::Outline { rect: area.area(), color: c.right_color, thick: true });
                    }
                }
                items
            }
            Mode::Search(search) => self.found_items(s, search, target),
            Mode::Scroll(area) => {
                let outline = |rect, thick| Item::Outline { rect, color: c.outline_color, thick };
                let mut items = vec![];
                let many = s.elements.len() > 1;
                if many {
                    let rects: Vec<_> = s.elements.iter().map(|e| e.rect).take(9).collect();
                    items.extend(rects.iter().map(|&rect| outline(rect, false)));
                    let numbers: Vec<_> = (1..=rects.len()).map(|n| n.to_string()).collect();
                    let badges = self.overlay.place(target, &rects, &numbers, c.hint_place.inside(), &|_| true);
                    let badges = badges.into_iter().zip(numbers).zip(1..);
                    items.extend(badges.map(|((spot, text), n)| {
                        Item::Badge { spot, text, typed: 0, fill: c.click_color, pick: Under::Key(Key::Digit(n), false) }
                    }));
                }
                items.push(outline(s.scroll_area(*area), true));
                items.extend(self.overlay.line(target, if many { scroll::HELP_MANY } else { scroll::HELP }));
                items
            }
            Mode::Leader(group) => {
                let row = |(info, key): (&crate::commands::Info, char)| Row {
                    key: key.to_string(),
                    text: info.label.to_string(),
                    ..Default::default()
                };
                let mut rows: Vec<_> = s.keys.group(*group).map(row).collect();
                if let Some(last) = s.keys.first(*group).checked_sub(1) {
                    rows[last].line = true;
                }
                if *group == Group::Main {
                    let own = |s: &Sequence| Row { key: s.key.into(), text: s.name.clone(), ..Default::default() };
                    rows.extend(c.sequences.iter().map(own));
                }
                if *group == Group::Desktops {
                    let all = Desktops::read();
                    rows.extend((0..s.desktops).map(|i| Row {
                        key: (i + 1).to_string(),
                        text: all.name(i),
                        selected: i == all.current && s.row.is_none(),
                        ..Default::default()
                    }));
                }
                rows.push(Row { key: "?".into(), text: "All keys".into(), ..Default::default() });
                rows.iter_mut().enumerate().for_each(|(i, row)| row.pick = Some(Under::Row(i)));
                if let Some(row) = s.row.and_then(|r| rows.get_mut(r)) {
                    row.selected = true;
                }
                if *group == Group::Main && !s.dock.is_empty() {
                    rows.push(Row { text: dock::HELP_LEADER.into(), dim: true, ..Default::default() });
                }
                if *group == Group::Desktops {
                    let text = "With Shift, a number takes this window along".into();
                    rows.push(Row { text, dim: true, ..Default::default() });
                }
                self.overlay.columns(target, rows).unwrap_or_default()
            }
            Mode::Help(_) => {
                // Large letters would not fit on the screen.
                const LARGEST: i32 = 14;
                const ROOMIEST: i32 = 12;
                let (bar_font_size, bar_spacing) = (c.bar_font_size.min(LARGEST), c.bar_spacing.min(ROOMIEST));
                let small = Config { bar_font_size, bar_spacing, ..c.clone() };
                self.overlay.set_look(&small);
                let columns = help::columns(help::sections(c), 4).into_iter().map(|sections| {
                    let mut rows = vec![];
                    for s in sections {
                        if !rows.is_empty() {
                            rows.push(Row::default());
                        }
                        rows.push(Row { text: s.title, dim: true, ..Default::default() });
                        rows.extend(s.rows.into_iter().map(|(key, text)| Row { key, text, ..Default::default() }));
                    }
                    rows
                });
                let drawn = self.overlay.sheet(target, columns.collect()).and_then(|i| self.overlay.draw(target, i));
                self.overlay.set_look(&self.config);
                self.report("help", drawn);
                return;
            }
            Mode::GiveKey(index) => {
                let rect = s.elements[*index].rect;
                let mut items = vec![Item::Outline { rect, color: c.outline_color, thick: true }];
                let ask = "Press a letter or 1-9: it will always be the hint of this item    Backspace  take it away    Esc";
                items.extend(self.overlay.line(target, ask));
                items
            }
            Mode::SendAway => {
                let all = Desktops::read();
                let mut rows = vec![Row { text: "Send this window to".into(), dim: true, ..Default::default() }];
                rows.extend((0..s.desktops).map(|i| Row {
                    key: (i + 1).to_string(),
                    text: all.name(i),
                    note: if i == all.current { "here".into() } else { Default::default() },
                    selected: s.row == Some(i),
                    pick: Some(Under::Row(i)),
                    ..Default::default()
                }));
                self.overlay.columns(target, rows).unwrap_or_default()
            }
            &Mode::Letter { of, set } => {
                let ask = match (of, set) {
                    (Slot::Mark, true) => "Type a letter for this window",
                    (Slot::Mark, false) => "Type the letter of a window",
                    (Slot::Scene, true) => "Type a letter for where all windows are now",
                    (Slot::Scene, false) => "Type the letter of a window layout",
                };
                let mut rows = vec![Row { text: ask.into(), dim: true, ..Default::default() }];
                let known: Vec<(char, Icon, String)> = match of {
                    Slot::Mark => self.existing_marks().into_iter().map(|(l, w)| (l, self.icon(Of::window(w.0 as isize), target), desktop::title(w))).collect(),
                    Slot::Scene => s.scenes.iter().map(|&l| (l, Icon::None, self.scenes.describe(l))).collect(),
                };
                let free = ('A'..='Z').find(|l| set && known.iter().all(|k| k.0 != *l));
                let blank = known.iter().any(|k| !matches!(k.1, Icon::None));
                rows.extend(known.into_iter().map(|(letter, icon, text)| Row { line: false, note: "".into(), level: None,
                    key: letter.to_string(),
                    icon,
                    pick: Some(Under::Key(Key::Letter(letter), false)),
                    text: text.chars().take(60).collect(),
                    selected: s.row.is_some_and(|r| s.saved(of).get(r) == Some(&letter)),
                    dim: false,
                }));
                // For the mouse, as any letter can be typed.
                rows.extend(free.map(|letter| Row {
                    key: letter.to_string(),
                    icon: if blank { Icon::Blank } else { Icon::None },
                    text: "is free".into(),
                    pick: Some(Under::Key(Key::Letter(letter), false)),
                    ..Default::default()
                }));
                self.overlay.columns(target, rows).unwrap_or_default()
            }
            Mode::Ask(power) => {
                let name = launcher::POWER.iter().find(|p| p.1 == *power).map_or("", |p| p.0);
                // Where the launcher was, as it asks for that.
                let text = format!("{name}?  All apps will close    Enter  yes    Esc");
                self.overlay.sheet(target, vec![vec![Row { text, ..Default::default() }]]).unwrap_or_default()
            }
            Mode::Dock(_) => self.overlay.line(target, dock::HELP).into_iter().collect(),
            Mode::Load(panel) => {
                let line = |l: &load::Line| Row { text: l.text.clone(), note: l.note.clone().into(), level: l.percent.map(|p| (p, true)), ..Default::default() };
                let app = |(i, a): (usize, &load::App)| Row {
                    key: (i + 1).to_string(),
                    text: a.name.chars().take(30).collect(),
                    note: a.needs().into(),
                    selected: Some(&a.program) == panel.selected.as_ref(),
                    pick: Some(Under::Key(Key::Digit(i as u8 + 1), false)),
                    ..Default::default()
                };
                let mut rows: Vec<_> = panel.lines.iter().map(line).collect();
                rows.last_mut().into_iter().for_each(|r| r.line = true);
                rows.extend(panel.apps.iter().enumerate().map(app));
                let help = match panel.app().filter(|_| panel.asks) {
                    Some(a) => format!("Close {}?    Enter  yes    Esc  no", a.name.chars().take(30).collect::<String>()),
                    None => load::HELP.into(),
                };
                rows.push(Row { text: help, dim: !panel.asks, ..Default::default() });
                match self.clicked {
                    Some(place) => self.overlay.beside(target, rows, place).unwrap_or_default(),
                    None => self.overlay.columns(target, rows).unwrap_or_default(),
                }
            }
            Mode::Controls(panel) => {
                let foot = [panel.about.clone(), controls::HELP.into()].into_iter().filter(|t| !t.is_empty()).collect();
                let mut rows = controls::rows(&panel.controls);
                rows.iter_mut().flatten().for_each(|t| t.selected = t.pick == Some(Under::Tile(panel.selected)));
                self.overlay.board(target, rows, foot, self.clicked).ok().map(|b| b.0).into_iter().collect()
            }
            Mode::Today(panel) => {
                let board = |with_month| self.overlay.board(target, panel.rows(with_month), vec![panel.help().into()], self.clicked).ok();
                board(true).filter(|b| b.1).or_else(|| board(false)).map(|b| b.0).into_iter().collect()
            }
            Mode::DockMenu(menu) => {
                let title = Row { text: menu.name.chars().take(50).collect(), dim: true, line: true, ..Default::default() };
                let entry = |(i, e): (usize, &dock_menu::Entry)| Row {
                    key: e.key.label().map(String::from).unwrap_or_default(),
                    text: e.text.clone(),
                    selected: menu.selected == Some(i),
                    pick: Some(Under::Key(e.key, false)),
                    ..Default::default()
                };
                let rows = [title].into_iter().chain(menu.entries.iter().enumerate().map(entry)).collect();
                match self.dock.as_ref().and_then(|d| d.place_of(menu.go)) {
                    Some(place) => self.overlay.beside(target, rows, place).unwrap_or_default(),
                    None => self.overlay.columns(target, rows).unwrap_or_default(),
                }
            }
            Mode::Switch(switcher) => {
                const SHOWN: usize = 20;
                let first = switcher.selected.saturating_sub(SHOWN - 1);
                let windows = switcher.windows.iter().enumerate().skip(first).take(SHOWN);
                let help = Row { text: switcher.help(), dim: true, ..Default::default() };
                let rows = windows.map(|(i, w)| Row { line: false, note: "".into(), level: None,
                    key: w.letter.unwrap_or('-').to_string(),
                    icon: self.icon(Of::window(w.id), target),
                    pick: Some(Under::Window(i)),
                    text: w.name.clone(),
                    selected: i == switcher.selected,
                    dim: w.closing,
                });
                self.overlay.columns(target, rows.chain([help]).collect()).unwrap_or_default()
            }
            &Mode::Adjust { resizable } => {
                let text = if resizable { adjust::HELP } else { adjust::HELP_FIXED };
                self.overlay.line(target, text).into_iter().collect()
            }
            Mode::Mouse => {
                let text = if self.holding { "Mouse:  the button is down   V  let go   Esc" } else { mouse::HELP };
                self.overlay.line(target, text).into_iter().collect()
            }
        };
        self.clear_of_history(&mut items, target);
        if let Err(e) = self.overlay.draw(target, items) {
            self.log(&format!("overlay failed: {e}"));
            self.end();
        }
    }

    /// True if these are hints for a notification and it is no longer there. They close by themselves,
    /// and a click would reach whatever is behind.
    fn is_gone(&self, at: (i32, i32)) -> bool {
        let of_notification = self.running.as_ref().is_some_and(|r| r.session.find() == Find::Notifications);
        of_notification && !desktop::notifications().iter().any(|&h| desktop::is_on_top(h, at))
    }

    /// A button of a notification leaves the taskbar with the focus. Gives it back to the window the
    /// user was in, unless the button opened something.
    fn go_back(&mut self) {
        let Some((window, since)) = self.leaving else { return self.stop_going_back() };
        if since.elapsed() < RETURN_TIMEOUT && !desktop::notifications().is_empty() {
            return; // it may have a text to type or a menu
        }
        self.stop_going_back();
        if desktop::notifications().is_empty() && desktop::is_nothing_active() && desktop::exists(window) {
            let result = desktop::focus(window);
            self.log(&format!("back to the window {result:?}"));
        }
    }

    /// To the window, the text field and the place of the mouse from before the click.
    fn come_back(&mut self) {
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), COME_BACK_TIMER) };
        let Some((mouse, clicked)) = self.coming_back.take() else { return };
        // Unless the user is doing something else already.
        if self.running.is_some() {
            return;
        }
        self.places.return_to_kept();
        if !pointer::has_moved(clicked, desktop::mouse()) {
            self.report("mouse", action::move_to(mouse));
        }
        self.log("came back");
    }

    fn stop_going_back(&mut self) {
        self.leaving = None;
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), RETURN_TIMER) };
    }

    /// Drops the hints when the user switches windows or a scan hangs.
    fn watch(&mut self) {
        if self.aside.is_some_and(|since| since.elapsed() >= ASIDE) {
            self.aside = None;
            self.mouse_moved();
        }
        if self.drop_closed() {
            return;
        }
        let Some(r) = &self.running else { return };
        if let Some((since, from)) = r.arriving {
            return self.arrive(since, from);
        }
        let waiting = matches!(r.session.mode, Mode::Scanning(_));
        let moved_on = if let Some(panel) = r.panel {
            // It takes the focus when it opens, and closes if the user goes elsewhere.
            !waiting && !panel.is_open()
        } else {
            !desktop::is_active(r.target)
        };
        let stuck = waiting && r.started.elapsed() > SCAN_TIMEOUT;
        if moved_on {
            self.log("window changed");
            self.end();
        } else if stuck {
            self.apply(Effect::Fail("This window is not responding"));
        } else if !matches!(r.session.mode, Mode::Scanning(_))
            && r.session.find() == Find::Notifications
            && desktop::notifications().is_empty()
        {
            self.apply(Effect::Fail(GONE));
        }
    }

    /// Takes windows out of the switcher that were closed. True if there were any.
    fn drop_closed(&mut self) -> bool {
        let Some(r) = &mut self.running else { return false };
        let Mode::Switch(switcher) = &mut r.session.mode else { return false };
        if !switcher.keep(|id| desktop::is_shown(HWND(id as _))) {
            return false;
        }
        self.drop_from_list(|_| true);
        true
    }

    fn drop_from_list(&mut self, stays: impl Fn(isize) -> bool) {
        let Some(Mode::Switch(switcher)) = self.running.as_mut().map(|r| &mut r.session.mode) else { return };
        switcher.keep(stays);
        if switcher.windows.is_empty() {
            self.end();
        } else {
            self.redraw();
        }
    }

    /// Goes on once the window is in front that something is dragged to.
    fn arrive(&mut self, since: Instant, from: (i32, i32)) {
        let Some(r) = &mut self.running else { return };
        if desktop::is_active(r.target) && !desktop::is_minimized(r.target) {
            r.arriving = None;
            let Ok(window) = window_rect(r.target) else { return self.end() };
            // One that is maximized reaches over the edge of its screen.
            let screen = desktop::screen_of(r.target).unwrap_or(window);
            let effects = r.session.aim(window.intersect(&screen).unwrap_or(window), from, self.config.scroll_step);
            effects.into_iter().for_each(|e| self.apply(e));
        } else if since.elapsed() > ARRIVE_TIMEOUT {
            self.apply(Effect::Fail("That window did not come to the front"));
        }
    }

    /// Also closes the panel of Windows that was opened for the hints.
    fn end_with_panel(&mut self) {
        let Some((panel, target)) = self.running.as_ref().map(|r| (r.panel, r.target)) else { return };
        self.end();
        match panel.filter(|p| p.is_open()) {
            Some(Panel::Icons) => self.report("window", desktop::focus(target)),
            Some(Panel::History) => self.report("key", action::press_escape()),
            None => {}
        }
    }

    fn end(&mut self) {
        extension_host::close_list();
        self.let_go();
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), AGAIN_TIMER) };
        self.running = None;
        self.controls = None;
        self.today = None;
        self.clicked = None;
        self.load = None;
        self.finder = None;
        self.opening = None;
        self.look_at_taskbar();
        if std::mem::take(&mut self.watching_mouse) {
            self.report("mouse", desktop::watch_mouse(self.overlay.hwnd, false));
        }
        self.overlay.hide();
        self.keyboard.release();
        self.dock.iter_mut().for_each(|d| d.settle(&self.icons));
        if self.hint_letters.changed || self.usage.changed || self.habits.changed {
            unsafe { SetTimer(Some(self.overlay.hwnd), SAVE_TIMER, SAVE_MS, None) };
        }
        let _ = unsafe { KillTimer(Some(self.overlay.hwnd), WATCH_TIMER) };
    }

    /// Shows a text for a moment. Does not capture keys.
    fn message(&mut self, target: HWND, text: &str) {
        if let Err(e) = self.overlay.message(target, text) {
            return self.log(&format!("message failed: {e}"));
        }
        self.overlay.take_mouse(true); // a click takes it away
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

fn put_beside(items: &mut [Item], near: Rect, screen: Rect, gap: i32) {
    for item in items {
        if let Item::Panel { rect, .. } = item {
            *rect = arrange::beside((rect.width(), rect.height()), near, screen, gap);
        }
    }
}

/// Called by Windows on our own thread, while it waits for messages.
unsafe extern "system" fn active_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_ACTIVE, WPARAM(0), LPARAM(0));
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
