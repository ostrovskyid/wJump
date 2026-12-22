//! Hint labels and the hint-mode state machine. Pure logic, no Windows calls.

use crate::model::{Action, Rect};

/// Easy-to-reach keys first.
const ALPHABET: &[u8] = b"SADFJKLEWCMPGH";

/// `n` prefix-free labels, so a completed label is never the start of another one.
pub fn labels(n: usize) -> Vec<String> {
    let mut tree = vec![String::new()];
    let mut start = 0;
    while tree.len() - start < n || tree.len() == 1 {
        let parent = tree[start].clone();
        start += 1;
        tree.extend(ALPHABET.iter().map(|&c| format!("{parent}{}", c as char)));
    }
    tree[start..].iter().take(n).cloned().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Tab,
    Escape,
    Other,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Run { index: usize, action: Action },
}

pub struct HintMode {
    labels: Vec<String>,
    typed: String,
    action: Action,
}

impl HintMode {
    pub fn new(count: usize) -> Self {
        Self { labels: labels(count), typed: String::new(), action: Action::Click }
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

    pub fn key(&mut self, key: Key, mods: Mods) -> Outcome {
        match key {
            Key::Escape => Outcome::Cancel,
            Key::Tab => {
                self.action = match self.action {
                    Action::Click => Action::DoubleClick,
                    Action::DoubleClick => Action::RightClick,
                    Action::RightClick => Action::Click,
                };
                Outcome::Redraw
            }
            Key::Backspace => match self.typed.pop() {
                Some(_) => Outcome::Redraw,
                None => Outcome::Ignore,
            },
            Key::Char(c) => {
                let next = format!("{}{}", self.typed, c.to_ascii_uppercase());
                if let Some(index) = self.labels.iter().position(|l| *l == next) {
                    let action = if mods.ctrl {
                        Action::DoubleClick
                    } else if mods.shift {
                        Action::RightClick
                    } else {
                        self.action
                    };
                    return Outcome::Run { index, action };
                }
                if self.labels.iter().any(|l| l.starts_with(&next)) {
                    self.typed = next;
                    Outcome::Redraw
                } else {
                    Outcome::Ignore
                }
            }
            Key::Other => Outcome::Ignore,
        }
    }
}

/// Puts a badge of the given size on each target, nudging it when it would cover another badge.
pub fn place_badges(targets: &[Rect], sizes: &[(i32, i32)], bounds: Rect) -> Vec<Rect> {
    let mut placed: Vec<Rect> = Vec::with_capacity(targets.len());
    for (t, &(w, h)) in targets.iter().zip(sizes) {
        let at = |x: i32, y: i32| {
            let x = x.min(bounds.right - w).max(bounds.left);
            let y = y.min(bounds.bottom - h).max(bounds.top);
            Rect::new(x, y, x + w, y + h)
        };
        let candidates = [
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

    const NONE: Mods = Mods { ctrl: false, shift: false };

    fn type_label(m: &mut HintMode, label: &str, last: Mods) -> Outcome {
        let mut out = Outcome::Ignore;
        for (i, c) in label.chars().enumerate() {
            out = m.key(Key::Char(c), if i + 1 == label.len() { last } else { NONE });
        }
        out
    }

    #[test]
    fn labels_are_unique_prefix_free_and_exact_count() {
        for n in [0, 1, 2, 14, 15, 27, 196, 197, 1000] {
            let l = labels(n);
            assert_eq!(l.len(), n);
            for (i, a) in l.iter().enumerate() {
                assert!(!a.is_empty());
                assert!(l.iter().enumerate().all(|(j, b)| i == j || !b.starts_with(a.as_str())));
            }
        }
        assert!(labels(14).iter().all(|l| l.len() == 1));
        assert!(labels(196).iter().all(|l| l.len() <= 2));
    }

    #[test]
    fn every_label_selects_its_own_element() {
        for (i, l) in labels(300).iter().enumerate() {
            let got = type_label(&mut HintMode::new(300), l, NONE);
            assert_eq!(got, Outcome::Run { index: i, action: Action::Click });
        }
    }

    #[test]
    fn modifiers_and_tab_choose_the_action() {
        let run = |action| Outcome::Run { index: 0, action };
        let l = &labels(300)[0];
        let ctrl = Mods { ctrl: true, shift: false };
        let shift = Mods { ctrl: false, shift: true };
        assert_eq!(type_label(&mut HintMode::new(300), l, ctrl), run(Action::DoubleClick));
        assert_eq!(type_label(&mut HintMode::new(300), l, shift), run(Action::RightClick));
        let mut m = HintMode::new(300);
        m.key(Key::Tab, NONE);
        assert_eq!(type_label(&mut m, l, NONE), run(Action::DoubleClick));
    }

    #[test]
    fn wrong_key_is_ignored_and_backspace_undoes() {
        let mut m = HintMode::new(300);
        assert_eq!(m.key(Key::Char('Z'), NONE), Outcome::Ignore);
        let first = labels(300)[299].chars().next().unwrap();
        assert_eq!(m.key(Key::Char(first), NONE), Outcome::Redraw);
        assert_eq!(m.key(Key::Backspace, NONE), Outcome::Redraw);
        assert_eq!(m.typed(), "");
        assert_eq!(m.key(Key::Escape, NONE), Outcome::Cancel);
    }

    #[test]
    fn badges_avoid_each_other_and_stay_in_bounds() {
        let bounds = Rect::new(0, 0, 200, 100);
        let targets = [Rect::new(0, 0, 80, 40), Rect::new(0, 0, 80, 40), Rect::new(195, 95, 200, 100)];
        let b = place_badges(&targets, &[(20, 15); 3], bounds);
        assert!(b[0].intersect(&b[1]).is_none());
        assert_eq!(b[2], Rect::new(180, 85, 200, 100));
    }
}
