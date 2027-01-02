//! The dock, a slim bar with open windows, desktops, language and clock: what is on it, where, and walking along it
//! with keys. No Windows code.

use crate::commands::{Command, Group, Keys};
use crate::input::{Key, Press};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Apps that are always there.
    Apps,
    Windows,
    /// Commands and the like, with their keys.
    Buttons,
    /// Icons of apps that are next to the clock of the taskbar.
    Tray,
    /// What extensions have to say.
    Extensions,
    Desktops,
    /// What matters right now, one thing at most.
    Status,
    /// Processor and memory.
    Load,
    /// These three are signs as on the taskbar.
    Network,
    Volume,
    Battery,
    Language,
    Date,
    Clock,
}

pub const PARTS: &[(&str, Part)] =
    &[("apps", Part::Apps), ("windows", Part::Windows), ("buttons", Part::Buttons), ("tray", Part::Tray), ("extensions", Part::Extensions), ("desktops", Part::Desktops), ("status", Part::Status), ("load", Part::Load), ("network", Part::Network), ("volume", Part::Volume), ("battery", Part::Battery), ("language", Part::Language), ("date", Part::Date), ("clock", Part::Clock)];

/// When the dock is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Never,
    /// Other windows make room for it.
    Always,
    /// Above other windows, while the mouse is at the edge of the screen, and after the leader key.
    Auto,
    /// Above other windows, from the leader key until its command.
    Leader,
}

/// The edge of the main screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Quiet, with lines under what is open and rings for numbers.
    #[default]
    Modern,
    /// Filled boxes, dots and text.
    Classic,
}

/// What is written beside the icon of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    App,
    Title,
    Nothing,
}

/// "windows, clock" -> the parts, from left to right.
pub fn parse_parts(text: &str) -> Result<Vec<Part>, String> {
    let mut parts = vec![];
    for name in text.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        let Some(&(_, part)) = PARTS.iter().find(|p| p.0 == name.to_lowercase()) else {
            let known: Vec<_> = PARTS.iter().map(|p| p.0).collect();
            return Err(format!("\"{name}\" should be one of: {}", known.join(", ")));
        };
        if parts.contains(&part) {
            return Err(format!("{name} is there twice"));
        }
        parts.push(part);
    }
    Ok(parts)
}

pub fn part_names(parts: &[Part]) -> String {
    let name = |part: &Part| PARTS.iter().find(|p| p.1 == *part).map_or("", |p| p.0);
    parts.iter().map(name).collect::<Vec<_>>().join(", ")
}

/// What a button does. All of them have a key after the leader key, which it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Command(Command),
    /// The user's own, by its key.
    Sequence(char),
    /// Puts windows back where they were saved.
    Layout(char),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub does: Does,
    /// What the user calls it. Otherwise it has its usual name.
    pub text: Option<String>,
}

/// As in `mute: Quiet`, `sequence x` and `layout W: Work`.
impl std::str::FromStr for Button {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (what, name) = text.split_once(':').map_or((text, ""), |(w, n)| (w, n.trim()));
        let what = what.trim();
        let letter = |word: &str| {
            let rest = what.strip_prefix(word)?.strip_prefix(' ')?.trim();
            rest.parse::<char>().ok().filter(char::is_ascii_alphabetic)
        };
        let does = if let Some(key) = letter("sequence") {
            Does::Sequence(key)
        } else if let Some(key) = letter("layout") {
            Does::Layout(key)
        } else {
            let setting = format!("key_{}", what.to_lowercase());
            let command = Keys::default().iter().find(|(i, _)| i.setting == setting).map(|(i, _)| i.command);
            Does::Command(command.ok_or_else(|| format!("\"{what}\" is no command. It can also be as in \"sequence x\" or \"layout W\""))?)
        };
        Ok(Self { does, text: Some(name).filter(|n| !n.is_empty()).map(String::from) })
    }
}

impl fmt::Display for Button {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.does {
            Does::Command(command) => {
                let keys = Keys::default();
                let setting = keys.iter().find(|(i, _)| i.command == command).map_or("", |(i, _)| i.setting);
                f.write_str(setting.trim_start_matches("key_"))?;
            }
            Does::Sequence(key) => write!(f, "sequence {key}")?,
            Does::Layout(key) => write!(f, "layout {key}")?,
        }
        self.text.iter().try_for_each(|t| write!(f, ": {t}"))
    }
}

pub fn parse_buttons(text: &str) -> Result<Vec<Button>, String> {
    split(text).map(str::parse).collect()
}

/// The names of apps, each once.
pub fn parse_apps(text: &str) -> Vec<String> {
    let mut apps: Vec<String> = vec![];
    for name in split(text) {
        if !apps.iter().any(|a| a.eq_ignore_ascii_case(name)) {
            apps.push(name.into());
        }
    }
    apps
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty())
}

/// The keys after the leader key for a command, as "jm".
fn way(keys: &Keys, command: Command) -> String {
    let key = |command| keys.iter().find(|(i, _)| i.command == command);
    let Some((info, last)) = key(command) else { return String::new() };
    let list = match info.group {
        Group::Main => None,
        Group::Windows => key(Command::Windows),
        Group::Desktops => key(Command::Desktops),
        Group::Sound => key(Command::Sound),
    };
    list.map(|l| l.1).into_iter().chain([last]).collect()
}

/// The buttons as they are shown. `sequences` are keys and names; a button for one that is gone is left out.
pub fn buttons(buttons: &[Button], keys: &Keys, sequences: &[(char, &str)]) -> Vec<Item> {
    let item = |(number, button): (usize, &Button)| {
        let (keys, usual) = match button.does {
            Does::Command(command) => {
                let label = keys.iter().find(|(i, _)| i.command == command)?.0.label;
                (way(keys, command), label.trim_end_matches("...").to_string())
            }
            Does::Sequence(key) => (key.to_string(), sequences.iter().find(|s| s.0 == key)?.1.to_string()),
            Does::Layout(key) => (format!("{}{key}", way(keys, Command::Scene)), format!("Layout {key}")),
        };
        let text = button.text.clone().unwrap_or(usual);
        Some(Item { go: Go::Button(number), number: None, keys, text, active: false })
    };
    buttons.iter().enumerate().filter_map(item).collect()
}

/// The icons that the user picked, and what shows all of them. Without a picture the name is there.
pub fn tray(picked: &[String], has_picture: impl Fn(&str) -> bool, keys: &Keys) -> Vec<Item> {
    let item = |go, keys, text| Item { go, number: None, keys, text, active: false };
    let one = |(i, name): (usize, &String)| item(Go::Tray(i), String::new(), if has_picture(name) { String::new() } else { name.clone() });
    picked.iter().enumerate().map(one).chain([item(Go::AllIcons, way(keys, Command::HiddenIcons), "...".into())]).collect()
}

/// Which window stands for each pinned app: the same as before, or else the last used one of that app.
/// `windows` have the name of their app, the last used first.
pub fn hold(held: &mut Vec<Option<isize>>, apps: &[String], windows: &[(isize, String)]) {
    held.resize(apps.len(), None);
    for (held, app) in held.iter_mut().zip(apps) {
        let mut own = windows.iter().filter(|w| w.1.eq_ignore_ascii_case(app)).map(|w| w.0);
        let first = own.clone().next();
        *held = held.filter(|h| own.any(|o| o == *h)).or(first);
    }
}

/// What an item leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    Window(isize),
    /// A pinned app that is not open, by its place among them.
    App(usize),
    /// By its place among the buttons.
    Button(usize),
    /// One of the icons next to the clock, by its place among those the user picked.
    Tray(usize),
    /// All of them.
    AllIcons,
    /// By its number in `extension_host`.
    Extension(usize),
    /// Windows that found no room: the list of all.
    More,
    /// Counted from 0.
    Desktop(usize),
    /// What matters right now.
    Now,
    /// The list of the heaviest apps.
    Load,
    /// These three open the control panel.
    Network,
    Volume,
    Battery,
    /// The next keyboard language.
    Language,
    /// These two open the calendar and the last notifications.
    Date,
    Clock,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub go: Go,
    /// The key for a window, 1 to 9.
    pub number: Option<u8>,
    /// The keys of a button, after the leader key.
    pub keys: String,
    pub text: String,
    /// The active window, or the desktop the user is on.
    pub active: bool,
}

/// An item and its place, counted from the left end of the dock.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub item: Item,
    pub left: i32,
    pub width: i32,
}

/// The numbers of windows. One keeps its number for as long as it is open, also while it is on another desktop.
#[derive(Default)]
pub struct Numbers {
    /// The number of each window, 1 for the first.
    known: Vec<(isize, usize)>,
}

impl Numbers {
    /// Two windows change places.
    pub fn swap(&mut self, a: isize, b: isize) {
        let at = |id| self.known.iter().position(|k| k.0 == id);
        if let (Some(a), Some(b)) = (at(a), at(b)) {
            let number = self.known[a].1;
            self.known[a].1 = std::mem::replace(&mut self.known[b].1, number);
        }
    }

    /// Puts the windows in the order of their numbers. New ones get the lowest that is free, from `first` on: those
    /// before belong to pinned apps.
    pub fn order(&mut self, windows: &[isize], first: usize, exists: impl Fn(isize) -> bool) -> Vec<(isize, usize)> {
        self.known.retain(|k| k.1 >= first && (windows.contains(&k.0) || exists(k.0)));
        let mut here: Vec<(isize, usize)> = vec![];
        for &(id, number) in self.known.iter().filter(|k| windows.contains(&k.0)) {
            // One that came from another desktop can have the number of one here.
            if here.iter().all(|h| h.1 != number) {
                here.push((id, number));
            }
        }
        for &id in windows {
            if here.iter().any(|h| h.0 == id) {
                continue;
            }
            let number = (first..).find(|n| here.iter().all(|h| h.1 != *n)).unwrap_or(0);
            here.push((id, number));
            self.known.retain(|k| k.0 != id);
            self.known.push((id, number));
        }
        here.sort_by_key(|h| h.1);
        here
    }
}

/// Finds a place for the items on the left, in the middle and on the right. `size` is the width of one, and whether
/// it has room for its text. When space runs out, windows lose their text, then buttons, then the last ones share a "+3".
pub fn layout(sides: [Vec<Item>; 3], width: i32, size: impl Fn(&Item) -> i32) -> Vec<Placed> {
    let mut sides = sides;
    let is_window = |i: &Item| matches!(i.go, Go::Window(_));
    let needed = |sides: &[Vec<Item>; 3]| sides.iter().flatten().map(&size).sum::<i32>();
    if needed(&sides) > width {
        sides.iter_mut().flatten().filter(|i| is_window(i)).for_each(|i| i.text.clear());
    }
    if needed(&sides) > width {
        sides.iter_mut().flatten().filter(|i| matches!(i.go, Go::Button(_))).for_each(|i| i.text.clear());
    }
    let mut hidden = 0;
    while needed(&sides) > width {
        let Some(side) = sides.iter_mut().find(|s| s.iter().any(is_window)) else { break };
        side.retain(|i| i.go != Go::More);
        // The active one stays.
        let last = side.iter().rposition(|i| is_window(i) && !i.active).or_else(|| side.iter().rposition(is_window));
        let Some(last) = last else { break };
        side.remove(last);
        hidden += 1;
        let at = side.iter().rposition(is_window).map_or(last, |i| i + 1);
        side.insert(at, Item { go: Go::More, number: None, keys: String::new(), text: format!("+{hidden}"), active: false });
        if !side.iter().any(is_window) {
            break;
        }
    }
    let [left, middle, right] = sides.each_ref().map(|s| s.iter().map(&size).sum::<i32>());
    // In the middle of the screen, or as close to it as the others allow.
    let start = ((width - middle) / 2).min(width - right - middle).max(left);
    let mut out = vec![];
    for (side, mut at) in sides.into_iter().zip([0, start, (width - right).max(start + middle)]) {
        for item in side {
            let width = size(&item);
            out.push(Placed { item, left: at, width });
            at += width;
        }
    }
    out
}

/// Whether something that is dragged should change places with its neighbour, and if so with the right one.
/// Only once it would be under the mouse there, or two of different widths would jump to and fro.
pub fn drag_step(items: &[Placed], dragged: Go, x: i32) -> Option<bool> {
    let at = items.iter().position(|p| p.item.go == dragged)?;
    let own = items[at].width;
    if items.get(at + 1).is_some_and(|next| x >= next.left + next.width - own && x >= next.left) {
        return Some(true);
    }
    let before = at.checked_sub(1).map(|b| &items[b])?;
    (x < before.left + own && x < before.left + before.width).then_some(false)
}

/// Below the list after the leader key.
pub const HELP_LEADER: &str = "Dock:  1-9  go to a window    Shift+1-9  its menu    Tab  walk along it";
pub const HELP: &str = "Dock:  H L  walk    Shift+H Shift+L  sort    1-9  window    Enter  open    Shift+Enter  menu    Esc";

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Cancel,
    Select(Go),
    Open(Go),
    /// Shows what else can be done with it.
    Menu(Go),
    /// Changes places with the one on its right, or else on its left.
    Move { right: bool },
}

/// The panel that a click on this opens. Another click closes it.
pub fn panel_of(go: Go) -> Option<Command> {
    match go {
        Go::Network | Go::Volume | Go::Battery => Some(Command::Controls),
        Go::Clock => Some(Command::Today),
        Go::Load => Some(Command::Load),
        _ => None,
    }
}

/// True if a right-click opens the same of Windows: its quick settings, or its calendar with the notifications.
pub fn has_windows_own(go: Go) -> bool {
    matches!(go, Go::Network | Go::Volume | Go::Battery | Go::Clock | Go::Date)
}

/// True if there is a menu for it.
pub fn has_menu(go: Go) -> bool {
    matches!(go, Go::Window(_) | Go::App(_) | Go::Tray(_))
}

/// The window with this number.
pub fn numbered(items: &[Item], number: u8) -> Option<Go> {
    items.iter().find(|i| i.number == Some(number)).map(|i| i.go)
}

/// Where walking along the dock begins: at the active window.
pub fn first(items: &[Item]) -> Option<Go> {
    items.iter().find(|i| i.active && matches!(i.go, Go::Window(_))).or(items.first()).map(|i| i.go)
}

/// A key while walking along the dock.
pub fn key(items: &[Item], selected: Go, press: Press) -> Outcome {
    let count = items.len();
    // It is gone if its window was closed meanwhile.
    let at = items.iter().position(|i| i.go == selected);
    let to = |by: usize| items.get(at.map_or(0, |a| (a + by) % count)).map_or(Outcome::Cancel, |i| Outcome::Select(i.go));
    let back = count.saturating_sub(1);
    match press.key {
        Key::Tab if press.mods.shift => to(back),
        Key::Letter('H') | Key::Left if press.mods.shift => Outcome::Move { right: false },
        Key::Letter('L') | Key::Right if press.mods.shift => Outcome::Move { right: true },
        Key::Letter('H') | Key::Left => to(back),
        Key::Letter('L') | Key::Right | Key::Tab => to(1),
        _ if press.repeat => Outcome::Ignore,
        Key::Enter | Key::Space if press.mods.shift => if at.is_some() && has_menu(selected) { Outcome::Menu(selected) } else { Outcome::Ignore },
        Key::Enter | Key::Space if at.is_some() => Outcome::Open(selected),
        Key::Digit(n) => numbered(items, n).map_or(Outcome::Ignore, if press.mods.shift { Outcome::Menu } else { Outcome::Open }),
        Key::Escape => Outcome::Cancel,
        _ => Outcome::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    fn window(id: isize) -> Item {
        Item { go: Go::Window(id), number: u8::try_from(id).ok().filter(|n| *n < 10), keys: String::new(), text: "Name".into(), active: false }
    }
    fn clock() -> Item {
        Item { go: Go::Clock, number: None, keys: String::new(), text: "14:32".into(), active: false }
    }

    /// A part that is missing there would be lost when another one is dragged.
    #[test]
    fn the_settings_page_knows_every_part() {
        let page = include_str!("settings.html");
        for (name, _) in PARTS {
            assert!(page.contains(&format!("\n  {name}: ['")), "{name} is missing in settings.html");
        }
    }

    /// 10 for each letter, and 20 for the icon of a window.
    fn size(i: &Item) -> i32 {
        i.text.len() as i32 * 10 + if matches!(i.go, Go::Window(_)) { 20 } else { 0 }
    }
    fn press(key: Key) -> Press {
        Press { key, text: None, mods: Mods::default(), repeat: false }
    }

    #[test]
    fn picked_icons_have_a_picture_or_their_name() {
        let items = tray(&["Mail".into(), "Cloud".into()], |n| n == "Mail", &Keys::default());
        assert_eq!(items.iter().map(|i| (i.go, i.text.as_str())).collect::<Vec<_>>(), [(Go::Tray(0), ""), (Go::Tray(1), "Cloud"), (Go::AllIcons, "...")]);
        assert_eq!(items[2].keys, "u");
    }

    #[test]
    fn parts_are_read_and_written() {
        let parts = parse_parts("Windows,  clock").unwrap();
        assert_eq!(parts, [Part::Windows, Part::Clock]);
        assert_eq!(part_names(&parts), "windows, clock");
        assert_eq!(parse_parts("").unwrap(), []);
        assert!(parse_parts("clock, clock").is_err() && parse_parts("weather").is_err());
    }

    #[test]
    fn a_window_keeps_its_number() {
        let mut n = Numbers::default();
        let all = |_| true;
        assert_eq!(n.order(&[10, 20, 30], 1, all), [(10, 1), (20, 2), (30, 3)]);
        assert_eq!(n.order(&[30, 10, 20], 1, all), [(10, 1), (20, 2), (30, 3)], "another one is active");
        assert_eq!(n.order(&[30, 10], 1, |id| id != 20), [(10, 1), (30, 3)]);
        assert_eq!(n.order(&[40, 30, 10], 1, |id| id != 20), [(10, 1), (40, 2), (30, 3)], "the free number is used");
    }

    #[test]
    fn numbers_of_other_desktops_come_back() {
        let mut n = Numbers::default();
        n.order(&[10, 20], 1, |_| true);
        assert_eq!(n.order(&[50], 1, |_| true), [(50, 1)], "each desktop starts with 1");
        assert_eq!(n.order(&[20, 10], 1, |_| true), [(10, 1), (20, 2)]);
        // One that is taken along gets another number if its own is taken there.
        assert_eq!(n.order(&[50, 20, 10], 1, |_| true), [(10, 1), (20, 2), (50, 3)]);
        assert_eq!(n.order(&[50], 1, |_| true), [(50, 3)]);
    }

    #[test]
    fn windows_can_be_sorted() {
        let mut n = Numbers::default();
        n.order(&[10, 20, 30], 1, |_| true);
        n.swap(10, 30);
        n.swap(10, 99);
        assert_eq!(n.order(&[10, 20, 30], 1, |_| true), [(30, 1), (20, 2), (10, 3)]);
        // One is 60 wide, the other 100.
        let wide = |go, left, width| Placed { item: Item { go, ..clock() }, left, width };
        let (a, b) = (Go::Window(1), Go::Window(2));
        let before = [wide(a, 0, 60), wide(b, 60, 100), wide(Go::Clock, 400, 50)];
        assert_eq!([30, 70, 99, 100, 159].map(|x| drag_step(&before, a, x)), [None, None, None, Some(true), Some(true)]);
        let after = [wide(b, 0, 100), wide(a, 100, 60), wide(Go::Clock, 400, 50)];
        assert_eq!([100, 159, 59, 60].map(|x| drag_step(&after, a, x)), [None, None, Some(false), None], "it stays where it went");
        assert_eq!([70, 59, 20].map(|x| drag_step(&before, b, x)), [None, Some(false), Some(false)]);
        assert_eq!(drag_step(&before, Go::Date, 5), None);
    }

    #[test]
    fn pinned_apps_come_first() {
        let mut n = Numbers::default();
        n.order(&[10, 20], 1, |_| true);
        assert_eq!(n.order(&[10, 20], 3, |_| true), [(10, 3), (20, 4)], "two apps were pinned");
        let apps = parse_apps("Edge, , mail, edge");
        assert_eq!(apps, ["Edge", "mail"]);
        let window = |id, app: &str| (id, app.to_string());
        let mut held = vec![];
        hold(&mut held, &apps, &[window(3, "Notepad"), window(2, "Edge"), window(1, "Edge")]);
        assert_eq!(held, [Some(2), None]);
        hold(&mut held, &apps, &[window(1, "Edge"), window(2, "Edge"), window(4, "Mail")]);
        assert_eq!(held, [Some(2), Some(4)], "it stays with its window");
        hold(&mut held, &apps, &[window(1, "Edge")]);
        assert_eq!(held, [Some(1), None]);
    }

    #[test]
    fn buttons_are_read_and_shown_with_their_keys() {
        let text = "mute: Quiet, sequence x, layout W: Work, palette";
        let all = parse_buttons(text).unwrap();
        assert_eq!(all.iter().map(Button::to_string).collect::<Vec<_>>().join(", "), text);
        assert!(parse_buttons("explode").is_err() && parse_buttons("sequence").is_err() && parse_buttons("layout 7").is_err());
        let shown = |own: &[(char, &str)]| buttons(&all, &Keys::default(), own).into_iter().map(|i| (i.keys, i.text)).collect::<Vec<_>>();
        let row = |k: &str, t: &str| (k.to_string(), t.to_string());
        let way = |c| super::way(&Keys::default(), c);
        assert_eq!(shown(&[('x', "Mail")]), [
            row(&way(Command::Mute), "Quiet"), row("x", "Mail"), row(&(way(Command::Scene) + "W"), "Work"), row("p", "Find a window or action"),
        ]);
        assert_eq!((way(Command::Mute).len(), way(Command::Scene).len()), (2, 2), "the key of the list comes first");
        assert_eq!(shown(&[]).len(), 3, "that sequence is gone");
    }

    #[test]
    fn the_sides_find_their_places() {
        let items = layout([vec![window(1), window(2)], vec![clock()], vec![clock()]], 500, size);
        assert_eq!(items.iter().map(|p| (p.left, p.width)).collect::<Vec<_>>(), [(0, 60), (60, 60), (225, 50), (450, 50)]);
        let pushed = layout([vec![window(1), window(2)], vec![clock()], vec![clock()]], 220, size);
        assert_eq!(pushed.iter().map(|p| p.left).collect::<Vec<_>>(), [0, 60, 120, 170], "nothing overlaps");
        assert!(layout([vec![], vec![], vec![]], 100, size).is_empty());
    }

    #[test]
    fn a_full_dock_drops_names_then_windows() {
        let text = |all: &[Placed]| all.iter().map(|p| p.item.text.clone()).collect::<Vec<_>>();
        let sides = |n: isize| {
            let mut windows: Vec<_> = (1..=n).map(window).collect();
            windows[n as usize - 1].active = true;
            [windows, vec![], vec![clock()]]
        };
        assert_eq!(text(&layout(sides(3), 140, size)), ["", "", "", "14:32"]);
        let full = layout(sides(6), 140, size);
        assert_eq!(text(&full), ["", "", "", "+3", "14:32"]);
        assert_eq!(full[2].item.go, Go::Window(6), "the active one is never hidden");
        assert!(full.windows(2).all(|p| p[0].left + p[0].width <= p[1].left) && full[4].left + full[4].width == 140);
        assert_eq!(layout(sides(4), 10, size).iter().filter(|p| p.item.go == Go::More).count(), 1, "far too small");
    }

    #[test]
    fn keys_walk_along_it() {
        let mut items = vec![window(1), window(2), clock()];
        items[1].active = true;
        assert_eq!(first(&items), Some(Go::Window(2)));
        assert_eq!(key(&items, Go::Window(2), press(Key::Letter('L'))), Outcome::Select(Go::Clock));
        assert_eq!(key(&items, Go::Clock, press(Key::Right)), Outcome::Select(Go::Window(1)));
        assert_eq!(key(&items, Go::Window(1), press(Key::Letter('H'))), Outcome::Select(Go::Clock));
        assert_eq!(key(&items, Go::Clock, press(Key::Enter)), Outcome::Open(Go::Clock));
        assert_eq!(key(&items, Go::Clock, press(Key::Digit(1))), Outcome::Open(Go::Window(1)));
        assert_eq!(key(&items, Go::Clock, press(Key::Digit(7))), Outcome::Ignore);
        let shift = |key| Press { mods: Mods { shift: true, ..Mods::default() }, ..press(key) };
        assert_eq!(key(&items, Go::Window(1), shift(Key::Enter)), Outcome::Menu(Go::Window(1)));
        assert_eq!(key(&items, Go::Clock, shift(Key::Enter)), Outcome::Ignore, "it has none");
        assert_eq!(key(&items, Go::Clock, shift(Key::Digit(1))), Outcome::Menu(Go::Window(1)));
        assert_eq!(key(&items, Go::Clock, press(Key::Escape)), Outcome::Cancel);
        let shift = |key| Press { mods: Mods { shift: true, ..Mods::default() }, ..press(key) };
        assert_eq!(key(&items, Go::Window(1), shift(Key::Letter('L'))), Outcome::Move { right: true });
        assert_eq!(key(&items, Go::Window(1), shift(Key::Left)), Outcome::Move { right: false });
        assert_eq!(key(&items, Go::Window(9), press(Key::Enter)), Outcome::Ignore, "it was closed meanwhile");
        assert_eq!(key(&items, Go::Window(9), press(Key::Tab)), Outcome::Select(Go::Window(1)));
        let desktop = Item { go: Go::Desktop(0), active: true, ..clock() };
        assert_eq!(first(&[window(1), desktop]), Some(Go::Window(1)), "no window is active");
        assert_eq!((first(&[]), key(&[], Go::Clock, press(Key::Tab))), (None, Outcome::Cancel));
        let held = Press { repeat: true, ..press(Key::Enter) };
        assert_eq!(key(&items, Go::Clock, held), Outcome::Ignore);
    }
}
