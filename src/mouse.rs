//! Mouse mode keys. Pure logic, no Windows calls.

use crate::input::{Key, Press};
use crate::model::Action;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Cancel,
    /// Pixels at 100% display scaling.
    Move(i32, i32),
    Click(Action),
    /// Click, then leave mouse mode.
    ClickAndEnd,
    /// Press the button and keep it down, or let go of it.
    ToggleHold,
    /// Copy the color of this place.
    Color,
}

pub const HELP: &str =
    "Mouse:  H J K L  move   Shift  far   Ctrl  fine   Space  click   D  double   R  right   C  middle   V  hold   P  copy color   Esc";

pub fn key(p: Press) -> Outcome {
    let step = match (p.mods.ctrl, p.mods.shift) {
        (true, _) => 2,
        (_, true) => 120,
        _ => 20,
    };
    match p.key {
        Key::Letter('H') | Key::Left => Outcome::Move(-step, 0),
        Key::Letter('L') | Key::Right => Outcome::Move(step, 0),
        Key::Letter('K') | Key::Up => Outcome::Move(0, -step),
        Key::Letter('J') | Key::Down => Outcome::Move(0, step),
        _ if p.repeat => Outcome::Ignore,
        Key::Escape | Key::Letter('Q') => Outcome::Cancel,
        Key::Enter => Outcome::ClickAndEnd,
        Key::Space => Outcome::Click(Action::Click),
        Key::Letter('D') => Outcome::Click(Action::DoubleClick),
        Key::Letter('R') => Outcome::Click(Action::RightClick),
        Key::Letter('C') => Outcome::Click(Action::MiddleClick),
        Key::Letter('V') => Outcome::ToggleHold,
        Key::Letter('P') => Outcome::Color,
        _ => Outcome::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    #[test]
    fn letters_move_and_click() {
        let press = |key, ctrl, shift, repeat| key_of(key, Mods { ctrl, shift }, repeat);
        fn key_of(k: Key, mods: Mods, repeat: bool) -> Outcome {
            key(Press { key: k, text: None, mods, repeat })
        }
        assert_eq!(press(Key::Letter('H'), false, false, true), Outcome::Move(-20, 0));
        assert_eq!(press(Key::Letter('J'), false, true, false), Outcome::Move(0, 120));
        assert_eq!(press(Key::Letter('L'), true, false, false), Outcome::Move(2, 0));
        assert_eq!(press(Key::Space, false, false, false), Outcome::Click(Action::Click));
        assert_eq!(press(Key::Space, false, false, true), Outcome::Ignore, "holding must not click again");
        assert_eq!(press(Key::Letter('V'), false, false, true), Outcome::Ignore);
    }
}
