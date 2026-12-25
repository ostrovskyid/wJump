//! What appeared after a click that may have opened a menu. Pure logic.

use crate::model::{Element, Rect};

/// UI Automation's number for menu items.
const MENU_ITEM: i32 = 50011;

#[derive(Debug)]
pub enum Change {
    Nothing,
    /// New items, but not marked as a menu: a popup with buttons, or something shown on hover.
    Maybe(Vec<Element>),
    Menu(Vec<Element>),
}

/// Compares two scans of a window. `click` is where the click went.
pub fn change(before: &[Element], now: Vec<Element>, click: (i32, i32)) -> Change {
    let is_at = |old: &Element, e: &Element| old.kind == e.kind && old.rect.is_near(&e.rect);
    let known = |e: &Element| {
        // The clicked button may change its name, such as "Open menu" to "Close menu".
        before.iter().any(|b| is_at(b, e) && (b.name == e.name || contains(&b.rect, click)))
    };
    let mut new: Vec<Element> = now.iter().filter(|e| !known(e)).cloned().collect();
    let count = new.len();
    // An item that moved is not new. When something unfolds inside a page, what is below it moves;
    // a menu lies on top and moves nothing.
    new.retain(|e| {
        let same = |b: &&Element| {
            b.kind == e.kind
                && b.name == e.name
                && (b.rect.width(), b.rect.height()) == (e.rect.width(), e.rect.height())
        };
        let moved = |b: &Element| !now.iter().any(|n| n.name == b.name && is_at(b, n));
        e.name.is_empty() || !before.iter().filter(same).any(moved)
    });
    let moved = new.len() < count;
    if new.iter().any(|e| e.kind == MENU_ITEM) {
        Change::Menu(new)
    } else if new.is_empty() || moved {
        Change::Nothing
    } else {
        Change::Maybe(new)
    }
}

/// True if the items stopped moving, so clicks will hit them. Menus often slide in.
pub fn is_settled(a: &[Element], b: &[Element]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.rect == b.rect)
}

fn contains(r: &Rect, (x, y): (i32, i32)) -> bool {
    (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUTTON: i32 = 50000;
    const CLICK: (i32, i32) = (10, 10);

    fn el(kind: i32, name: &str, top: i32) -> Element {
        let rect = Rect::new(0, top, 100, top + 20);
        Element { rect, name: name.into(), kind, invokable: true, opens_menu: false, outside: false }
    }
    fn names(items: &[Element]) -> Vec<&str> {
        items.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn only_the_new_menu_items_are_returned() {
        let before = [el(BUTTON, "Open menu", 0), el(BUTTON, "Other", 100)];
        let now = vec![
            el(BUTTON, "Close menu", 0),
            el(BUTTON, "Other", 100),
            el(MENU_ITEM, "Rename", 30),
            el(MENU_ITEM, "Delete", 50),
        ];
        let Change::Menu(new) = change(&before, now, CLICK) else { panic!() };
        assert_eq!(names(&new), ["Rename", "Delete"]);
    }

    #[test]
    fn a_menu_that_hides_the_page_behind_it_counts() {
        let before = [el(BUTTON, "Open", 0), el(BUTTON, "Other", 100)];
        assert!(matches!(change(&before, vec![el(MENU_ITEM, "Rename", 30)], CLICK), Change::Menu(_)));
    }

    #[test]
    fn nothing_new_is_no_menu() {
        let before = [el(BUTTON, "Open", 0), el(BUTTON, "Other", 100)];
        assert!(matches!(change(&before, before.to_vec(), CLICK), Change::Nothing));
        assert!(matches!(change(&before, vec![], CLICK), Change::Nothing));
    }

    #[test]
    fn a_section_that_unfolds_is_no_menu() {
        let before = [el(BUTTON, "Section", 0), el(BUTTON, "Next", 30)];
        let now = vec![el(BUTTON, "Section", 0), el(BUTTON, "Inside", 30), el(BUTTON, "Next", 60)];
        assert!(matches!(change(&before, now, CLICK), Change::Nothing));
    }

    #[test]
    fn a_menu_is_found_while_the_page_behind_it_moves() {
        let before = [el(BUTTON, "Open", 0), el(BUTTON, "Copy", 200)];
        let now = vec![el(BUTTON, "Open", 0), el(MENU_ITEM, "Rename", 30), el(BUTTON, "Copy", 180)];
        let Change::Menu(new) = change(&before, now, CLICK) else { panic!() };
        assert_eq!(names(&new), ["Rename"]);
    }

    #[test]
    fn a_popup_with_buttons_may_be_one() {
        let before = [el(BUTTON, "Open", 0)];
        let now = vec![el(BUTTON, "Open", 0), el(BUTTON, "Apply", 30)];
        assert!(matches!(change(&before, now, CLICK), Change::Maybe(new) if names(&new) == ["Apply"]));
    }

    #[test]
    fn settled_means_same_items_in_the_same_place() {
        let a = [el(MENU_ITEM, "Rename", 30)];
        assert!(is_settled(&a, &a));
        assert!(!is_settled(&a, &[el(MENU_ITEM, "Rename", 34)]));
        assert!(!is_settled(&a, &[]));
    }
}
