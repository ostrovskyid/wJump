//! The list of open windows, each with a letter to go there. Pure logic, no Windows calls.

use crate::input::{Key, Press};
use std::collections::HashMap;

pub struct Window {
    pub id: isize,
    /// None if all letters are taken.
    pub letter: Option<char>,
    pub name: String,
}

pub struct Switcher {
    /// The last used first.
    pub windows: Vec<Window>,
    pub selected: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Go(isize),
    Search,
}

impl Switcher {
    pub fn new(windows: Vec<Window>) -> Self {
        Self { windows, selected: 0 }
    }

    /// Goes to the selected window, which is the previous one until another is chosen.
    pub fn go(&self) -> Outcome {
        self.windows.get(self.selected).map_or(Outcome::Cancel, |w| Outcome::Go(w.id))
    }

    pub fn key(&mut self, p: Press) -> Outcome {
        let count = self.windows.len().max(1);
        match p.key {
            Key::Up => self.selected = (self.selected + count - 1) % count,
            Key::Down | Key::Tab => self.selected = (self.selected + 1) % count,
            _ if p.repeat => return Outcome::Ignore,
            Key::Escape => return Outcome::Cancel,
            Key::Enter | Key::Space => return self.go(),
            Key::Slash => return Outcome::Search,
            Key::Letter(c) => {
                let window = self.windows.iter().find(|w| w.letter == Some(c));
                return window.map_or(Outcome::Ignore, |w| Outcome::Go(w.id));
            }
            _ => return Outcome::Ignore,
        }
        Outcome::Redraw
    }
}

/// Gives every window a letter and remembers it in `kept`, so it stays the same while the window is
/// open. `windows` are ids and app names. A mark is the user's own choice and wins.
pub fn assign_letters(windows: &[(isize, &str)], marks: &HashMap<char, isize>, kept: &mut HashMap<isize, char>) {
    kept.retain(|id, letter| {
        let open = windows.iter().any(|w| w.0 == *id);
        open && marks.get(letter).is_none_or(|owner| owner == id)
    });
    let mut marks: Vec<_> = marks.iter().collect();
    marks.sort(); // a window with two marks gets the same one every time
    for (&letter, &id) in marks.into_iter().rev() {
        if windows.iter().any(|w| w.0 == id) {
            kept.insert(id, letter);
        }
    }
    for (id, app) in windows {
        if kept.contains_key(id) {
            continue;
        }
        let wanted = app.chars().map(|c| c.to_ascii_uppercase()).filter(char::is_ascii_uppercase);
        let free = wanted.chain('A'..='Z').find(|c| !kept.values().any(|k| k == c));
        if let Some(letter) = free {
            kept.insert(*id, letter);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    fn press(key: Key) -> Press {
        Press { key, text: None, mods: Mods::default(), repeat: false }
    }

    fn switcher() -> Switcher {
        let window = |(i, c)| Window { id: i, letter: Some(c), name: String::new() };
        Switcher::new([(1, 'C'), (2, 'T'), (3, 'E')].map(window).into())
    }

    #[test]
    fn a_letter_goes_to_its_window() {
        assert_eq!(switcher().key(press(Key::Letter('T'))), Outcome::Go(2));
        assert_eq!(switcher().key(press(Key::Letter('Z'))), Outcome::Ignore);
    }

    #[test]
    fn enter_goes_to_the_previous_window_or_the_chosen_one() {
        assert_eq!(switcher().key(press(Key::Enter)), Outcome::Go(1));
        let mut s = switcher();
        s.key(press(Key::Up));
        assert_eq!(s.go(), Outcome::Go(3));
        s.key(press(Key::Tab));
        assert_eq!(s.go(), Outcome::Go(1));
        let mut empty = Switcher::new(vec![]);
        assert_eq!((empty.key(press(Key::Down)), empty.go()), (Outcome::Redraw, Outcome::Cancel));
    }

    #[test]
    fn letters_come_from_the_app_and_stay() {
        let mut kept = HashMap::new();
        let none = HashMap::new();
        assign_letters(&[(1, "chrome"), (2, "code"), (3, "7zfm")], &none, &mut kept);
        assert_eq!((kept[&1], kept[&2], kept[&3]), ('C', 'O', 'Z'));
        // Another order and a new window change nothing for the others.
        assign_letters(&[(4, "claude"), (3, "7zfm"), (2, "code"), (1, "chrome")], &none, &mut kept);
        assert_eq!((kept[&1], kept[&2], kept[&3], kept[&4]), ('C', 'O', 'Z', 'L'));
        // A closed window frees its letter.
        assign_letters(&[(2, "code"), (5, "calc")], &none, &mut kept);
        assert_eq!((kept.len(), kept[&5]), (2, 'C'));
    }

    #[test]
    fn a_mark_takes_the_letter() {
        let mut kept = HashMap::new();
        assign_letters(&[(1, "chrome"), (2, "code")], &HashMap::new(), &mut kept);
        let marks = HashMap::from([('C', 2), ('X', 99)]);
        assign_letters(&[(1, "chrome"), (2, "code")], &marks, &mut kept);
        assert_eq!((kept[&1], kept[&2]), ('H', 'C'));
    }

    #[test]
    fn more_windows_than_letters_is_fine() {
        let windows: Vec<_> = (0..40).map(|i| (i, "app")).collect();
        let mut kept = HashMap::new();
        assign_letters(&windows, &HashMap::new(), &mut kept);
        assert_eq!(kept.len(), 26);
    }
}
