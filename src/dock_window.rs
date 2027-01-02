//! The window of the dock: reserves its strip of the screen, follows what changes, and draws. What is on it and where
//! is decided in `dock.rs`.

use crate::canvas::{Canvas, Image};
use crate::config::Config;
use crate::dock::{self, Edge, Go, Item, Names, Numbers, Part, Placed, Shown, Style};
use crate::extension::Tone;
use crate::icons::{Icons, Of};
use crate::model::Rect;
use crate::now::Now;
use crate::overlay::{blend, color, hint_of, present, text_size, to_windows, wide};
use crate::virtual_desktop::{Desktops, Locator};
use crate::load_host::Meter;
use crate::commands::Command;
use crate::signs::Signs;
use crate::signs_host::{Wanted, Watch};
use crate::{action, apps, desktop, extension_host, load, now_host, timer, tray_icons};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, ReleaseCapture, SetCapture, TrackMouseEvent, HKL, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the UI thread: an item was clicked, see `Dock::take_click`.
/// `wParam` is 1 for the right button.
pub const MSG_DOCK_CLICKED: u32 = WM_APP + 71;
/// Posted to the UI thread: names of apps were found.
pub const MSG_DOCK_NAMES: u32 = WM_APP + 72;
/// Posted to the UI thread: the mouse touched the edge where the dock hides, see `Dock::peek`.
pub const MSG_DOCK_TOUCHED: u32 = WM_APP + 73;
/// Posted to the UI thread: something may have been dragged past its neighbour, see `Dock::drag`.
pub const MSG_DOCK_DRAGGED: u32 = WM_APP + 74;
/// The mouse left the dock. A moment later it hides, or a small slip of the hand would do it.
pub const LEFT_TIMER: usize = 22;
const LEFT_MS: u32 = 150;
/// Something happened to windows or screens. A moment later, as more of it mostly follows.
pub const SOON_TIMER: usize = 21;
const SOON_MS: u32 = 60;
/// Nobody tells about the language, the desktop, the battery and the time, so they are looked at. That takes some microseconds.
pub const TICK_TIMER: usize = 20;
const TICK_MS: u32 = 500;
/// Processor and memory are looked at every so many ticks.
const LOAD_TICKS: u32 = 5;
/// What Windows tells a bar at the edge of the screen.
const MSG_EDGE: u32 = WM_APP + 70;

/// Sizes at 100%.
const PAD: i32 = 7;
const MODERN_PAD: i32 = 9;
const SIGN_PAD: i32 = 5;
/// The rings for processor and memory, and the lines under what is open.
const RING: i32 = 14;
const LINE: i32 = 14;
const ACTIVE_LINE: i32 = 22;
const GAP: i32 = 5;
/// A desktop, and the space around it that can be clicked.
const DOT: i32 = 10;
const DOT_SPACE: i32 = 26;
/// The widest text of a window.
const APP_WIDTH: i32 = 120;
const TITLE_WIDTH: i32 = 200;

static SHELL_HOOK: LazyLock<u32> = LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) });
/// Explorer was started again, and forgot the strip.
static TASKBAR_CREATED: LazyLock<u32> = LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });

#[derive(Default)]
struct Scene {
    /// On the screen.
    area: Rect,
    /// What is left of it while it hides. It can't be seen, but the mouse can touch it.
    edge: Rect,
    hides: bool,
    items: Vec<(Placed, Option<Arc<Image>>)>,
    look: Config,
    dpi: i32,
    font: HFONT,
    /// Of Windows, with its pictures for network, volume and battery.
    sign_font: HFONT,
    signs: Signs,
    hover: Option<Go>,
    selected: Option<Go>,
    click: Option<Go>,
    /// What the mouse went down on, while it is down, and where the mouse is.
    pressed: Option<Go>,
    mouse_x: i32,
    /// It has changed places, so letting go is no click.
    dragged: bool,
    /// Processor and memory in percent.
    load: Option<(u8, u8)>,
}

thread_local! {
    static SCENE: RefCell<Scene> = RefCell::default();
    /// Set by Windows' messages, for the next look.
    static MOVED: Cell<bool> = const { Cell::new(false) };
    static FORGOTTEN: Cell<bool> = const { Cell::new(false) };
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

/// Windows that flash because they want the user, the last one at the end, with the desktop of those that are not on this
/// one. Until the user goes there.
static WAITING: Mutex<Vec<(isize, Option<usize>)>> = Mutex::new(vec![]);

fn waiting_list() -> MutexGuard<'static, Vec<(isize, Option<usize>)>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The window that asked last.
pub fn waiting() -> Option<HWND> {
    let mut all = waiting_list();
    all.retain(|w| desktop::exists(HWND(w.0 as _)));
    all.last().map(|w| HWND(w.0 as _))
}

/// Returns whether that is new.
fn wants_user(window: isize) -> bool {
    let hwnd = HWND(window as _);
    if hwnd == desktop::active() || !desktop::exists(hwnd) || waiting_list().iter().any(|w| w.0 == window) {
        return false;
    }
    waiting_list().push((window, None));
    if !desktop::window_list().contains(&hwnd) {
        // The shell knows its desktop, and must not be waited for here.
        let ui_thread = unsafe { GetCurrentThreadId() };
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let place = Locator::new().ok().and_then(|l| l.desktop_of(HWND(window as _)));
            waiting_list().iter_mut().filter(|w| w.0 == window).for_each(|w| w.1 = place);
            let _ = unsafe { PostThreadMessageW(ui_thread, MSG_DOCK_NAMES, WPARAM(0), LPARAM(0)) };
        });
    }
    true
}

/// What has to be looked at again and again.
#[derive(Clone, Debug, Default, PartialEq)]
struct Status {
    desktops: (usize, usize),
    now: Option<Now>,
    /// Of the timer.
    left: String,
    signs: Signs,
    language: Option<String>,
    date: String,
    time: String,
}

/// A window with its process, as Windows gives the number of a closed one to another.
type Id = (isize, u32);

pub struct Dock {
    hwnd: HWND,
    shown: Shown,
    reserved: bool,
    /// Above everything until the leader key is done.
    raised: bool,
    /// The mouse is on it. Only where it hides otherwise.
    peeked: bool,
    numbers: Numbers,
    /// The window of each pinned app that is open.
    held: Vec<Option<isize>>,
    status: Status,
    meter: Meter,
    signs: Watch,
    ticks: u32,
    /// None while a name is being looked for.
    names: HashMap<Id, Option<String>>,
    found: Receiver<(Id, String)>,
    finder: Sender<(Id, String)>,
}

impl Dock {
    pub fn new(config: &Config) -> Result<Self> {
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let name = w!("wJumpDock");
            let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance, lpszClassName: name, ..Default::default() };
            RegisterClassW(&class);
            let style = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            CreateWindowExW(style, name, w!("wJump dock"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)?
        };
        let (finder, found) = channel();
        let mut dock = Self {
            hwnd,
            shown: config.dock,
            reserved: false,
            raised: false,
            peeked: false,
            numbers: Numbers::default(),
            held: vec![],
            status: Status::default(),
            meter: Meter::default(),
            signs: Watch::new(Wanted::default()),
            ticks: 0,
            names: HashMap::new(),
            found,
            finder,
        };
        // Tells about windows that open and close.
        let _ = unsafe { RegisterShellHookWindow(hwnd) };
        dock.set_look(config);
        Ok(dock)
    }

    /// Uses these settings from now on. `refresh` draws it.
    pub fn set_look(&mut self, config: &Config) {
        self.shown = config.dock;
        let has = |part| [&config.dock_left, &config.dock_middle, &config.dock_right].iter().any(|p| p.contains(&part));
        let wanted = Wanted { network: has(Part::Network), volume: has(Part::Volume), battery: has(Part::Battery) };
        if !self.signs.is_for(wanted) {
            self.signs = Watch::new(wanted);
        }
        SCENE.with_borrow_mut(|s| {
            s.look = config.clone();
            s.dpi = 0;
        });
        if self.shown != Shown::Always {
            self.give_back();
            self.hide();
        }
        MOVED.set(true);
        if !config.dock_apps.is_empty() {
            // They can only be found once the list of apps is there.
            let ui_thread = unsafe { GetCurrentThreadId() };
            std::thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                apps::now();
                let _ = unsafe { PostThreadMessageW(ui_thread, MSG_DOCK_NAMES, WPARAM(0), LPARAM(0)) };
            });
        }
    }

    /// Takes the strip at the edge of the main screen, so other windows make room.
    fn place(&mut self) {
        let screen = main_screen();
        let (Ok(whole), Ok(work)) = (desktop::whole_area(screen), desktop::work_area(screen)) else { return };
        let (mut x, mut y) = (96, 96);
        let _ = unsafe { GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
        let dpi = x as i32;
        let (edge, height) = SCENE.with_borrow(|s| (s.look.dock_place, s.look.dock_height * dpi / 96));
        let strip = |r: &Rect| match edge {
            Edge::Top => Rect::new(r.left, r.top, r.right, r.top + height),
            Edge::Bottom => Rect::new(r.left, r.bottom - height, r.right, r.bottom),
        };
        let mut area = strip(&work);
        if self.shown == Shown::Always {
            let mut bar = self.bar(strip(&whole), edge);
            unsafe {
                if FORGOTTEN.take() {
                    self.reserved = false;
                }
                if !self.reserved {
                    self.reserved = SHAppBarMessage(ABM_NEW, &mut bar) != 0;
                }
                SHAppBarMessage(ABM_QUERYPOS, &mut bar);
                // Beside the taskbar, if that is at the same edge.
                area = strip(&Rect::new(bar.rc.left, bar.rc.top, bar.rc.right, bar.rc.bottom));
                bar.rc = to_windows(&area);
                // Every bar hears of a new place, so without this two of them could go on forever.
                if SCENE.with_borrow(|s| s.area != area) || (work.top < area.bottom && area.top < work.bottom) {
                    SHAppBarMessage(ABM_SETPOS, &mut bar);
                }
            }
        }
        // Thicker where the mouse can go past it, as with the taskbar below.
        let at_end = if edge == Edge::Top { area.top == whole.top } else { area.bottom == whole.bottom };
        let thin = if at_end { 1 } else { 4 * dpi / 96 };
        SCENE.with_borrow_mut(|s| {
            s.area = area;
            s.edge = match edge {
                Edge::Top => Rect { bottom: area.top + thin, ..area },
                Edge::Bottom => Rect { top: area.bottom - thin, ..area },
            };
            if s.dpi == dpi {
                return;
            }
            s.dpi = dpi;
            unsafe {
                let _ = DeleteObject(s.font.into());
                s.font = CreateFontW(
                    -(height / 2), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(s.look.bar_font.as_str()),
                );
                let _ = DeleteObject(s.sign_font.into());
                s.sign_font = sign_font(s.icon_size());
            }
        });
    }

    fn bar(&self, r: Rect, edge: Edge) -> APPBARDATA {
        APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uCallbackMessage: MSG_EDGE,
            uEdge: if edge == Edge::Top { ABE_TOP } else { ABE_BOTTOM },
            rc: to_windows(&r),
            ..Default::default()
        }
    }

    /// Other windows get the strip back.
    fn give_back(&mut self) {
        if std::mem::take(&mut self.reserved) {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut self.bar(Rect::default(), Edge::Top)) };
        }
    }

    fn hide(&self) {
        extension_host::dock_is_seen(false);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = KillTimer(Some(self.hwnd), TICK_TIMER);
        }
    }

    fn is_shown(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    /// Looks at the things that nobody tells about. Draws only if something is different.
    pub fn tick(&mut self, icons: &Icons) {
        self.ticks = self.ticks.wrapping_add(1);
        let measured = self.ticks.is_multiple_of(LOAD_TICKS) && self.measure();
        if CHANGED.get() || measured || self.status_now() != self.status {
            self.refresh(icons);
        }
    }

    /// Processor and memory, if there is a place for them. Returns whether they changed.
    fn measure(&mut self) -> bool {
        let wanted = SCENE.with_borrow(|s| [&s.look.dock_left, &s.look.dock_middle, &s.look.dock_right].iter().any(|p| p.contains(&Part::Load)));
        // Nobody sees them while the screen is locked.
        if !wanted || desktop::active().is_invalid() {
            return false;
        }
        let before = self.meter.now;
        self.meter.look();
        self.meter.now != before
    }

    /// Reads everything again and shows it.
    pub fn refresh(&mut self, icons: &Icons) {
        let _ = unsafe { KillTimer(Some(self.hwnd), SOON_TIMER) };
        CHANGED.set(false);
        let moved = MOVED.take() || FORGOTTEN.get();
        if moved {
            self.place();
        }
        let wanted = self.raised || (self.shown != Shown::Leader && !is_covered());
        if !wanted {
            self.peeked = false;
            return self.hide(); // what brings it back is told by Windows
        }
        let hides = self.shown == Shown::Auto && !self.raised && !self.peeked;
        let hid = SCENE.with_borrow_mut(|s| std::mem::replace(&mut s.hides, hides));
        extension_host::dock_is_seen(!hides);
        for (id, name) in self.found.try_iter() {
            self.names.insert(id, Some(name));
        }
        if self.meter.now.is_none() {
            self.measure();
        }
        self.status = self.status_now();
        let items = self.items();
        let new = SCENE.with_borrow(|s| {
            let width = s.area.width();
            let placed = unsafe {
                let dc = GetDC(None);
                let old = SelectObject(dc, s.font.into());
                let placed = dock::layout(items, width, |i| s.width_of(dc, i));
                SelectObject(dc, old);
                ReleaseDC(None, dc);
                placed
            };
            let icon = |i: &Item| match i.go {
                Go::Window(id) => icons.get(Of::window(id), s.icon_size()),
                Go::Tray(n) if i.text.is_empty() => icons.get(Of::tray(s.look.dock_tray.get(n)?), s.icon_size()),
                Go::App(pin) => icons.get(Of::App(apps::find(s.look.dock_apps.get(pin)?)?), s.icon_size()),
                _ => None,
            };
            placed.into_iter().map(|p| { let image = icon(&p.item); (p, image) }).collect::<Vec<_>>()
        });
        SCENE.with_borrow_mut(|s| (s.items, s.load, s.signs) = (new, self.meter.now, self.status.signs));
        let shown = self.is_shown();
        // While it hides, all is read only so that names and icons are there when it is wanted.
        if !(hides && hid && shown && !moved) {
            self.draw();
        }
        if hides != hid || !shown {
            unsafe {
                let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE;
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                if hides {
                    let _ = KillTimer(Some(self.hwnd), TICK_TIMER);
                } else {
                    SetTimer(Some(self.hwnd), TICK_TIMER, TICK_MS, None);
                }
            }
        }
    }

    fn draw(&self) {
        SCENE.with_borrow(|s| s.show(self.hwnd));
    }

    fn items(&mut self) -> [Vec<Item>; 3] {
        let (names, sides) = SCENE.with_borrow(|s| {
            let l = &s.look;
            (l.dock_names, [l.dock_left.clone(), l.dock_middle.clone(), l.dock_right.clone()])
        });
        let all: Vec<isize> = desktop::window_list().into_iter().map(|h| h.0 as isize).collect();
        let has = |part| sides.iter().any(|s| s.contains(&part));
        let pinned = if has(Part::Apps) { SCENE.with_borrow(|s| s.look.dock_apps.clone()) } else { vec![] };
        if names == Names::App || !pinned.is_empty() {
            self.look_for_names(&all);
        }
        let named: Vec<_> = all.iter().map(|&w| (w, self.app_of(w))).collect();
        dock::hold(&mut self.held, &pinned, &named);
        sides.map(|parts| parts.into_iter().flat_map(|part| self.part(part, names, &all, &pinned)).collect())
    }

    fn status_now(&self) -> Status {
        Status { signs: self.signs.now(), ..status() }
    }

    /// Empty until it is known.
    fn app_of(&self, window: isize) -> String {
        self.names.get(&(window, desktop::process_id(HWND(window as _)))).cloned().flatten().unwrap_or_default()
    }

    fn window(&self, id: isize, number: usize, names: Names) -> Item {
        let hwnd = HWND(id as _);
        let text = match names {
            Names::App => self.app_of(id),
            Names::Title => desktop::title(hwnd),
            Names::Nothing => String::new(),
        };
        Item { go: Go::Window(id), number: key_for(number), keys: String::new(), text, active: desktop::is_active(hwnd) || hwnd == desktop::active() }
    }

    fn part(&mut self, part: Part, names: Names, windows: &[isize], pinned: &[String]) -> Vec<Item> {
        let one = |go, text: &str| vec![Item { go, number: None, keys: String::new(), text: text.into(), active: false }];
        match part {
            Part::Apps => {
                let item = |(i, app): (usize, &String)| match self.held.get(i).copied().flatten() {
                    Some(window) => Some(self.window(window, i + 1, names)),
                    // Not installed, or the list of apps is not there yet.
                    None if apps::find(app).is_none() => None,
                    None => Some(Item { go: Go::App(i), number: key_for(i + 1), keys: String::new(), text: String::new(), active: false }),
                };
                pinned.iter().enumerate().filter_map(item).collect()
            }
            Part::Windows => {
                // One without a name yet can turn out to be that of a pinned app, and would have taken a number for nothing.
                let is_named = |w: isize| pinned.is_empty() || !self.app_of(w).is_empty();
                let others: Vec<_> = windows.iter().copied().filter(|&w| !self.held.contains(&Some(w)) && is_named(w)).collect();
                let ordered = self.numbers.order(&others, pinned.len() + 1, |id| desktop::exists(HWND(id as _)));
                ordered.into_iter().map(|(id, number)| self.window(id, number, names)).collect()
            }
            Part::Tray => SCENE.with_borrow(|s| dock::tray(&s.look.dock_tray, |name| tray_icons::program(name).is_some(), &s.look.keys)),
            Part::Extensions => extension_host::on_dock()
                .into_iter()
                .map(|(i, text)| Item { go: Go::Extension(i), number: None, keys: String::new(), text, active: false })
                .collect(),
            Part::Buttons => SCENE.with_borrow(|s| {
                let own: Vec<_> = s.look.sequences.iter().map(|s| (s.key, s.name.as_str())).collect();
                dock::buttons(&s.look.dock_buttons, &s.look.keys, &own)
            }),
            // One desktop is nothing to choose from.
            Part::Desktops if self.status.desktops.0 < 2 => vec![],
            Part::Desktops => (0..self.status.desktops.0)
                .map(|d| Item { go: Go::Desktop(d), number: None, keys: String::new(), text: String::new(), active: d == self.status.desktops.1 })
                .collect(),
            Part::Status => self.status.now.map_or(vec![], |n| one(Go::Now, if n == Now::Timer { &self.status.left } else { n.text() })),
            Part::Load => self.meter.now.map_or(vec![], |(cpu, mem)| one(Go::Load, &load::on_dock(cpu, mem))),
            Part::Network => self.status.signs.network.map_or(vec![], |_| one(Go::Network, "")),
            Part::Volume => self.status.signs.volume.map_or(vec![], |_| one(Go::Volume, "")),
            Part::Battery => self.status.signs.battery.map_or(vec![], |b| one(Go::Battery, &format!("{}%", b.percent))),
            Part::Language => self.status.language.as_deref().map_or(vec![], |l| one(Go::Language, l)),
            Part::Date => one(Go::Date, &self.status.date),
            Part::Clock => one(Go::Clock, &self.status.time),
        }
    }

    /// On another thread, as the shell is asked. The names are there a moment later, and are then kept.
    fn look_for_names(&mut self, windows: &[isize]) {
        self.names.retain(|id, _| desktop::exists(HWND(id.0 as _)));
        let ids = windows.iter().map(|&w| (w, desktop::process_id(HWND(w as _))));
        let new: Vec<Id> = ids.filter(|id| !self.names.contains_key(id)).collect();
        if new.is_empty() {
            return;
        }
        self.names.extend(new.iter().map(|&id| (id, None)));
        let (found, ui_thread) = (self.finder.clone(), unsafe { GetCurrentThreadId() });
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            for id in new {
                let _ = found.send((id, apps::name_of(HWND(id.0 as _))));
            }
            let _ = unsafe { PostThreadMessageW(ui_thread, MSG_DOCK_NAMES, WPARAM(0), LPARAM(0)) };
        });
    }

    /// Shows it above everything, also where it is not all the time.
    pub fn raise(&mut self, icons: &Icons) {
        self.raised = true;
        if self.shown != Shown::Always {
            MOVED.set(true);
        }
        self.refresh(icons);
    }

    /// The leader key is done.
    pub fn settle(&mut self, icons: &Icons) {
        self.select(None);
        if std::mem::take(&mut self.raised) {
            self.refresh(icons);
        }
    }

    /// The mouse touched the edge. Shows at once what is known already; `refresh` should follow.
    /// Returns whether the dock came.
    pub fn peek(&mut self) -> bool {
        let hides = SCENE.with_borrow_mut(|s| std::mem::take(&mut s.hides));
        if hides {
            extension_host::dock_is_seen(true);
            self.peeked = true;
            self.draw();
            unsafe { SetTimer(Some(self.hwnd), TICK_TIMER, TICK_MS, None) };
        }
        hides
    }

    /// Some time after the mouse left.
    pub fn left(&mut self, icons: &Icons) {
        let ((x, y), area) = (desktop::mouse(), SCENE.with_borrow(|s| s.area));
        let is_back = (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y);
        // Over another window that is above the dock. Nobody tells when it leaves that, so the timer goes on.
        // While something is dragged the mouse may slip off.
        if is_back || SCENE.with_borrow(|s| s.pressed.is_some()) {
            return;
        }
        let _ = unsafe { KillTimer(Some(self.hwnd), LEFT_TIMER) };
        if std::mem::take(&mut self.peeked) {
            self.refresh(icons);
        }
    }

    /// Marks an item while the user walks along the dock.
    pub fn select(&self, go: Option<Go>) {
        if SCENE.with_borrow_mut(|s| std::mem::replace(&mut s.selected, go)) != go {
            self.draw();
        }
    }

    /// What can be chosen, from left to right.
    pub fn choices(&self) -> Vec<Item> {
        if !self.is_shown() || SCENE.with_borrow(|s| s.hides) {
            return vec![];
        }
        SCENE.with_borrow(|s| s.items.iter().map(|(p, _)| p.item.clone()).collect())
    }

    /// Lets an item change places with the one beside it. Pinned apps stay among themselves, and so do windows.
    /// Returns what leads to it now, and the pinned apps if their order is another one.
    pub fn shift(&mut self, go: Go, right: bool, icons: &Icons) -> Option<(Go, Option<Vec<String>>)> {
        let next = SCENE.with_borrow(|s| {
            let at = s.items.iter().position(|(p, _)| p.item.go == go)?;
            let next = if right { at + 1 } else { at.checked_sub(1)? };
            s.items.get(next).map(|(p, _)| p.item.go)
        })?;
        let pin = |go| match go {
            Go::App(pin) => Some(pin),
            Go::Window(id) => self.held.iter().position(|h| *h == Some(id)),
            _ => None,
        };
        let done = match (pin(go), pin(next), go, next) {
            (Some(a), Some(b), ..) => {
                self.held.swap(a, b);
                let apps = SCENE.with_borrow_mut(|s| {
                    s.look.dock_apps.swap(a, b);
                    s.look.dock_apps.clone()
                });
                (if go == Go::App(a) { Go::App(b) } else { go }, Some(apps))
            }
            (None, None, Go::Window(a), Go::Window(b)) => {
                self.numbers.swap(a, b);
                (go, None)
            }
            _ => return None,
        };
        self.refresh(icons);
        Some(done)
    }

    /// Follows the mouse with what is dragged. Returns the pinned apps if their order is another one.
    pub fn drag(&mut self, icons: &Icons) -> Option<Vec<String>> {
        let mut apps = None;
        // The mouse can have passed several at once.
        for _ in 0..50 {
            let step = SCENE.with_borrow(|s| {
                let placed: Vec<_> = s.items.iter().map(|(p, _)| p.clone()).collect();
                Some((s.pressed?, dock::drag_step(&placed, s.pressed?, s.mouse_x)?))
            });
            let Some((go, new)) = step.and_then(|(go, right)| self.shift(go, right, icons)) else { break };
            SCENE.with_borrow_mut(|s| (s.pressed, s.hover, s.dragged) = (Some(go), Some(go), true));
            apps = new.or(apps);
            self.draw();
        }
        apps
    }

    pub fn take_click(&self) -> Option<Go> {
        SCENE.with_borrow_mut(|s| s.click.take())
    }

    /// Where an item is on the screen.
    pub fn place_of(&self, go: Go) -> Option<Rect> {
        SCENE.with_borrow(|s| {
            let p = s.items.iter().map(|i| &i.0).find(|p| p.item.go == go)?;
            Some(Rect::new(s.area.left + p.left, s.area.top, s.area.left + p.left + p.width, s.area.bottom))
        })
    }

    /// The name of the app of a window, empty if it is not known, and all windows here that belong to it.
    pub fn app_and_windows(&self, window: isize) -> (String, Vec<isize>) {
        let name = self.app_of(window);
        let mut all: Vec<_> = desktop::window_list().into_iter().map(|h| h.0 as isize).collect();
        all.retain(|&w| w == window || !name.is_empty() && self.app_of(w) == name);
        (name, all)
    }
}

/// One without a picture has its name instead.
fn has_icon(go: Go, text: &str) -> bool {
    matches!(go, Go::Window(_) | Go::App(_)) || matches!(go, Go::Tray(_)) && text.is_empty()
}

impl Drop for Dock {
    fn drop(&mut self) {
        self.give_back();
        // Without the dock nobody tells us when the user goes there.
        waiting_list().clear();
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Scene {
    fn px(&self, v: i32) -> i32 {
        v * self.dpi.max(96) / 96
    }

    fn icon_size(&self) -> i32 {
        self.px(16).min(self.area.height() - self.px(4))
    }

    fn is_modern(&self) -> bool {
        self.look.dock_style == Style::Modern
    }

    fn pad(&self) -> i32 {
        self.px(if self.is_modern() { MODERN_PAD } else { PAD })
    }

    /// Network, volume and battery belong together.
    fn pad_of(&self, go: Go) -> i32 {
        if matches!(go, Go::Network | Go::Volume | Go::Battery) { self.px(SIGN_PAD) } else { self.pad() }
    }

    fn ring_size(&self) -> i32 {
        self.px(RING).min(self.area.height() - self.px(6))
    }

    fn width_of(&self, dc: HDC, item: &Item) -> i32 {
        let text = if item.text.is_empty() { 0 } else { text_size(dc, &wide(&item.text)).cx };
        match item.go {
            Go::Desktop(_) => self.px(DOT_SPACE),
            Go::Load if self.is_modern() => 2 * self.ring_size() + self.px(GAP) + 2 * self.pad(),
            go if has_icon(go, &item.text) => {
                let most = self.px(if self.look.dock_names == Names::Title { TITLE_WIDTH } else { APP_WIDTH });
                let number = item.number.map(|n| text_size(dc, &wide(&n.to_string())).cx);
                let icon = Some(self.icon_size());
                let text = (text > 0).then(|| text.min(most));
                let parts = [number, icon, text];
                let gaps = parts.iter().flatten().count().max(1) as i32 - 1;
                parts.iter().flatten().sum::<i32>() + gaps * self.px(GAP) + 2 * self.pad()
            }
            Go::Button(_) | Go::AllIcons => {
                let keys = if item.keys.is_empty() { 0 } else { text_size(dc, &wide(&item.keys)).cx };
                let gap = if text > 0 && keys > 0 { self.px(GAP) } else { 0 };
                keys + gap + text.min(self.px(APP_WIDTH)) + 2 * self.pad()
            }
            Go::Network | Go::Volume | Go::Battery => self.icon_size() + if text > 0 { self.px(GAP) + text } else { 0 } + 2 * self.pad_of(item.go),
            _ => text + 2 * self.pad(),
        }
    }

    /// The picture for network, volume or battery, and its color.
    fn sign(&self, go: Go) -> Option<(char, Tone)> {
        match go {
            Go::Network => self.signs.network.map(|n| (n.picture(), n.tone())),
            Go::Volume => self.signs.volume.map(|v| (v.picture(), Tone::Usual)),
            Go::Battery => self.signs.battery.map(|b| (b.picture(), b.tone())),
            _ => None,
        }
    }

    fn at(&self, (x, y): (i32, i32)) -> Option<Go> {
        let (x, y) = (x - self.area.left, y - self.area.top);
        let inside = !self.hides && (0..self.area.height()).contains(&y);
        self.items.iter().find(|(p, _)| inside && (p.left..p.left + p.width).contains(&x)).map(|(p, _)| p.item.go)
    }

    fn show(&self, hwnd: HWND) {
        let r = if self.hides { &self.edge } else { &self.area };
        let size = (r.width(), r.height());
        if self.hides {
            // The mouse goes through what is see-through completely.
            const NEARLY: u32 = 0x0100_0000;
            let paint = |_, bits| unsafe { std::slice::from_raw_parts_mut(bits, (size.0 * size.1) as usize).fill(NEARLY) };
            if size.0 > 0 && size.1 > 0 {
                let _ = unsafe { present(hwnd, (r.left, r.top), size, paint) };
            }
        } else if size.0 > 0 && size.1 > 0 {
            let _ = unsafe { present(hwnd, (self.area.left, self.area.top), size, |dc, bits| self.paint(dc, bits)) };
        }
    }

    unsafe fn paint(&self, dc: HDC, bits: *mut u32) {
        let (look, px) = (&self.look, |v| self.px(v));
        let (width, height) = (self.area.width(), self.area.height());
        let canvas = || {
            let _ = GdiFlush();
            Canvas::new(std::slice::from_raw_parts_mut(bits, width as usize * height as usize), width, height)
        };
        let whole = Rect::new(0, 0, width, height);
        let waiting = waiting_list().clone();
        let is_shown = |id: isize| self.items.iter().any(|(p, _)| p.item.go == Go::Window(id));
        let wants = |go: Go| match go {
            Go::Window(id) => waiting.iter().any(|w| w.0 == id),
            Go::Desktop(d) => waiting.iter().any(|w| w.1 == Some(d)),
            Go::More => waiting.iter().any(|w| w.1.is_none() && !is_shown(w.0)),
            _ => false,
        };
        let amber = tone(Tone::Warning, look);
        let (modern, quiet) = (self.is_modern(), blend(look.bar_text_color, look.bar_color));
        canvas().fill(&whole, 0, look.bar_color);
        if modern {
            let y = if look.dock_place == Edge::Top { height - px(1) } else { 0 };
            canvas().fill(&Rect::new(0, y, width, y + px(1)), 0, hint_of(look.bar_text_color, look.bar_color));
        }
        for (p, _) in &self.items {
            let (go, r) = (p.item.go, Rect::new(p.left + px(1), px(2), p.left + p.width - px(1), height - px(2)));
            let corners = px(look.bar_corners.min(6));
            let is_dot = !modern && matches!(go, Go::Desktop(_));
            if modern {
                if wants(go) && !p.item.active {
                    canvas().fill(&r, corners, hint_of(amber, look.bar_color));
                } else if self.hover == Some(go) {
                    canvas().fill(&r, corners, hint_of(look.bar_text_color, look.bar_color));
                }
                let line = match go {
                    _ if p.item.active => Some((ACTIVE_LINE, look.outline_color)),
                    go if wants(go) => Some((ACTIVE_LINE, amber)),
                    Go::Window(_) => Some((LINE, quiet)),
                    _ => None,
                };
                if let Some((long, rgb)) = line {
                    let long = px(long).min(p.width - px(4));
                    let left = p.left + (p.width - long) / 2;
                    canvas().fill(&Rect::new(left, height - px(2), left + long, height), px(1), rgb);
                }
                if let (Go::Load, Some((cpu, mem))) = (go, self.load) {
                    let (size, track) = (self.ring_size(), hint_of(look.bar_text_color, look.bar_color));
                    let first = p.left + self.pad();
                    // Each has a colour of its own, so it can be seen which one is high.
                    for (left, percent, tone_of) in [(first, cpu, load::tone(cpu, 0)), (first + size + px(GAP), mem, load::tone(0, mem))] {
                        let top = (height - size) / 2;
                        let rgb = if tone_of == Tone::Usual { look.outline_color } else { amber };
                        canvas().ring(&Rect::new(left, top, left + size, top + size), px(2), percent, rgb, track);
                    }
                }
            } else if p.item.active && !is_dot {
                canvas().fill(&r, corners, look.bar_selected_color);
            } else if wants(go) && !is_dot {
                // All of it, as numbers are yellow in some themes.
                canvas().fill(&r, corners, amber);
            } else if self.hover == Some(go) {
                canvas().fill(&r, corners, hint_of(look.bar_text_color, look.bar_color));
            }
            if is_dot {
                let ((x, y), size) = (r.center(), px(DOT));
                let dot = Rect::new(x - size / 2, y - size / 2, x - size / 2 + size, y - size / 2 + size);
                let faint = hint_of(look.bar_text_color, hint_of(look.bar_text_color, look.bar_color));
                canvas().fill(&dot, size / 2, if wants(go) { amber } else if p.item.active { look.bar_text_color } else { faint });
            }
            if self.selected == Some(go) || self.dragged && self.pressed == Some(go) {
                canvas().outline(&r, corners, look.outline_color, px(2));
            }
        }
        let before = canvas().copy(&whole);
        let old = SelectObject(dc, self.font.into());
        SetBkMode(dc, TRANSPARENT);
        let mut icons = vec![];
        for (p, image) in &self.items {
            if modern && p.item.go == Go::Load {
                continue; // it has rings
            }
            if let (true, Go::Desktop(d)) = (modern, p.item.go) {
                let mut place = RECT { left: p.left, top: 0, right: p.left + p.width, bottom: height };
                SetTextColor(dc, color(if p.item.active { look.bar_text_color } else if wants(p.item.go) { amber } else { quiet }));
                DrawTextW(dc, &mut wide(&(d + 1).to_string()), &mut place, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
                continue;
            }
            let mut left = p.left + self.pad_of(p.item.go);
            let write = |text: &str, from: i32, rgb: u32| {
                let mut place = RECT { left: from, top: 0, right: p.left + p.width - self.pad_of(p.item.go), bottom: height };
                SetTextColor(dc, color(rgb));
                // Windows crashes on a text without any characters.
                if !text.is_empty() {
                    DrawTextW(dc, &mut wide(text), &mut place, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
                }
            };
            let keys = p.item.number.map_or(p.item.keys.clone(), |n| n.to_string());
            if !keys.is_empty() {
                let text = keys;
                write(&text, left, if modern { if wants(p.item.go) { amber } else { quiet } } else if wants(p.item.go) && !p.item.active { look.bar_color } else { look.outline_color });
                left += text_size(dc, &wide(&text)).cx + px(GAP);
            }
            if has_icon(p.item.go, &p.item.text) {
                if let Some(image) = image {
                    // One that is not open is fainter.
                    let opacity = if matches!(p.item.go, Go::App(_)) { 45 } else { 100 };
                    icons.push((Rect::new(left, 0, left + self.icon_size(), height), image, opacity));
                }
                left += self.icon_size() + px(GAP);
            }
            let sign = self.sign(p.item.go);
            if let Some((picture, tone_of)) = sign {
                let mut place = RECT { left, top: 0, right: left + self.icon_size(), bottom: height };
                SelectObject(dc, self.sign_font.into());
                SetTextColor(dc, color(tone(tone_of, look)));
                DrawTextW(dc, &mut wide(picture.encode_utf8(&mut [0; 4])), &mut place, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX | DT_NOCLIP);
                SelectObject(dc, self.font.into());
                left += self.icon_size() + px(GAP);
            }
            let color = match p.item.go {
                _ if sign.is_some() => tone(sign.map_or(Tone::Usual, |s| s.1), look),
                Go::Now => tone(now_host::current().map_or(Tone::Usual, Now::tone), look),
                Go::Load => tone(self.load.map_or(Tone::Usual, |(cpu, mem)| load::tone(cpu, mem)), look),
                Go::Extension(i) => tone(extension_host::tone(i), look),
                Go::App(_) | Go::More | Go::Language | Go::Date if modern => quiet,
                go if !modern && wants(go) && !p.item.active => look.bar_color,
                _ => look.bar_text_color,
            };
            write(&p.item.text, left, color);
        }
        SelectObject(dc, old);
        canvas().finish(&whole, &before, look.bar_opacity as u32);
        icons.into_iter().for_each(|(place, image, opacity)| canvas().image(&place, image, opacity));
    }
}

/// Windows 11 has a newer one.
unsafe fn sign_font(size: i32) -> HFONT {
    let make = |name| CreateFontW(-size, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, name);
    let (new, dc) = (make(w!("Segoe Fluent Icons")), GetDC(None));
    let old = SelectObject(dc, new.into());
    let mut name = [0u16; 32];
    GetTextFaceW(dc, Some(&mut name));
    SelectObject(dc, old);
    ReleaseDC(None, dc);
    if String::from_utf16_lossy(&name).starts_with("Segoe Fluent Icons") {
        return new;
    }
    let _ = DeleteObject(new.into());
    make(w!("Segoe MDL2 Assets"))
}

/// Colors that can be read on a dark and on a light dock.
fn tone(tone: Tone, look: &Config) -> u32 {
    let [r, g, b] = [16, 8, 0].map(|shift| look.bar_color >> shift & 0xFF);
    let (dark, light) = match tone {
        Tone::Usual => return look.bar_text_color,
        Tone::Good => (0x7FD88F, 0x1E7B34),
        Tone::Warning => (0xF2C55C, 0x8A5A00),
        Tone::Bad => (0xFF8A80, 0xB3261E),
    };
    if r * 3 + g * 6 + b < 1280 { dark } else { light }
}

fn key_for(number: usize) -> Option<u8> {
    u8::try_from(number).ok().filter(|n| *n < 10)
}

fn main_screen() -> HMONITOR {
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

/// True if an app fills the whole main screen, such as a video.
fn is_covered() -> bool {
    let active = desktop::active();
    let screen = main_screen();
    let same = unsafe { MonitorFromWindow(active, MONITOR_DEFAULTTONEAREST) } == screen;
    same && !desktop::is_shell(active)
        && desktop::window_list().contains(&active)
        && desktop::visible_rect(active).ok().zip(desktop::whole_area(screen).ok()).is_some_and(|(r, all)| r.union(&all) == r)
}

fn status() -> Status {
    let desktops = Desktops::read();
    let now = now_host::current();
    let left = now_host::timer_left().filter(|_| now == Some(Now::Timer)).map_or(String::new(), |t| timer::left(t.0));
    Status { desktops: (desktops.count(), desktops.current), now, left, signs: Signs::default(), language: language(), date: date(), time: time() }
}

/// The language that is typed in the active window, as "EN". None if there is only one.
fn language() -> Option<String> {
    unsafe {
        if GetKeyboardLayoutList(None) < 2 {
            return None;
        }
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let HKL(layout) = GetKeyboardLayout(thread);
        // The lower half is the language.
        let language = layout as usize as u32 & 0xFFFF;
        let mut name = [0u16; 85];
        LCIDToLocaleName(language, Some(&mut name), 0);
        let mut short = [0u16; 10];
        let n = GetLocaleInfoEx(PCWSTR(name.as_ptr()), LOCALE_SISO639LANGNAME, Some(&mut short));
        Some(text_of(&short, n).to_uppercase()).filter(|t| !t.is_empty())
    }
}

/// As the user has it in Windows.
fn time() -> String {
    let mut text = [0u16; 40];
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, None, Some(&mut text)) };
    text_of(&text, n)
}

fn date() -> String {
    let mut text = [0u16; 60];
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, w!("ddd d MMM"), Some(&mut text), None) };
    text_of(&text, n)
}

/// `count` is with the zero at the end.
fn text_of(text: &[u16], count: i32) -> String {
    String::from_utf16_lossy(&text[..(count.max(1) as usize - 1).min(text.len())])
}

fn soon(hwnd: HWND) {
    unsafe { SetTimer(Some(hwnd), SOON_TIMER, SOON_MS, None) };
}

/// Where the mouse was when this message was sent.
fn event_place() -> (i32, i32) {
    let at = unsafe { GetMessagePos() };
    (at as i16 as i32, (at >> 16) as i16 as i32)
}

fn hover(hwnd: HWND, go: Option<Go>) {
    SCENE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        if std::mem::replace(&mut s.hover, go) != go {
            s.show(hwnd);
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || SCENE.with(|s| s.try_borrow().ok().and_then(|s| s.at(event_place())));
    match msg {
        // The app keeps the focus, or its menus would close.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if let Ok(cursor) = LoadCursorW(None, if at().is_some() { IDC_HAND } else { IDC_ARROW }) {
                SetCursor(Some(cursor));
            }
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut track);
            let _ = KillTimer(Some(hwnd), LEFT_TIMER);
            if SCENE.with(|s| s.try_borrow().is_ok_and(|s| s.hides)) {
                let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_DOCK_TOUCHED, WPARAM(0), LPARAM(0));
            }
            let dragging = SCENE.with(|s| s.try_borrow_mut().is_ok_and(|mut s| {
                s.mouse_x = event_place().0 - s.area.left;
                s.pressed.is_some()
            }));
            if dragging {
                let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_DOCK_DRAGGED, WPARAM(0), LPARAM(0));
            } else {
                hover(hwnd, at());
            }
        }
        WM_MOUSELEAVE => {
            hover(hwnd, None);
            SetTimer(Some(hwnd), LEFT_TIMER, LEFT_MS, None);
        }
        // Only now: what follows must not come while the button is still down.
        WM_LBUTTONUP => {
            let go = at();
            let (pressed, dragged) = SCENE.with(|s| s.try_borrow_mut().map_or((None, false), |mut s| (s.pressed.take(), std::mem::take(&mut s.dragged))));
            let _ = ReleaseCapture();
            if dragged {
                SCENE.with(|s| s.try_borrow().iter().for_each(|s| s.show(hwnd)));
            } else if go.is_some() && go == pressed {
                SCENE.with(|s| s.try_borrow_mut().iter_mut().for_each(|s| s.click = go));
                let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_DOCK_CLICKED, WPARAM(0), LPARAM(0));
            }
            if go.is_none() {
                // Nobody told that the mouse left while the button was down.
                SetTimer(Some(hwnd), LEFT_TIMER, LEFT_MS, None);
            }
        }
        WM_RBUTTONUP => {
            let go = at().filter(|&go| dock::has_menu(go));
            if go.is_some() {
                SCENE.with(|s| s.try_borrow_mut().iter_mut().for_each(|s| s.click = go));
                let _ = PostThreadMessageW(GetCurrentThreadId(), MSG_DOCK_CLICKED, WPARAM(1), LPARAM(0));
            }
        }
        // As on the taskbar.
        WM_MOUSEWHEEL if at() == Some(Go::Volume) => {
            let turned = (w.0 >> 16) as i16;
            let _ = action::sound(if turned > 0 { Command::VolumeUp } else { Command::VolumeDown });
        }
        WM_LBUTTONDOWN => {
            let go = at();
            SCENE.with(|s| s.try_borrow_mut().iter_mut().for_each(|s| (s.pressed, s.dragged) = (go, false)));
            if go.is_some() {
                SetCapture(hwnd);
            }
        }
        // Windows took the mouse away from us, for example for the lock screen.
        WM_CAPTURECHANGED => SCENE.with(|s| s.try_borrow_mut().iter_mut().for_each(|s| (s.pressed, s.dragged) = (None, false))),
        MSG_EDGE => {
            // Also when an app starts or stops to fill the screen.
            if w.0 as u32 == ABN_POSCHANGED {
                MOVED.set(true);
            }
            soon(hwnd);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            MOVED.set(true);
            soon(hwnd);
        }
        WM_SETTINGCHANGE if w.0 as u32 == SPI_SETWORKAREA.0 => {
            MOVED.set(true);
            soon(hwnd);
        }
        _ if msg == *TASKBAR_CREATED => {
            FORGOTTEN.set(true);
            MOVED.set(true);
            soon(hwnd);
        }
        _ if msg == *SHELL_HOOK => {
            const FLASHES: u32 = 0x8000;
            /// A window flashes on the taskbar.
            const HSHELL_FLASH: u32 = HSHELL_REDRAW | FLASHES;
            match w.0 as u32 {
                HSHELL_FLASH if wants_user(l.0) => soon(hwnd),
                n if n & !FLASHES == HSHELL_WINDOWACTIVATED || n == HSHELL_WINDOWDESTROYED => waiting_list().retain(|w| w.0 != l.0),
                _ => {}
            }
            match w.0 as u32 & !FLASHES {
                HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWREPLACED | HSHELL_WINDOWACTIVATED => soon(hwnd),
                // A title changed. Some apps do that many times a second, so it waits for the next tick.
                HSHELL_REDRAW => {
                    let matters = SCENE.with(|s| s.try_borrow().is_ok_and(|s| {
                        s.look.dock_names == Names::Title || !s.items.iter().any(|(p, _)| p.item.go == Go::Window(l.0))
                    }));
                    if matters {
                        CHANGED.set(true);
                    }
                }
                _ => {}
            }
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    LRESULT(0)
}
