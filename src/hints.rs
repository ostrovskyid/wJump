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
    grow(n, alphabet, alphabet)
}

/// `n` such labels that all start with one of the letters in `first`.
pub fn rooted(n: usize, first: &str, alphabet: &str) -> Vec<String> {
    let mut all = grow(n, first, alphabet);
    all.truncate(n);
    all
}

fn grow(n: usize, first: &str, alphabet: &str) -> Vec<String> {
    let mut tree: Vec<_> = first.chars().map(String::from).collect();
    let mut start = 0;
    while tree.len() - start < n {
        let parent = tree[start].clone();
        start += 1;
        tree.extend(alphabet.chars().map(|c| format!("{parent}{c}")));
    }
    tree.split_off(start)
}

/// While the hint that is wrong is being chosen.
pub const HELP_REPORT: &str = "Type the hint that is wrong   Space  a hint is missing   Esc";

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
            // Items can have a number that the user gave them.
            Key::Letter(_) | Key::Digit(_) => {
                let next = format!("{}{}", self.typed, p.key.label().unwrap_or_default());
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

    /// The item with this number was chosen, by its letters or with the mouse.
    pub fn pick(&mut self, index: usize, p: Press) -> Outcome {
        if !self.action.takes_two() {
            return Outcome::Run { index, action: self.action.with(p.mods) };
        }
        match self.drag_from {
            Some(from) if from == index => Outcome::Ignore,
            Some(from) => Outcome::Drag { from, to: index },
            None => {
                self.drag_from = Some(index);
                self.typed.clear();
                Outcome::Redraw
            }
        }
    }
}

/// Where a badge goes. Where it is crowded it is a small one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub rect: Rect,
    pub small: bool,
}

/// The usual and the small size of a badge, as width and height.
pub type Sizes = [(i32, i32); 2];

/// Puts a badge on each target, or next to it, so that badges don't cover each other as long as there is
/// a way. `is_empty` tells whether there is nothing to see at a place.
pub fn place_badges(targets: &[Rect], sizes: &[Sizes], bounds: Rect, place: Place, is_empty: &dyn Fn(&Rect) -> bool) -> Vec<Spot> {
    let mut placed: Vec<Spot> = Vec::with_capacity(targets.len());
    for (t, sizes) in targets.iter().zip(sizes) {
        let covered = |r: &Rect| -> i32 {
            placed.iter().filter_map(|p| p.rect.intersect(r)).map(|r| r.width() * r.height()).sum()
        };
        // Next to an item can also be on another one, and would then look like the hint of that.
        let is_nobodys = |r: &Rect| targets.iter().all(|o| o.intersect(r).is_none() || o.intersect(t) == Some(*t));
        let beside = || {
            let mut tries = sizes.iter().enumerate().flat_map(|(i, &size)| next_to(t, size).map(move |rect| Spot { rect, small: i == 1 }));
            tries.find(|s| s.rect.intersect(&bounds) == Some(s.rect) && is_empty(&s.rect) && covered(&s.rect) == 0 && is_nobodys(&s.rect))
        };
        let spot = (place == Place::Beside).then(beside).flatten().unwrap_or_else(|| {
            let mut least: Option<(i32, Spot)> = None;
            for (i, &size) in sizes.iter().enumerate() {
                for rect in around(t, size, bounds, place) {
                    let cost = covered(&rect);
                    if least.is_none_or(|l| cost < l.0) {
                        least = Some((cost, Spot { rect, small: i == 1 }));
                    }
                    if cost == 0 {
                        break;
                    }
                }
            }
            least.expect("there are always candidates").1
        });
        placed.push(spot);
    }
    placed
}

/// Places for a hint next to what an item shows, best first: in the item before or after its text, then
/// outside of it.
fn next_to(t: &Rect, (w, h): (i32, i32)) -> impl Iterator<Item = Rect> {
    const GAP: i32 = 2;
    /// Further to the right it would be far from the text.
    const MOST: usize = 40;
    let at = move |x: i32, y: i32| Rect::new(x, y, x + w, y + h);
    let middle = t.center().1 - h / 2;
    let last = if h <= t.height() { t.right - GAP - w } else { t.left };
    let inside = (t.left + GAP..=last).step_by((w / 2).max(1) as usize).take(MOST).map(move |x| at(x, middle));
    inside.chain([at(t.left - GAP - w, middle), at(t.right + GAP, middle), at(t.left, t.top - h), at(t.left, t.bottom)])
}

/// Places on an item, the wanted one first, then others close to it.
fn around(t: &Rect, (w, h): (i32, i32), bounds: Rect, place: Place) -> [Rect; 13] {
    let at = |x: i32, y: i32| {
        let x = x.min(bounds.right - w).max(bounds.left);
        let y = y.min(bounds.bottom - h).max(bounds.top);
        Rect::new(x, y, x + w, y + h)
    };
    let (x, y) = (t.center().0 - w / 2, t.center().1 - h / 2);
    let above = place == Place::Above;
    let wanted = match place {
        Place::TopLeft | Place::Beside => at(t.left, t.top),
        Place::TopRight => at(t.right - w, t.top),
        Place::BottomLeft => at(t.left, t.bottom - h),
        Place::BottomRight => at(t.right - w, t.bottom - h),
        Place::Center => at(x, y),
        Place::Above => at(x, t.top - h),
    };
    let on = [at(t.left, t.top), at(t.left, t.bottom - h), at(t.right - w, t.top), at(t.right - w, t.bottom - h)];
    let near = [
        at(x, t.bottom),
        at(x - w / 2, t.top - h),
        at(x + w / 2, t.top - h),
        at(x - w / 2, t.bottom),
        at(x + w / 2, t.bottom),
        at(t.left + w, t.top),
        at(t.left, t.top - h),
        at(t.left - w, t.top),
    ];
    let mut all = [wanted; 13];
    let (first, second) = all[1..].split_at_mut(if above { near.len() } else { on.len() });
    if above {
        first.copy_from_slice(&near);
        second.copy_from_slice(&on);
    } else {
        first.copy_from_slice(&on);
        second.copy_from_slice(&near);
    }
    all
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

    /// All badges of one size, and small ones of half that.
    fn spots(targets: &[Rect], (w, h): (i32, i32), bounds: Rect, place: Place, is_empty: &dyn Fn(&Rect) -> bool) -> Vec<Spot> {
        place_badges(targets, &vec![[(w, h), (w / 2, h / 2)]; targets.len()], bounds, place, is_empty)
    }

    #[test]
    fn badges_sit_where_the_settings_say() {
        let target = [Rect::new(100, 100, 200, 140)];
        let bounds = Rect::new(0, 0, 500, 500);
        let at = |place| {
            let b = spots(&target, (20, 10), bounds, place, &|_| true)[0].rect;
            (b.left, b.top)
        };
        assert_eq!(at(Place::TopLeft), (100, 100));
        assert_eq!(at(Place::BottomRight), (180, 130));
        assert_eq!(at(Place::Center), (140, 115));
        assert_eq!(at(Place::Above), (140, 90));
        assert_eq!(at(Place::Beside), (102, 115));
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
        let b = spots(&targets, (20, 15), bounds, Place::TopLeft, &|_| true);
        assert!(b[0].rect.intersect(&b[1].rect).is_none());
        assert_eq!(b[2].rect, Rect::new(180, 85, 200, 100));
    }

    #[test]
    fn beside_needs_an_empty_place() {
        let bounds = Rect::new(0, 0, 500, 500);
        let item = Rect::new(100, 100, 200, 120);
        let at = |targets: &[Rect], filled: &[Rect]| {
            spots(targets, (20, 10), bounds, Place::Beside, &|r| filled.iter().all(|f| f.intersect(r).is_none()))[0].rect
        };
        // In the item, before its text or after it.
        assert_eq!(at(&[item], &[]), Rect::new(102, 105, 122, 115));
        assert_eq!(at(&[item], &[Rect::new(100, 100, 130, 120)]), Rect::new(132, 105, 152, 115));
        // Next to it, if the text fills it.
        let (left, right) = (Rect::new(78, 105, 98, 115), Rect::new(202, 105, 222, 115));
        assert_eq!(at(&[item], &[item]), left);
        assert_eq!(at(&[item], &[item, Rect::new(80, 100, 90, 120)]), right);
        assert_eq!(at(&[item, Rect::new(50, 100, 99, 120)], &[item]), right, "that would be on another item");
        assert_eq!(at(&[item, Rect::new(0, 0, 400, 400)], &[item]), left, "but it may be inside a larger one");
        // Nothing is empty: on the item.
        assert_eq!(at(&[item], &[bounds]), Rect::new(100, 100, 120, 110));
        // Never pushed onto the item by the edge of the screen.
        let edge = Rect::new(5, 100, 60, 120);
        assert_eq!(at(&[edge], &[edge]), Rect::new(62, 105, 82, 115));
    }

    #[test]
    fn crowded_badges_get_small() {
        let bounds = Rect::new(0, 0, 40, 40);
        let targets = [Rect::new(10, 10, 20, 20); 4];
        let b = spots(&targets, (20, 20), bounds, Place::TopLeft, &|_| true);
        assert!(!b[0].small && b.iter().any(|s| s.small));
        for (i, a) in b.iter().enumerate() {
            assert!(b[..i].iter().all(|o| o.rect.intersect(&a.rect).is_none()), "{b:?}");
        }
    }
}
