//! Search mode: filters items by name while typing. Pure logic, no Windows calls.

use crate::habits::Known;
use crate::input::{Key, Press};
use crate::layouts::{self, Layout};
use crate::model::Action;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::rc::Rc;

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
    /// The keyboard layouts, to find what was typed in the wrong one.
    layouts: Rc<[Layout]>,
    /// What the user did before with each item. May be shorter than `names`.
    known: Vec<Known>,
}

/// How well a name matches. Lower is better: first the kind of match, then how scattered it is.
type Rank = (u8, u32);
/// The kind of match where only the letters are there, with others between them.
const SCATTERED: u8 = 5;

/// None means no match. Both are lowercase.
fn rank(name: &str, query: &str) -> Option<Rank> {
    // For a menu path such as "File > Save", the last part is the name.
    let last = name.rsplit(" > ").next().unwrap_or(name);
    if last == query {
        return Some((0, 0));
    }
    if last.starts_with(query) {
        return Some((1, 0));
    }
    let word_start = |i: usize| i == 0 || !name[..i].ends_with(char::is_alphanumeric);
    if name.match_indices(query).any(|(i, _)| word_start(i)) {
        return Some((2, 0));
    }
    if name.contains(query) {
        return Some((3, 0));
    }
    // Every word somewhere, in any order. Those inside a word count less.
    let inside = |w: &str| {
        let mut found = name.match_indices(w).map(|(i, _)| !word_start(i) as u32);
        found.next().map(|first| found.fold(first, u32::min))
    };
    if let Some(cost) = query.split_whitespace().map(inside).sum() {
        return Some((4, cost));
    }
    let letters: Vec<char> = name.chars().collect();
    query.split_whitespace().map(|w| scattered(&letters, w)).sum::<Option<u32>>().map(|cost| (SCATTERED, cost))
}

/// Finds the letters of `word` in this order with others between them, as "ntpd" in "notepad".
/// Returns how scattered they are, or None if too much, because in a long name nearly any letters
/// can be found somewhere.
fn scattered(name: &[char], word: &str) -> Option<u32> {
    const NEW_WORD: u32 = 1;
    const GAP: u32 = 3;
    let starts_word = |i: usize| i == 0 || !name[i - 1].is_alphanumeric();
    // The cost of the best way to end at each letter of the name.
    let mut costs: Vec<Option<u32>> = vec![];
    for (n, letter) in word.chars().enumerate() {
        let mut next = vec![None; name.len()];
        // The best place before this one, and what skipping up to here adds to it.
        let (mut best, mut skipping) = (None::<u32>, None::<u32>);
        for i in 0..name.len() {
            let before = if i > 0 { costs.get(i - 1).copied().flatten() } else { None };
            if name[i] == letter {
                next[i] = if n == 0 {
                    Some(if starts_word(i) { 0 } else { GAP })
                } else {
                    let new_word = best.filter(|_| starts_word(i)).map(|c| c + NEW_WORD);
                    [before, new_word, skipping.map(|c| c + GAP)].into_iter().flatten().min()
                };
            }
            best = best.into_iter().chain(before).min();
            skipping = skipping.into_iter().chain(before).min().map(|c| c + 1);
        }
        costs = next;
    }
    costs.into_iter().flatten().min().filter(|&c| c <= GAP * word.chars().count() as u32)
}

impl Search {
    pub fn new(names: impl Iterator<Item = String>, action: Action) -> Self {
        let names = names.map(|n| n.to_lowercase()).collect();
        Self { names, query: String::new(), matches: Vec::new(), selected: 0, action, list_all: false, layouts: Rc::new([]), known: vec![] }
    }
    pub fn with_layouts(mut self, layouts: Rc<[Layout]>) -> Self {
        self.layouts = layouts;
        self
    }
    /// What is used often comes first among those that match equally well.
    pub fn with_habits(mut self, known: Vec<Known>) -> Self {
        self.known = known;
        self
    }
    pub fn list_all(mut self) -> Self {
        self.list_all = true;
        self.refresh();
        self
    }
    pub fn lists_all(&self) -> bool {
        self.list_all
    }
    /// Adds items that were found later. What the user has chosen meanwhile stays chosen.
    pub fn add(&mut self, names: impl Iterator<Item = String>) {
        let chosen = self.matches.get(self.selected).copied().filter(|_| self.selected > 0);
        self.names.extend(names.map(|n| n.to_lowercase()));
        self.refresh();
        self.selected = chosen.and_then(|c| self.matches.iter().position(|&m| m == c)).unwrap_or(0);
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
        let query = self.query.trim();
        self.matches.clear();
        if query.is_empty() {
            if self.list_all {
                self.matches.extend(0..self.names.len());
            }
            return;
        }
        // Good matches first, then those of the text as it was typed.
        let find = |query: &str, reading: usize| {
            let query = query.to_lowercase();
            let names = self.names.iter().enumerate();
            let ranked = names.filter_map(|(i, n)| {
                rank(n, &query).map(|(kind, cost)| (kind == SCATTERED, reading, kind, Reverse(self.score(i)), cost, n.chars().count(), i))
            });
            ranked.collect::<Vec<_>>()
        };
        let mut ranked = find(query, 0);
        let others = layouts::readings(query, &self.layouts);
        // Another layout only counts if the text means nothing as it is.
        if ranked.iter().all(|r| r.0) {
            ranked.extend(others.iter().enumerate().flat_map(|(i, (text, _))| find(text, i + 1)));
        }
        ranked.sort_unstable();
        let mut seen = HashSet::new();
        self.matches.extend(ranked.into_iter().map(|r| r.6).filter(|&i| seen.insert(i)));
        // What was chosen with these letters before is most likely meant again.
        let query = query.to_lowercase();
        let mut matches = std::mem::take(&mut self.matches);
        // The same keys count in another layout, too.
        let others: Vec<_> = others.into_iter().map(|(text, _)| text.to_lowercase()).collect();
        let in_others = |i| others.iter().map(|text| self.chosen_with(i, text)).sum::<u32>();
        matches.sort_by_cached_key(|&i| Reverse((self.chosen_with(i, &query), in_others(i))));
        self.matches = matches;
    }

    fn score(&self, item: usize) -> u32 {
        self.known.get(item).map_or(0, |k| k.score)
    }

    /// How often this item was chosen by typing this, or by typing on from here. Whoever types more than then
    /// is looking for something else.
    fn chosen_with(&self, item: usize, query: &str) -> u32 {
        let typed = self.known.get(item).into_iter().flat_map(|k| &k.typed);
        typed.filter(|(text, _)| text.starts_with(query)).map(|(_, n)| n).sum()
    }

    /// Goes to one of the matches. False if there is none.
    pub fn select(&mut self, index: usize) -> bool {
        let there = index < self.matches.len();
        if there {
            self.selected = index;
        }
        there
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
    fn words_match_in_any_order_and_parts_are_enough() {
        let names = ["Open", "Save as", "Unsaved assets"];
        assert_eq!(search(&names, "as save").matches(), [1, 2]);
        assert_eq!(search(&names, "sa as").matches(), [1, 2]);
        assert!(search(&names, "save close").matches().is_empty());
    }

    #[test]
    fn letters_may_be_left_out() {
        for (query, name) in [
            ("ntpd", "notepad"),
            ("clse", "Close the window"),
            ("gthb", "wJump - GitHub"),
            ("svas", "Save as"),
            ("wcl", "Windows > Close"),
            ("збрт", "Зберегти"),
            ("sttngs opn", "Open Settings"),
        ] {
            assert_eq!(search(&[name], query).matches(), [0], "{query} in {name}");
        }
        assert!(search(&["Save"], "evas").matches().is_empty(), "the order counts");
        let long = "some sentence that contains rather many letters of all kinds";
        assert!(search(&[long], "mchk").matches().is_empty(), "too scattered");
    }

    #[test]
    fn exact_matches_come_before_fuzzy_ones() {
        assert_eq!(search(&["Set a view", "Unsaved", "Save"], "sav").matches(), [2, 1, 0]);
        assert_eq!(search(&["sxaxv", "Slave"], "sav").matches(), [1, 0]);
    }

    #[test]
    fn items_added_later_keep_the_choice() {
        let mut s = search(&["Save as", "Save all"], "save");
        s.key(press(Key::Down, None));
        s.add(["Save".to_string()].into_iter());
        assert_eq!((s.matches(), s.selected()), (&[2, 0, 1][..], 2));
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
    fn habits_decide_between_names_that_match_alike() {
        let used = |score, typed: &[(&str, u32)]| Known { score, typed: typed.iter().map(|t| (t.0.into(), t.1)).collect(), ..Default::default() };
        let found = |query: &str, known: Vec<Known>| {
            let names = ["Terminal", "Telegram", "Text editor", "Calculator"];
            let mut s = Search::new(names.iter().map(|n| n.to_string()), Action::Click).with_habits(known);
            query.chars().for_each(|c| _ = s.key(press(Key::Other, Some(c))));
            s.matches().to_vec()
        };
        assert_eq!(found("te", vec![])[..3], [0, 1, 2]);
        assert_eq!(found("te", vec![used(0, &[]), used(100, &[]), used(300, &[])])[..3], [2, 1, 0]);
        // The letters typed before win over how often something is used.
        let known = vec![used(900, &[]), used(100, &[("tel", 1)]), used(100, &[("t", 5)])];
        assert_eq!(found("te", known.clone())[..2], [1, 0]);
        assert_eq!(found("t", known.clone())[..2], [2, 1]);
        assert_eq!(found("term", known)[0], 0, "typing on means another one");
        assert_eq!(found("calc", vec![used(900, &[("c", 9)])]), [3]);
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

    #[test]
    fn finds_what_was_typed_in_another_layout() {
        let layout = |keys: &str| -> Layout { keys.chars().map(|c| [Some(c), c.to_uppercase().next()]).collect() };
        let layouts: Rc<[Layout]> = Rc::new([
            layout("qwertyuiopasdfghjklzxcvbnm"),
            layout("йцукенгшщзфівапролдячсмить"),
            layout("йцукенгшщзфывапролдячсмить"),
        ]);
        let found = |names: &[&str], text: &str| {
            let names = names.iter().map(|n| n.to_string());
            let mut s = Search::new(names, Action::Click).with_layouts(layouts.clone());
            for c in text.chars() {
                s.key(Press { key: Key::Other, text: Some(c), mods: Mods::default(), repeat: false });
            }
            s.matches().to_vec()
        };
        assert_eq!(found(&["Open", "Save as", "Save"], "ыфму"), [2, 1]);
        assert_eq!(found(&["Open", "Save"], "іфму"), [1]);
        assert_eq!(found(&["Файл", "Правка", "Привіт"], "ghbdsn"), [2]);
        assert_eq!(found(&["Notepad"], "тезв"), [0]); // with letters left out
        // As typed it means something, so nothing else is mixed in.
        assert_eq!(found(&["Ыфму", "Save"], "ыфму"), [0]);
        assert_eq!(found(&["Open"], "ыфму"), [0; 0]);
        // Letters that were learned in one layout count in the others.
        let learned = |typed: &str, query: &str| {
            let known = vec![Known::default(), Known { score: 100, typed: vec![(typed.into(), 1)], ..Default::default() }];
            let known = [known, vec![Known { score: 900, ..Default::default() }]].concat();
            let names = ["Terminal", "Telegram", "Text editor"].iter().map(|n| n.to_string());
            let mut s = Search::new(names, Action::Click).with_layouts(layouts.clone()).with_habits(known);
            query.chars().for_each(|c| _ = s.key(Press { key: Key::Other, text: Some(c), mods: Mods::default(), repeat: false }));
            s.matches()[0]
        };
        assert_eq!((learned("te", "te"), learned("te", "еу"), learned("еу", "te"), learned("еу", "еу")), (1, 1, 1, 1));
        assert_eq!(learned("x", "еу"), 2);
    }
}
