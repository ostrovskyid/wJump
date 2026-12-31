//! The menu of an app or a window on the dock: what is in it, and its keys. No Windows code.

use crate::dock::Go;
use crate::input::{Key, Press};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// Starts the app, also if it has a window already.
    Start,
    StartAsAdmin,
    ShowFolder,
    /// Or brings it back from there.
    Minimize,
    Maximize,
    /// To the desktop with this number, counted from 0.
    Send(usize),
    /// To the pinned apps, or away from them.
    Pin,
    Close,
    CloseAll,
}

/// What is known about the item.
#[derive(Clone, Copy, Debug, Default)]
pub struct About {
    /// It is in the Start menu.
    pub installed: bool,
    pub has_folder: bool,
    pub pinned: bool,
    /// There is a place for pinned apps, and its name can be written there.
    pub can_pin: bool,
    /// How many windows the app has here. None if it is not open.
    pub windows: usize,
    pub minimized: bool,
    pub maximized: bool,
    /// How many desktops there are, and the one of the window.
    pub desktops: (usize, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: Key,
    pub text: String,
    pub does: Does,
}

#[derive(Debug)]
pub struct Menu {
    pub go: Go,
    /// Of the window or app. Can be private.
    pub name: String,
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Run(Does),
}

impl Menu {
    pub fn new(go: Go, name: String, about: About) -> Self {
        Self { go, name, entries: entries(about), selected: None }
    }

    pub fn key(&mut self, press: Press) -> Outcome {
        let count = self.entries.len();
        match press.key {
            Key::Down if count > 0 => self.selected = Some(self.selected.map_or(0, |s| (s + 1) % count)),
            Key::Up if count > 0 => self.selected = Some(self.selected.map_or(count - 1, |s| (s + count - 1) % count)),
            // It may still be held from opening the menu.
            _ if press.repeat => return Outcome::Ignore,
            Key::Escape => return Outcome::Cancel,
            Key::Enter => return self.selected.and_then(|s| self.entries.get(s)).map_or(Outcome::Ignore, |e| Outcome::Run(e.does)),
            key => return self.entries.iter().find(|e| e.key == key).map_or(Outcome::Ignore, |e| Outcome::Run(e.does)),
        }
        Outcome::Redraw
    }
}

fn entries(a: About) -> Vec<Entry> {
    let open = a.windows > 0;
    let mut all = vec![];
    let mut add = |when: bool, key: char, text: &str, does| {
        if when {
            all.push(Entry { key: Key::Letter(key), text: text.into(), does });
        }
    };
    add(a.installed, 'N', if open { "New window" } else { "Start" }, Does::Start);
    add(a.installed, 'A', "Start as administrator", Does::StartAsAdmin);
    add(a.has_folder, 'F', "Show its folder", Does::ShowFolder);
    add(open, 'M', if a.minimized { "Restore" } else { "Minimize" }, Does::Minimize);
    add(open && !a.minimized, 'X', if a.maximized { "Restore size" } else { "Maximize" }, Does::Maximize);
    add(a.pinned || a.can_pin && a.installed, 'P', if a.pinned { "Unpin" } else { "Pin" }, Does::Pin);
    add(open, 'C', "Close", Does::Close);
    add(a.windows > 1, 'W', &format!("Close all {} windows", a.windows), Does::CloseAll);
    if open && a.desktops.0 > 1 {
        let others = (0..a.desktops.0.min(9)).filter(|&d| d != a.desktops.1);
        all.extend(others.map(|d| Entry { key: Key::Digit(d as u8 + 1), text: format!("Send to desktop {}", d + 1), does: Does::Send(d) }));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    fn press(key: Key) -> Press {
        Press { key, text: None, mods: Mods::default(), repeat: false }
    }
    fn texts(about: About) -> Vec<String> {
        entries(about).into_iter().map(|e| e.text).collect()
    }

    #[test]
    fn it_offers_only_what_can_be_done() {
        let app = About { installed: true, pinned: true, desktops: (2, 0), ..Default::default() };
        assert_eq!(texts(app), ["Start", "Start as administrator", "Unpin"]);
        let window = About { installed: true, has_folder: true, can_pin: true, windows: 2, desktops: (3, 1), ..Default::default() };
        assert_eq!(texts(window), [
            "New window", "Start as administrator", "Show its folder", "Minimize", "Maximize", "Pin", "Close",
            "Close all 2 windows", "Send to desktop 1", "Send to desktop 3",
        ]);
        let unknown = About { can_pin: true, windows: 1, minimized: true, desktops: (1, 0), ..Default::default() };
        assert_eq!(texts(unknown), ["Restore", "Close"]);
    }

    #[test]
    fn every_key_is_there_once() {
        let all = entries(About { installed: true, has_folder: true, can_pin: true, windows: 2, desktops: (9, 0), ..Default::default() });
        assert!(all.iter().enumerate().all(|(i, e)| all[i + 1..].iter().all(|o| o.key != e.key)));
    }

    #[test]
    fn letters_and_arrows_choose() {
        let mut menu = Menu::new(Go::Window(1), "Name".into(), About { windows: 1, ..Default::default() });
        assert_eq!(menu.key(press(Key::Letter('C'))), Outcome::Run(Does::Close));
        assert_eq!(menu.key(press(Key::Letter('N'))), Outcome::Ignore, "not installed");
        assert_eq!(menu.key(press(Key::Enter)), Outcome::Ignore, "nothing is chosen yet");
        assert_eq!(menu.key(press(Key::Up)), Outcome::Redraw);
        assert_eq!(menu.key(press(Key::Enter)), Outcome::Run(Does::Close), "the last one");
        assert_eq!(menu.key(press(Key::Down)), Outcome::Redraw);
        assert_eq!(menu.key(Press { repeat: true, ..press(Key::Enter) }), Outcome::Ignore);
        assert_eq!(menu.key(press(Key::Enter)), Outcome::Run(Does::Minimize), "goes round");
        assert_eq!(menu.key(press(Key::Escape)), Outcome::Cancel);
    }
}
