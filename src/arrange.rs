//! Where windows are and go. Pure logic, no Windows calls.

use crate::commands::Command;
use crate::model::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Down,
    Up,
    Right,
}

/// The closest of `others` on that side of `from`.
pub fn neighbour(from: Rect, others: &[Rect], side: Side) -> Option<usize> {
    let (x, y) = from.center();
    let distance = |r: &Rect| {
        let (dx, dy) = (r.center().0 - x, r.center().1 - y);
        let (ahead, aside) = match side {
            Side::Left => (-dx, dy),
            Side::Right => (dx, dy),
            Side::Up => (-dy, dx),
            Side::Down => (dy, dx),
        };
        // Within 45 degrees, so a window diagonally above is not "left" and "up" at random.
        (ahead > 0 && ahead >= aside.abs()).then_some(ahead + 2 * aside.abs())
    };
    let ranked = others.iter().enumerate().filter_map(|(i, r)| distance(r).map(|d| (d, i)));
    ranked.min().map(|(_, i)| i)
}

/// The part of the screen a command puts a window in. None for commands that do something else.
pub fn part(command: Command, screen: Rect) -> Option<Rect> {
    // Column and row, each as a number and out of how many.
    let ((column, columns), (row, rows)) = match command {
        Command::SnapLeft => ((0, 2), (0, 1)),
        Command::SnapRight => ((1, 2), (0, 1)),
        Command::TopLeft => ((0, 2), (0, 2)),
        Command::TopRight => ((1, 2), (0, 2)),
        Command::BottomLeft => ((0, 2), (1, 2)),
        Command::BottomRight => ((1, 2), (1, 2)),
        Command::LeftThird => ((0, 3), (0, 1)),
        Command::MiddleThird => ((1, 3), (0, 1)),
        Command::RightThird => ((2, 3), (0, 1)),
        _ => return None,
    };
    let x = |i: i32| screen.left + screen.width() * i / columns;
    let y = |i: i32| screen.top + screen.height() * i / rows;
    Some(Rect::new(x(column), y(row), x(column + 1), y(row + 1)))
}

/// In the middle of the screen, no larger than it.
pub fn centered(window: Rect, screen: Rect) -> Rect {
    let (w, h) = (window.width().min(screen.width()), window.height().min(screen.height()));
    let left = screen.left + (screen.width() - w) / 2;
    let top = screen.top + (screen.height() - h) / 2;
    Rect::new(left, top, left + w, top + h)
}

/// The same share of another screen, so a half stays a half.
pub fn transferred(window: Rect, from: Rect, to: Rect) -> Rect {
    let x = |v: i32| to.left + (v - from.left) * to.width() / from.width().max(1);
    let y = |v: i32| to.top + (v - from.top) * to.height() / from.height().max(1);
    let moved = Rect::new(x(window.left), y(window.top), x(window.right), y(window.bottom));
    // A window that hung over the edge would end up on two screens.
    moved.intersect(&to).unwrap_or_else(|| centered(window, to))
}

/// The screen after this one, from left to right and round again. None if there is only one.
pub fn next_screen(current: Rect, screens: &[Rect]) -> Option<Rect> {
    let mut screens = screens.to_vec();
    screens.sort_by_key(|s| (s.left, s.top));
    let at = screens.iter().position(|&s| s == current)?;
    (screens.len() > 1).then(|| screens[(at + 1) % screens.len()])
}

/// Windows have an invisible border. Returns the full size that makes the visible part fill `wanted`.
pub fn with_border(wanted: Rect, full: Rect, visible: Rect) -> Rect {
    Rect::new(
        wanted.left - (visible.left - full.left),
        wanted.top - (visible.top - full.top),
        wanted.right + (full.right - visible.right),
        wanted.bottom + (full.bottom - visible.bottom),
    )
}

/// Puts something of this size next to `near` without covering it: above it, or else below, or at its left.
pub fn beside(size: (i32, i32), near: Rect, screen: Rect, gap: i32) -> Rect {
    let (w, h) = size;
    let above = near.top - gap - h;
    let below = near.bottom + gap;
    let (left, top) = if above >= screen.top {
        (near.right - w, above)
    } else if below + h <= screen.bottom {
        (near.right - w, below)
    } else {
        (near.left - gap - w, screen.bottom - h)
    };
    let left = left.min(screen.right - w).max(screen.left);
    let top = top.max(screen.top);
    Rect::new(left, top, left + w, top + h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_does_not_cover_what_it_is_for() {
        let screen = Rect::new(0, 0, 1000, 800);
        let low = Rect::new(600, 600, 980, 780);
        assert_eq!(beside((300, 200), low, screen, 10), Rect::new(680, 390, 980, 590));
        let high = Rect::new(600, 20, 980, 200);
        assert_eq!(beside((300, 200), high, screen, 10), Rect::new(680, 210, 980, 410));
        let tall = Rect::new(600, 20, 980, 780);
        assert_eq!(beside((300, 200), tall, screen, 10), Rect::new(290, 600, 590, 800));
    }

    #[test]
    fn the_closest_window_on_that_side_wins() {
        let at = |x: i32, y: i32| Rect::new(x, y, x + 100, y + 100);
        let others = [at(-500, 0), at(-200, 10), at(0, 300), at(200, 0), at(0, 0)];
        assert_eq!(neighbour(at(0, 0), &others, Side::Left), Some(1));
        assert_eq!(neighbour(at(0, 0), &others, Side::Right), Some(3));
        assert_eq!(neighbour(at(0, 0), &others, Side::Down), Some(2));
        assert_eq!(neighbour(at(0, 0), &others, Side::Up), None);
    }

    #[test]
    fn halves_fill_the_screen() {
        let screen = Rect::new(0, 0, 1921, 1000);
        let part = |c| part(c, screen).unwrap();
        assert_eq!(part(Command::SnapLeft).right, part(Command::SnapRight).left);
        assert_eq!(part(Command::SnapRight).right, 1921);
        assert_eq!(part(Command::RightThird).right, 1921);
        assert_eq!(part(Command::MiddleThird), Rect::new(640, 0, 1280, 1000));
        assert_eq!(part(Command::BottomRight), Rect::new(960, 500, 1921, 1000));
        assert_eq!(super::part(Command::Close, screen), None);
    }

    #[test]
    fn a_centered_window_keeps_its_size_if_it_fits() {
        let screen = Rect::new(1000, 0, 2000, 800);
        assert_eq!(centered(Rect::new(0, 0, 500, 400), screen), Rect::new(1250, 200, 1750, 600));
        assert_eq!(centered(Rect::new(0, 0, 5000, 400), screen), Rect::new(1000, 200, 2000, 600));
    }

    #[test]
    fn windows_go_round_the_screens() {
        let (a, b) = (Rect::new(0, 0, 2000, 1000), Rect::new(-1000, 0, 0, 500));
        assert_eq!(next_screen(a, &[a, b]), Some(b));
        assert_eq!(next_screen(b, &[a, b]), Some(a));
        assert_eq!(next_screen(a, &[a]), None);
        assert_eq!(transferred(Rect::new(1000, 0, 2000, 1000), a, b), Rect::new(-500, 0, 0, 500));
        assert_eq!(transferred(Rect::new(-100, 0, 1000, 1000), a, b), Rect::new(-1000, 0, -500, 500));
    }

    #[test]
    fn invisible_borders_are_added() {
        let out = with_border(Rect::new(0, 0, 500, 500), Rect::new(10, 10, 110, 110), Rect::new(17, 10, 103, 103));
        assert_eq!(out, Rect::new(-7, 0, 507, 507));
    }
}
