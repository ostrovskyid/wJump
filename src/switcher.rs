//! The list of open windows, each with a letter to go there. Pure logic, no Windows calls.

use crate::input::{Key, Press};
use std::collections::HashMap;

pub struct Window {
    pub id: isize,
    /// None if all letters are taken.
    pub letter: Option<char>,
    pub name: String,
    /// Was asked to close, and is still there.
    pub closing: bool,
}

/// What the chosen window is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// Go there.
    Go,
    /// Put it beside the active one.
    Beside,
    /// Drop what is at this place into it.
    Drop((i32, i32)),
}

pub struct Switcher {
    /// The last used first.
    pub windows: Vec<Window>,
    pub selected: usize,
    pub wanted: Wanted,
    /// How many virtual desktops there are, and which one this is, counted from 0.
    pub desktops: (usize, usize),
    /// The desktop that the next window is sent to, counted from 0.
    pub send_to: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Go(isize),
    Close(isize),
    /// Move it to the desktop with this number, counted from 0.
    Send(isize, usize),
    Search,
}

impl Switcher {
    pub fn new(windows: Vec<Window>, wanted: Wanted, desktops: (usize, usize)) -> Self {
        Self { windows, selected: 0, wanted, desktops, send_to: None }
    }

    /// The line below the list.
    pub fn help(&self) -> String {
        match (self.wanted, self.send_to) {
            (_, Some(desktop)) => format!("A letter sends its window to desktop {}    Esc", desktop + 1),
            (Wanted::Beside, _) => "Which one goes to the right half?    Esc".into(),
            (Wanted::Drop(_), _) => "Which one is it for?    Esc".into(),
            _ if self.desktops.0 > 1 => {
                let others = (0..self.desktops.0.min(9)).filter(|&d| d != self.desktops.1).map(|d| (d + 1).to_string());
                format!("With Shift, a letter closes its window    Send one to desktop:  {}", others.collect::<Vec<_>>().join(" "))
            }
            _ => "With Shift, a letter closes its window".into(),
        }
    }

    /// Goes to the selected window, which is the previous one until another is chosen.
    pub fn go(&self) -> Outcome {
        self.windows.get(self.selected).map_or(Outcome::Cancel, |w| Outcome::Go(w.id))
    }

    fn choose(&mut self, id: isize) -> Outcome {
        self.send_to.take().map_or(Outcome::Go(id), |desktop| Outcome::Send(id, desktop))
    }

    pub fn key(&mut self, p: Press) -> Outcome {
        let count = self.windows.len().max(1);
        let going = self.wanted == Wanted::Go;
        match p.key {
            Key::Tab if p.mods.shift => self.selected = (self.selected + count - 1) % count,
            Key::Up => self.selected = (self.selected + count - 1) % count,
            Key::Down | Key::Tab => self.selected = (self.selected + 1) % count,
            _ if p.repeat => return Outcome::Ignore,
            Key::Escape | Key::Backspace if self.send_to.is_some() => self.send_to = None,
            Key::Escape => return Outcome::Cancel,
            Key::Digit(n) if going => {
                let desktop = n as usize - 1;
                if desktop >= self.desktops.0 || desktop == self.desktops.1 {
                    return Outcome::Ignore;
                }
                self.send_to = Some(desktop);
            }
            Key::Enter | Key::Space if p.mods.shift && going => {
                let window = self.windows.get(self.selected).map(|w| w.id);
                return window.map_or(Outcome::Ignore, |id| self.close(id));
            }
            Key::Enter | Key::Space => {
                let window = self.windows.get(self.selected).map(|w| w.id);
                return window.map_or(Outcome::Cancel, |id| self.choose(id));
            }
            Key::Slash if going => return Outcome::Search,
            Key::Letter(c) => {
                let window = self.windows.iter().find(|w| w.letter == Some(c)).map(|w| w.id);
                return match window {
                    None => Outcome::Ignore,
                    Some(id) if p.mods.shift && going => self.close(id),
                    Some(id) => self.choose(id),
                };
            }
            _ => return Outcome::Ignore,
        }
        Outcome::Redraw
    }

    fn close(&mut self, id: isize) -> Outcome {
        self.windows.iter_mut().filter(|w| w.id == id).for_each(|w| w.closing = true);
        Outcome::Close(id)
    }

    /// Takes windows out that are gone. The one chosen stays chosen, or the one below it is.
    /// True if there were any.
    pub fn keep(&mut self, is_open: impl Fn(isize) -> bool) -> bool {
        let count = self.windows.len();
        let above = self.windows.iter().take(self.selected).filter(|w| is_open(w.id)).count();
        self.windows.retain(|w| is_open(w.id));
        self.selected = above.min(self.windows.len().saturating_sub(1));
        self.windows.len() < count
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
        let window = |(i, c)| Window { id: i, letter: Some(c), name: String::new(), closing: false };
        Switcher::new([(1, 'C'), (2, 'T'), (3, 'E')].map(window).into(), Wanted::Go, (3, 0))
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
        let mut empty = Switcher::new(vec![], Wanted::Go, (1, 0));
        assert_eq!((empty.key(press(Key::Down)), empty.go()), (Outcome::Redraw, Outcome::Cancel));
    }

    #[test]
    fn shift_closes_a_window_and_the_list_stays() {
        let shift = |key| Press { mods: Mods { shift: true, ctrl: false }, ..press(key) };
        let mut s = switcher();
        assert_eq!(s.key(shift(Key::Letter('T'))), Outcome::Close(2));
        assert!(s.windows[1].closing && !s.windows[0].closing);
        assert_eq!(s.key(shift(Key::Letter('Z'))), Outcome::Ignore);
        assert_eq!(s.key(Press { repeat: true, ..shift(Key::Letter('E')) }), Outcome::Ignore, "only one for each press");
        s.key(press(Key::Up));
        assert!(!s.keep(|_| true), "it may ask whether to save");
        assert!(s.keep(|id| id != 2));
        assert_eq!((s.windows.len(), s.go()), (2, Outcome::Go(3)));
        assert_eq!(s.key(shift(Key::Enter)), Outcome::Close(3));
        assert!(s.keep(|id| id != 3));
        assert_eq!(s.go(), Outcome::Go(1));
        assert!(s.keep(|_| false) && s.windows.is_empty());
    }

    #[test]
    fn a_number_and_a_letter_send_a_window_to_a_desktop() {
        let mut s = switcher();
        assert_eq!(s.key(press(Key::Digit(1))), Outcome::Ignore, "they are there already");
        assert_eq!(s.key(press(Key::Digit(4))), Outcome::Ignore, "there is no such desktop");
        assert_eq!(s.key(press(Key::Digit(2))), Outcome::Redraw);
        assert!(s.help().contains("desktop 2"));
        assert!(switcher().help().ends_with("desktop:  2 3"), "not the one it is on");
        assert_eq!(s.key(press(Key::Letter('T'))), Outcome::Send(2, 1));
        assert_eq!(s.key(press(Key::Letter('T'))), Outcome::Go(2), "only the next one");
        s.key(press(Key::Digit(3)));
        assert_eq!(s.key(press(Key::Escape)), Outcome::Redraw, "Esc takes the number back first");
        assert_eq!(s.key(press(Key::Escape)), Outcome::Cancel);
    }

    #[test]
    fn choosing_a_window_for_something_else_only_chooses() {
        let mut s = switcher();
        s.wanted = Wanted::Beside;
        assert_eq!(s.key(press(Key::Digit(2))), Outcome::Ignore);
        assert_eq!(s.key(press(Key::Slash)), Outcome::Ignore);
        let shift = Press { mods: Mods { shift: true, ctrl: false }, ..press(Key::Letter('T')) };
        assert_eq!(s.key(shift), Outcome::Go(2), "nothing is closed");
        let back = Press { mods: Mods { shift: true, ctrl: false }, ..press(Key::Tab) };
        s.key(back);
        assert_eq!(s.key(press(Key::Enter)), Outcome::Go(3));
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
