//! Grid mode: narrows the window down to a point, for places where nothing can get a hint.
//! Pure logic, no Windows calls.

use crate::input::{Key, Press};
use crate::model::{Action, Rect};

/// The keys sit on the keyboard as the cells do on the screen.
pub const KEYS: [char; 9] = ['Q', 'W', 'E', 'A', 'S', 'D', 'Z', 'X', 'C'];
/// Smaller parts than this, in pixels, are no use.
const SMALLEST: i32 = 3;

pub const HELP: &str =
    "Grid:  Q W E  A S D  Z X C  zoom in   Space  click   Shift  right   Ctrl  double   M  mouse   Backspace   Esc";

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Click(Action, (i32, i32)),
    /// Put the mouse there and go on in mouse mode.
    Mouse((i32, i32)),
}

pub struct Grid {
    /// The whole area, then each part that was chosen.
    areas: Vec<Rect>,
}

impl Grid {
    pub fn new(area: Rect) -> Self {
        Self { areas: vec![area] }
    }

    pub fn area(&self) -> Rect {
        self.areas[self.areas.len() - 1]
    }

    pub fn is_whole(&self) -> bool {
        self.areas.len() == 1
    }

    /// The nine parts, in the order of `KEYS`.
    pub fn cells(&self) -> [Rect; 9] {
        let a = self.area();
        let x = |i: i32| a.left + a.width() * i / 3;
        let y = |i: i32| a.top + a.height() * i / 3;
        std::array::from_fn(|i| {
            let (row, column) = (i as i32 / 3, i as i32 % 3);
            Rect::new(x(column), y(row), x(column + 1), y(row + 1))
        })
    }

    pub fn key(&mut self, p: Press) -> Outcome {
        if p.repeat && p.key != Key::Backspace {
            return Outcome::Ignore;
        }
        // Arrows go to the part in the middle of that side.
        let key = match p.key {
            Key::Up => Key::Letter('W'),
            Key::Left => Key::Letter('A'),
            Key::Right => Key::Letter('D'),
            Key::Down => Key::Letter('X'),
            key => key,
        };
        match key {
            Key::Escape => Outcome::Cancel,
            key if clicks(key) => Outcome::Click(Action::Click.with(p.mods), self.area().center()),
            Key::Letter('M') => Outcome::Mouse(self.area().center()),
            Key::Backspace if !self.is_whole() => {
                self.areas.pop();
                Outcome::Redraw
            }
            Key::Letter(c) => {
                let cell = KEYS.iter().position(|&k| k == c).map(|i| self.cells()[i]);
                match cell.filter(|r| r.width() >= SMALLEST && r.height() >= SMALLEST) {
                    Some(cell) => {
                        self.areas.push(cell);
                        Outcome::Redraw
                    }
                    None => Outcome::Ignore,
                }
            }
            _ => Outcome::Ignore,
        }
    }
}

/// These keys click, also with Ctrl or Shift. In the grid they come before a hotkey on the same keys.
pub fn clicks(key: Key) -> bool {
    matches!(key, Key::Space | Key::Enter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    fn press(key: Key) -> Press {
        Press { key, text: None, mods: Mods::default(), repeat: false }
    }

    #[test]
    fn keys_zoom_in_and_space_clicks_the_middle() {
        let mut g = Grid::new(Rect::new(100, 0, 1000, 900));
        assert_eq!(g.key(press(Key::Letter('E'))), Outcome::Redraw);
        assert_eq!(g.area(), Rect::new(700, 0, 1000, 300));
        g.key(press(Key::Letter('Z')));
        assert_eq!(g.area(), Rect::new(700, 200, 800, 300));
        assert_eq!(g.key(press(Key::Space)), Outcome::Click(Action::Click, (750, 250)));
        let right = Press { mods: Mods { shift: true, ctrl: false }, ..press(Key::Space) };
        assert_eq!(g.key(right), Outcome::Click(Action::RightClick, (750, 250)));
        let double = Press { mods: Mods { shift: false, ctrl: true }, ..press(Key::Space) };
        assert_eq!(g.key(double), Outcome::Click(Action::DoubleClick, (750, 250)));
        assert_eq!(g.key(press(Key::Letter('M'))), Outcome::Mouse((750, 250)));
        g.key(press(Key::Backspace));
        g.key(press(Key::Backspace));
        assert!(g.is_whole());
        assert_eq!(g.key(press(Key::Backspace)), Outcome::Ignore);
    }

    #[test]
    fn the_cells_cover_everything_and_every_pixel_is_in_reach() {
        let mut g = Grid::new(Rect::new(0, 0, 1921, 1079));
        let area: i32 = g.cells().iter().map(|c| c.width() * c.height()).sum();
        assert_eq!(area, 1921 * 1079);
        let steps = (0..20).take_while(|_| g.key(press(Key::Letter('S'))) == Outcome::Redraw).count();
        assert_eq!(steps, 5);
        assert!(g.area().width() < 10 && g.area().height() < 6);
    }
}
