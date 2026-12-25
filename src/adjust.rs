//! Keys that move a window and change its size in steps. Pure logic, no Windows calls.

use crate::arrange::Change;
use crate::input::{Key, Press};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Cancel,
    /// In pixels at 100% display scaling.
    Change(Change),
}

pub const HELP: &str = "Window:  H J K L  move   Shift  narrower, taller, shorter, wider   Ctrl  small steps   Esc";
/// For a window with a fixed size.
pub const HELP_FIXED: &str = "Window:  H J K L  move   Ctrl  small steps   Esc";

pub fn key(p: Press) -> Outcome {
    let step = if p.mods.ctrl { 4 } else { 40 };
    let (x, y) = match p.key {
        Key::Letter('H') | Key::Left => (-step, 0),
        Key::Letter('L') | Key::Right => (step, 0),
        Key::Letter('K') | Key::Up => (0, -step),
        Key::Letter('J') | Key::Down => (0, step),
        Key::Escape | Key::Enter | Key::Letter('Q') if !p.repeat => return Outcome::Cancel,
        _ => return Outcome::Ignore,
    };
    Outcome::Change(if p.mods.shift { Change::Size(x, y) } else { Change::Move(x, y) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    #[test]
    fn letters_and_arrows_move_and_shift_changes_the_size() {
        let press = |k, ctrl, shift, repeat| key(Press { key: k, text: None, mods: Mods { ctrl, shift }, repeat });
        assert_eq!(press(Key::Letter('H'), false, false, true), Outcome::Change(Change::Move(-40, 0)));
        assert_eq!(press(Key::Down, false, true, false), Outcome::Change(Change::Size(0, 40)));
        assert_eq!(press(Key::Letter('L'), true, true, false), Outcome::Change(Change::Size(4, 0)));
        assert_eq!(press(Key::Enter, false, false, false), Outcome::Cancel);
        assert_eq!(press(Key::Escape, false, false, true), Outcome::Ignore);
        assert_eq!(press(Key::Letter('X'), false, false, false), Outcome::Ignore);
    }
}
