//! Scroll mode keys. Pure logic, no Windows calls.

use crate::input::{Key, Press};
use crate::model::Rect;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Cancel,
    /// Wheel notches: positive is down / right.
    Vertical(i32),
    Horizontal(i32),
    /// Go on in another area: this many further, or back if negative.
    Other(isize),
    /// The area with this number, from 0.
    Area(usize),
}

pub const HELP: &str = "Scroll:  J K  lines    D U  pages    G  top    Shift+G  end    Esc";
pub const HELP_MANY: &str = "Scroll:  J K  lines    D U  pages    G  top    Shift+G  end    Tab, 1-9  other area    Esc";

/// Where the mouse has to be to scroll this area: near its middle, but not on an area inside it, which
/// would take the wheel for itself.
pub fn aim(areas: &[Rect], index: usize) -> (i32, i32) {
    /// Points to try in each direction.
    const N: i32 = 9;
    let area = areas[index];
    let size = |r: &Rect| r.width() as i64 * r.height() as i64;
    let inside: Vec<_> = areas.iter().filter(|o| size(o) < size(&area)).collect();
    let is_free = |&(x, y): &(i32, i32)| {
        !inside.iter().any(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
    };
    let at = |i: i32, j: i32| {
        (area.left + area.width() * (2 * i + 1) / (2 * N), area.top + area.height() * (2 * j + 1) / (2 * N))
    };
    let mut points: Vec<_> = (0..N * N).map(|n| (n % N, n / N)).collect();
    points.sort_by_key(|(i, j)| (i - N / 2).pow(2) + (j - N / 2).pow(2));
    let middle = area.center();
    std::iter::once(middle).chain(points.into_iter().map(|(i, j)| at(i, j))).find(is_free).unwrap_or(middle)
}

/// Enough notches to reach the end of nearly anything.
const TO_THE_END: i32 = 200;

pub fn key(p: Press, step: i32) -> Outcome {
    if p.repeat && matches!(p.key, Key::Letter('G')) {
        return Outcome::Ignore;
    }
    match p.key {
        Key::Escape | Key::Enter | Key::Letter('Q') => Outcome::Cancel,
        Key::Tab => Outcome::Other(if p.mods.shift { -1 } else { 1 }),
        Key::Digit(n) => Outcome::Area(n as usize - 1),
        Key::Letter('J') | Key::Down => Outcome::Vertical(step),
        Key::Letter('K') | Key::Up => Outcome::Vertical(-step),
        Key::Letter('D') | Key::Space => Outcome::Vertical(step * 4),
        Key::Letter('U') => Outcome::Vertical(-step * 4),
        Key::Letter('L') | Key::Right => Outcome::Horizontal(step),
        Key::Letter('H') | Key::Left => Outcome::Horizontal(-step),
        Key::Letter('G') if p.mods.shift => Outcome::Vertical(TO_THE_END),
        Key::Letter('G') => Outcome::Vertical(-TO_THE_END),
        _ => Outcome::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    #[test]
    fn keys_scroll_as_in_vim() {
        let press = |c, shift, repeat| {
            key(Press { key: Key::Letter(c), text: None, mods: Mods { ctrl: false, shift }, repeat }, 3)
        };
        assert_eq!(press('J', false, true), Outcome::Vertical(3));
        assert_eq!(press('U', false, false), Outcome::Vertical(-12));
        assert_eq!(press('H', false, false), Outcome::Horizontal(-3));
        assert_eq!(press('G', false, false), Outcome::Vertical(-200));
        assert_eq!(press('G', true, false), Outcome::Vertical(200));
        assert_eq!(press('G', true, true), Outcome::Ignore);
        assert_eq!(press('Q', false, false), Outcome::Cancel);
    }

    #[test]
    fn the_mouse_avoids_areas_inside() {
        let page = Rect::new(0, 0, 900, 900);
        let list = Rect::new(300, 300, 700, 700);
        assert_eq!(aim(&[page], 0), (450, 450));
        assert_eq!(aim(&[page, list], 1), (500, 500));
        let (x, y) = aim(&[page, list], 0);
        assert!((0..900).contains(&x) && (0..900).contains(&y), "{x} {y}");
        assert!(!((300..700).contains(&x) && (300..700).contains(&y)), "{x} {y}");
        // Nothing of it is free: better its middle than nothing.
        assert_eq!(aim(&[page, Rect::new(0, 0, 900, 899)], 0), (450, 450));
    }
}
