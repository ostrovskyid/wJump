//! One use of wJump, from the hotkey to the click: what is showing, and what a key or a scan result
//! leads to. Pure logic: it returns effects, and `app.rs` carries them out.

use crate::adjust;
use crate::arrange::Change;
use crate::commands::{Command, Group, Keys};
use crate::grid::{self, Area, Grid};
use crate::habits::Known;
use crate::dock::{self, Go};
use crate::controls::{self, Panel, Value, What};
use crate::dock_menu::{self, Menu};
use crate::load;
use crate::today::{self, Today};
use crate::help;
use crate::hints::{self, HintMode};
use crate::input::{Key, Mods, Press};
use crate::launcher;
use crate::layouts::Layout;
use crate::model::{Action, Element, FileHow, PutHow, Find, Found, How, MenuItem, Power, Rect, Run, LINK};
use crate::mouse;
use crate::pointer::Under;
use crate::repeat::Done;
use crate::report;
use crate::search::{self, Search};
use crate::scroll;
use crate::select::{self, By, Purpose, Select};
use crate::switcher::{self, Switcher, Wanted};
use crate::tray_icons;
use crate::virtual_desktop::To;
use std::rc::Rc;

pub enum Mode {
    /// Waiting for a scan; keys typed meanwhile are kept.
    Scanning(Vec<Press>),
    /// Hints on clickable things, or on scroll areas to choose one. With `names`, typing searches at once.
    Hints { mode: HintMode, purpose: Find, names: Option<Search> },
    Search(Search),
    /// Choosing text to copy.
    Select(Select),
    /// Scrolling the element with this number, or the window if there is none.
    Scroll(usize),
    /// The leader key was pressed; one of these commands is next.
    Leader(Group),
    /// Waiting for the letter of one of these, to set it or to use it.
    Letter { of: Slot, set: bool },
    /// Waiting for the number of the desktop that gets this window.
    SendAway,
    /// Waiting for the key that this item gets.
    GiveKey(usize),
    Mouse,
    /// Moving the window and changing its size, if it can be changed.
    Adjust { resizable: bool },
    Grid(Grid),
    /// Choosing a part of the screen, whose text is copied.
    Area(Area),
    /// Choosing where to drop what was at the place in the other window.
    Drop { grid: Grid, from: (i32, i32) },
    /// Choosing the place where a hint is missing.
    Missing(Grid),
    /// Choosing the part of the window that gets hints.
    Part,
    Switch(Switcher),
    /// Walking along the dock, with this item marked.
    Dock(Go),
    /// The menu of something on the dock.
    DockMenu(Menu),
    /// What needs processor and memory.
    Load(load::Panel),
    /// The control panel.
    Controls(Panel),
    /// The panel for the day.
    Today(Box<Today>),
    /// Making sure that the user wants this.
    Ask(Power),
    /// The cheat sheet, and what was showing before.
    Help(Box<Mode>),
}

/// What can be saved under a letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The active window.
    Mark,
    /// Where all windows are.
    Scene,
}

#[derive(Debug, PartialEq)]
pub enum Effect {
    /// New hints: place their badges, then draw.
    PlaceHints,
    Redraw,
    /// Close everything.
    End,
    /// Close everything and show why.
    Fail(&'static str),
    Click(Action, (i32, i32)),
    /// A click that probably opens a menu, whose items get hints next.
    OpenMenu(Action, (i32, i32)),
    Drag((i32, i32), (i32, i32)),
    RunMenu(u32),
    /// Go to a window and show the tab with this number.
    GoToTab(isize, usize),
    /// Start an extension, with what was typed for it.
    Extension(usize, String),
    /// Do what a line of an extension is for. True for its second action.
    Line(usize, bool),
    /// Move the mouse there, then draw.
    PutMouse((i32, i32)),
    ScrollVertical(i32),
    ScrollHorizontal(i32),
    /// Look for things on the screen.
    Scan(Find),
    /// Show the open windows, to choose one for this.
    ListWindows(Wanted),
    /// A command about windows.
    Window(Command),
    /// Go on with keys that move the window.
    StartAdjusting,
    Adjust(Change),
    FocusWindow(isize),
    /// Ask a window of the switcher to close. The list stays.
    CloseWindow(isize),
    /// Move a window of the switcher to the desktop with this number. The list stays.
    SendWindow(isize, usize),
    /// Put a window beside the active one.
    Beside(isize),
    /// Bring this window to the front, to choose where something from the active one is dropped.
    AimAt { window: isize, from: (i32, i32) },
    /// Drag from the window before to this place in the one that is in front now.
    Carry { from: (i32, i32), to: (i32, i32) },
    /// The volume or the music. Not the end if more may follow.
    Sound { command: Command, ends: bool },
    GoToDesktop(To),
    /// Move the window there and follow it.
    TakeToDesktop(To),
    /// The user stays here.
    SendToDesktop(To),
    AddDesktop,
    CloseDesktop,
    SetMark(char),
    GoToMark(char),
    SaveScene(char),
    PutScene(char),
    /// Go to the window or text field from before.
    GoBack,
    GoToWaiting,
    /// Shows the hidden taskbar, or hides it again.
    ToggleTaskbar,
    OpenControls,
    OpenToday,
    /// The list of things to do was changed.
    SaveTasks,
    /// A timer of 25 minutes without notifications.
    Focus,
    /// Copies the color where the mouse is.
    CopyColor,
    OpenLoad,
    /// The list of what was copied before.
    OpenCopied,
    /// One of those, or a snippet.
    Put(Run, PutHow),
    ForgetCopied,
    /// To a window of this program.
    GoToProgram(String),
    /// Asks all its windows to close.
    CloseProgram(String),
    /// Starts a timer as it was typed, or stops the one that runs.
    Timer(String),
    SetControl(What, Value),
    /// Opens this page of the settings of Windows.
    WindowsPage(&'static str),
    /// Does what the status on the dock is for.
    ActOnNow,
    /// Give the element this key, or take it away.
    GiveKey(usize, Option<char>),
    Copy(String),
    /// Note this line about a hint.
    Report(String),
    SelectText((i32, i32), (i32, i32), Purpose),
    /// Select from here to there and look it up. The first and last word are to check what got selected.
    GoogleText((i32, i32), (i32, i32), [String; 2]),
    /// Correct the selected text.
    FixLayout,
    OpenTutor,
    /// Start to record a sequence, or stop.
    Record,
    /// One of the user's own sequences, by its number.
    Play(usize),
    MoveMouse(i32, i32),
    /// Click where the mouse is, and stay in mouse mode.
    ClickHere(Action),
    ClickHereAndEnd,
    ToggleHold,
    /// Hide the hints and scan again, this time for text.
    ReadText,
    /// Start the app with this number.
    Launch(usize, How),
    /// Open this page of Windows' settings.
    OpenPage(usize),
    /// One of the user's links, with what was typed for it.
    OpenLink(usize, String),
    File(String, FileHow),
    Power(Power),
    /// Close everything and do what this item of the dock is for.
    Dock(Go),
    /// An item of the dock changes places with its neighbour.
    /// Show the menu of something on the dock.
    DockMenu(Go),
    RunDockMenu(Go, dock_menu::Does),
    MoveOnDock { go: Go, right: bool },
    /// Close everything and let the app have this key.
    HandOver(Key),
}

impl Effect {
    pub fn is_final(&self) -> bool {
        use Effect::*;
        matches!(
            self,
            End | Fail(_) | Beside(_) | Carry { .. } | Sound { ends: true, .. } | Click(..) | OpenMenu(..) | Drag(..) | RunMenu(_) | GoToTab(..) | Extension(..) | Line(..) | Window(_) | FocusWindow(_)
                | GoToDesktop(_) | TakeToDesktop(_) | SendToDesktop(_) | AddDesktop | CloseDesktop | SetMark(_) | GoToMark(_) | SaveScene(_) | PutScene(_) | GoBack | GoToWaiting | ActOnNow | ToggleTaskbar | WindowsPage(_) | GoToProgram(_) | Timer(_) | Focus | CopyColor | OpenCopied | Put(..) | ForgetCopied | GiveKey(..) | Copy(_) | Report(_) | SelectText(..) | GoogleText(..) | ClickHereAndEnd | FixLayout | OpenTutor | Record | Play(_) | Launch(..) | OpenPage(_) | OpenLink(..) | File(..) | Power(_) | Dock(_) | RunDockMenu(..) | HandOver(_)
        )
    }
}

/// Chooses the labels for the elements of a scan.
pub type Labels<'a> = &'a mut dyn FnMut(Find, &[Element]) -> Vec<String>;

pub struct Session {
    /// Number of the scan being waited for. Answers to earlier ones are dropped.
    pub scan: u32,
    /// The target window, used when an app doesn't say what can be scrolled.
    window: Rect,
    pub elements: Vec<Element>,
    pub menu: Vec<MenuItem>,
    /// Paths of the files that were found.
    files: Vec<String>,
    pub mode: Mode,
    /// The row chosen with arrows in the list after the leader key, or in a list of letters.
    pub row: Option<usize>,
    /// How many desktops there are.
    pub desktops: usize,
    /// The letters of marked windows.
    pub marks: Vec<char>,
    /// The letters of saved window layouts.
    pub scenes: Vec<char>,
    /// What is on the dock, if it is there.
    pub dock: Vec<dock::Item>,
    /// The usable part of the screen the window is on.
    pub screen: Rect,
    pub keys: Keys,
    /// The keys of the user's own sequences.
    sequences: Vec<char>,
    /// What the next hints do.
    action: Action,
    /// Start with search instead of hints.
    search_first: bool,
    /// Typing over hints searches by name, and Shift is for the hints.
    pub type_names: bool,
    /// The window is a browser, where a middle-click opens a link in a new tab.
    pub browser: bool,
    /// How text is selected, and the letters for its hints.
    pub select_by: By,
    purpose: Purpose,
    pub letters: String,
    /// To find names that were typed in the wrong keyboard layout.
    pub layouts: Rc<[Layout]>,
    /// After a click, show hints again.
    pub several: bool,
    /// After a click, go back to where the user is now. Items of other windows get hints too.
    pub come_back: bool,
    /// Only items in this part of the window get hints.
    within: Option<Rect>,
    /// The place that a report is about, and the item if its hint is wrong.
    reported: Option<((i32, i32), Option<Element>)>,
    /// What `Command::Repeat` does, if this window has something to repeat.
    pub repeat: Option<Done>,
    /// The scan under way looks for the item to repeat.
    repeating: bool,
    /// The icon next to the clock that the scan under way looks for, and what to do with it.
    icon: Option<(String, Action)>,
    /// The last scan shown.
    find: Find,
    /// What was just done, to be remembered.
    pub done: Option<Done>,
    /// What was just chosen by name, and what was typed for it, to be remembered.
    pub picked: Option<(Run, String)>,
    /// What the user did before with something in the launcher.
    pub habits: Rc<dyn Fn(Run) -> Known>,
    /// Why something is at the top of the launcher, in the order of `menu`.
    reasons: Vec<&'static str>,
    /// The command that was just used, to be counted.
    pub used: Option<Command>,
    /// The hints are hidden as long as a key is held.
    pub peeking: bool,
    /// Tabs that were found before the list they belong to was ready.
    early: Vec<MenuItem>,
}

impl Session {
    pub fn new(window: Rect) -> Self {
        Self {
            scan: 0,
            window,
            elements: vec![],
            menu: vec![],
            files: vec![],
            mode: Mode::Scanning(vec![]),
            row: None,
            desktops: 0,
            marks: vec![],
            scenes: vec![],
            dock: vec![],
            screen: window,
            keys: Keys::default(),
            sequences: vec![],
            action: Action::Click,
            search_first: false,
            type_names: false,
            browser: false,
            select_by: By::Line,
            purpose: Purpose::Copy,
            letters: String::new(),
            layouts: Rc::new([]),
            several: false,
            come_back: false,
            within: None,
            reported: None,
            repeat: None,
            repeating: false,
            icon: None,
            find: Find::Clickable,
            done: None,
            picked: None,
            habits: Rc::new(|_| Known::default()),
            reasons: vec![],
            used: None,
            peeking: false,
            early: vec![],
        }
    }

    pub fn leader(window: Rect, keys: Keys, sequences: Vec<char>) -> Self {
        Self { keys, sequences, mode: Mode::Leader(Group::Main), ..Self::new(window) }
    }

    /// Clicks an icon next to the clock, by the start of its name.
    pub fn click_icon(&mut self, name: String, action: Action) -> Effect {
        self.icon = Some((name, action));
        Effect::Scan(Find::HiddenIcons)
    }

    /// Carries out what was chosen after the leader key or in the palette.
    pub fn command(&mut self, command: Command) -> Effect {
        self.used = Some(command);
        let mut scan = |action, find| {
            self.action = action;
            Effect::Scan(find)
        };
        match command {
            Command::Hints => scan(Action::Click, Find::Clickable),
            Command::Input => scan(Action::Click, Find::Inputs),
            Command::Repeat => match self.repeat {
                None => Effect::Fail("Nothing to repeat in this window"),
                Some(ref done) => {
                    self.repeating = true;
                    Effect::Scan(match done {
                        Done::Menu { .. } => Find::Menus,
                        Done::Item { find, .. } => *find,
                    })
                }
            },
            Command::Copy => scan(Action::Copy, Find::Clickable),
            Command::CopyLink => scan(Action::Copy, Find::Links),
            Command::Notifications => scan(Action::Click, Find::Notifications),
            Command::CopyCode => scan(Action::Copy, Find::Code),
            Command::History => scan(Action::Click, Find::History),
            Command::DragTo => scan(Action::Carry, Find::Clickable),
            Command::CopyArea => self.show_mode(Mode::Area(Area::new(self.screen))),
            Command::SideBySide => Effect::ListWindows(Wanted::Beside),
            Command::HiddenIcons => scan(Action::Click, Find::HiddenIcons),
            Command::Report => scan(Action::Report, Find::Clickable),
            Command::ClickBack => {
                self.come_back = true;
                Effect::Scan(Find::Clickable)
            }
            Command::Part => self.show_mode(Mode::Part),
            Command::GiveKey => scan(Action::GiveKey, Find::Clickable),
            Command::Hover => scan(Action::Hover, Find::Clickable),
            Command::MiddleClick => scan(Action::MiddleClick, Find::Clickable),
            Command::SelectText => self.choose_text(Purpose::Copy),
            Command::GoogleText => self.choose_text(Purpose::Google),
            Command::ReplaceText => self.choose_text(Purpose::Replace),
            Command::PutCursor => self.choose_text(Purpose::Cursor),
            Command::Scroll => Effect::Scan(Find::ScrollAreas),
            Command::Switch => Effect::ListWindows(Wanted::Go),
            Command::Palette => Effect::Scan(Find::Palette),
            Command::Launcher => Effect::Scan(Find::Launcher),
            Command::Search => {
                self.search_first = true;
                Effect::Scan(Find::Clickable)
            }
            Command::Several => {
                self.several = true;
                Effect::Scan(Find::Clickable)
            }
            Command::Windows => self.show_mode(Mode::Leader(Group::Windows)),
            Command::Desktops => self.show_mode(Mode::Leader(Group::Desktops)),
            Command::Sound => self.show_mode(Mode::Leader(Group::Sound)),
            Command::VolumeDown | Command::VolumeUp | Command::PreviousTrack | Command::NextTrack => {
                Effect::Sound { command, ends: !matches!(self.mode, Mode::Leader(Group::Sound)) }
            }
            Command::PlayPause | Command::Mute => Effect::Sound { command, ends: true },
            Command::DesktopLeft => Effect::GoToDesktop(To::Left),
            Command::DesktopRight => Effect::GoToDesktop(To::Right),
            Command::TakeLeft => Effect::TakeToDesktop(To::Left),
            Command::TakeRight => Effect::TakeToDesktop(To::Right),
            Command::SendAway if self.desktops < 2 => Effect::Fail("There is only one desktop"),
            Command::SendAway => self.show_mode(Mode::SendAway),
            Command::AddDesktop => Effect::AddDesktop,
            Command::CloseDesktop => Effect::CloseDesktop,
            Command::Mark => self.show_mode(Mode::Letter { of: Slot::Mark, set: true }),
            Command::Jump => self.show_mode(Mode::Letter { of: Slot::Mark, set: false }),
            Command::SaveScene => self.show_mode(Mode::Letter { of: Slot::Scene, set: true }),
            Command::Scene if self.scenes.is_empty() => Effect::Fail("No window layout is saved yet"),
            Command::Scene => self.show_mode(Mode::Letter { of: Slot::Scene, set: false }),
            Command::Back => Effect::GoBack,
            Command::Load => Effect::OpenLoad,
            Command::Clipboard => Effect::OpenCopied,
            Command::ForgetCopied => Effect::ForgetCopied,
            Command::Controls => Effect::OpenControls,
            Command::Today => Effect::OpenToday,
            Command::Taskbar => Effect::ToggleTaskbar,
            Command::Now => Effect::ActOnNow,
            Command::Waiting => Effect::GoToWaiting,
            Command::Mouse => self.show_mode(Mode::Mouse),
            Command::Adjust => Effect::StartAdjusting,
            Command::Grid => self.show_mode(Mode::Grid(Grid::new(self.window))),
            Command::FixLayout => Effect::FixLayout,
            Command::Record => Effect::Record,
            Command::Tutor => Effect::OpenTutor,
            _ => Effect::Window(command),
        }
    }

    pub fn start_adjusting(&mut self, resizable: bool) -> Effect {
        self.show_mode(Mode::Adjust { resizable })
    }

    /// The window something is dragged to is in front now. Takes its place, then the keys typed meanwhile.
    pub fn aim(&mut self, window: Rect, from: (i32, i32), step: i32) -> Vec<Effect> {
        self.window = window;
        self.open(Mode::Drop { grid: Grid::new(window), from }, step)
    }

    pub fn list_windows(&mut self, switcher: Switcher, step: i32) -> Vec<Effect> {
        self.open(Mode::Switch(switcher), step)
    }

    fn open(&mut self, mode: Mode, step: i32) -> Vec<Effect> {
        let pending = match &mut self.mode {
            Mode::Scanning(pending) => std::mem::take(pending),
            _ => vec![],
        };
        let first = self.show_mode(mode);
        self.replay(first, pending, step)
    }

    fn choose_text(&mut self, purpose: Purpose) -> Effect {
        self.purpose = purpose;
        Effect::Scan(Find::Words)
    }

    /// The hotkey of the switcher was pressed again.
    pub fn switch_now(&mut self) -> Option<Effect> {
        let Mode::Switch(switcher) = &self.mode else { return None };
        let outcome = switcher.go();
        self.switch(outcome)
    }

    /// The wheel was turned over a slider of the control panel.
    pub fn turn(&mut self, what: What, up: bool) -> Option<Effect> {
        let Mode::Controls(panel) = &mut self.mode else { return None };
        let outcome = panel.turn(what, up);
        self.controlled(outcome)
    }

    fn controlled(&mut self, outcome: controls::Outcome) -> Option<Effect> {
        match outcome {
            controls::Outcome::Ignore => None,
            controls::Outcome::Redraw => Some(Effect::Redraw),
            controls::Outcome::Cancel => Some(Effect::End),
            controls::Outcome::Set(what, value) => Some(Effect::SetControl(what, value)),
            controls::Outcome::Page(page) => Some(Effect::WindowsPage(page)),
            controls::Outcome::Color => Some(self.show_mode(Mode::Mouse)),
        }
    }

    /// What a window in the list was chosen for.
    fn chosen(&self, window: isize) -> Effect {
        match self.mode {
            Mode::Switch(Switcher { wanted: Wanted::Beside, .. }) => Effect::Beside(window),
            Mode::Switch(Switcher { wanted: Wanted::Drop(from), .. }) => Effect::AimAt { window, from },
            _ => Effect::FocusWindow(window),
        }
    }

    fn switch(&mut self, outcome: switcher::Outcome) -> Option<Effect> {
        match outcome {
            switcher::Outcome::Ignore => None,
            switcher::Outcome::Redraw => Some(Effect::Redraw),
            switcher::Outcome::Cancel => Some(Effect::End),
            switcher::Outcome::Go(window) => Some(self.chosen(window)),
            switcher::Outcome::Send(window, desktop) => Some(Effect::SendWindow(window, desktop)),
            switcher::Outcome::Close(window) => Some(Effect::CloseWindow(window)),
            switcher::Outcome::Search => Some(Effect::Scan(Find::Palette)),
        }
    }

    /// How many rows of the list that is showing can be chosen. The last one after the leader key is help.
    fn rows(&self) -> usize {
        match self.mode {
            Mode::Leader(group) => {
                let more = match group {
                    Group::Main => self.sequences.len(),
                    Group::Windows | Group::Sound => 0,
                    Group::Desktops => self.desktops,
                };
                self.keys.group(group).count() + more + 1
            }
            Mode::Letter { of, set: false } => self.saved(of).len(),
            Mode::SendAway => self.desktops,
            _ => 0,
        }
    }

    /// The letters that are in use.
    pub fn saved(&self, of: Slot) -> &[char] {
        match of {
            Slot::Mark => &self.marks,
            Slot::Scene => &self.scenes,
        }
    }

    /// Moves to another row, or does what the chosen one says.
    fn choose(&mut self, press: Press) -> Option<Effect> {
        let count = self.rows();
        if count == 0 {
            return None;
        }
        match press.key {
            Key::Down => self.row = Some(self.row.map_or(0, |r| (r + 1) % count)),
            Key::Up => self.row = Some(self.row.map_or(count - 1, |r| (r + count - 1) % count)),
            _ => return self.run_row(self.row?, press),
        }
        Some(Effect::Redraw)
    }

    fn run_row(&mut self, row: usize, press: Press) -> Option<Effect> {
        let group = match self.mode {
            Mode::Leader(group) => group,
            Mode::SendAway => return Some(Effect::SendToDesktop(To::Number(row))),
            Mode::Letter { of, .. } => return self.saved(of).get(row).map(|&letter| use_letter(of, letter)),
            _ => return None,
        };
        let command = self.keys.group(group).nth(row).map(|(info, _)| info.command);
        if press.key == Key::Right && !matches!(command, Some(Command::Windows | Command::Desktops | Command::Sound | Command::Jump | Command::Scene)) {
            return None; // it only goes into other lists
        }
        if let Some(command) = command {
            return Some(self.command(command));
        }
        let rest = row - self.keys.group(group).count();
        Some(match group {
            Group::Main if rest < self.sequences.len() => Effect::Play(rest),
            Group::Desktops if rest < self.desktops => go_to_desktop(rest, press),
            _ => self.show_mode(Mode::Help(Box::new(Mode::Leader(group)))),
        })
    }

    fn show_mode(&mut self, mode: Mode) -> Effect {
        self.mode = mode;
        self.row = None;
        Effect::Redraw
    }

    /// Keys that were typed while already waiting are kept.
    pub fn wait_for(&mut self, scan: u32) {
        self.scan = scan;
        self.early.clear();
        self.peeking = false;
        if !matches!(self.mode, Mode::Scanning(_)) {
            self.mode = Mode::Scanning(vec![]);
        }
    }

    /// True if something is showing at places that are wrong once the window scrolls, or is about to.
    pub fn sticks_to_places(&self) -> bool {
        let mode = match &self.mode {
            Mode::Help(before) => before,
            mode => mode,
        };
        !matches!(self.find, Find::Notifications | Find::History | Find::HiddenIcons)
            && match mode {
                Mode::Hints { .. } | Mode::Select(_) | Mode::GiveKey(_) => true,
                Mode::Search(_) => !self.elements.is_empty(),
                Mode::Scanning(_) => self.several,
                _ => false,
            }
    }

    /// Adds tabs or new apps to the search they were looked up for. Nobody waits for them.
    pub fn add_tabs(&mut self, scan: u32, tabs: Vec<MenuItem>) -> Option<Effect> {
        if scan != self.scan {
            return None;
        }
        match &mut self.mode {
            Mode::Scanning(_) => {
                self.early.extend(tabs);
                None
            }
            Mode::Search(search) if matches!(self.find, Find::Palette | Find::Launcher | Find::Extension) => {
                search.add(tabs.iter().map(|t| t.path.clone()));
                self.menu.extend(tabs);
                Some(Effect::Redraw)
            }
            _ => None,
        }
    }

    /// Files that were found for what is typed: how each is searched for, how it is shown, and its path.
    pub fn set_files(&mut self, files: Vec<(String, String, String)>) -> Option<Effect> {
        let (Mode::Search(search), Find::Launcher) = (&mut self.mode, self.find) else { return None };
        if files.is_empty() && self.files.is_empty() {
            return None;
        }
        search.replace_last(files.iter().map(|f| f.0.clone()));
        self.menu.retain(|m| !matches!(m.run, Run::File(_)));
        self.menu.extend(files.iter().enumerate().map(|(i, f)| MenuItem { path: f.1.clone(), run: Run::File(i) }));
        self.files = files.into_iter().map(|f| f.2).collect();
        Some(Effect::Redraw)
    }

    /// Takes a scan result, then replays the keys typed while waiting for it.
    pub fn scanned(
        &mut self,
        scan: u32,
        find: Find,
        found: Option<Found>,
        labels: Labels,
        step: i32,
    ) -> Vec<Effect> {
        let Mode::Scanning(pending) = &mut self.mode else { return vec![] };
        if scan != self.scan {
            return vec![];
        }
        let pending = std::mem::take(pending);
        let first = self.show(find, found, labels);
        self.replay(first, pending, step)
    }

    /// Goes on with the keys that were typed too early.
    fn replay(&mut self, first: Effect, pending: Vec<Press>, step: i32) -> Vec<Effect> {
        let mut pending = pending.into_iter();
        let mut effects = vec![first];
        loop {
            // After these there are new hints, and the other keys are for them.
            let goes_on = match effects.last() {
                Some(Effect::Click(..)) => self.several,
                Some(Effect::Scan(_) | Effect::ReadText | Effect::ListWindows(_) | Effect::AimAt { .. }) => true,
                _ => false,
            };
            if goes_on || effects.last().is_some_and(Effect::is_final) {
                // Nobody would see the hints, so drawing them only costs time.
                effects.retain(|e| !matches!(e, Effect::PlaceHints | Effect::Redraw));
                if goes_on {
                    self.mode = Mode::Scanning(pending.collect());
                }
                return effects;
            }
            let Some(press) = pending.next() else { return effects };
            effects.extend(self.key(press, step));
        }
    }

    fn show(&mut self, find: Find, found: Option<Found>, labels: Labels) -> Effect {
        let found = match (found, find) {
            (Some(f), _) => f,
            // Not knowing the scroll areas is fine, the middle of the window usually works.
            (None, Find::ScrollAreas | Find::Place(..)) => Found::default(),
            // That is worth a report too.
            (None, Find::Clickable) if self.action == Action::Report => Found::default(),
            (None, Find::Text | Find::Words | Find::Area(_)) => return Effect::Fail("Windows can't read text here"),
            (None, Find::Clickable | Find::Links | Find::Inputs | Find::Opened | Find::Palette | Find::Launcher | Find::Extension | Find::Copied | Find::Menus | Find::Notifications | Find::Code | Find::History | Find::OldCode | Find::HiddenIcons) => return Effect::Fail("This window can't be read"),
        };
        self.elements = found.elements;
        self.menu = found.menu;
        if let Some(part) = self.within {
            // Entries of closed menus are in no part.
            self.menu.clear();
            let is_in = |(x, y): (i32, i32)| part.left <= x && x < part.right && part.top <= y && y < part.bottom;
            self.elements.retain(|e| !e.outside && is_in(e.rect.center()));
        }
        if find == Find::ScrollAreas {
            // They are numbered, so in the order of reading.
            self.elements.sort_by_key(|e| (e.rect.top, e.rect.left));
        }
        self.menu.append(&mut self.early);
        self.find = find;
        if std::mem::take(&mut self.repeating) {
            return self.do_again().unwrap_or(Effect::Fail("That item is no longer here"));
        }
        self.reasons.clear();
        match find {
            Find::Inputs if self.elements.is_empty() => Effect::Fail("No text field here"),
            Find::Inputs if self.elements.len() == 1 => self.run(0, self.action).unwrap_or(Effect::End),
            Find::ScrollAreas if self.elements.len() <= 1 => self.start_scroll(0),
            Find::Palette | Find::Launcher => {
                let mut known: Vec<_> = self.menu.iter().map(|m| (self.habits)(m.run)).collect();
                if find == Find::Launcher {
                    let order = launcher::arrange(&self.menu, &known);
                    self.menu = order.iter().map(|&(i, _)| self.menu[i].clone()).collect();
                    known = order.iter().map(|&(i, _)| std::mem::take(&mut known[i])).collect();
                    self.reasons = order.into_iter().map(|(_, why)| why).collect();
                }
                let search = Search::new(self.menu.iter().map(|m| m.path.clone()), Action::Click);
                let sum = self.menu.iter().position(|m| m.run == Run::Sum);
                let search = search.with_layouts(self.layouts.clone()).with_habits(known).with_sum(sum);
                self.show_mode(Mode::Search(search.list_all()))
            }
            Find::Links if self.elements.is_empty() => Effect::Fail("No link here"),
            Find::Notifications if self.elements.is_empty() => Effect::Fail("No notification is showing. Win+N opens the last ones"),
            Find::Code => match self.elements.first() {
                Some(e) => Effect::Copy(e.name.clone()),
                // Notifications go away after some seconds, but stay in that list.
                None => Effect::Scan(Find::OldCode),
            },
            Find::OldCode => match self.elements.first() {
                Some(e) => Effect::Copy(e.name.clone()),
                None => Effect::Fail("There is no code in the last notifications"),
            },
            Find::Area(_) => match self.elements.first() {
                Some(e) => Effect::Copy(e.name.clone()),
                None => Effect::Fail("No text found there"),
            },
            Find::History if self.elements.is_empty() => Effect::Fail("There are no notifications"),
            Find::HiddenIcons if self.elements.is_empty() => Effect::Fail("No icons next to the clock"),
            Find::HiddenIcons if self.icon.is_some() => {
                let names: Vec<_> = self.elements.iter().map(|e| e.name.as_str()).collect();
                let icon = self.icon.take().and_then(|(name, action)| Some((tray_icons::find(&names, &name)?, action)));
                icon.and_then(|(i, action)| self.run(i, action)).unwrap_or(Effect::Fail("This icon is not next to the clock now"))
            }
            Find::Text | Find::Words if self.elements.is_empty() => Effect::Fail("No text found here"),
            Find::Place(..) => {
                let there = self.elements.first().map_or("", |e| &e.name);
                match self.reported.take() {
                    Some((at, item)) => Effect::Report(report::line(item.as_ref(), at, self.window, there)),
                    None => Effect::End,
                }
            }
            Find::Words => {
                let select = Select::new(&self.elements, self.select_by, self.purpose, &self.letters, self.layouts.clone());
                self.mode = Mode::Select(select);
                Effect::PlaceHints
            }
            Find::Clickable if self.elements.is_empty() && self.action == Action::Report => self.choose_missing(),
            Find::Clickable if self.elements.is_empty() && self.within.is_some() => Effect::Fail("Nothing to click in that part"),
            Find::Clickable if self.elements.is_empty() && self.menu.is_empty() => {
                Effect::Fail("Nothing to click here")
            }
            // Only a closed menu to offer: that needs search.
            Find::Clickable if self.elements.is_empty() || self.search_first => {
                self.start_search(self.action)
            }
            _ => {
                // The letters that items have in the whole window can be long.
                let labels = match self.within {
                    Some(_) => hints::labels(self.elements.len(), &self.letters),
                    None => labels(find, &self.elements),
                };
                let mode = HintMode::new(labels).start_with(self.action);
                let names = (self.type_names && find != Find::ScrollAreas).then(|| self.search(self.action));
                self.mode = Mode::Hints { mode, purpose: find, names };
                Effect::PlaceHints
            }
        }
    }

    fn do_again(&mut self) -> Option<Effect> {
        let last = self.repeat.take()?;
        let (index, action) = match last {
            Done::Item { action, .. } => (last.locate(&self.elements, self.window)?, action),
            Done::Menu { .. } => (self.elements.len() + last.locate_entry(&self.menu)?, Action::Click),
        };
        self.run(index, action)
    }

    fn search(&self, action: Action) -> Search {
        let names = self.elements.iter().map(|e| e.name.clone());
        let paths = self.menu.iter().map(|m| m.path.clone());
        Search::new(names.chain(paths), action).with_layouts(self.layouts.clone())
    }

    fn choose_missing(&mut self) -> Effect {
        self.show_mode(Mode::Missing(Grid::new(self.window)))
    }

    /// Has the place looked at, to note it.
    fn report(&mut self, at: (i32, i32), item: Option<Element>) -> Effect {
        self.reported = Some((at, item));
        Effect::Scan(Find::Place(at.0, at.1))
    }

    fn start_search(&mut self, action: Action) -> Effect {
        self.mode = Mode::Search(self.search(action));
        Effect::Redraw
    }

    /// A key over hints where typing searches. None if it means the same as without that.
    fn type_name(&mut self, press: Press) -> Option<Option<Effect>> {
        let Mode::Hints { mode, names: Some(search), .. } = &mut self.mode else { return None };
        if mode.action().takes_two() {
            return None;
        }
        let searching = !search.query().is_empty();
        // Shift is only needed for the first letter of a hint. Ctrl types nothing, so it is for hints too.
        let in_hint = !mode.typed().is_empty() && matches!(press.key, Key::Letter(_) | Key::Backspace);
        let for_hint = match press.key {
            Key::Letter(_) => press.mods.shift || press.mods.ctrl,
            // Only those that the user gave to an item.
            Key::Digit(n) => (press.mods.shift || press.mods.ctrl || !searching) && mode.labels().contains(&n.to_string()),
            _ => false,
        };
        if in_hint || for_hint {
            let mods = Mods { shift: false, ..press.mods };
            return Some(match mode.key(Press { mods, ..press }) {
                // Those that don't match are not shown.
                hints::Outcome::Run { index, .. } if searching && !search.matches().contains(&index) => None,
                hints::Outcome::Run { index, action } => self.choose_item(index, action, press),
                hints::Outcome::Redraw => Some(Effect::Redraw),
                _ => None,
            });
        }
        if !searching && (press.key == Key::Space || !press.types()) {
            return None;
        }
        if press.key == Key::Slash && !searching {
            return None; // the search as it always was
        }
        let action = mode.action().with(press.mods);
        Some(match search.key(press) {
            search::Outcome::Ignore => None,
            search::Outcome::Redraw => Some(Effect::Redraw),
            search::Outcome::Cancel => Some(Effect::End),
            search::Outcome::Run { index, .. } => self.choose_item(index, action, press),
        })
    }

    fn start_scroll(&mut self, area: usize) -> Effect {
        self.mode = Mode::Scroll(area);
        self.scroll_point().map_or(Effect::Redraw, Effect::PutMouse)
    }

    /// The area being scrolled.
    pub fn scroll_area(&self, index: usize) -> Rect {
        self.elements.get(index).map_or(self.window, |e| e.rect)
    }

    /// Something of ours was clicked. `mods` are the keys held meanwhile.
    pub fn pick(&mut self, pick: Under, mods: Mods, step: i32) -> Option<Effect> {
        let press = |key, shift| Press { key, text: None, mods: Mods { shift: mods.shift || shift, ..mods }, repeat: false };
        let enter = press(Key::Enter, false);
        match (pick, &mut self.mode) {
            (Under::Key(key, shift), _) => self.key(press(key, shift), step),
            (Under::Hint(index), Mode::Hints { mode, purpose, .. }) if index < mode.labels().len() => {
                let areas = *purpose == Find::ScrollAreas;
                match mode.pick(index, enter) {
                    hints::Outcome::Run { index, .. } if areas => Some(self.start_scroll(index)),
                    outcome => self.hinted(outcome, enter),
                }
            }
            (Under::Tile(what), Mode::Controls(panel)) => {
                let outcome = panel.click(what);
                self.controlled(outcome)
            }
            (Under::Level(what, at), Mode::Controls(panel)) => {
                let outcome = panel.slide(what, at);
                self.controlled(outcome)
            }
            (Under::Hint(index), Mode::Select(select)) => {
                let outcome = select.pick_hint(index, mods.shift);
                self.selected(outcome)
            }
            (Under::Match(index), Mode::Search(search) | Mode::Hints { names: Some(search), .. }) => {
                search.select(index).then(|| self.key(enter, step)).flatten()
            }
            (Under::Window(index), Mode::Switch(switcher)) if index < switcher.windows.len() => {
                switcher.selected = index;
                self.key(enter, step)
            }
            (Under::Row(row), Mode::Leader(_) | Mode::Letter { .. } | Mode::SendAway) => self.run_row(row, enter),
            _ => None,
        }
    }

    /// A hint was dragged with the mouse, to another one or just to a place. Its item is dragged there.
    pub fn drop_hint(&self, from: usize, over: Option<Under>, at: (i32, i32)) -> Option<Effect> {
        // Others are not in the window, or have their hint somewhere else.
        let Mode::Hints { purpose: Find::Clickable | Find::Opened | Find::Links | Find::Text, .. } = self.mode else { return None };
        let item = self.elements.get(from)?.rect;
        let to = match over {
            Some(Under::Hint(i)) => self.elements.get(i)?.rect.center(),
            _ => at,
        };
        let inside = (item.left..item.right).contains(&to.0) && (item.top..item.bottom).contains(&to.1);
        (!inside).then(|| Effect::Drag(item.center(), to))
    }

    /// True if this key hides the hints while it is held.
    fn peeks(&self, press: &Press) -> bool {
        let here = match &self.mode {
            // It can be a letter in other layouts, and those search.
            Mode::Hints { names: Some(search), .. } => search.query().is_empty() && !press.text.is_some_and(char::is_alphabetic),
            Mode::Hints { .. } | Mode::Select(_) => true,
            _ => false,
        };
        here && press.key == Key::Quote && !press.repeat && !press.mods.ctrl && !press.mods.shift
    }

    /// The key for that was let go of.
    pub fn stop_peeking(&mut self) -> Option<Effect> {
        if let Mode::Scanning(pending) = &mut self.mode {
            pending.retain(|p| p.key != Key::Quote);
        }
        std::mem::take(&mut self.peeking).then_some(Effect::Redraw)
    }

    /// True if a click next to what is showing closes it. In the other modes there are clicks to be expected.
    pub fn closes_on_click(&self) -> bool {
        !matches!(self.mode, Mode::Scanning(_) | Mode::Scroll(_) | Mode::Mouse | Mode::Adjust { .. })
    }

    /// True if something in the window can depend on the mouse staying where it is, such as a menu that is only
    /// there while the mouse is on its button. Then we must not be under the mouse unless the user moves it.
    pub fn leaves_mouse(&self) -> bool {
        matches!(self.mode, Mode::Hints { .. } | Mode::Select(_) | Mode::GiveKey(_) | Mode::Scroll(_) | Mode::Mouse)
    }

    /// Where the mouse has to be to scroll.
    pub fn scroll_point(&self) -> Option<(i32, i32)> {
        let Mode::Scroll(area) = self.mode else { return None };
        let areas: Vec<_> = self.elements.iter().map(|e| e.rect).collect();
        Some(if areas.is_empty() { self.window.center() } else { scroll::aim(&areas, area) })
    }

    /// What follows from a key over hints, or from a click on one.
    fn hinted(&mut self, outcome: hints::Outcome, press: Press) -> Option<Effect> {
        match outcome {
            hints::Outcome::Ignore => None,
            hints::Outcome::Redraw => Some(Effect::Redraw),
            hints::Outcome::Cancel => Some(Effect::End),
            hints::Outcome::Run { index, action } => self.choose_item(index, action, press),
            hints::Outcome::Drag { from, to } => {
                let at = |i: usize| self.elements[i].rect.center();
                Some(Effect::Drag(at(from), at(to)))
            }
            hints::Outcome::Search | hints::Outcome::ReadText => {
                let Mode::Hints { mode, .. } = &self.mode else { return None };
                let action = mode.action();
                if outcome == hints::Outcome::ReadText && action == Action::Report {
                    return Some(self.choose_missing());
                }
                if outcome == hints::Outcome::ReadText {
                    self.action = action;
                    return Some(Effect::ReadText);
                }
                Some(self.start_search(if action == Action::Drag { Action::Click } else { action }))
            }
        }
    }

    /// The same for text.
    fn selected(&self, outcome: select::Outcome) -> Option<Effect> {
        match outcome {
            select::Outcome::Ignore => None,
            select::Outcome::NewHints => Some(Effect::PlaceHints),
            select::Outcome::Redraw => Some(Effect::Redraw),
            select::Outcome::Cancel => Some(Effect::End),
            select::Outcome::Done(from, to) => {
                let (a, b) = (self.elements[from].rect, self.elements[to].rect);
                let (start, end) = ((a.left, a.center().1), (b.right, b.center().1));
                Some(if self.purpose == Purpose::Google {
                    Effect::GoogleText(start, end, [from, to].map(|w| self.elements[w].name.clone()))
                } else {
                    Effect::SelectText(start, end, self.purpose)
                })
            }
            select::Outcome::Cursor { word, behind } => {
                let r = self.elements[word].rect;
                Some(Effect::Click(Action::Click, (if behind { r.right } else { r.left }, r.center().1)))
            }
        }
    }

    /// None if the key means nothing here.
    pub fn key(&mut self, press: Press, step: i32) -> Option<Effect> {
        if self.peeking && press.key == Key::Quote && press.repeat {
            return None;
        }
        // Another key brings the hints back, also should it be missed that this one went up.
        let hidden = std::mem::take(&mut self.peeking);
        if self.peeks(&press) {
            self.peeking = true;
            return Some(Effect::Redraw);
        }
        self.key_now(press, step).or(hidden.then_some(Effect::Redraw))
    }

    fn key_now(&mut self, press: Press, step: i32) -> Option<Effect> {
        let typing = match &self.mode {
            Mode::Scanning(_) | Mode::Search(_) | Mode::Help(_) => true,
            Mode::Hints { names: Some(search), .. } => !search.query().is_empty(),
            _ => false,
        };
        if !typing && help::is_asked(&press) {
            let before = std::mem::replace(&mut self.mode, Mode::Mouse);
            return Some(self.show_mode(Mode::Help(Box::new(before))));
        }
        if let Some(effect) = self.type_name(press) {
            return effect;
        }
        match &mut self.mode {
            Mode::Help(_) if press.repeat => None,
            Mode::Help(before) => {
                let before = std::mem::replace(&mut **before, Mode::Mouse);
                Some(self.show_mode(before))
            }
            Mode::Scanning(_) if press.key == Key::Escape => Some(Effect::End),
            Mode::Scanning(pending) => {
                pending.push(press);
                None
            }
            // Whoever uses arrows is done with hints, and goes on in the menu that is open, for example.
            Mode::Hints { .. } | Mode::Select(_) if press.key.is_arrow() => Some(Effect::HandOver(press.key)),
            // The hints of a menu may appear just after the arrows were used.
            Mode::Hints { purpose: Find::Opened, .. } if press.key == Key::Enter => Some(Effect::HandOver(press.key)),
            Mode::Hints { mode, purpose: Find::ScrollAreas, .. } => match press.key {
                Key::Letter(_) | Key::Backspace | Key::Escape => match mode.key(press) {
                    hints::Outcome::Run { index, .. } => Some(self.start_scroll(index)),
                    hints::Outcome::Redraw => Some(Effect::Redraw),
                    hints::Outcome::Cancel => Some(Effect::End),
                    _ => None,
                },
                _ => None, // choosing an area is all there is to do
            },
            Mode::Hints { mode, .. } => {
                let outcome = mode.key(press);
                self.hinted(outcome, press)
            }
            Mode::Search(search) => match search.key(press) {
                search::Outcome::Ignore => None,
                search::Outcome::Redraw => Some(Effect::Redraw),
                search::Outcome::Cancel => Some(Effect::End),
                search::Outcome::Run { index, action } => self.choose_item(index, action, press),
            },
            Mode::Select(select) => {
                let outcome = select.key(press);
                self.selected(outcome)
            }
            &mut Mode::Scroll(area) => match scroll::key(press, step) {
                scroll::Outcome::Ignore => None,
                scroll::Outcome::Cancel => Some(Effect::End),
                scroll::Outcome::Vertical(n) => Some(Effect::ScrollVertical(n)),
                scroll::Outcome::Horizontal(n) => Some(Effect::ScrollHorizontal(n)),
                scroll::Outcome::Other(_) if self.elements.len() < 2 => None,
                scroll::Outcome::Other(by) => {
                    let next = (area as isize + by).rem_euclid(self.elements.len() as isize);
                    Some(self.start_scroll(next as usize))
                }
                scroll::Outcome::Area(n) => (n < self.elements.len()).then(|| self.start_scroll(n)),
            },
            Mode::Leader(_) | Mode::Letter { .. } | Mode::SendAway if matches!(press.key, Key::Up | Key::Down) => self.choose(press),
            Mode::Leader(group) if press.repeat => {
                // Only the volume goes on while its key is held.
                let command = self.keys.find(*group, press.command_key()?);
                command.filter(|c| matches!(c, Command::VolumeDown | Command::VolumeUp)).map(|c| self.command(c))
            }
            Mode::Letter { .. } | Mode::SendAway if press.repeat => None,
            Mode::Leader(_) | Mode::Letter { .. } | Mode::SendAway if matches!(press.key, Key::Enter | Key::Right) => self.choose(press),
            Mode::Leader(_) | Mode::Letter { .. } | Mode::SendAway if press.key == Key::Escape => Some(Effect::End),
            Mode::SendAway => match press.key {
                Key::Digit(n) => Some(Effect::SendToDesktop(To::Number(n as usize - 1))),
                Key::Backspace | Key::Left => Some(self.show_mode(Mode::Leader(Group::Desktops))),
                _ => None,
            },
            Mode::Leader(Group::Windows | Group::Desktops | Group::Sound) if matches!(press.key, Key::Backspace | Key::Left) => {
                Some(self.show_mode(Mode::Leader(Group::Main)))
            }
            Mode::Leader(group) => {
                match (*group, press.key) {
                    (Group::Desktops, Key::Digit(n)) => return Some(go_to_desktop(n as usize - 1, press)),
                    (Group::Main, Key::Digit(n)) => return dock::numbered(&self.dock, n).map(if press.mods.shift { Effect::DockMenu } else { Effect::Dock }),
                    (Group::Main, Key::Tab) => return dock::first(&self.dock).map(|go| self.show_mode(Mode::Dock(go))),
                    _ => {}
                }
                let key = press.command_key()?;
                if let Some(command) = self.keys.find(*group, key) {
                    return Some(self.command(command));
                }
                let own = self.sequences.iter().position(|&k| k == key);
                own.filter(|_| *group == Group::Main).map(Effect::Play)
            }
            &mut Mode::Letter { of, set } => match press.key {
                Key::Letter(c) if set => Some(match of {
                    Slot::Mark => Effect::SetMark(c),
                    Slot::Scene => Effect::SaveScene(c),
                }),
                Key::Letter(c) => Some(use_letter(of, c)),
                _ => None,
            },
            Mode::GiveKey(_) if press.repeat => None,
            &mut Mode::GiveKey(index) => match press.key {
                Key::Escape => Some(Effect::End),
                Key::Backspace => Some(Effect::GiveKey(index, None)),
                key => key.label().map(|c| Effect::GiveKey(index, Some(c))),
            },
            Mode::Ask(_) if press.repeat => None, // Enter may still be held from the list
            &mut Mode::Ask(power) => match press.key {
                Key::Enter => Some(Effect::Power(power)),
                Key::Escape | Key::Backspace => Some(Effect::End),
                _ => None,
            },
            Mode::Switch(switcher) => {
                let outcome = switcher.key(press);
                self.switch(outcome)
            }
            &mut Mode::Dock(selected) => match dock::key(&self.dock, selected, press) {
                dock::Outcome::Ignore => None,
                dock::Outcome::Cancel => Some(Effect::End),
                dock::Outcome::Select(go) => Some(self.show_mode(Mode::Dock(go))),
                dock::Outcome::Open(go) => Some(Effect::Dock(go)),
                dock::Outcome::Menu(go) => Some(Effect::DockMenu(go)),
                dock::Outcome::Move { right } => Some(Effect::MoveOnDock { go: selected, right }),
            },
            Mode::Load(panel) => match panel.key(press) {
                load::Outcome::Ignore => None,
                load::Outcome::Redraw => Some(Effect::Redraw),
                load::Outcome::Cancel => Some(Effect::End),
                load::Outcome::Go(program) => Some(Effect::GoToProgram(program)),
                load::Outcome::Close(program) => Some(Effect::CloseProgram(program)),
            },
            Mode::Controls(panel) => {
                let outcome = panel.key(press);
                self.controlled(outcome)
            }
            Mode::Today(panel) => match panel.key(press) {
                today::Outcome::Ignore => None,
                today::Outcome::Redraw => Some(Effect::Redraw),
                today::Outcome::Cancel => Some(Effect::End),
                today::Outcome::Save => Some(Effect::SaveTasks),
                today::Outcome::Do(command @ (Command::PreviousTrack | Command::NextTrack | Command::PlayPause)) => Some(Effect::Sound { command, ends: false }),
                today::Outcome::Do(command) => Some(self.command(command)),
                today::Outcome::Timer(text) => Some(Effect::Timer(text)),
                today::Outcome::Focus => Some(Effect::Focus),
                today::Outcome::Paste(id) => Some(Effect::Put(Run::Copied(id), PutHow::Paste)),
            },
            Mode::DockMenu(menu) => match menu.key(press) {
                dock_menu::Outcome::Ignore => None,
                dock_menu::Outcome::Redraw => Some(Effect::Redraw),
                dock_menu::Outcome::Cancel => Some(Effect::End),
                dock_menu::Outcome::Run(does) => Some(Effect::RunDockMenu(menu.go, does)),
            },
            Mode::Grid(grid) => match grid.key(press) {
                grid::Outcome::Ignore => None,
                grid::Outcome::Redraw => Some(Effect::Redraw),
                grid::Outcome::Cancel => Some(Effect::End),
                grid::Outcome::Click(action, at) => Some(Effect::Click(action, at)),
                grid::Outcome::Mouse(at) => {
                    self.mode = Mode::Mouse;
                    Some(Effect::PutMouse(at))
                }
            },
            Mode::Missing(grid) => match grid.key(press) {
                grid::Outcome::Redraw => Some(Effect::Redraw),
                grid::Outcome::Cancel => Some(Effect::End),
                grid::Outcome::Click(_, at) => Some(self.report(at, None)),
                grid::Outcome::Ignore | grid::Outcome::Mouse(_) => None,
            },
            Mode::Part if press.key == Key::Escape => Some(Effect::End),
            Mode::Part if press.repeat => None,
            Mode::Part => grid::part(self.window, press.key).map(|part| {
                self.within = Some(part);
                Effect::Scan(Find::Clickable)
            }),
            Mode::Area(area) => match area.key(press) {
                grid::Chosen::Ignore => None,
                grid::Chosen::Redraw => Some(Effect::Redraw),
                grid::Chosen::Cancel => Some(Effect::End),
                grid::Chosen::Done(part) => Some(Effect::Scan(Find::Area(part))),
            },
            Mode::Drop { grid, from } => match grid.key(press) {
                grid::Outcome::Redraw => Some(Effect::Redraw),
                grid::Outcome::Cancel => Some(Effect::End),
                grid::Outcome::Click(_, to) => Some(Effect::Carry { from: *from, to }),
                grid::Outcome::Ignore | grid::Outcome::Mouse(_) => None,
            },
            &mut Mode::Adjust { resizable } => match adjust::key(press) {
                adjust::Outcome::Ignore => None,
                adjust::Outcome::Cancel => Some(Effect::End),
                adjust::Outcome::Change(Change::Size(..)) if !resizable => None,
                adjust::Outcome::Change(change) => Some(Effect::Adjust(change)),
            },
            Mode::Mouse => match mouse::key(press) {
                mouse::Outcome::Ignore => None,
                mouse::Outcome::Cancel => Some(Effect::End),
                mouse::Outcome::Move(x, y) => Some(Effect::MoveMouse(x, y)),
                mouse::Outcome::Click(action) => Some(Effect::ClickHere(action)),
                mouse::Outcome::ClickAndEnd => Some(Effect::ClickHereAndEnd),
                mouse::Outcome::ToggleHold => Some(Effect::ToggleHold),
                mouse::Outcome::Color => Some(Effect::CopyColor),
            },
        }
    }

    /// Where the window is.
    pub fn window(&self) -> Rect {
        self.window
    }

    /// What the last scan looked for.
    pub fn find(&self) -> Find {
        self.find
    }

    /// Ctrl double-clicks, which is no use on a link: there it opens a new tab.
    fn choose_item(&mut self, index: usize, action: Action, press: Press) -> Option<Effect> {
        if let (Some(run), Mode::Search(search)) = (self.run_of(index), &self.mode) {
            self.picked = Some((run, search.query().into()));
            if let Run::App { index, window } = run {
                return Some(match (press.mods.ctrl, press.mods.shift, window) {
                    (true, true, _) => Effect::Launch(index, How::Admin),
                    (true, false, _) => Effect::Launch(index, How::Folder),
                    (false, false, Some(window)) => Effect::FocusWindow(window),
                    _ => Effect::Launch(index, How::Usual),
                });
            }
            match run {
                Run::Extension(number) => return Some(Effect::Extension(number, search.typed_for(index).into())),
                Run::Copied(_) | Run::Snippet(_) => {
                    let how = match (press.mods.ctrl, press.mods.shift) {
                        (true, _) if matches!(run, Run::Copied(_)) => PutHow::Forget,
                        (_, true) => PutHow::Copy,
                        _ => PutHow::Paste,
                    };
                    return Some(Effect::Put(run, how));
                }
                Run::Sum => return Some(Effect::Copy(search.answer().into())),
                Run::Link(number) => return Some(Effect::OpenLink(number, search.typed_for(index).into())),
                Run::File(number) => {
                    let how = match (press.mods.ctrl, press.mods.shift) {
                        (false, false) => FileHow::Open,
                        (true, false) => FileHow::Show,
                        (false, true) => FileHow::CopyPath,
                        (true, true) => FileHow::Terminal,
                    };
                    return Some(Effect::File(self.files.get(number)?.clone(), how));
                }
                Run::Timer => return Some(Effect::Timer(search.typed_for(index).into())),
                Run::Line(number) => return Some(Effect::Line(number, press.mods.shift)),
                _ => {}
            }
        }
        let link = self.browser && self.elements.get(index).is_some_and(|e| e.kind == LINK);
        let new_tab = link && press.mods.ctrl && action == Action::DoubleClick;
        self.run(index, if new_tab { Action::MiddleClick } else { action })
    }

    /// The items are the elements on the screen, followed by the entries of closed menus.
    fn run(&mut self, index: usize, action: Action) -> Option<Effect> {
        if action == Action::GiveKey {
            return Some(match self.elements.get(index) {
                // Those have new hints every time.
                _ if self.find != Find::Clickable => Effect::Fail("Text on the screen can't have a key of its own"),
                None => Effect::Fail("An entry of a closed menu can't have a key of its own"),
                Some(e) if e.name.trim().is_empty() => Effect::Fail("This item has no name to recognise it by"),
                Some(_) => self.show_mode(Mode::GiveKey(index)),
            });
        }
        if action == Action::Report {
            return Some(match self.elements.get(index).cloned() {
                Some(e) => self.report(e.rect.center(), Some(e)),
                None => Effect::Fail("An entry of a closed menu has no hint"),
            });
        }
        if action == Action::Carry {
            return Some(match self.elements.get(index) {
                Some(e) if !e.outside => Effect::ListWindows(Wanted::Drop(e.rect.center())),
                _ => Effect::Fail("Only an item of the active window can be dragged to another one"),
            });
        }
        if let Some(e) = self.elements.get(index) {
            if !matches!(self.find, Find::HiddenIcons | Find::History) {
                self.done = Some(Done::item(e, action, self.find, self.window));
            }
            if action == Action::Copy {
                let empty = e.name.trim().is_empty();
                let nothing = Effect::Fail("This item has no text. Press Space to read the screen");
                return Some(if empty { nothing } else { Effect::Copy(e.name.clone()) });
            }
            // With several clicks the whole window gets hints again anyway.
            // Some things only show up while the mouse is on an item.
            let opens = matches!(action, Action::RightClick | Action::Hover) || (action == Action::Click && e.opens_menu);
            let elsewhere = match self.find {
                Find::Notifications | Find::History => true,
                Find::HiddenIcons => action != Action::RightClick,
                _ => false,
            };
            let menu = opens && !self.several && !(self.come_back && action == Action::Click) && !elsewhere;
            let effect = if menu { Effect::OpenMenu } else { Effect::Click };
            return Some(effect(action, e.rect.center()));
        }
        let entry = self.menu.get(index - self.elements.len())?;
        Some(match entry.run {
            Run::Menu(id) => {
                self.done = Some(Done::Menu { path: entry.path.clone(), id });
                Effect::RunMenu(id)
            }
            Run::Window(window) => Effect::FocusWindow(window),
            Run::Tab { window, index } => Effect::GoToTab(window, index),
            Run::Command(command) => self.command(command),
            Run::Sequence(index) => Effect::Play(index),
            Run::App { index, .. } => Effect::Launch(index, How::Usual),
            Run::Page(index) => Effect::OpenPage(index),
            Run::Extension(index) => Effect::Extension(index, String::new()),
            Run::Line(index) => Effect::Line(index, false),
            Run::Timer => Effect::Timer(String::new()),
            Run::Link(index) => Effect::OpenLink(index, String::new()),
            // Those are only there in a search, see `choose_item`.
            Run::Sum | Run::File(_) => return None,
            Run::Copied(_) | Run::Snippet(_) => Effect::Put(entry.run, PutHow::Paste),
            Run::Power(power) if power.asks_first() => self.show_mode(Mode::Ask(power)),
            Run::Power(power) => Effect::Power(power),
        })
    }

    /// An empty list that an extension fills, through `add_tabs`.
    pub fn list(window: Rect, scan: u32, query: &str, layouts: Rc<[Layout]>) -> Self {
        let search = Search::new(std::iter::empty(), Action::Click).with_layouts(layouts).list_all().with_query(query);
        Self { scan, find: Find::Extension, mode: Mode::Search(search), ..Self::new(window) }
    }

    /// What was copied before, and the snippets.
    pub fn copied(window: Rect, menu: Vec<MenuItem>, query: &str, layouts: Rc<[Layout]>) -> Self {
        let search = Search::new(menu.iter().map(|m| m.path.clone()), Action::Click).with_layouts(layouts).list_all().with_query(query);
        Self { find: Find::Copied, mode: Mode::Search(search), menu, ..Self::new(window) }
    }

    /// What is shown at the end of the line of an item.
    pub fn note(&self, index: usize) -> &'static str {
        let Some(run) = self.run_of(index) else { return "" };
        let typed = matches!(&self.mode, Mode::Search(search) if !search.query().is_empty());
        let why = self.reasons.get(index - self.elements.len()).filter(|why| !typed && !why.is_empty());
        why.copied().unwrap_or(launcher::kind(run))
    }

    /// What an item does if it is not on the screen, but was found by name.
    pub fn run_of(&self, index: usize) -> Option<Run> {
        self.menu.get(index.checked_sub(self.elements.len())?).map(|m| m.run)
    }

    /// The name shown for an item in the search results.
    pub fn item_name(&self, index: usize) -> &str {
        match self.elements.get(index) {
            Some(e) => &e.name,
            None => self.menu.get(index - self.elements.len()).map_or("", |m| &m.path),
        }
    }
}

fn use_letter(of: Slot, letter: char) -> Effect {
    match of {
        Slot::Mark => Effect::GoToMark(letter),
        Slot::Scene => Effect::PutScene(letter),
    }
}

/// With Shift the window comes along.
fn go_to_desktop(number: usize, press: Press) -> Effect {
    let to = To::Number(number);
    if press.mods.shift { Effect::TakeToDesktop(to) } else { Effect::GoToDesktop(to) }
}

#[cfg(test)]
mod tests {
    use crate::model::Power;
    use super::*;
    use Effect::*;

    const LETTERS: &str = "ASDF";
    const STEP: i32 = 3;

    fn labels(_: Find, elements: &[Element]) -> Vec<String> {
        hints::labels(elements.len(), LETTERS)
    }

    /// 20x20 elements in a row: element i has its centre at (100 * i + 10, 10).
    fn found(names: &[&str], menu: &[(&str, u32)]) -> Found {
        let element = |(i, n): (usize, &&str)| Element {
            rect: Rect::new(100 * i as i32, 0, 100 * i as i32 + 20, 20),
            name: n.to_string(),
            kind: 0,
            invokable: true,
            opens_menu: n.ends_with("..."),
            outside: false,
        };
        Found {
            elements: names.iter().enumerate().map(element).collect(),
            menu: menu.iter().map(|&(p, id)| MenuItem { path: p.into(), run: Run::Menu(id) }).collect(),
        }
    }

    fn press(c: char) -> Press {
        let (key, text) = match c {
            '↑' => (Key::Up, None),
            '↓' => (Key::Down, None),
            '←' => (Key::Left, None),
            '→' => (Key::Right, None),
            '\t' => (Key::Tab, None),
            '\n' => (Key::Enter, None),
            '\x1b' => (Key::Escape, None),
            '\x08' => (Key::Backspace, None),
            ' ' => (Key::Space, Some(' ')),
            '/' => (Key::Slash, Some('/')),
            '.' => (Key::Period, Some('.')),
            '1'..='9' => (Key::Digit(c as u8 - b'0'), Some(c)),
            '\'' => (Key::Quote, Some('\'')),
            c => (Key::Letter(c.to_ascii_uppercase()), Some(c)),
        };
        Press { key, text, mods: Mods { ctrl: false, shift: c.is_ascii_uppercase() }, repeat: false }
    }

    fn keys(s: &mut Session, text: &str) -> Vec<Effect> {
        text.chars().filter_map(|c| s.key(press(c), STEP)).collect()
    }

    #[test]
    fn one_part_of_the_window_gets_short_hints() {
        let all = found(&["One", "Two", "Three", "Four", "Five", "Six", "Seven"], &[("File > Open", 1)]);
        let mut long = |_: Find, e: &[Element]| vec!["XYZ".to_string(); e.len()];
        let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
        s.letters = LETTERS.into();
        assert_eq!(keys(&mut s, "Fmq"), [Redraw, Scan(Find::Clickable)], "M is no part");
        s.wait_for(1);
        assert_eq!(s.scanned(1, Find::Clickable, Some(all), &mut long, STEP), [PlaceHints]);
        assert_eq!((s.elements.len(), s.menu.len()), (3, 0));
        assert_eq!(keys(&mut s, "d"), [Click(Action::Click, (210, 10))]);
        // Nothing is in the bottom half.
        let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
        keys(&mut s, "F↓");
        s.wait_for(1);
        assert_eq!(s.scanned(1, Find::Clickable, Some(found(&["One"], &[])), &mut long, STEP), [Fail("Nothing to click in that part")]);
    }

    #[test]
    fn a_click_to_come_back_from_waits_for_no_menu() {
        for (key, effect) in [("s", Click(Action::Click, (10, 10))), ("S", OpenMenu(Action::RightClick, (10, 10)))] {
            let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
            assert_eq!(keys(&mut s, "O"), [Scan(Find::Clickable)]);
            s.wait_for(1);
            s.scanned(1, Find::Clickable, Some(found(&["More...", "Two"], &[])), &mut |_, e| hints::labels(e.len(), "SA"), STEP);
            assert_eq!((keys(&mut s, key), s.come_back), (vec![effect], true));
        }
    }

    #[test]
    fn hints_are_reported_without_names() {
        let start = |names: &[&str]| {
            let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
            assert_eq!(keys(&mut s, "R"), [Scan(Find::Clickable)]);
            s.wait_for(1);
            let first = s.scanned(1, Find::Clickable, Some(found(names, &[])), &mut labels, STEP);
            (s, first)
        };
        let answer = |s: &mut Session, at| {
            s.wait_for(2);
            let there = Found { elements: vec![Element { rect: at, name: "Win32".into(), kind: 0, invokable: false, opens_menu: false, outside: false }], menu: vec![] };
            s.scanned(2, Find::Place(0, 0), Some(there), &mut labels, STEP)
        };
        let nowhere = Rect::new(0, 0, 0, 0);
        let (mut s, _) = start(&["Secret", "Two"]);
        assert_eq!(keys(&mut s, "a"), [Scan(Find::Place(10, 10))]);
        assert_eq!(answer(&mut s, nowhere), [Report("wrong: 0 20x20 named invokable | at 1% 1% of 900x900 | Win32".into())]);
        // One that is missing.
        let (mut s, _) = start(&["Secret", "Two"]);
        assert_eq!(keys(&mut s, " s "), [Redraw, Redraw, Scan(Find::Place(450, 450))]);
        assert_eq!(answer(&mut s, nowhere), [Report("missing | at 50% 50% of 900x900 | Win32".into())]);
        // Where nothing was found, all of them are.
        let (s, first) = start(&[]);
        assert!(first == [Redraw] && matches!(s.mode, Mode::Missing(_)));
    }

    #[test]
    fn a_held_key_hides_the_hints() {
        let (quote, held) = (Press { key: Key::Quote, text: Some('\''), ..press('a') }, Press { key: Key::Quote, repeat: true, ..press('a') });
        let mut s = Session::new(Rect::new(0, 0, 900, 900));
        s.scanned(0, Find::Clickable, Some(found(&["One", "Two"], &[])), &mut labels, STEP);
        assert_eq!((s.key(quote, STEP), s.peeking, s.key(held, STEP)), (Some(Redraw), true, None));
        assert_eq!((s.stop_peeking(), s.peeking, s.stop_peeking()), (Some(Redraw), false, None));
        // Any other key shows them again, also one that means nothing.
        s.key(quote, STEP);
        assert_eq!((s.key(press('z'), STEP), s.peeking), (Some(Redraw), false));
        s.key(quote, STEP);
        assert_eq!(s.key(press('s'), STEP), Some(Click(Action::Click, (110, 10))));
    }

    #[test]
    fn a_hint_is_dragged_with_the_mouse() {
        let mut s = Session::new(Rect::new(0, 0, 900, 900));
        s.scanned(0, Find::Clickable, Some(found(&["One", "Two"], &[])), &mut labels, STEP);
        assert_eq!(s.drop_hint(0, None, (400, 300)), Some(Drag((10, 10), (400, 300))));
        assert_eq!(s.drop_hint(0, Some(Under::Hint(1)), (103, 25)), Some(Drag((10, 10), (110, 10))), "to the item of that hint");
        assert_eq!(s.drop_hint(0, None, (15, 5)), None, "a slip");
        s.scanned(0, Find::ScrollAreas, Some(found(&["One", "Two"], &[])), &mut labels, STEP);
        s.mode = Mode::Mouse;
        assert_eq!(s.drop_hint(0, None, (400, 300)), None);
    }

    #[test]
    fn the_mouse_does_what_the_keys_do() {
        let (none, shift) = (Mods::default(), Mods { shift: true, ctrl: false });
        let (mut s, _) = showing(Find::Clickable, found(&["Open", "Save"], &[]));
        assert_eq!(s.pick(Under::Hint(1), none, STEP), Some(Click(Action::Click, (110, 10))));
        assert_eq!(s.pick(Under::Hint(1), shift, STEP), Some(OpenMenu(Action::RightClick, (110, 10))));
        assert_eq!(s.pick(Under::Hint(2), none, STEP), None);
        assert_eq!(s.pick(Under::Row(0), none, STEP), None, "of a list that has gone");
        // A search shows its matches, the best one first.
        keys(&mut s, "/s");
        assert_eq!(s.pick(Under::Match(0), none, STEP), Some(Click(Action::Click, (110, 10))));
        assert_eq!(s.pick(Under::Match(5), none, STEP), None);
        // The rows after the leader key, the last one of which is help.
        let (mut s, _) = after_leader("");
        let first = s.keys.group(Group::Main).next().unwrap().0.command;
        let expected = after_leader("").0.command(first);
        assert_eq!(s.pick(Under::Row(0), none, STEP), Some(expected));
        let (mut s, _) = after_leader("");
        let last = s.rows() - 1;
        s.pick(Under::Row(last), none, STEP);
        assert!(matches!(s.mode, Mode::Help(_)));
        assert_eq!(s.pick(Under::Key(Key::Escape, false), none, STEP), Some(Redraw));
        assert!(matches!(s.mode, Mode::Leader(_)));
        assert_eq!(s.pick(Under::Key(Key::Escape, false), none, STEP), Some(End));
    }

    #[test]
    fn both_ends_of_a_drag_can_be_clicked() {
        let (mut s, _) = showing(Find::Clickable, found(&["Open", "Save"], &[]));
        keys(&mut s, "\t\t\t");
        assert_eq!(s.pick(Under::Hint(0), Mods::default(), STEP), Some(Redraw));
        assert_eq!(s.pick(Under::Hint(1), Mods::default(), STEP), Some(Drag((10, 10), (110, 10))));
    }

    #[test]
    fn a_window_in_the_list_can_be_clicked() {
        let window = |id| switcher::Window { id, letter: None, name: String::new(), closing: false };
        let mut s = Session::new(Rect::new(0, 0, 100, 100));
        s.list_windows(Switcher::new(vec![window(7), window(8)], Wanted::Go, (3, 0)), STEP);
        assert_eq!(s.pick(Under::Window(1), Mods::default(), STEP), Some(FocusWindow(8)));
        assert_eq!(s.pick(Under::Window(2), Mods::default(), STEP), None);
        s.pick(Under::Key(Key::Digit(2), false), Mods::default(), STEP);
        assert_eq!(s.pick(Under::Window(0), Mods::default(), STEP), Some(SendWindow(7, 1)));
    }

    #[test]
    fn arrows_go_on_in_the_app() {
        let (mut s, _) = showing(Find::Opened, found(&["Open", "Save"], &[]));
        assert_eq!(keys(&mut s, "↓"), [HandOver(Key::Down)]);
        assert_eq!(keys(&mut s, "\n"), [HandOver(Key::Enter)]);
        let (mut s, _) = showing(Find::Clickable, found(&["Open", "Save"], &[]));
        assert_eq!(keys(&mut s, "\n→"), [HandOver(Key::Right)]);
        // They choose a match here.
        assert_eq!(keys(&mut s, "/s↓"), [Redraw, Redraw, Redraw]);
    }

    #[test]
    fn ctrl_opens_links_in_a_new_tab() {
        let click = |browser, kind, typed: &str, ctrl| {
            let mut s = waiting();
            s.browser = browser;
            let mut items = found(&["Read more", "Other"], &[]);
            items.elements[0].kind = kind;
            s.scanned(1, Find::Clickable, Some(items), &mut labels, STEP);
            keys(&mut s, typed);
            let label = match &s.mode {
                Mode::Hints { mode, .. } => mode.labels()[0].clone(),
                _ => panic!(),
            };
            let key = Key::Letter(label.chars().next().unwrap());
            s.key(Press { key, text: None, mods: Mods { ctrl, ..Mods::default() }, repeat: false }, STEP)
        };
        let at = (10, 10);
        assert_eq!(click(true, LINK, "", true), Some(Click(Action::MiddleClick, at)));
        assert_eq!(click(true, LINK, "", false), Some(Click(Action::Click, at)));
        assert_eq!(click(true, 0, "", true), Some(Click(Action::DoubleClick, at)));
        assert_eq!(click(false, LINK, "", true), Some(Click(Action::DoubleClick, at)));
        // Chosen with Tab it is meant.
        assert_eq!(click(true, LINK, "\t", false), Some(Click(Action::DoubleClick, at)));
    }

    #[test]
    fn the_volume_goes_on_until_esc() {
        let sound = |command, ends| Sound { command, ends };
        let (mut s, _) = after_leader("j");
        assert_eq!(keys(&mut s, "jk"), [sound(Command::VolumeDown, false), sound(Command::VolumeUp, false)]);
        let held = |c| Press { key: Key::Letter(c), text: None, mods: Mods::default(), repeat: true };
        assert_eq!(s.key(held('K'), STEP), Some(sound(Command::VolumeUp, false)));
        assert_eq!(s.key(held('L'), STEP), None, "it would skip many tracks");
        assert_eq!(keys(&mut s, "p"), [sound(Command::PlayPause, true)]);
        // From the palette there is no list that could stay.
        let louder = Found { elements: vec![], menu: vec![MenuItem { path: "Louder".into(), run: Run::Command(Command::VolumeUp) }] };
        assert_eq!(leader_then("p", Find::Palette, louder, "loud\n").last(), Some(&sound(Command::VolumeUp, true)));
    }

    #[test]
    fn a_code_is_copied_at_once() {
        assert_eq!(after_leader("C").1, [Scan(Find::Code)]);
        assert_eq!(showing(Find::Code, found(&["482913"], &[])).1, [Copy("482913".into())]);
        assert_eq!(showing(Find::Code, Found::default()).1, [Scan(Find::OldCode)], "it may have gone already");
        assert_eq!(showing(Find::OldCode, found(&["482913"], &[])).1, [Copy("482913".into())]);
        assert!(matches!(showing(Find::OldCode, Found::default()).1[..], [Fail(_)]));
    }

    #[test]
    fn hidden_icons_open_their_own_menus() {
        let icons = || found(&["Cloud", "Updates"], &[]);
        assert!(matches!(leader_then("u", Find::HiddenIcons, icons(), "S").last(), Some(OpenMenu(Action::RightClick, _))));
        let mut s = waiting();
        s.click_icon("cloud".into(), Action::Click);
        assert!(matches!(s.scanned(1, Find::HiddenIcons, Some(icons()), &mut labels, STEP)[..], [Click(Action::Click, _)]), "one that was picked");
        let mut s = waiting();
        s.click_icon("Mail".into(), Action::Click);
        assert!(matches!(s.scanned(1, Find::HiddenIcons, Some(icons()), &mut labels, STEP)[..], [Fail(_)]));
        assert!(matches!(showing(Find::HiddenIcons, Found::default()).1[..], [Fail(_)]));
    }

    #[test]
    fn notifications_are_only_clicked() {
        let mut s = waiting();
        let mut items = found(&["Snooze for"], &[]);
        items.elements[0].opens_menu = true;
        s.scanned(1, Find::Notifications, Some(items), &mut labels, STEP);
        assert!(matches!(s.run(0, Action::Click), Some(Click(Action::Click, _))));
        let mut s = waiting();
        let shown = s.scanned(1, Find::Notifications, Some(Found::default()), &mut labels, STEP);
        assert!(matches!(shown[..], [Fail(_)]));
    }

    #[test]
    fn names_can_be_typed_right_away() {
        let new = || {
            let mut s = waiting();
            s.type_names = true;
            let items = found(&["Save", "Send", "Open", "Help", "Find"], &[("File > Export", 7)]);
            s.scanned(1, Find::Clickable, Some(items), &mut labels, STEP);
            s
        };
        // Five items and four letters: the labels are S, D, F, AA, AS.
        let label = |s: &Session, i: usize| match &s.mode {
            Mode::Hints { mode, .. } => mode.labels()[i].clone(),
            _ => panic!(),
        };
        assert_eq!(keys(&mut new(), "sen\n").last(), Some(&Click(Action::Click, (110, 10))));
        assert_eq!(keys(&mut new(), "export\n").last(), Some(&RunMenu(7)));
        let mut s = new();
        keys(&mut s, "s↓");
        assert!(matches!(&s.mode, Mode::Hints { names: Some(n), .. } if n.selected() == 1));
        // Tab chooses the kind of click first, and with something typed the next match.
        assert_eq!(keys(&mut new(), "\topen\n").last(), Some(&Click(Action::DoubleClick, (210, 10))));
        // Hints with Shift, which is not a right-click here. The second letter needs none.
        let mut s = new();
        let (first, long) = (label(&s, 0), label(&s, 4));
        assert_eq!(keys(&mut s, &first), [Click(Action::Click, (10, 10))]);
        assert_eq!(long.len(), 2);
        let typed = format!("{}{}", &long[..1], long[1..].to_lowercase());
        assert_eq!(keys(&mut new(), &typed).last(), Some(&Click(Action::Click, (410, 10))));
        // A hint that is not shown does nothing.
        assert_eq!(keys(&mut new(), &format!("open{first}")).last(), Some(&Redraw));
        // Nothing typed yet: as without it.
        assert_eq!(keys(&mut new(), " "), [ReadText]);
        assert_eq!(keys(&mut new(), "↓"), [HandOver(Key::Down)]);
        assert_eq!(keys(&mut new(), "\x1b"), [End]);
        let mut s = new();
        assert_eq!(keys(&mut s, "a b\x08\x08\x08\x08").len(), 6); // the last one has nothing to delete
        assert!(matches!(&s.mode, Mode::Hints { names: Some(n), .. } if n.query().is_empty()));
    }

    #[test]
    fn arrows_choose_in_the_leader_list() {
        let new = || {
            let mut s = Session::leader(Rect::new(0, 0, 1000, 600), Keys::default(), vec!['N']);
            (s.desktops, s.marks) = (2, vec!['A', 'B']);
            s
        };
        assert_eq!(keys(&mut new(), "\n→"), []); // nothing is chosen yet
        assert_eq!(keys(&mut new(), "↓\n"), [Redraw, Scan(Find::Clickable)]);
        assert_eq!(keys(&mut new(), "↓↓\n"), [Redraw, Redraw, Scan(Find::Inputs)]);
        assert_eq!(keys(&mut new(), "↑↑\n").last(), Some(&Play(0)));
        let mut s = new();
        keys(&mut s, "↑\n");
        assert!(matches!(s.mode, Mode::Help(_)));
        // Right goes into a list, Left comes back.
        let mut s = new();
        keys(&mut s, "↑↑↑↑↑↑↑↑→");
        assert!(matches!(s.mode, Mode::Leader(Group::Desktops)) && s.row.is_none());
        keys(&mut s, "←");
        assert!(matches!(s.mode, Mode::Leader(Group::Main)));
        assert_eq!(keys(&mut new(), "d↑↑\n").last(), Some(&GoToDesktop(To::Number(1))));
        assert_eq!(keys(&mut new(), "'↓↓\n").last(), Some(&GoToMark('B')));
    }

    fn waiting() -> Session {
        let mut s = Session::new(Rect::new(0, 0, 1000, 600));
        s.wait_for(1);
        s
    }

    fn showing(find: Find, f: Found) -> (Session, Vec<Effect>) {
        let mut s = waiting();
        let effects = s.scanned(1, find, Some(f), &mut labels, STEP);
        (s, effects)
    }

    fn clickable(names: &[&str], menu: &[(&str, u32)]) -> Session {
        let (s, effects) = showing(Find::Clickable, found(names, menu));
        assert_eq!(effects, [PlaceHints]);
        s
    }

    #[test]
    fn a_hint_clicks_its_element() {
        assert_eq!(keys(&mut clickable(&["One", "Two"], &[]), "s"), [Click(Action::Click, (110, 10))]);
        assert_eq!(keys(&mut clickable(&["One", "Two"], &[]), "S"), [OpenMenu(Action::RightClick, (110, 10))]);
        let tab = keys(&mut clickable(&["One", "Two"], &[]), "\ta");
        assert_eq!(tab, [Redraw, Click(Action::DoubleClick, (10, 10))]);
    }

    #[test]
    fn a_menu_button_opens_a_menu_only_when_clicked() {
        let more = || clickable(&["One", "More..."], &[]);
        assert_eq!(keys(&mut more(), "s"), [OpenMenu(Action::Click, (110, 10))]);
        assert_eq!(keys(&mut more(), "/more\n").last(), Some(&OpenMenu(Action::Click, (110, 10))));
        assert_eq!(keys(&mut more(), "\ts"), [Redraw, Click(Action::DoubleClick, (110, 10))]);
    }

    #[test]
    fn hints_on_an_opened_menu_work_like_the_first_ones() {
        let (mut s, effects) = showing(Find::Opened, found(&["Rename", "More..."], &[]));
        assert_eq!(effects, [PlaceHints]);
        assert_eq!(keys(&mut s, "s"), [OpenMenu(Action::Click, (110, 10))]);
    }

    #[test]
    fn drag_goes_from_the_first_hint_to_the_second() {
        let mut s = clickable(&["One", "Two", "Three"], &[]);
        assert_eq!(keys(&mut s, "\t\t\tad"), [Redraw, Redraw, Redraw, Redraw, Drag((10, 10), (210, 10))]);
    }

    #[test]
    fn search_clicks_the_match_or_runs_a_closed_menu() {
        let menu = [("File > Save", 7), ("File > Close", 8)];
        let mut s = clickable(&["Alpha", "Beta"], &menu);
        assert_eq!(keys(&mut s, "/bet\n").last(), Some(&Click(Action::Click, (110, 10))));
        let mut s = clickable(&["Alpha", "Beta"], &menu);
        assert_eq!(keys(&mut s, "/clo\n").last(), Some(&RunMenu(8)));
        assert_eq!((s.item_name(1), s.item_name(3)), ("Beta", "File > Close"));
    }

    #[test]
    fn search_started_while_dragging_clicks() {
        let mut s = clickable(&["Alpha", "Beta"], &[]);
        assert_eq!(keys(&mut s, "\t\t\t/alp\n").last(), Some(&Click(Action::Click, (10, 10))));
    }

    #[test]
    fn a_window_with_only_a_closed_menu_opens_search() {
        let (mut s, effects) = showing(Find::Clickable, found(&[], &[("File > Save", 7)]));
        assert_eq!(effects, [Redraw]);
        assert_eq!(keys(&mut s, "save\n").last(), Some(&RunMenu(7)));
    }

    #[test]
    fn keys_typed_during_the_scan_are_replayed_until_the_click() {
        let mut s = waiting();
        assert!(keys(&mut s, "sa").is_empty());
        let effects = s.scanned(1, Find::Clickable, Some(found(&["One", "Two"], &[])), &mut labels, STEP);
        assert_eq!(effects, [Click(Action::Click, (110, 10))], "no hints are drawn, and the second key must not act");
    }

    #[test]
    fn keys_typed_ahead_are_kept_for_the_next_hints() {
        let two = || Some(found(&["One", "Two"], &[]));
        let mut s = waiting();
        s.several = true;
        keys(&mut s, "sa");
        assert_eq!(s.scanned(1, Find::Clickable, two(), &mut labels, STEP), [Click(Action::Click, (110, 10))]);
        s.wait_for(0); // the pause after a click
        keys(&mut s, "s");
        s.wait_for(2);
        assert_eq!(s.scanned(2, Find::Clickable, two(), &mut labels, STEP), [Click(Action::Click, (10, 10))]);
        s.wait_for(3);
        assert_eq!(s.scanned(3, Find::Clickable, two(), &mut labels, STEP), [Click(Action::Click, (110, 10))]);
        // The letter is for a hint on the text, not for one of those Space replaces.
        let mut s = waiting();
        keys(&mut s, " s");
        assert_eq!(s.scanned(1, Find::Clickable, two(), &mut labels, STEP), [ReadText]);
        s.wait_for(2);
        assert_eq!(s.scanned(2, Find::Text, two(), &mut labels, STEP), [Click(Action::Click, (110, 10))]);
    }

    #[test]
    fn scrolling_matters_to_all_that_shows_places() {
        let after = |typed: &str| {
            let mut s = clickable(&["One", "Two"], &[]);
            keys(&mut s, typed);
            s
        };
        assert!(after("").sticks_to_places());
        assert!(after("/on").sticks_to_places());
        let mut s = after("");
        s.key(Press { mods: Mods { shift: true, ctrl: false }, ..press('/') }, STEP);
        assert!(matches!(s.mode, Mode::Help(_)) && s.sticks_to_places());
        assert!(!waiting().sticks_to_places());
        assert!(!showing(Find::Palette, found(&[], &[("Window", 1)])).0.sticks_to_places());
        assert!(!showing(Find::Notifications, found(&["Snooze"], &[])).0.sticks_to_places());
        assert!(!showing(Find::ScrollAreas, found(&["List"], &[])).0.sticks_to_places());
    }

    #[test]
    fn late_results_are_dropped() {
        let mut s = waiting();
        s.wait_for(2);
        assert!(s.scanned(1, Find::Clickable, Some(found(&["Old"], &[])), &mut labels, STEP).is_empty());
        assert!(matches!(s.mode, Mode::Scanning(_)) && s.elements.is_empty());
        assert_eq!(s.scanned(2, Find::Clickable, Some(found(&["New"], &[])), &mut labels, STEP), [PlaceHints]);
        assert!(s.scanned(2, Find::Clickable, Some(found(&["Twice"], &[])), &mut labels, STEP).is_empty());
        assert_eq!(s.elements[0].name, "New");
    }

    #[test]
    fn escape_ends_every_mode() {
        assert_eq!(keys(&mut waiting(), "\x1b"), [End]);
        assert_eq!(keys(&mut clickable(&["One"], &[]), "\x1b"), [End]);
        assert_eq!(keys(&mut clickable(&["One"], &[]), "/o\x1b").last(), Some(&End));
        let (mut s, _) = showing(Find::ScrollAreas, found(&["List"], &[]));
        assert_eq!(keys(&mut s, "\x1b"), [End]);
    }

    #[test]
    fn one_scroll_area_is_scrolled_at_once() {
        let (mut s, effects) = showing(Find::ScrollAreas, found(&["List"], &[]));
        assert_eq!(effects, [PutMouse((10, 10))]);
        assert_eq!(keys(&mut s, "jkL"), [ScrollVertical(3), ScrollVertical(-3), ScrollHorizontal(3)]);
    }

    #[test]
    fn several_scroll_areas_are_chosen_with_a_hint_and_nothing_else() {
        let (mut s, effects) = showing(Find::ScrollAreas, found(&["List", "Page"], &[]));
        assert_eq!(effects, [PlaceHints]);
        assert!(keys(&mut s, "\t\t\t/ ").is_empty(), "no drag, search or text here");
        assert_eq!(keys(&mut s, "sj"), [PutMouse((110, 10)), ScrollVertical(3)]);
        // Another area without leaving.
        assert_eq!(keys(&mut s, "\tj"), [PutMouse((10, 10)), ScrollVertical(3)]);
        assert_eq!(keys(&mut s, "2139"), [PutMouse((110, 10)), PutMouse((10, 10))]);
        let back = Press { mods: Mods { ctrl: false, shift: true }, ..press('\t') };
        assert_eq!(s.key(back, STEP), Some(PutMouse((110, 10))));
        let (mut s, _) = showing(Find::ScrollAreas, found(&["List"], &[]));
        assert_eq!(keys(&mut s, "\t2"), []);
    }

    #[test]
    fn unknown_scroll_areas_fall_back_to_the_middle_of_the_window() {
        let mut s = waiting();
        assert_eq!(s.scanned(1, Find::ScrollAreas, None, &mut labels, STEP), [PutMouse((500, 300))]);
    }

    #[test]
    fn space_reads_text_and_hints_it() {
        let mut s = clickable(&["One"], &[]);
        assert_eq!(keys(&mut s, " "), [ReadText]);
        s.wait_for(2);
        assert_eq!(s.scanned(2, Find::Text, Some(found(&["Painted", "Words"], &[])), &mut labels, STEP), [PlaceHints]);
        assert_eq!(keys(&mut s, "s"), [Click(Action::Click, (110, 10))]);
    }

    fn after_leader(text: &str) -> (Session, Vec<Effect>) {
        let mut s = Session::leader(Rect::new(0, 0, 1000, 600), Keys::default(), vec![]);
        let effects = keys(&mut s, text);
        (s, effects)
    }

    /// Types a command, answers its scan, then types the rest.
    fn leader_then(command: &str, find: Find, f: Found, rest: &str) -> Vec<Effect> {
        let (mut s, effects) = after_leader(command);
        assert_eq!(effects.last(), Some(&Scan(find)));
        s.wait_for(1);
        s.scanned(1, find, Some(f), &mut labels, STEP);
        keys(&mut s, rest)
    }

    #[test]
    fn leader_commands_about_windows() {
        assert_eq!(after_leader("wh").1, [Redraw, Window(Command::FocusLeft)]);
        assert_eq!(after_leader("wH").1, [Redraw, Window(Command::SnapLeft)]);
        assert_eq!(after_leader("wmc").1, [Redraw, Redraw, SetMark('C')]);
        assert_eq!(after_leader("'c").1, [Redraw, GoToMark('C')]);
        assert_eq!(after_leader("o").1, [GoBack]);
        assert_eq!(after_leader("I").1, [ActOnNow]);
        assert_eq!(after_leader("M").1, [OpenLoad]);
        assert_eq!(after_leader("V").1, [OpenCopied]);
        let item = |path: &str, run| MenuItem { path: path.into(), run };
        let copied = |mods| {
            let menu = vec![item("new text", Run::Copied(7)), item("old text", Run::Copied(3)), item("Address", Run::Snippet(0))];
            let mut s = Session::copied(Rect::new(0, 0, 1000, 600), menu, "", Rc::new([]));
            s.key(Press { key: Key::Enter, text: None, mods, repeat: false }, STEP)
        };
        let (shift, ctrl) = (Mods { shift: true, ..Mods::default() }, Mods { ctrl: true, ..Mods::default() });
        assert_eq!(copied(Mods::default()), Some(Put(Run::Copied(7), PutHow::Paste)));
        assert_eq!((copied(shift), copied(ctrl)), (Some(Put(Run::Copied(7), PutHow::Copy)), Some(Put(Run::Copied(7), PutHow::Forget))));
        assert_eq!(after_leader("J").1, [OpenControls]);
        assert_eq!(after_leader("T").1, [ToggleTaskbar]);
        assert_eq!(after_leader("W").1, [GoToWaiting]);
    }

    #[test]
    fn the_dock_is_used_after_the_leader_key() {
        let window = |id: isize| dock::Item { go: Go::Window(id), number: Some(id as u8), keys: String::new(), text: String::new(), active: id == 2 };
        let start = || {
            let mut s = after_leader("").0;
            s.dock = vec![window(1), window(2), dock::Item { go: Go::Clock, number: None, ..window(3) }];
            s
        };
        let press = |key| Press { key, text: None, mods: Mods::default(), repeat: false };
        assert_eq!(start().key(press(Key::Digit(1)), STEP), Some(Effect::Dock(Go::Window(1))));
        assert_eq!(start().key(press(Key::Digit(9)), STEP), None);
        let mut s = start();
        assert_eq!(s.key(press(Key::Tab), STEP), Some(Redraw));
        assert!(matches!(s.mode, Mode::Dock(Go::Window(2))));
        s.key(press(Key::Letter('L')), STEP);
        let sort = Press { mods: Mods { shift: true, ..Mods::default() }, ..press(Key::Left) };
        assert_eq!(s.key(sort, STEP), Some(Effect::MoveOnDock { go: Go::Clock, right: false }));
        assert_eq!(s.key(press(Key::Enter), STEP), Some(Effect::Dock(Go::Clock)));
        assert_eq!(s.key(press(Key::Escape), STEP), Some(End));
        let mut without = after_leader("").0;
        assert_eq!((without.key(press(Key::Tab), STEP), without.key(press(Key::Digit(1)), STEP)), (None, None));
    }

    #[test]
    fn window_layouts_are_saved_and_used_by_letter() {
        assert_eq!(after_leader("wSc").1, [Redraw, Redraw, SaveScene('C')]);
        assert_eq!(after_leader("ww").1, [Redraw, Fail("No window layout is saved yet")]);
        let new = || {
            let mut s = Session::leader(Rect::new(0, 0, 1000, 600), Keys::default(), vec![]);
            (s.marks, s.scenes) = (vec!['M'], vec!['A', 'B']);
            s
        };
        assert_eq!(keys(&mut new(), "wwb").last(), Some(&PutScene('B')));
        assert_eq!(keys(&mut new(), "ww↓↓\n").last(), Some(&PutScene('B')));
        assert_eq!(keys(&mut new(), "'↓\n").last(), Some(&GoToMark('M')));
    }

    #[test]
    fn the_launcher_has_files_links_and_sums() {
        let open = || {
            let mut s = Session::leader(Rect::new(0, 0, 1000, 600), Keys::default(), vec![]);
            assert_eq!(keys(&mut s, "A"), [Scan(Find::Launcher)]);
            s.wait_for(1);
            s.habits = Rc::new(|run| Known { word: (run == Run::Link(0)).then(|| "g".into()), ..Default::default() });
            let item = |path: &str, run| MenuItem { path: path.into(), run };
            let menu = vec![item("Notes", Run::Page(4)), item("", Run::Sum), item("Google", Run::Link(0))];
            s.scanned(1, Find::Launcher, Some(Found { elements: vec![], menu }), &mut labels, STEP);
            s
        };
        assert_eq!(keys(&mut open(), "6*7\n").last(), Some(&Copy("42".into())));
        assert_eq!(keys(&mut open(), "g Rust Book\n").last(), Some(&OpenLink(0, "Rust Book".into())));
        let file = |n: &str| (n.to_string(), format!("{n}   in Work"), format!("C:\\Work\\{n}"));
        let mut s = open();
        keys(&mut s, "note");
        assert_eq!(s.set_files(vec![file("note a"), file("note b")]), Some(Redraw));
        assert_eq!(s.set_files(vec![file("note b")]), Some(Redraw));
        assert_eq!(keys(&mut s, "↓\n").last(), Some(&File("C:\\Work\\note b".into(), FileHow::Open)));
        let mut s = open();
        keys(&mut s, "note");
        s.set_files(vec![file("note b")]);
        assert_eq!(keys(&mut s, "\n").last(), Some(&OpenPage(4)), "files never take the first place");
        assert_eq!(open().set_files(vec![]), None);
    }

    #[test]
    fn an_item_gets_a_key_of_its_own() {
        let first = LETTERS.chars().next().unwrap().to_ascii_lowercase();
        let second = LETTERS.chars().nth(1).unwrap().to_ascii_lowercase();
        let choose = |typed: &str| {
            let typed = typed.replace('1', &first.to_string()).replace('2', &second.to_string());
            leader_then("k", Find::Clickable, found(&["Save", " "], &[("File > Open", 5)]), &typed)
        };
        assert_eq!(choose("17"), [Redraw, GiveKey(0, Some('7'))]);
        assert_eq!(choose("1q"), [Redraw, GiveKey(0, Some('Q'))]);
        assert_eq!(choose("1\x08"), [Redraw, GiveKey(0, None)]);
        assert_eq!(choose("1\x1b"), [Redraw, End]);
        assert!(matches!(choose("2")[..], [Fail(_)]), "no name");
        assert!(matches!(choose("/open\n").last(), Some(Fail(_))), "not on the screen");
        assert_eq!(after_leader("w\x08f").1, [Redraw, Redraw, Scan(Find::Clickable)]);
        assert_eq!(after_leader("b").1, [ListWindows(Wanted::Go)]);
        assert_eq!(after_leader("x\x1b").1, [End], "an unknown key does nothing");
    }

    fn list(ids: &[(isize, char)], wanted: Wanted) -> Switcher {
        let window = |&(id, c): &(isize, char)| switcher::Window { id, letter: Some(c), name: String::new(), closing: false };
        Switcher::new(ids.iter().map(window).collect(), wanted, (2, 0))
    }

    #[test]
    fn the_launcher_starts_apps_and_goes_to_open_ones() {
        let app = |path: &str, index, window| MenuItem { path: path.into(), run: Run::App { index, window } };
        let items = || Found {
            elements: vec![],
            menu: vec![app("Alpha", 0, None), app("Beta", 1, Some(7)), app("Gamma", 2, None),
                MenuItem { path: "Restart the PC".into(), run: Run::Power(Power::Restart) },
                MenuItem { path: "Sleep".into(), run: Run::Power(Power::Sleep) },
                MenuItem { path: "Mouse".into(), run: Run::Page(4) }],
        };
        let open = || {
            let mut s = Session::new(Rect::new(0, 0, 100, 100));
            s.habits = Rc::new(|run| match run {
                Run::App { index: 2, .. } => Known { score: 100, last: 9, ..Default::default() },
                _ => Known::default(),
            });
            s.wait_for(1);
            s.scanned(1, Find::Launcher, Some(items()), &mut |_, _| vec![], STEP);
            s
        };
        let press = |key, ctrl, shift| Press { key, text: None, mods: Mods { ctrl, shift }, repeat: false };
        let after = |text: &str, ctrl, shift| {
            let mut s = open();
            keys(&mut s, text);
            let effect = s.key(press(Key::Enter, ctrl, shift), STEP);
            (effect, s.picked.take())
        };
        let s = open();
        assert_eq!((s.item_name(0), s.note(0), s.item_name(1), s.note(1), s.note(2)), ("Gamma", "last used", "Alpha", "", "open"));
        assert_eq!(after("", false, false), (Some(Launch(2, How::Usual)), Some((Run::App { index: 2, window: None }, String::new()))));
        assert_eq!(after("bet", false, false), (Some(FocusWindow(7)), Some((Run::App { index: 1, window: Some(7) }, "bet".into()))));
        assert_eq!(after("bet", false, true).0, Some(Launch(1, How::Usual)));
        assert_eq!(after("bet", true, false).0, Some(Launch(1, How::Folder)));
        assert_eq!(after("alp", true, true).0, Some(Launch(0, How::Admin)));
        assert_eq!(after("mouse", false, false).0, Some(OpenPage(4)));
        assert_eq!(after("sleep", false, false).0, Some(Effect::Power(Power::Sleep)));
        let mut s = open();
        keys(&mut s, "restart");
        assert_eq!(s.key(press(Key::Enter, false, false), STEP), Some(Redraw), "asks first");
        assert_eq!(s.key(Press { repeat: true, ..press(Key::Enter, false, false) }, STEP), None);
        assert_eq!(s.key(press(Key::Enter, false, false), STEP), Some(Effect::Power(Power::Restart)));
        assert_eq!(leader_then("A", Find::Launcher, items(), "alpha\n").last(), Some(&Launch(0, How::Usual)));
    }

    #[test]
    fn windows_go_side_by_side_or_to_another_desktop() {
        let (mut s, effects) = after_leader("wv");
        assert_eq!(effects.last(), Some(&ListWindows(Wanted::Beside)));
        s.list_windows(list(&[(1, 'C'), (2, 'T')], Wanted::Beside), STEP);
        assert_eq!(keys(&mut s, "t"), [Beside(2)]);
        let (mut s, _) = after_leader("b");
        s.list_windows(list(&[(1, 'C'), (2, 'T')], Wanted::Go), STEP);
        assert_eq!(keys(&mut s, "2t"), [Redraw, SendWindow(2, 1)]);
    }

    #[test]
    fn an_item_is_dragged_to_another_window() {
        // All typed before the hints were there.
        let (mut s, _) = after_leader("D");
        s.wait_for(1);
        keys(&mut s, "st");
        let effects = s.scanned(1, Find::Clickable, Some(found(&["File", "Other"], &[])), &mut labels, STEP);
        assert_eq!(effects, [ListWindows(Wanted::Drop((110, 10)))]);
        let effects = s.list_windows(list(&[(1, 'C'), (2, 'T')], Wanted::Drop((110, 10))), STEP);
        assert_eq!(effects, [AimAt { window: 2, from: (110, 10) }]);
        s.wait_for(0);
        let target = Rect::new(0, 0, 900, 900);
        assert_eq!(s.aim(target, (10, 10), STEP), [Redraw]);
        assert_eq!(keys(&mut s, "q "), [Redraw, Carry { from: (10, 10), to: (150, 150) }]);
        let mut other = found(&["File", "Taskbar"], &[]);
        other.elements[1].outside = true;
        assert!(matches!(leader_then("D", Find::Clickable, other, "S").last(), Some(Fail(_))));
    }

    #[test]
    fn a_part_of_the_screen_is_read() {
        let (mut s, _) = after_leader("Y");
        let part = s.screen;
        assert_eq!(keys(&mut s, "\n"), [Scan(Find::Area(part))]);
        s.wait_for(1);
        let text = s.scanned(1, Find::Area(part), Some(found(&["one\ntwo"], &[])), &mut labels, STEP);
        assert_eq!(text, [Copy("one\ntwo".into())]);
        assert!(matches!(showing(Find::Area(part), Found::default()).1[..], [Fail(_)]));
    }

    #[test]
    fn leader_commands_about_desktops() {
        assert_eq!(after_leader("dl").1, [Redraw, GoToDesktop(To::Right)]);
        assert_eq!(after_leader("dH").1, [Redraw, TakeToDesktop(To::Left)]);
        assert_eq!(after_leader("d3").1, [Redraw, GoToDesktop(To::Number(2))]);
        assert_eq!(after_leader("dn").1, [Redraw, AddDesktop]);
        assert!(after_leader("3").1.is_empty(), "numbers only count after the key for desktops");
        let (mut s, _) = after_leader("d");
        let mods = Mods { shift: true, ..Default::default() };
        let press = Press { key: Key::Digit(1), text: None, mods, repeat: false };
        assert_eq!(s.key(press, STEP), Some(TakeToDesktop(To::Number(0))));
        let away = |desktops, typed| {
            let (mut s, _) = after_leader("d");
            s.desktops = desktops;
            keys(&mut s, typed)
        };
        assert_eq!(away(3, "s2"), [Redraw, SendToDesktop(To::Number(1))]);
        assert_eq!(away(3, "s↓↓\n").last(), Some(&SendToDesktop(To::Number(1))));
        assert_eq!(away(3, "s←l").last(), Some(&GoToDesktop(To::Right)), "back to the commands");
        assert!(matches!(away(1, "s")[..], [Fail(_)]));
    }

    #[test]
    fn leader_commands_with_hints() {
        let two = || found(&["One", "Two"], &[]);
        assert_eq!(leader_then("f", Find::Clickable, two(), "s"), [Click(Action::Click, (110, 10))]);
        assert_eq!(leader_then("y", Find::Clickable, two(), "s"), [Copy("Two".into())]);
        assert_eq!(leader_then("h", Find::Clickable, two(), "S"), [OpenMenu(Action::Hover, (110, 10))]);
        assert_eq!(leader_then("c", Find::Clickable, two(), "s"), [Click(Action::MiddleClick, (110, 10))]);
        assert_eq!(leader_then("/", Find::Clickable, two(), "tw\n").last(), Some(&Click(Action::Click, (110, 10))));
        assert_eq!(leader_then("s", Find::ScrollAreas, found(&["List"], &[]), "j"), [ScrollVertical(3)]);
    }

    #[test]
    fn an_item_without_text_is_not_copied() {
        assert!(matches!(leader_then("y", Find::Clickable, found(&["One", ""], &[]), "s")[..], [Fail(_)]));
    }

    #[test]
    fn text_is_selected_between_two_words_in_any_order() {
        let choose = |by, typed: &str| {
            let (mut s, _) = after_leader("v");
            (s.select_by, s.letters) = (by, LETTERS.into());
            s.wait_for(1);
            s.scanned(1, Find::Words, Some(found(&["a", "b", "c"], &[])), &mut labels, STEP);
            keys(&mut s, typed)
        };
        let wanted = || SelectText((0, 10), (220, 10), Purpose::Copy);
        assert_eq!(choose(By::Word, "ad"), [PlaceHints, wanted()]);
        assert_eq!(choose(By::Word, "da"), [PlaceHints, wanted()]);
        assert_eq!(choose(By::Word, "ss"), [PlaceHints, SelectText((100, 10), (120, 10), Purpose::Copy)]);
        // The gaps are so wide that each word is a line of its own.
        assert_eq!(choose(By::Line, "s\n"), [PlaceHints, SelectText((100, 10), (120, 10), Purpose::Copy)]);
        assert_eq!(choose(By::Letters, "a c "), [PlaceHints, PlaceHints, PlaceHints, wanted()]);
        assert!(choose(By::Word, "/ ").is_empty());
        assert_eq!(choose(By::Line, "↓"), [HandOver(Key::Down)]);
    }

    #[test]
    fn chosen_text_can_be_for_other_things() {
        let choose = |key: &str, typed: &str| {
            let (mut s, _) = after_leader(key);
            (s.select_by, s.letters) = (By::Word, LETTERS.into());
            s.wait_for(1);
            s.scanned(1, Find::Words, Some(found(&["a", "b", "c"], &[])), &mut labels, STEP);
            keys(&mut s, typed).pop()
        };
        assert_eq!(choose("q", "as"), Some(GoogleText((0, 10), (120, 10), ["a".into(), "b".into()])));
        assert_eq!(choose("e", "as"), Some(SelectText((0, 10), (120, 10), Purpose::Replace)));
        assert_eq!(choose("a", "s"), Some(Click(Action::Click, (100, 10))));
        assert_eq!(choose("a", "S"), Some(Click(Action::Click, (120, 10))), "with Shift behind the word");
    }

    #[test]
    fn a_window_is_moved_until_escape() {
        let (mut s, _) = after_leader("w");
        assert_eq!(keys(&mut s, "r"), [StartAdjusting]);
        s.start_adjusting(true);
        assert_eq!(keys(&mut s, "hJ\x1b"), [Effect::Adjust(Change::Move(-40, 0)), Effect::Adjust(Change::Size(0, 40)), End]);
        s.start_adjusting(false);
        assert_eq!(keys(&mut s, "J↓"), [Effect::Adjust(Change::Move(0, 40))]);
    }

    #[test]
    fn several_clicks_never_wait_for_a_menu() {
        let more = found(&["One", "More..."], &[]);
        assert_eq!(leader_then("r", Find::Clickable, more, "s"), [Click(Action::Click, (110, 10))]);
    }

    #[test]
    fn the_palette_lists_everything_and_runs_it() {
        let items = || Found {
            elements: vec![],
            menu: vec![
                MenuItem { path: "Inbox".into(), run: Run::Window(5) },
                MenuItem { path: "Snap to the left half".into(), run: Run::Command(Command::SnapLeft) },
                MenuItem { path: "Scroll".into(), run: Run::Command(Command::Scroll) },
            ],
        };
        assert_eq!(leader_then("p", Find::Palette, items(), "\n"), [FocusWindow(5)]);
        assert_eq!(leader_then("p", Find::Palette, items(), "snap\n").last(), Some(&Window(Command::SnapLeft)));
        assert_eq!(leader_then("p", Find::Palette, items(), "scr\n").last(), Some(&Scan(Find::ScrollAreas)));
    }

    #[test]
    fn tabs_join_the_palette_whenever_they_come() {
        let tab = |path: &str, index| MenuItem { path: path.into(), run: Run::Tab { window: 5, index } };
        let open = |early: Vec<MenuItem>| {
            let mut s = Session::leader(Rect::new(0, 0, 1000, 600), Keys::default(), vec![]);
            assert_eq!(keys(&mut s, "p"), [Scan(Find::Palette)]);
            s.wait_for(1);
            assert_eq!(s.add_tabs(1, early), None);
            s.scanned(1, Find::Palette, Some(found(&[], &[("Notes", 7)])), &mut labels, STEP);
            s
        };
        let mut s = open(vec![tab("Mail", 0)]);
        assert_eq!(keys(&mut s, "mail\n").last(), Some(&GoToTab(5, 0)));
        let mut s = open(vec![]);
        keys(&mut s, "ma");
        assert_eq!(s.add_tabs(0, vec![tab("Old", 0)]), None, "they belong to an earlier search");
        assert_eq!(s.add_tabs(1, vec![tab("News", 0), tab("Mail", 1)]), Some(Redraw));
        assert_eq!(keys(&mut s, "\n"), [GoToTab(5, 1)]);
        assert_eq!(after_leader("").0.add_tabs(0, vec![tab("Mail", 0)]), None, "not while something else shows");
    }

    #[test]
    fn the_switcher_goes_to_a_window() {
        let open = || {
            let mut s = Session::new(Rect::new(0, 0, 1000, 600));
            let window = |(id, c)| switcher::Window { id, letter: Some(c), name: String::new(), closing: false };
            s.mode = Mode::Switch(Switcher::new([(7, 'C'), (8, 'T')].map(window).into(), Wanted::Go, (1, 0)));
            s
        };
        assert_eq!(keys(&mut open(), "t"), [FocusWindow(8)]);
        assert_eq!(keys(&mut open(), "/"), [Scan(Find::Palette)]);
        let mut s = open();
        assert_eq!(keys(&mut s, "T"), [CloseWindow(8)]);
        assert_eq!(keys(&mut s, "c"), [FocusWindow(7)], "the list is still there");
        assert_eq!(open().switch_now(), Some(FocusWindow(7)));
        assert_eq!(clickable(&["One"], &[]).switch_now(), None);
    }

    #[test]
    fn a_single_text_field_needs_no_hint() {
        assert_eq!(leader_then("i", Find::Inputs, found(&["One", "Two"], &[]), "s"), [Click(Action::Click, (110, 10))]);
        let scan = |names| {
            let (mut s, _) = after_leader("i");
            s.wait_for(1);
            s.scanned(1, Find::Inputs, Some(found(names, &[])), &mut labels, STEP)
        };
        assert_eq!(scan(&["Address"]), [Click(Action::Click, (10, 10))]);
        assert!(matches!(scan(&[])[..], [Fail(_)]));
    }

    #[test]
    fn the_last_action_is_repeated_on_the_same_item() {
        // Click "Two" and remember it, as the app does.
        let mut s = clickable(&["One", "Two"], &[]);
        assert_eq!(keys(&mut s, "S"), [OpenMenu(Action::RightClick, (110, 10))]);
        let done = s.done.take();
        let again = |names| {
            let mut s = Session::leader(Rect::new(0, 0, 1000, 600), Keys::default(), vec![]);
            s.repeat = done.clone();
            assert_eq!(keys(&mut s, "."), [Scan(Find::Clickable)]);
            s.wait_for(1);
            s.scanned(1, Find::Clickable, Some(found(names, &[])), &mut labels, STEP)
        };
        assert_eq!(again(&["New", "One", "Two"]), [OpenMenu(Action::RightClick, (210, 10))]);
        assert!(matches!(again(&["One", "Three"])[..], [Fail(_)]), "never clicks something else");
        assert!(matches!(after_leader(".").1[..], [Fail(_)]));
    }

    #[test]
    fn a_menu_command_is_repeated_only_if_it_is_still_the_same() {
        let mut s = clickable(&["One"], &[("File > 1 notes.txt", 42), ("File > 2 todo.txt", 43)]);
        assert_eq!(keys(&mut s, "/notes\n").last(), Some(&RunMenu(42)));
        let done = s.done.take();
        let again = |menu: &[(&str, u32)]| {
            let mut s = Session::leader(Rect::new(0, 0, 1000, 600), Keys::default(), vec![]);
            s.repeat = done.clone();
            assert_eq!(keys(&mut s, "."), [Scan(Find::Menus)]);
            s.wait_for(1);
            s.scanned(1, Find::Menus, Some(found(&[], menu)), &mut labels, STEP)
        };
        assert_eq!(again(&[("File > 1 notes.txt", 42)]), [RunMenu(42)]);
        assert_eq!(again(&[("File > 1 todo.txt", 42), ("File > 1 notes.txt", 50)]), [RunMenu(50)]);
        assert!(matches!(again(&[("File > 1 todo.txt", 42)])[..], [Fail(_)]), "the number means another file now");
    }

    #[test]
    fn help_goes_back_to_what_was_showing() {
        let ask = Press {
            key: Key::Slash,
            text: Some('?'),
            mods: Mods { shift: true, ..Default::default() },
            repeat: false,
        };
        let mut s = clickable(&["One", "Two"], &[]);
        assert_eq!(s.key(ask, STEP), Some(Redraw));
        assert!(matches!(s.mode, Mode::Help(_)));
        assert_eq!(s.key(Press { repeat: true, ..ask }, STEP), None, "holding the key must not close it");
        assert_eq!(keys(&mut s, "\x1bs"), [Redraw, Click(Action::Click, (110, 10))]);
        // While searching, "?" is something to search for.
        let mut s = clickable(&["One", "Two"], &[]);
        keys(&mut s, "/");
        s.key(ask, STEP);
        assert!(matches!(s.mode, Mode::Search(_)));
    }

    #[test]
    fn mouse_mode_stays_until_escape() {
        let (_, effects) = after_leader("mlvJ \x1b");
        let wanted =
            [Redraw, MoveMouse(20, 0), ToggleHold, MoveMouse(0, 120), ClickHere(Action::Click), End];
        assert_eq!(effects, wanted);
    }

    #[test]
    fn failures_say_why_and_ignore_waiting_keys() {
        for (find, result) in
            [(Find::Clickable, None), (Find::Clickable, Some(Found::default())), (Find::Text, None), (Find::Text, Some(Found::default()))]
        {
            let mut s = waiting();
            keys(&mut s, "as");
            assert!(matches!(s.scanned(1, find, result, &mut labels, STEP)[..], [Fail(_)]));
        }
    }

    #[test]
    fn the_grid_clicks_a_place_or_hands_over_to_the_mouse() {
        let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
        assert_eq!(keys(&mut s, "gqs "), [Redraw, Redraw, Redraw, Click(Action::Click, (150, 150))]);
        let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
        assert_eq!(keys(&mut s, "gem").last(), Some(&PutMouse((750, 150))));
        assert!(matches!(s.mode, Mode::Mouse));
    }

    #[test]
    fn the_address_of_a_link_is_copied() {
        let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
        assert_eq!(keys(&mut s, "l"), [Scan(Find::Links)]);
        s.wait_for(1);
        let links = found(&["https://a.example/", "https://b.example/"], &[]);
        assert_eq!(s.scanned(1, Find::Links, Some(links), &mut labels, STEP), [PlaceHints]);
        assert_eq!(keys(&mut s, "s"), [Copy("https://b.example/".into())]);
    }

    #[test]
    fn recording_starts_and_stops_with_its_key() {
        let mut s = Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec![]);
        assert_eq!(keys(&mut s, "Q"), [Record]);
        assert!(Record.is_final());
    }

    #[test]
    fn a_sequence_starts_with_its_key_or_from_the_palette() {
        let leader = || Session::leader(Rect::new(0, 0, 900, 900), Keys::default(), vec!['x', 'N']);
        assert_eq!(keys(&mut leader(), "N"), [Play(1)]);
        assert_eq!(keys(&mut leader(), "x"), [Play(0)]);
        assert_eq!(keys(&mut leader(), "wN"), [Redraw], "only right after the leader key");
        let mut all = found(&[], &[]);
        all.menu.push(MenuItem { path: "New note".into(), run: Run::Sequence(1) });
        let (mut s, _) = showing(Find::Palette, all);
        assert_eq!(keys(&mut s, "note\n").last(), Some(&Play(1)));
    }
}
