//! Where all windows were, saved under a letter. Windows are told apart by their app and a checksum of
//! the title, because titles can be private. No Windows code.

use crate::arrange;
use crate::letters::checksum_of;
use crate::model::Rect;
use std::collections::BTreeMap;
use std::fmt::{self, Display};

/// A window that is open now.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub id: isize,
    pub app: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Only good until wJump or the window is closed. 0 if it comes from the file.
    id: isize,
    app: String,
    title: u64,
    pub rect: Rect,
    pub maximized: bool,
}

impl Placed {
    pub fn new(window: Open, rect: Rect, maximized: bool) -> Self {
        Self { id: window.id, title: checksum_of(&window.title), app: window.app, rect, maximized }
    }
}

/// The windows of each letter, the topmost first.
#[derive(Default, Debug, PartialEq)]
pub struct Scenes(BTreeMap<char, Vec<Placed>>);

impl Scenes {
    pub fn letters(&self) -> Vec<char> {
        self.0.keys().copied().collect()
    }

    pub fn get(&self, letter: char) -> Option<&[Placed]> {
        self.0.get(&letter).map(Vec::as_slice)
    }

    pub fn set(&mut self, letter: char, windows: Vec<Placed>) {
        self.0.insert(letter, windows);
    }

    pub fn remove(&mut self, letter: char) {
        self.0.remove(&letter);
    }

    /// The apps in it, to recognise it by.
    pub fn describe(&self, letter: char) -> String {
        let mut apps: Vec<&str> = vec![];
        for w in self.get(letter).unwrap_or_default() {
            if !apps.contains(&w.app.as_str()) {
                apps.push(&w.app);
            }
        }
        apps.join(", ")
    }

    pub fn parse(text: &str) -> Self {
        let mut all = Self::default();
        let mut windows = None;
        for line in text.lines() {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let letter = name.chars().next().filter(|c| c.is_ascii_uppercase() && name.len() == 1);
                windows = letter.map(|l| all.0.entry(l).or_default());
            } else if let (Some(windows), Some(window)) = (&mut windows, parse_window(line)) {
                windows.push(window);
            }
        }
        all.0.retain(|_, windows| !windows.is_empty());
        all
    }
}

fn parse_window(line: &str) -> Option<Placed> {
    let mut parts = line.splitn(7, ' ');
    let mut number = || parts.next()?.parse::<i32>().ok();
    let rect = Rect::new(number()?, number()?, number()?, number()?);
    let maximized = parts.next()? == "maximized";
    let title = u64::from_str_radix(parts.next()?, 16).ok()?;
    let app = parts.next()?.to_string();
    // Anything can be in a file, and sizes are calculated with it.
    const FAR: i32 = 100_000;
    let sane = [rect.left, rect.top, rect.right, rect.bottom].iter().all(|v| (-FAR..FAR).contains(v));
    (sane && rect.width() > 0 && rect.height() > 0).then_some(Placed { id: 0, app, title, rect, maximized })
}

impl Display for Scenes {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (letter, windows) in &self.0 {
            writeln!(f, "[{letter}]")?;
            for w in windows {
                let (r, state) = (w.rect, if w.maximized { "maximized" } else { "normal" });
                writeln!(f, "{} {} {} {} {state} {:x} {}", r.left, r.top, r.right, r.bottom, w.title, w.app)?;
            }
        }
        Ok(())
    }
}

/// Which open window each saved one is: the same one, or else one with the same title, or else any of
/// the same app. `open` is sorted with the last used first. A window that is still there but not in
/// `open`, such as one on another desktop, is not replaced by another.
pub fn find(saved: &[Placed], open: &[Open], is_there: impl Fn(isize) -> bool) -> Vec<Option<usize>> {
    let titles: Vec<_> = open.iter().map(|o| checksum_of(&o.title)).collect();
    let mut found = vec![None; saved.len()];
    for rule in 0..3 {
        let fits = |s: &Placed, i: usize| match rule {
            0 => s.id == open[i].id,
            1 => s.title == titles[i],
            // All Store apps have their windows in this one.
            _ => s.app != "applicationframehost",
        };
        for (n, s) in saved.iter().enumerate() {
            let is_elsewhere = || rule > 0 && s.id != 0 && is_there(s.id);
            if found[n].is_none() && !is_elsewhere() {
                found[n] = (0..open.len()).find(|i| open[*i].app == s.app && !found.contains(&Some(*i)) && fits(s, *i));
            }
        }
    }
    found
}

/// The screen that shows most of a window, or the first one.
pub fn screen_for(window: Rect, screens: &[Rect]) -> Option<Rect> {
    let shown = |s: &Rect| window.intersect(s).map_or(0, |r| r.width() as i64 * r.height() as i64);
    screens.iter().copied().rev().max_by_key(shown)
}

/// The same place, unless its screen is no longer there.
pub fn fit(window: Rect, screens: &[Rect]) -> Rect {
    const REST: i32 = 50;
    let in_reach = |s: &Rect| {
        // Windows have an invisible border, also above the title of some.
        let title = Rect::new(window.left, window.top, window.right, window.top + REST);
        title.intersect(s).is_some_and(|r| r.width() >= REST.min(window.width()) && r.height() >= REST / 2)
    };
    match screen_for(window, screens) {
        Some(screen) if !screens.iter().any(in_reach) => arrange::centered(window, screen),
        _ => window,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(id: isize, app: &str, title: &str) -> Open {
        Open { id, app: app.into(), title: title.into() }
    }
    fn placed(id: isize, app: &str, title: &str) -> Placed {
        Placed::new(open(id, app, title), Rect::new(-8, 0, 800, 600), id == 2)
    }

    #[test]
    fn scenes_survive_a_restart_and_no_title_is_written() {
        let mut s = Scenes::default();
        s.set('B', vec![placed(1, "chrome", "My secret page"), placed(2, "my app", ""), placed(3, "chrome", "x")]);
        s.set('A', vec![placed(4, "code", "main.rs")]);
        assert_eq!((s.letters(), s.describe('B')), (vec!['A', 'B'], "chrome, my app".into()));
        let text = s.to_string();
        assert!(!text.contains("secret") && !text.contains("main.rs"));
        let read = Scenes::parse(&text);
        assert_eq!(read.to_string(), text);
        assert!(read.get('B').unwrap()[1].maximized && read.get('B').unwrap()[0].id == 0);
        assert_eq!(read.get('C'), None);
        let junk = "1 2 3 4 normal 0 lost\n[AB]\n0 0 9 9 normal 0 x\n[C]\n0 0 0 0 normal 0 x\n0 0 2147483647 9 normal 0 x\nhm\n[é]";
        assert_eq!(Scenes::parse(junk), Scenes::default());
    }

    #[test]
    fn windows_are_found_again() {
        let saved = [placed(1, "chrome", "Mail"), placed(2, "chrome", "News"), placed(3, "code", "a"), placed(4, "gone", "")];
        // The same ones, whatever their title is now.
        let now = [open(2, "chrome", "Mail"), open(3, "code", "b"), open(1, "chrome", "Else")];
        assert_eq!(find(&saved, &now, |_| true), [Some(2), Some(0), Some(1), None]);
        // Opened anew: first by title, then what is left of that app.
        let now = [open(7, "chrome", "Else"), open(8, "chrome", "Mail"), open(9, "chrome", "Third"), open(1, "code", "b")];
        assert_eq!(find(&saved, &now, |_| false), [Some(1), Some(0), Some(3), None]);
        // The first one is on another desktop.
        assert_eq!(find(&saved, &now, |id| id == 1), [None, Some(0), Some(3), None]);
        // Store apps only by title.
        let host = "applicationframehost";
        let saved = [placed(1, host, "Settings"), placed(2, host, "Clock")];
        assert_eq!(find(&saved, &[open(7, host, "Calculator"), open(8, host, "Clock")], |_| false), [None, Some(1)]);
    }

    #[test]
    fn a_window_whose_screen_is_gone_comes_to_another() {
        let (first, second) = (Rect::new(0, 0, 2000, 1000), Rect::new(2000, 0, 4000, 1000));
        let window = Rect::new(2100, -8, 2900, 600);
        assert_eq!(fit(window, &[first, second]), window);
        assert_eq!(fit(window, &[first]), Rect::new(600, 196, 1400, 804));
        assert_eq!(fit(window, &[]), window);
        assert_eq!(screen_for(window, &[first, second]), Some(second));
        assert_eq!(screen_for(window, &[first]), Some(first));
        // Partly outside on purpose stays so.
        let aside = Rect::new(1900, 100, 2700, 700);
        assert_eq!(fit(aside, &[first]), aside);
    }
}
