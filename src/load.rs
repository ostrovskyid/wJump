//! What keeps the computer busy: the numbers for the dock, and the list with the heaviest apps. No Windows code.

use crate::extension::Tone;
use crate::input::{Key, Press};
use std::collections::HashMap;

pub const HELP: &str = "1-5: choose    Enter  go there    X  close    Esc";
/// So many apps are listed.
pub const APPS: usize = 5;

/// How long the processor did something, and how long it could have.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Times {
    pub idle: u64,
    pub all: u64,
}

/// In percent, between two looks.
pub fn processor(before: Times, now: Times) -> u8 {
    let all = now.all.saturating_sub(before.all);
    let idle = now.idle.saturating_sub(before.idle).min(all);
    ((all - idle) * 100).checked_div(all).unwrap_or(0) as u8
}

/// As wide with one digit as with two, or everything beside it would move. That space is as wide as a digit.
fn padded(number: u8, width: usize) -> String {
    let number = number.to_string();
    "\u{2007}".repeat(width.saturating_sub(number.len())) + &number
}

/// Processor and memory on the dock.
pub fn on_dock(processor: u8, memory: u8) -> String {
    format!("cpu {}  mem {}", padded(processor, 2), padded(memory, 2))
}

pub fn tone(processor: u8, memory: u8) -> Tone {
    if processor >= 85 || memory >= 90 { Tone::Warning } else { Tone::Usual }
}

/// All processes of one program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub program: String,
    /// What the user calls it. Can be found later.
    pub name: String,
    /// Of the whole processor, in tenths of a percent.
    pub processor: u32,
    /// In bytes.
    pub memory: u64,
}

/// One process at one look: its number, program, time on the processor and memory.
pub struct Process {
    pub id: u32,
    pub program: String,
    pub time: u64,
    pub memory: u64,
}

/// The programs that need most, the heaviest first. What counts is the share of the processor and of the memory together.
pub fn heaviest(before: &HashMap<u32, u64>, now: Vec<Process>, all_time: u64, all_memory: u64) -> Vec<App> {
    let mut apps: Vec<(App, u64)> = vec![];
    for p in now {
        // A new one, or one with the number of another that is gone, was not measured yet.
        let time = before.get(&p.id).map_or(0, |b| p.time.saturating_sub(*b));
        match apps.iter_mut().find(|a| a.0.program == p.program) {
            Some((app, sum)) => {
                app.memory += p.memory;
                *sum += time;
            }
            None => apps.push((App { program: p.program, memory: p.memory, ..Default::default() }, time)),
        }
    }
    for (app, time) in &mut apps {
        app.processor = (*time * 1000 / all_time.max(1)).min(1000) as u32;
    }
    let weight = |a: &App| a.processor as u64 + a.memory * 1000 / all_memory.max(1);
    let mut apps: Vec<_> = apps.into_iter().map(|a| a.0).collect();
    apps.sort_by_key(|a| std::cmp::Reverse(weight(a)));
    apps.truncate(APPS);
    apps
}

pub fn size(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    match bytes {
        b if b >= 1000 * MB => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= MB => format!("{} MB", b / MB),
        b => format!("{} KB", b >> 10),
    }
}

impl App {
    /// What it needs, in two columns.
    pub fn needs(&self) -> String {
        format!("{}.{}%\t{}", self.processor / 10, self.processor % 10, size(self.memory))
    }
}

/// A line about the whole computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub note: String,
    pub percent: Option<u8>,
}

#[derive(Debug, Default)]
pub struct Panel {
    pub lines: Vec<Line>,
    pub apps: Vec<App>,
    /// The program that was chosen. By its name, as the order changes.
    pub selected: Option<String>,
    /// Waiting for Enter before it is closed.
    pub asks: bool,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Go(String),
    Close(String),
}

impl Panel {
    /// Returns whether anything is to be drawn.
    pub fn update(&mut self, lines: Vec<Line>, apps: Vec<App>) -> bool {
        if self.asks {
            return false; // what is asked about stays where it is
        }
        (self.lines, self.apps) = (lines, apps);
        if self.app().is_none() {
            self.selected = None;
        }
        true
    }

    /// The app that was chosen.
    pub fn app(&self) -> Option<&App> {
        self.apps.iter().find(|a| Some(&a.program) == self.selected.as_ref())
    }

    pub fn key(&mut self, press: Press) -> Outcome {
        let at = self.apps.iter().position(|a| Some(&a.program) == self.selected.as_ref());
        let count = self.apps.len();
        if press.repeat && !matches!(press.key, Key::Down | Key::Up | Key::Letter('J' | 'K')) {
            return Outcome::Ignore;
        }
        let chosen = self.app().map(|a| a.program.clone());
        if std::mem::take(&mut self.asks) {
            return match (press.key, chosen) {
                (Key::Enter, Some(program)) => Outcome::Close(program),
                _ => Outcome::Redraw,
            };
        }
        let next = match press.key {
            Key::Escape | Key::Backspace => return Outcome::Cancel,
            Key::Enter => return chosen.map_or(Outcome::Ignore, Outcome::Go),
            Key::Letter('X') if chosen.is_some() => {
                self.asks = true;
                return Outcome::Redraw;
            }
            Key::Digit(n) if (n as usize) <= count => n as usize - 1,
            Key::Down | Key::Letter('J') if count > 0 => at.map_or(0, |i| (i + 1) % count),
            Key::Up | Key::Letter('K') if count > 0 => at.map_or(count - 1, |i| (i + count - 1) % count),
            _ => return Outcome::Ignore,
        };
        self.selected = Some(self.apps[next].program.clone());
        Outcome::Redraw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    fn press(key: Key) -> Press {
        Press { key, text: None, mods: Mods::default(), repeat: false }
    }
    fn app(program: &str) -> App {
        App { program: program.into(), ..Default::default() }
    }

    #[test]
    fn the_processor_is_what_was_not_idle() {
        let at = |idle, all| Times { idle, all };
        assert_eq!(processor(at(0, 0), at(75, 100)), 25);
        assert_eq!(processor(at(75, 100), at(75, 200)), 100);
        assert_eq!(processor(at(5, 5), at(5, 5)), 0);
        assert_eq!(processor(at(50, 100), at(10, 20)), 0, "the numbers started again");
    }

    #[test]
    fn numbers_keep_their_width() {
        assert_eq!(on_dock(5, 54).chars().count(), on_dock(50, 54).chars().count());
        assert_eq!((tone(20, 60), tone(85, 60), tone(3, 90)), (Tone::Usual, Tone::Warning, Tone::Warning));
        assert_eq!([500 << 10, 812 << 20, 1536 << 20].map(size), ["500 KB", "812 MB", "1.5 GB"]);
    }

    #[test]
    fn processes_of_one_program_count_together() {
        let one = |id, program: &str, time, memory| Process { id, program: program.into(), time, memory };
        let before = HashMap::from([(1, 100), (2, 0), (3, 0)]);
        let now = vec![one(1, "small", 100, 10), one(2, "web", 100, 200), one(3, "web", 100, 200), one(4, "new", 900, 20)];
        let apps = heaviest(&before, now, 1000, 1000);
        assert_eq!(apps.iter().map(|a| a.program.as_str()).collect::<Vec<_>>(), ["web", "new", "small"]);
        assert_eq!((apps[0].processor, apps[0].memory), (200, 400));
        assert_eq!(apps[1].processor, 0, "nobody knows since when");
        let many = (0..9).map(|i| one(i, &i.to_string(), 0, 1)).collect();
        assert_eq!(heaviest(&HashMap::new(), many, 0, 0).len(), APPS);
    }

    #[test]
    fn closing_asks_first_and_about_the_same_app() {
        let mut p = Panel::default();
        p.update(vec![], vec![app("a"), app("b")]);
        assert_eq!(p.key(press(Key::Enter)), Outcome::Ignore);
        assert_eq!(p.key(press(Key::Letter('X'))), Outcome::Ignore, "nothing is chosen");
        assert_eq!(p.key(press(Key::Digit(2))), Outcome::Redraw);
        // It moves up, and stays chosen.
        assert!(p.update(vec![], vec![app("b"), app("a")]));
        assert_eq!(p.key(press(Key::Letter('X'))), Outcome::Redraw);
        assert!(!p.update(vec![], vec![app("a")]));
        assert_eq!(p.key(press(Key::Escape)), Outcome::Redraw, "only not closing");
        assert_eq!(p.key(press(Key::Enter)), Outcome::Go("b".into()));
        p.key(press(Key::Letter('X')));
        assert_eq!(p.key(Press { repeat: true, ..press(Key::Enter) }), Outcome::Ignore);
        assert_eq!(p.key(press(Key::Enter)), Outcome::Close("b".into()));
        p.update(vec![], vec![app("a")]);
        assert_eq!(p.key(press(Key::Enter)), Outcome::Ignore, "it is gone");
        assert_eq!(p.key(press(Key::Digit(5))), Outcome::Ignore);
    }
}
