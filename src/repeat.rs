//! Doing the last action again on the same item. The item is looked up anew, never clicked by its old
//! position alone: something else could be there by now. No Windows code.

use crate::model::{Action, Element, Find, MenuItem, Rect, Run};

#[derive(Clone, Debug, PartialEq)]
pub enum Done {
    /// The entry of a closed classic menu. Its number alone could mean something else by now, as in
    /// a list of recent files.
    Menu { path: String, id: u32 },
    Item { action: Action, find: Find, name: String, kind: i32, offset: (i32, i32) },
}

/// How far an item without a name may have moved and still count as the same.
const NEAR: i32 = 10;

impl Done {
    /// `find` is the kind of scan that found the item.
    pub fn item(e: &Element, action: Action, find: Find, window: Rect) -> Self {
        // The menu is closed by then, so look at the window itself.
        let find = if find == Find::Opened { Find::Clickable } else { find };
        Done::Item { action, find, name: e.name.clone(), kind: e.kind, offset: offset(e, window) }
    }

    /// Which menu entry it is now.
    pub fn locate_entry(&self, menu: &[MenuItem]) -> Option<usize> {
        let Done::Menu { path, id } = self else { return None };
        let same = |m: &MenuItem| m.path == *path;
        let exact = menu.iter().position(|m| same(m) && m.run == Run::Menu(*id));
        exact.or_else(|| menu.iter().position(same))
    }

    /// Where the item is now. Of several with the same name, the one closest to the old place.
    pub fn locate(&self, elements: &[Element], window: Rect) -> Option<usize> {
        let Done::Item { name, kind, offset: old, .. } = self else { return None };
        let distance = |e: &Element| {
            let (x, y) = offset(e, window);
            (x - old.0).abs() + (y - old.1).abs()
        };
        let same = elements.iter().enumerate().filter(|(_, e)| e.name == *name && e.kind == *kind);
        let ranked = same.map(|(i, e)| (distance(e), i));
        ranked.filter(|(d, _)| !name.trim().is_empty() || *d <= NEAR).min().map(|(_, i)| i)
    }
}

/// The place inside the window, so moving the window changes nothing.
fn offset(e: &Element, window: Rect) -> (i32, i32) {
    let (x, y) = e.rect.center();
    (x - window.left, y - window.top)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, x: i32, y: i32) -> Element {
        let rect = Rect::new(x, y, x + 20, y + 20);
        Element { rect, name: name.into(), kind: 0, invokable: true, opens_menu: false, outside: false }
    }
    const WINDOW: Rect = Rect::new(100, 100, 900, 700);

    fn done(e: &Element) -> Done {
        Done::item(e, Action::Click, Find::Clickable, WINDOW)
    }

    #[test]
    fn the_same_item_is_found_after_it_moved() {
        let now = [item("Back", 200, 200), item("Next", 600, 500)];
        assert_eq!(done(&item("Next", 300, 200)).locate(&now, WINDOW), Some(1));
        assert_eq!(done(&item("Finish", 300, 200)).locate(&now, WINDOW), None);
    }

    #[test]
    fn of_equal_names_the_closest_wins_even_if_the_window_moved() {
        let moved = Rect::new(400, 100, 1200, 700);
        let now = [item("Delete", 200, 200), item("Delete", 500, 200)];
        assert_eq!(done(&now[0]).locate(&now, WINDOW), Some(0));
        assert_eq!(done(&now[0]).locate(&now, moved), Some(1));
    }

    #[test]
    fn an_item_without_a_name_must_be_where_it_was() {
        assert_eq!(done(&item("", 200, 200)).locate(&[item("", 205, 200)], WINDOW), Some(0));
        assert_eq!(done(&item("", 200, 200)).locate(&[item("", 260, 200)], WINDOW), None);
    }
}
