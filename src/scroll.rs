//! Scroll mode keys. Pure logic, no Windows calls.

use crate::input::{Key, Press};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Cancel,
    /// Wheel notches: positive is down / right.
    Vertical(i32),
    Horizontal(i32),
}

/// Enough notches to reach the end of nearly anything.
const TO_THE_END: i32 = 200;

pub fn key(p: Press, step: i32) -> Outcome {
    if p.repeat && matches!(p.key, Key::Letter('G')) {
        return Outcome::Ignore;
    }
    match p.key {
        Key::Escape | Key::Enter | Key::Letter('Q') => Outcome::Cancel,
        Key::Letter('J') | Key::Down => Outcome::Vertical(step),
        Key::Letter('K') | Key::Up => Outcome::Vertical(-step),
        Key::Letter('D') | Key::Space => Outcome::Vertical(step * 4),
        Key::Letter('U') => Outcome::Vertical(-step * 4),
        Key::Letter('L') => Outcome::Horizontal(step),
        Key::Letter('H') => Outcome::Horizontal(-step),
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
}
