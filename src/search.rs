//! Search mode: filters items by name while typing. Pure logic, no Windows calls.

use crate::input::{Key, Press};
use crate::model::Action;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Run { index: usize, action: Action },
}

pub struct Search {
    /// Lowercase names, in the order of the items.
    names: Vec<String>,
    query: String,
    matches: Vec<usize>,
    selected: usize,
    action: Action,
    /// List everything until something is typed.
    list_all: bool,
}

/// Lower is better; None means no match.
fn rank(name: &str, query: &str) -> Option<u8> {
    // For a menu path such as "File > Save", the last part is the name.
    let last = name.rsplit(" > ").next().unwrap_or(name);
    if last == query {
        return Some(0);
    }
    if last.starts_with(query) {
        return Some(1);
    }
    let word_start = |(i, _): (usize, &str)| i == 0 || !name[..i].ends_with(char::is_alphanumeric);
    if name.match_indices(query).any(word_start) {
        return Some(2);
    }
    name.contains(query).then_some(3)
}

impl Search {
    pub fn new(names: impl Iterator<Item = String>, action: Action) -> Self {
        let names = names.map(|n| n.to_lowercase()).collect();
        Self { names, query: String::new(), matches: Vec::new(), selected: 0, action, list_all: false }
    }
    pub fn list_all(mut self) -> Self {
        self.list_all = true;
        self.refresh();
        self
    }
    pub fn lists_all(&self) -> bool {
        self.list_all
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    /// Matching items, best first.
    pub fn matches(&self) -> &[usize] {
        &self.matches
    }
    pub fn selected(&self) -> usize {
        self.selected
    }

    fn refresh(&mut self) {
        self.selected = 0;
        let query = self.query.trim().to_lowercase();
        self.matches.clear();
        if query.is_empty() {
            if self.list_all {
                self.matches.extend(0..self.names.len());
            }
            return;
        }
        let mut ranked: Vec<_> = self
            .names
            .iter()
            .enumerate()
            .filter_map(|(i, n)| rank(n, &query).map(|r| (r, n.chars().count(), i)))
            .collect();
        ranked.sort_unstable();
        self.matches.extend(ranked.into_iter().map(|r| r.2));
    }

    pub fn key(&mut self, p: Press) -> Outcome {
        match p.key {
            Key::Escape => Outcome::Cancel,
            Key::Enter => match self.matches.get(self.selected) {
                Some(&index) if !p.repeat => Outcome::Run { index, action: self.action.with(p.mods) },
                _ => Outcome::Ignore,
            },
            Key::Down | Key::Tab | Key::Up if self.matches.is_empty() => Outcome::Ignore,
            Key::Up => {
                self.selected = (self.selected + self.matches.len() - 1) % self.matches.len();
                Outcome::Redraw
            }
            Key::Down | Key::Tab => {
                self.selected = (self.selected + 1) % self.matches.len();
                Outcome::Redraw
            }
            Key::Backspace => {
                self.query.pop();
                self.refresh();
                Outcome::Redraw
            }
            _ => match p.text.filter(|c| !c.is_control()) {
                Some(c) => {
                    self.query.push(c);
                    self.refresh();
                    Outcome::Redraw
                }
                None => Outcome::Ignore,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    fn press(key: Key, text: Option<char>) -> Press {
        Press { key, text, mods: Mods::default(), repeat: false }
    }
    fn search(names: &[&str], query: &str) -> Search {
        let mut s = Search::new(names.iter().map(|n| n.to_string()), Action::Click);
        query.chars().for_each(|c| {
            s.key(press(Key::Other, Some(c)));
        });
        s
    }

    #[test]
    fn best_match_comes_first() {
        let names = ["Unsaved files", "Auto save", "Save as", "Save", "Open"];
        assert_eq!(search(&names, "save").matches(), [3, 2, 1, 0]);
        assert!(search(&names, "zzz").matches().is_empty());
        assert!(search(&names, "").matches().is_empty());
    }

    #[test]
    fn everything_is_listed_when_asked_for() {
        let mut s = search(&["Save", "Open"], "").list_all();
        assert_eq!(s.matches(), [0, 1]);
        s.key(press(Key::Other, Some('o')));
        assert_eq!(s.matches(), [1]);
        s.key(press(Key::Backspace, None));
        assert_eq!(s.matches(), [0, 1]);
    }

    #[test]
    fn cyrillic_names_match_in_any_case() {
        assert_eq!(search(&["Файл", "Зберегти"], "зБе").matches(), [1]);
    }

    #[test]
    fn menu_paths_match_by_last_part_first() {
        assert_eq!(search(&["Save > Options", "File > Save"], "save").matches(), [1, 0]);
    }

    #[test]
    fn enter_runs_the_selected_match() {
        let mut s = search(&["Save", "Save as"], "sa");
        s.key(press(Key::Down, None));
        assert_eq!(s.key(press(Key::Enter, None)), Outcome::Run { index: 1, action: Action::Click });
        let ctrl = Press { mods: Mods { ctrl: true, shift: false }, ..press(Key::Enter, None) };
        assert_eq!(s.key(ctrl), Outcome::Run { index: 1, action: Action::DoubleClick });
        s.key(press(Key::Backspace, None));
        assert_eq!((s.query(), s.selected()), ("s", 0));
        assert_eq!(search(&["Save"], "x").key(press(Key::Enter, None)), Outcome::Ignore);
    }
}
