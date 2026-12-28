//! What is noted about a hint that is missing or wrong. Pure logic. Never the name of an item: it can be private.

use crate::model::{Element, Rect};

/// Older ones are dropped.
const KEPT: usize = 200;

/// One line about a place in a window. `wrong` is the item whose hint it is about, or None if a hint is missing there.
/// `there` is what Windows knows about the place.
pub fn line(wrong: Option<&Element>, at: (i32, i32), window: Rect, there: &str) -> String {
    let part = |at: i32, start: i32, size: i32| (at - start) * 100 / size.max(1);
    let place = format!(
        "at {}% {}% of {}x{}",
        part(at.0, window.left, window.width()),
        part(at.1, window.top, window.height()),
        window.width(),
        window.height()
    );
    let what = wrong.map_or("missing".to_string(), |e| {
        let yes = |is, text| if is { text } else { "" };
        let notes = [yes(!e.name.trim().is_empty(), " named"), yes(e.invokable, " invokable"), yes(e.outside, " outside")].concat();
        format!("wrong: {} {}x{}{notes}", e.kind, e.rect.width(), e.rect.height())
    });
    format!("{what} | {place} | {}", if there.is_empty() { "nothing known" } else { there })
}

/// The file with another line at its end.
pub fn add(file: &str, line: &str) -> String {
    let lines: Vec<_> = file.lines().chain([line]).collect();
    lines[lines.len().saturating_sub(KEPT)..].iter().map(|l| format!("{l}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_where_and_what_but_no_name() {
        let window = Rect::new(100, 100, 300, 200);
        let item = Element { rect: Rect::new(110, 110, 150, 130), name: "Secret".into(), kind: 50026, invokable: true, opens_menu: false, outside: false };
        let wrong = line(Some(&item), (130, 120), window, "Qt < 50026 40x20 named");
        assert_eq!(wrong, "wrong: 50026 40x20 named invokable | at 15% 20% of 200x100 | Qt < 50026 40x20 named");
        assert_eq!(line(None, (200, 150), window, ""), "missing | at 50% 50% of 200x100 | nothing known");
    }

    #[test]
    fn the_file_does_not_grow_forever() {
        let mut file = String::new();
        (0..KEPT + 9).for_each(|i| file = add(&file, &i.to_string()));
        assert_eq!((file.lines().count(), file.lines().next()), (KEPT, Some("9")));
    }
}
