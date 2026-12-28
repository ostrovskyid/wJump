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

/// When copying a part of the screen, before and after its first part was chosen.
pub const HELP_AREA: &str =
    "Copy text:  Q W E  A S D  Z X C  zoom in   Enter  copy this part   Space  start here, then choose where it ends   Esc";
pub const HELP_AREA_END: &str =
    "Copy text up to:  Q W E  A S D  Z X C  zoom in   Space  copy   Backspace   Esc";
/// To say where a hint is missing.
pub const HELP_MISSING: &str =
    "Where is a hint missing?  Q W E  A S D  Z X C  zoom in   Space  here, in the middle   Backspace   Esc";
/// To have hints only there.
pub const HELP_PART: &str = "Hints only in one part:  Q W E  A S D  Z X C  or an arrow for half of the window   Esc";
pub const HELP_DROP: &str =
    "Drop:  Space  in the middle   Q W E  A S D  Z X C  zoom in first   Backspace   Esc";

/// The part of an area that a key stands for: a ninth, or half of it.
pub fn part(area: Rect, key: Key) -> Option<Rect> {
    let (x, y) = area.center();
    Some(match key {
        Key::Left => Rect { right: x, ..area },
        Key::Right => Rect { left: x, ..area },
        Key::Up => Rect { bottom: y, ..area },
        Key::Down => Rect { top: y, ..area },
        Key::Letter(c) => Grid::new(area).cells()[KEYS.iter().position(|&k| k == c)?],
        _ => return None,
    })
}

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

/// Chooses a part of the screen: one part of the grid, or all from one part to another.
pub struct Area {
    pub grid: Grid,
    /// The part where it starts.
    pub start: Option<Rect>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Chosen {
    Ignore,
    Redraw,
    Cancel,
    Done(Rect),
}

impl Area {
    pub fn new(screen: Rect) -> Self {
        Self { grid: Grid::new(screen), start: None }
    }

    /// What would be taken now.
    pub fn area(&self) -> Rect {
        match self.start {
            // Nothing was chosen since.
            Some(start) if self.grid.is_whole() => start,
            Some(start) => start.union(&self.grid.area()),
            None => self.grid.area(),
        }
    }

    pub fn key(&mut self, p: Press) -> Chosen {
        match p.key {
            Key::Backspace if self.grid.is_whole() && !p.repeat => match self.start.take() {
                Some(_) => Chosen::Redraw,
                None => Chosen::Ignore,
            },
            key if clicks(key) && p.repeat => Chosen::Ignore,
            Key::Space if self.start.is_none() => {
                self.start = Some(self.grid.area());
                self.grid = Grid::new(self.grid.areas[0]);
                Chosen::Redraw
            }
            key if clicks(key) => Chosen::Done(self.area()),
            _ => match self.grid.key(p) {
                Outcome::Redraw => Chosen::Redraw,
                Outcome::Cancel => Chosen::Cancel,
                _ => Chosen::Ignore,
            },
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
    fn an_area_goes_from_one_part_to_another() {
        let screen = Rect::new(0, 0, 900, 900);
        let mut a = Area::new(screen);
        a.key(press(Key::Letter('Q')));
        assert_eq!(a.key(press(Key::Enter)), Chosen::Done(Rect::new(0, 0, 300, 300)), "one part at once");
        assert_eq!(a.key(press(Key::Space)), Chosen::Redraw);
        assert_eq!(a.area(), Rect::new(0, 0, 300, 300), "Space twice takes that part, too");
        a.key(press(Key::Letter('S')));
        assert_eq!(a.key(press(Key::Space)), Chosen::Done(Rect::new(0, 0, 600, 600)));
        a.key(press(Key::Backspace));
        a.key(press(Key::Backspace));
        assert_eq!((a.start, a.area()), (None, screen));
        assert_eq!(a.key(press(Key::Backspace)), Chosen::Ignore);
        // The other way round.
        for c in "XQ".chars() {
            a.key(press(Key::Letter(c)));
        }
        a.key(press(Key::Space));
        a.key(press(Key::Letter('A')));
        assert_eq!(a.area(), Rect::new(0, 300, 400, 700));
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
