//! Data shared by scanners, modes and actions. No Windows types here.

use crate::commands::Command;
use crate::input::Mods;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn center(&self) -> (i32, i32) {
        (self.left + self.width() / 2, self.top + self.height() / 2)
    }
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let r = Rect::new(
            self.left.max(o.left),
            self.top.max(o.top),
            self.right.min(o.right),
            self.bottom.min(o.bottom),
        );
        (r.width() > 0 && r.height() > 0).then_some(r)
    }
    /// Practically the same area.
    pub fn is_near(&self, o: &Rect) -> bool {
        const TOLERANCE: i32 = 4;
        let near = |a: i32, b: i32| (a - b).abs() <= TOLERANCE;
        near(self.left, o.left)
            && near(self.top, o.top)
            && near(self.right, o.right)
            && near(self.bottom, o.bottom)
    }
    pub fn union(&self, o: &Rect) -> Rect {
        Rect::new(
            self.left.min(o.left),
            self.top.min(o.top),
            self.right.max(o.right),
            self.bottom.max(o.bottom),
        )
    }
}

/// Something clickable. `name` and `kind` are what a future search mode will match on.
#[derive(Clone, Debug)]
pub struct Element {
    pub rect: Rect,
    pub name: String,
    pub kind: i32,
    pub invokable: bool,
    /// It says that it opens something, and that this is closed now.
    pub opens_menu: bool,
}

/// Something that can be found by name but has no place on the screen.
#[derive(Clone, Debug)]
pub struct MenuItem {
    /// For example "File > Save as".
    pub path: String,
    pub run: Run,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// An entry of a classic menu that is not open.
    Menu(u32),
    /// Go to this window.
    Window(isize),
    /// Go to a tab in this window. The number counts through the last search for tabs.
    Tab { window: isize, index: usize },
    Command(Command),
    /// One of the user's own sequences.
    Sequence(usize),
}

/// Where a hint sits on its item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
}

/// Where the search bar sits in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarPlace {
    Top,
    Center,
    Bottom,
}

/// What a scan looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Find {
    Clickable,
    ScrollAreas,
    Text,
    /// Every word on the screen, on its own.
    Words,
    /// Where text can be typed.
    Inputs,
    /// Links, with their address as the name.
    Links,
    /// Open windows, wJump's own commands and closed menus, by name.
    Palette,
    /// The entries of closed classic menus, to repeat one.
    Menus,
    /// The items of a menu that a click just opened.
    Opened,
}

#[derive(Default)]
pub struct Found {
    pub elements: Vec<Element>,
    pub menu: Vec<MenuItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Click,
    DoubleClick,
    RightClick,
    Drag,
    MiddleClick,
    /// Only move the mouse there.
    Hover,
    /// Copy the name of the item.
    Copy,
    /// Select from one word to another, and copy.
    Select,
}

impl Action {
    /// Ctrl or Shift on the last key overrides the chosen action.
    pub fn with(self, mods: Mods) -> Action {
        match self {
            Action::Drag | Action::MiddleClick | Action::Hover | Action::Copy | Action::Select => self,
            _ if mods.ctrl => Action::DoubleClick,
            _ if mods.shift => Action::RightClick,
            _ => self,
        }
    }
    pub fn next(self) -> Action {
        match self {
            Action::Click => Action::DoubleClick,
            Action::DoubleClick => Action::RightClick,
            Action::RightClick => Action::Drag,
            Action::Select => Action::Select, // its hints are words, not things to click
            _ => Action::Click,
        }
    }
    /// Needs a start and an end.
    pub fn takes_two(self) -> bool {
        matches!(self, Action::Drag | Action::Select)
    }
}

/// Drops elements covering practically the same area (e.g. a list item and the link filling it).
pub fn dedup(elements: Vec<Element>) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::with_capacity(elements.len());
    for e in elements {
        let twin = out.iter_mut().find(|o| o.rect.is_near(&e.rect));
        match twin {
            Some(t) if t.name.is_empty() => *t = e,
            Some(_) => {}
            None => out.push(e),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(l: i32, name: &str) -> Element {
        Element { rect: Rect::new(l, 0, l + 50, 20), name: name.into(), kind: 0, invokable: true, opens_menu: false }
    }

    #[test]
    fn dedup_merges_twins_and_keeps_the_name() {
        let out = dedup(vec![el(0, ""), el(2, "Save"), el(100, "Open")]);
        let names: Vec<_> = out.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Save", "Open"]);
    }

    #[test]
    fn intersect_rejects_disjoint() {
        assert!(Rect::new(0, 0, 5, 5).intersect(&Rect::new(5, 0, 9, 5)).is_none());
    }
}
