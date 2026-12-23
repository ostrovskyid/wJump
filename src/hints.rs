//! Hint labels and the hint-mode state machine. Pure logic, no Windows calls.

use crate::input::{Key, Press};
use crate::model::{Action, Place, Rect};

/// `n` prefix-free labels, so a completed label is never the start of another one.
/// Letters that come first in `alphabet` are used most.
pub fn labels(n: usize, alphabet: &str) -> Vec<String> {
    let mut all = leaves(n, alphabet);
    all.truncate(n);
    all
}

/// The smallest complete set of at least `n` such labels.
pub fn leaves(n: usize, alphabet: &str) -> Vec<String> {
    let mut tree = vec![String::new()];
    let mut start = 0;
    while tree.len() - start < n || tree.len() == 1 {
        let parent = tree[start].clone();
        start += 1;
        tree.extend(alphabet.chars().map(|c| format!("{parent}{c}")));
    }
    tree.split_off(start)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Run { index: usize, action: Action },
    Drag { from: usize, to: usize },
    /// Switch to search by name.
    Search,
    /// Find targets by reading the text on the screen.
    ReadText,
}

pub struct HintMode {
    labels: Vec<String>,
    typed: String,
    action: Action,
    drag_from: Option<usize>,
}

impl HintMode {
    pub fn new(labels: Vec<String>) -> Self {
        Self { labels, typed: String::new(), action: Action::Click, drag_from: None }
    }
    pub fn start_with(mut self, action: Action) -> Self {
        self.action = action;
        self
    }
    pub fn labels(&self) -> &[String] {
        &self.labels
    }
    pub fn typed(&self) -> &str {
        &self.typed
    }
    pub fn action(&self) -> Action {
        self.action
    }
    pub fn drag_from(&self) -> Option<usize> {
        self.drag_from
    }

    pub fn key(&mut self, p: Press) -> Outcome {
        if p.repeat && p.key != Key::Backspace {
            return Outcome::Ignore;
        }
        match p.key {
            Key::Escape => Outcome::Cancel,
            Key::Slash if self.drag_from.is_none() => Outcome::Search,
            Key::Space if self.drag_from.is_none() => Outcome::ReadText,
            Key::Tab => {
                self.action = self.action.next();
                self.drag_from = None;
                Outcome::Redraw
            }
            Key::Backspace => {
                if self.typed.pop().is_some() || self.drag_from.take().is_some() {
                    Outcome::Redraw
                } else {
                    Outcome::Ignore
                }
            }
            Key::Letter(c) => {
                let next = format!("{}{c}", self.typed);
                if let Some(index) = self.labels.iter().position(|l| *l == next) {
                    return self.pick(index, p);
                }
                if self.labels.iter().any(|l| l.starts_with(&next)) {
                    self.typed = next;
                    Outcome::Redraw
                } else {
                    Outcome::Ignore
                }
            }
            _ => Outcome::Ignore,
        }
    }

    fn pick(&mut self, index: usize, p: Press) -> Outcome {
        if !self.action.takes_two() {
            return Outcome::Run { index, action: self.action.with(p.mods) };
        }
        match self.drag_from {
            // One word can be selected by itself, but nothing can be dragged onto itself.
            Some(from) if from == index && self.action == Action::Drag => Outcome::Ignore,
            Some(from) => Outcome::Drag { from, to: index },
            None => {
                self.drag_from = Some(index);
                self.typed.clear();
                Outcome::Redraw
            }
        }
    }
}

/// Puts a badge of the given size on each target, nudging it when it would cover another badge.
pub fn place_badges(targets: &[Rect], sizes: &[(i32, i32)], bounds: Rect, place: Place) -> Vec<Rect> {
    let mut placed: Vec<Rect> = Vec::with_capacity(targets.len());
    for (t, &(w, h)) in targets.iter().zip(sizes) {
        let at = |x: i32, y: i32| {
            let x = x.min(bounds.right - w).max(bounds.left);
            let y = y.min(bounds.bottom - h).max(bounds.top);
            Rect::new(x, y, x + w, y + h)
        };
        let wanted = match place {
            Place::TopLeft => at(t.left, t.top),
            Place::TopRight => at(t.right - w, t.top),
            Place::BottomLeft => at(t.left, t.bottom - h),
            Place::BottomRight => at(t.right - w, t.bottom - h),
            Place::Center => at(t.center().0 - w / 2, t.center().1 - h / 2),
        };
        let candidates = [
            wanted,
            at(t.left, t.top),
            at(t.left, t.bottom - h),
            at(t.right - w, t.top),
            at(t.right - w, t.bottom - h),
            at(t.left + w, t.top),
            at(t.left, t.top - h),
        ];
        let free = candidates.iter().find(|c| placed.iter().all(|p| p.intersect(c).is_none()));
        placed.push(*free.unwrap_or(&candidates[0]));
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    const ABC: &str = "SADFJKLEWCMPGH";
    const NONE: Mods = Mods { ctrl: false, shift: false };

    fn press(key: Key, mods: Mods) -> Press {
        Press { key, text: None, mods, repeat: false }
    }
    fn type_label(m: &mut HintMode, label: &str, last: Mods) -> Outcome {
        let mut out = Outcome::Ignore;
        for (i, c) in label.chars().enumerate() {
            out = m.key(press(Key::Letter(c), if i + 1 == label.len() { last } else { NONE }));
        }
        out
    }

    #[test]
    fn badges_sit_where_the_settings_say() {
        let target = [Rect::new(100, 100, 200, 140)];
        let bounds = Rect::new(0, 0, 500, 500);
        let at = |place| {
            let b = place_badges(&target, &[(20, 10)], bounds, place)[0];
            (b.left, b.top)
        };
        assert_eq!(at(Place::TopLeft), (100, 100));
        assert_eq!(at(Place::BottomRight), (180, 130));
        assert_eq!(at(Place::Center), (140, 115));
    }

    #[test]
    fn labels_are_unique_prefix_free_and_exact_count() {
        for abc in [ABC, "ASDF"] {
            for n in [0, 1, 2, 14, 15, 27, 196, 197, 1000] {
                let l = labels(n, abc);
                assert_eq!(l.len(), n);
                for (i, a) in l.iter().enumerate() {
                    assert!(!a.is_empty());
                    assert!(l.iter().enumerate().all(|(j, b)| i == j || !b.starts_with(a.as_str())));
                }
            }
        }
        assert!(labels(14, ABC).iter().all(|l| l.len() == 1));
        assert!(labels(196, ABC).iter().all(|l| l.len() <= 2));
    }

    #[test]
    fn every_label_selects_its_own_element() {
        for (i, l) in labels(300, ABC).iter().enumerate() {
            let got = type_label(&mut HintMode::new(labels(300, ABC)), l, NONE);
            assert_eq!(got, Outcome::Run { index: i, action: Action::Click });
        }
    }

    #[test]
    fn modifiers_and_tab_choose_the_action() {
        let run = |action| Outcome::Run { index: 0, action };
        let l = &labels(300, ABC)[0];
        let ctrl = Mods { ctrl: true, shift: false };
        let shift = Mods { ctrl: false, shift: true };
        assert_eq!(type_label(&mut HintMode::new(labels(300, ABC)), l, ctrl), run(Action::DoubleClick));
        assert_eq!(type_label(&mut HintMode::new(labels(300, ABC)), l, shift), run(Action::RightClick));
        let mut m = HintMode::new(labels(300, ABC));
        m.key(press(Key::Tab, NONE));
        assert_eq!(type_label(&mut m, l, NONE), run(Action::DoubleClick));
    }

    #[test]
    fn drag_needs_two_different_labels() {
        let l = labels(300, ABC);
        let mut m = HintMode::new(labels(300, ABC));
        (0..3).for_each(|_| assert_eq!(m.key(press(Key::Tab, NONE)), Outcome::Redraw));
        assert_eq!(m.action(), Action::Drag);
        assert_eq!(type_label(&mut m, &l[5], NONE), Outcome::Redraw);
        assert_eq!(m.drag_from(), Some(5));
        assert_eq!(type_label(&mut m, &l[7], NONE), Outcome::Drag { from: 5, to: 7 });
    }

    #[test]
    fn wrong_key_is_ignored_and_backspace_undoes() {
        let mut m = HintMode::new(labels(300, ABC));
        assert_eq!(m.key(press(Key::Letter('Z'), NONE)), Outcome::Ignore);
        let first = labels(300, ABC)[299].chars().next().unwrap();
        assert_eq!(m.key(press(Key::Letter(first), NONE)), Outcome::Redraw);
        assert_eq!(m.key(press(Key::Backspace, NONE)), Outcome::Redraw);
        assert_eq!(m.typed(), "");
        assert_eq!(m.key(press(Key::Slash, NONE)), Outcome::Search);
        assert_eq!(m.key(press(Key::Escape, NONE)), Outcome::Cancel);
    }

    #[test]
    fn badges_avoid_each_other_and_stay_in_bounds() {
        let bounds = Rect::new(0, 0, 200, 100);
        let targets = [Rect::new(0, 0, 80, 40), Rect::new(0, 0, 80, 40), Rect::new(195, 95, 200, 100)];
        let b = place_badges(&targets, &[(20, 15); 3], bounds, Place::TopLeft);
        assert!(b[0].intersect(&b[1]).is_none());
        assert_eq!(b[2], Rect::new(180, 85, 200, 100));
    }
}
