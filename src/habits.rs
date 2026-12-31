//! What the user starts in the launcher: how often, when last, and with which letters. No Windows code.

use std::collections::BTreeMap;
use std::fmt;

/// After so long, a use counts half.
const HALF_LIFE: f32 = 14.0 * 24.0 * 3600.0;
/// So many things and typed texts are remembered. The oldest go first.
const MOST: usize = 200;
/// Longer texts are no habit.
const LONGEST: usize = 24;

/// What is known about one thing in the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// How often it was used, 100 for each time. Less if that was long ago.
    pub score: u32,
    /// When it was used last, in seconds. 0 = never.
    pub last: u64,
    /// What was typed to choose it, in lowercase, and how often.
    pub typed: Vec<(String, u32)>,
    /// It is the app the user is in now.
    pub is_active: bool,
    /// Typed first, it means this one, and what follows is for it.
    pub word: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Used {
    /// As it was at the time of the last use.
    score: f32,
    last: u64,
}

impl Used {
    fn score(&self, now: u64) -> f32 {
        self.score * 0.5f32.powf(now.saturating_sub(self.last) as f32 / HALF_LIFE)
    }
}

#[derive(Clone, Default)]
pub struct Habits {
    used: BTreeMap<String, Used>,
    /// By the text, then what was chosen with it.
    typed: BTreeMap<String, BTreeMap<String, u32>>,
    /// Something was added since it was last written to the file.
    pub changed: bool,
}

impl Habits {
    /// `id` was chosen after typing `text`.
    pub fn add(&mut self, id: &str, text: &str, now: u64) {
        let used = self.used.entry(id.into()).or_insert(Used { score: 0.0, last: now });
        *used = Used { score: used.score(now) + 1.0, last: now };
        let text = text.trim().to_lowercase();
        if !text.is_empty() && text.chars().count() <= LONGEST && !text.contains(char::is_control) {
            let all = self.typed.entry(text).or_default();
            // What is chosen now wins soon over what was chosen before.
            all.iter_mut().filter(|(other, _)| *other != id).for_each(|(_, n)| *n /= 2);
            all.retain(|_, n| *n > 0);
            *all.entry(id.into()).or_default() += 1;
        }
        self.forget();
        self.changed = true;
    }

    fn forget(&mut self) {
        while self.used.len() > MOST {
            let oldest = self.used.iter().min_by_key(|(_, u)| u.last).map(|(id, _)| id.clone());
            oldest.map(|id| self.used.remove(&id));
        }
        let used = &self.used;
        self.typed.values_mut().for_each(|all| all.retain(|id, _| used.contains_key(id)));
        self.typed.retain(|_, all| !all.is_empty());
        while self.typed.len() > MOST {
            let last = |all: &BTreeMap<String, u32>| all.keys().filter_map(|id| used.get(id)).map(|u| u.last).max();
            let oldest = self.typed.iter().min_by_key(|(_, all)| last(all)).map(|(text, _)| text.clone());
            oldest.map(|text| self.typed.remove(&text));
        }
    }

    pub fn known(&self, id: &str, now: u64) -> Known {
        let Some(used) = self.used.get(id) else { return Known::default() };
        let typed = self.typed.iter().filter_map(|(text, all)| Some((text.clone(), *all.get(id)?)));
        Known { score: (used.score(now) * 100.0) as u32, last: used.last, typed: typed.collect(), ..Default::default() }
    }

    pub fn parse(file: &str) -> Self {
        let mut all = Self::default();
        for line in file.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["used", score, last, id] => {
                    if let (Ok(score), Ok(last)) = (score.parse::<f32>(), last.parse()) {
                        let score = if score.is_finite() { score.max(0.0) } else { 0.0 };
                        all.used.insert(id.into(), Used { score, last });
                    }
                }
                ["typed", count, text, id] => {
                    if let Ok(count) = count.parse() {
                        all.typed.entry(text.into()).or_default().insert(id.into(), count);
                    }
                }
                _ => {}
            }
        }
        all.forget();
        all
    }
}

impl fmt::Display for Habits {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.used.iter().try_for_each(|(id, u)| writeln!(f, "used\t{:.2}\t{}\t{id}", u.score, u.last))?;
        let typed = self.typed.iter().flat_map(|(text, all)| all.iter().map(move |(id, n)| (text, id, n)));
        typed.into_iter().try_for_each(|(text, id, n)| writeln!(f, "typed\t{n}\t{text}\t{id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    #[test]
    fn what_was_used_lately_counts_more() {
        let mut h = Habits::default();
        (0..6).for_each(|_| h.add("old", "", DAY));
        (0..4).for_each(|_| h.add("new", "", 40 * DAY));
        let score = |id| h.known(id, 41 * DAY).score;
        assert!(score("new") > 2 * score("old") && score("old") > 0, "{} {}", score("new"), score("old"));
        assert_eq!((h.known("new", 41 * DAY).last, h.known("other", 41 * DAY)), (40 * DAY, Known::default()));
    }

    #[test]
    fn typed_letters_belong_to_what_is_chosen_now() {
        let mut h = Habits::default();
        (0..3).for_each(|_| h.add("telegram", " Te ", 1));
        assert_eq!(h.known("telegram", 1).typed, [("te".to_string(), 3)]);
        (0..2).for_each(|_| h.add("terminal", "te", 2));
        let count = |id| h.known(id, 2).typed.first().map_or(0, |t| t.1);
        assert!(count("terminal") > count("telegram"));
        h.add("terminal", "a text that is much too long for this", 2);
        h.add("terminal", "tab\tin it", 2);
        assert_eq!(h.known("terminal", 2).typed.len(), 1);
    }

    #[test]
    fn it_is_the_same_after_saving() {
        let mut h = Habits::default();
        h.add("app:Some App!x", "so", 5);
        h.add("page:ms-settings:sound", "", 7);
        let read = Habits::parse(&format!("{h}nonsense\nused\tx\t1\ta\nused\tNaN\t1\tb\ntyped\t2\tzz\tnobody\n"));
        for id in ["app:Some App!x", "page:ms-settings:sound"] {
            assert_eq!(read.known(id, 9), h.known(id, 9));
        }
        assert!(!read.to_string().contains("nobody") && !read.changed);
    }

    #[test]
    fn the_oldest_are_forgotten() {
        let mut h = Habits::default();
        (0..MOST as u64 + 20).for_each(|n| h.add(&format!("app {n}"), &format!("t{n}"), n));
        assert_eq!((h.used.len(), h.typed.len()), (MOST, MOST));
        assert_eq!(h.known("app 3", 300).last, 0);
        assert_eq!(h.known("app 219", 300).last, 219);
    }
}
