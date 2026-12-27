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

/// The kind of an element that is a button, as UI Automation numbers it.
pub const BUTTON: i32 = 50000;
/// The kind of an element that is a link.
pub const LINK: i32 = 50005;

/// Something clickable. `name` and `kind` are what a future search mode will match on.
#[derive(Clone, Debug)]
pub struct Element {
    pub rect: Rect,
    pub name: String,
    pub kind: i32,
    pub invokable: bool,
    /// It says that it opens something, and that this is closed now.
    pub opens_menu: bool,
    /// Not in the active window, but on the taskbar or in another window.
    pub outside: bool,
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
    Above,
    /// Next to it where the screen is empty there, otherwise on it.
    Beside,
}

impl Place {
    /// For large areas, where a hint outside would be far from what is meant.
    pub fn inside(self) -> Place {
        if matches!(self, Place::Above | Place::Beside) { Place::TopLeft } else { self }
    }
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
    /// The notifications in the corner of the screen, whatever window is active.
    Notifications,
    /// The login code in one of them, as the name of an element.
    Code,
    /// Windows' list of the last notifications, which has to be open.
    History,
    /// The login code in one of those.
    OldCode,
    /// The icons that the taskbar hides, whose list this opens.
    HiddenIcons,
    /// All text in this part of the screen, as the name of one element.
    Area(Rect),
}

/// Makes items shorter that have others in their middle, so that a click there reaches the item itself.
pub fn clear_middles(elements: &mut [Element]) {
    let rects: Vec<Rect> = elements.iter().map(|e| e.rect).collect();
    for (i, e) in elements.iter_mut().enumerate() {
        let inside = |r: &Rect| r.intersect(&rects[i]) == Some(*r) && *r != rects[i];
        let covers = |r: &Rect, (x, y): (i32, i32)| r.left <= x && x < r.right && r.top <= y && y < r.bottom;
        while let Some(r) = rects.iter().find(|r| inside(r) && r.top > e.rect.top && covers(r, e.rect.center())) {
            e.rect.bottom = r.top;
        }
    }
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
    /// Choose a key that is always its hint.
    GiveKey,
    /// Drag it to a place in another window, which is chosen next.
    Carry,
}

impl Action {
    /// Ctrl or Shift on the last key overrides the chosen action.
    pub fn with(self, mods: Mods) -> Action {
        match self {
            Action::Drag | Action::MiddleClick | Action::Hover | Action::Copy | Action::GiveKey | Action::Carry => self,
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
            _ => Action::Click,
        }
    }
    /// Needs a start and an end.
    pub fn takes_two(self) -> bool {
        self == Action::Drag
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
        Element { rect: Rect::new(l, 0, l + 50, 20), name: name.into(), kind: 0, invokable: true, opens_menu: false, outside: false }
    }

    #[test]
    fn dedup_merges_twins_and_keeps_the_name() {
        let out = dedup(vec![el(0, ""), el(2, "Save"), el(100, "Open")]);
        let names: Vec<_> = out.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Save", "Open"]);
    }

    #[test]
    fn the_middle_of_an_item_is_its_own() {
        let at = |rect| Element { rect, ..el(0, "") };
        let (header, reply, button) = (Rect::new(300, 5, 340, 40), Rect::new(20, 110, 300, 150), Rect::new(20, 180, 180, 220));
        let mut all = [at(Rect::new(0, 0, 400, 240)), at(header), at(reply), at(button)];
        clear_middles(&mut all);
        let rects: Vec<_> = all.iter().map(|e| e.rect).collect();
        assert_eq!(rects, [Rect::new(0, 0, 400, 110), header, reply, button]);
    }

    #[test]
    fn intersect_rejects_disjoint() {
        assert!(Rect::new(0, 0, 5, 5).intersect(&Rect::new(5, 0, 9, 5)).is_none());
    }
}
