//! Data shared by scanners, modes and actions. No Windows types here.

use crate::commands::Command;
use crate::input::Mods;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

/// Whether anything of an area worth looking at shows, with others in front of it.
pub fn shows(area: Rect, in_front: &[Rect]) -> bool {
    const LEAST: i32 = 8;
    let mut left = vec![area];
    for front in in_front {
        left = left
            .into_iter()
            .flat_map(|r| {
                let Some(hidden) = r.intersect(front) else { return vec![r] };
                vec![
                    Rect { bottom: hidden.top, ..r },
                    Rect { top: hidden.bottom, ..r },
                    Rect { left: r.left, right: hidden.left, ..hidden },
                    Rect { left: hidden.right, right: r.right, ..hidden },
                ]
            })
            .filter(|r| r.width() >= LEAST && r.height() >= LEAST)
            .collect();
    }
    !left.is_empty()
}

/// The kind of an element that is a button, as UI Automation numbers it.
pub const BUTTON: i32 = 50000;
/// The kind of an element that is a link.
pub const LINK: i32 = 50005;

/// Kinds of elements that mostly hold others, and a text field.
const LIST: i32 = 50008;
const CUSTOM: i32 = 50025;
const GROUP: i32 = 50026;
const PANE: i32 = 50033;
const EDIT: i32 = 50004;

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
    /// An app by its number in `apps`, and a window of it that is open.
    App { index: usize, window: Option<isize> },
    /// A page of Windows' settings, by its number in `launcher::PAGES`.
    Page(usize),
    Power(Power),
    /// One of the user's extensions, by its number in `extension_host`.
    Extension(usize),
    /// Starts a timer with what is typed after it.
    Timer,
    /// Copies the result of the sum that is typed.
    Sum,
    /// Opens one of the user's links with what is typed after its word.
    Link(usize),
    /// Something that was copied before, by its id.
    Copied(u32),
    /// One of the user's snippets.
    Snippet(usize),
    /// A file or folder, by its number in the last answer.
    File(usize),
    /// A line that the extension printed that is running.
    Line(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

impl Power {
    /// These close all apps.
    pub fn asks_first(self) -> bool {
        matches!(self, Power::SignOut | Power::Restart | Power::ShutDown)
    }
}

/// What happens to a file that was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileHow {
    Open,
    /// Shown in File Explorer.
    Show,
    CopyPath,
    /// Its folder, or the folder itself.
    Terminal,
}

/// What happens to something that was copied before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutHow {
    Paste,
    /// Only on the clipboard.
    Copy,
    Forget,
}

/// How an app is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Usual,
    Admin,
    /// Not at all: its folder is shown.
    Folder,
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

/// Where lists to choose from open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListPlace {
    /// In the middle of the screen.
    Center,
    /// They drop down from the dock, if there is one.
    Dock,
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
    /// Open windows, wJump's own commands and closed menus, by name. Also all that the launcher has.
    Palette,
    /// Apps, windows, pages of Windows' settings and wJump's own commands, by name.
    Launcher,
    /// What an extension prints, line by line.
    Extension,
    /// What was copied before, and the snippets.
    Copied,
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
    /// What Windows knows about this place, as the name of one element. Without names of items.
    Place(i32, i32),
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
    /// Note that its hint is wrong.
    Report,
}

impl Action {
    /// Ctrl or Shift on the last key overrides the chosen action.
    pub fn with(self, mods: Mods) -> Action {
        match self {
            Action::Drag | Action::MiddleClick | Action::Hover | Action::Copy | Action::GiveKey | Action::Carry | Action::Report => self,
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

/// Leaves out what only holds other items. Some apps say that all of these can be clicked. In a page such a part can be
/// a card that opens something, so there it only goes if a click on it would reach an item inside anyway.
pub fn without_containers(elements: Vec<Element>, page: bool) -> Vec<Element> {
    /// So many items are inside of something that only holds them.
    const HOLDS: usize = 3;
    /// How many times longer than wide a line between two parts is, or the space for a scroll bar.
    const LINE: i32 = 40;
    let is_useless = |e: &Element| {
        let unnamed = matches!(e.kind, GROUP | PANE | CUSTOM) && e.name.trim().is_empty();
        if !unnamed && !matches!(e.kind, LIST | EDIT) {
            return false;
        }
        let (x, y) = e.rect.center();
        let on_middle = |r: &Rect| r.left <= x && x < r.right && r.top <= y && y < r.bottom;
        let mut inside = elements.iter().filter(|o| o.rect != e.rect && o.rect.intersect(&e.rect) == Some(o.rect));
        if e.kind == EDIT {
            // A field in the frame of the same field.
            return inside.any(|o| o.kind == EDIT && o.name == e.name && on_middle(&o.rect));
        }
        let (w, h) = (e.rect.width(), e.rect.height());
        inside.clone().any(|o| on_middle(&o.rect)) || !page && (inside.nth(HOLDS - 1).is_some() || w.min(h) * LINE < w.max(h))
    };
    let useless: Vec<bool> = elements.iter().map(is_useless).collect();
    elements.into_iter().zip(useless).filter(|(_, u)| !u).map(|(e, _)| e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(l: i32, name: &str) -> Element {
        Element { rect: Rect::new(l, 0, l + 50, 20), name: name.into(), kind: 0, invokable: true, opens_menu: false, outside: false }
    }

    #[test]
    fn a_window_shows_unless_others_cover_all_of_it() {
        let area = Rect::new(100, 100, 500, 400);
        let shows = |front: &[Rect]| shows(area, front);
        assert!(shows(&[]) && shows(&[Rect::new(600, 0, 900, 900)]));
        assert!(!shows(&[Rect::new(0, 0, 900, 900)]));
        // One side at a time stays free.
        assert!(shows(&[Rect::new(150, 0, 900, 900)]) && shows(&[Rect::new(0, 0, 450, 900)]));
        assert!(shows(&[Rect::new(0, 150, 900, 900)]) && shows(&[Rect::new(0, 0, 900, 350)]));
        assert!(!shows(&[Rect::new(0, 0, 300, 900), Rect::new(300, 0, 900, 900)]), "two together");
        assert!(shows(&[Rect::new(0, 0, 280, 900), Rect::new(300, 0, 900, 900)]), "a gap");
        assert!(!shows(&[Rect::new(103, 0, 900, 900)]), "only its border");
    }

    #[test]
    fn dedup_merges_twins_and_keeps_the_name() {
        let out = dedup(vec![el(0, ""), el(2, "Save"), el(100, "Open")]);
        let names: Vec<_> = out.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Save", "Open"]);
    }

    #[test]
    fn what_only_holds_items_gets_no_hint() {
        let at = |kind, name: &str, l, t, r, b| Element { rect: Rect::new(l, t, r, b), kind, ..el(0, name) };
        let left = |all: &[Element], page| without_containers(all.to_vec(), page).iter().map(|e| e.rect.left).collect::<Vec<_>>();
        // A title bar with its buttons, a list with a row in its middle, a splitter, a frame around a field.
        let window = [
            at(GROUP, "", 0, 0, 900, 40), at(BUTTON, "a", 700, 0, 740, 40), at(BUTTON, "b", 750, 0, 790, 40), at(BUTTON, "c", 800, 0, 840, 40),
            at(LIST, "Chats", 1, 50, 300, 800), at(GROUP, "", 2, 400, 300, 450), at(GROUP, "", 310, 50, 320, 800),
            at(EDIT, "Search", 400, 50, 600, 90), at(EDIT, "Search", 410, 55, 590, 85),
        ];
        assert_eq!(left(&window, false), [700, 750, 800, 2, 410]);
        // A card of a page with three buttons at its bottom, and one with a link on its middle.
        let card = [
            at(GROUP, "", 0, 0, 300, 300), at(BUTTON, "", 10, 260, 40, 290), at(BUTTON, "", 50, 260, 80, 290), at(BUTTON, "", 90, 260, 120, 290),
            at(GROUP, "", 400, 0, 700, 300), at(LINK, "Read", 410, 100, 690, 200),
        ];
        assert_eq!(left(&card, true), [0, 10, 50, 90, 410]);
        // A row that can be clicked, with one small button.
        assert_eq!(left(&[at(GROUP, "", 0, 0, 1287, 67), at(BUTTON, "", 1200, 10, 1230, 40)], false), [0, 1200]);
        assert_eq!(left(&[at(GROUP, "Card", 0, 0, 300, 300), at(BUTTON, "", 100, 100, 200, 200)], false), [0, 100]);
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
