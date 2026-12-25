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

/// A step to the right and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Move(i32, i32),
    /// That much wider and taller.
    Size(i32, i32),
}

/// What is left of a window at the edge of the screens, and its smallest size.
const REST: i32 = 100;

/// How far a step may be made longer to get over a gap between two screens, such as a taskbar.
const JUMP: i32 = 300;

/// Where a window is after a step. `screen` is the one it is on.
pub fn stepped(window: Rect, change: Change, screen: Rect, screens: &[Rect]) -> Rect {
    match change {
        Change::Move(x, y) => {
            let at = |left, top| Rect::new(left, top, left + window.width(), top + window.height());
            // The title bar must stay in reach.
            let in_reach = |r: &Rect| {
                screens.iter().any(|s| {
                    (s.top..=s.bottom - REST).contains(&r.top) && r.right.min(s.right) - r.left.max(s.left) >= REST.min(r.width())
                })
            };
            // Large steps mean large scaling, and so a taller taskbar.
            let longest = (JUMP / x.abs().max(y.abs()).max(1)).max(4);
            let steps = (1..=longest).map(|n| at(window.left + n * x, window.top + n * y));
            steps.into_iter().find(in_reach).unwrap_or_else(|| {
                let left = (window.left + x).min(screen.right - REST).max(screen.left + REST - window.width());
                at(left, (window.top + y).min(screen.bottom - REST).max(screen.top))
            })
        }
        Change::Size(x, y) => {
            let (left, right) = sized((window.left, window.right), x, (screen.left, screen.right));
            let (top, bottom) = sized((window.top, window.bottom), y, (screen.top, screen.bottom));
            Rect::new(left, top, right, bottom)
        }
    }
}

/// Moves the far edge. Where the screen ends, a window goes on growing at the near one.
fn sized((near, far): (i32, i32), by: i32, (first, last): (i32, i32)) -> (i32, i32) {
    if by <= 0 {
        return (near, far.min((far + by).max(near.max(first) + REST)));
    }
    let end = (far + by).min(last).max(far);
    (near.min((near - (by - (end - far))).max(first)), end)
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
    fn windows_move_in_steps_and_stay_in_reach() {
        let (screen, left) = (Rect::new(0, 0, 2000, 1000), Rect::new(-1000, 0, 0, 1000));
        let moved = |w, x, y| stepped(w, Change::Move(x, y), screen, &[screen, left]);
        let window = Rect::new(20, 30, 520, 430);
        assert_eq!(moved(window, -40, 40), Rect::new(-20, 70, 480, 470));
        assert_eq!(moved(window, 0, -40).top, 0);
        assert_eq!(moved(window, 5000, 5000), Rect::new(1900, 900, 2400, 1300));
        let at_the_edge = Rect::new(-1390, 0, -890, 400);
        assert_eq!(stepped(at_the_edge, Change::Move(-40, 0), left, &[screen, left]).right, -900);
    }

    #[test]
    fn a_window_never_goes_where_no_screen_is() {
        // The right one is lower than the left one, and there is a taskbar above the one below.
        let (high, low, below) = (Rect::new(0, 0, 2560, 1400), Rect::new(2560, 0, 4480, 1040), Rect::new(0, 1440, 2560, 2840));
        let moved = |w, x, y, screen| stepped(w, Change::Move(x, y), screen, &[high, low, below]);
        let mut w = Rect::new(3000, 100, 3500, 500);
        for _ in 0..100 {
            w = moved(w, 0, 40, low);
        }
        assert_eq!(w.top, 940);
        assert_eq!(moved(Rect::new(3000, 0, 3500, 400), 0, -40, low).top, 0);
        // From one to the other and back.
        assert_eq!(moved(Rect::new(2100, 0, 2600, 400), 40, 0, high).left, 2140);
        let over = moved(Rect::new(100, 1300, 600, 1700), 0, 40, high);
        assert_eq!(over.top, 1460);
        assert_eq!(moved(over, 0, -40, below).top, 1300);
        // At 300% the steps and the taskbar are three times as large.
        let screens = [Rect::new(0, 0, 3840, 2016), Rect::new(0, 2160, 3840, 4176)];
        let down = stepped(Rect::new(0, 1916, 900, 2500), Change::Move(0, 120), screens[0], &screens);
        assert_eq!(down.top, 2276);
        assert_eq!(stepped(down, Change::Move(0, -120), screens[1], &screens).top, 1916);
    }

    #[test]
    fn a_window_grows_where_there_is_room() {
        let screen = Rect::new(0, 0, 2000, 1000);
        let sized = |w, x, y| stepped(w, Change::Size(x, y), screen, &[screen]);
        let window = Rect::new(100, 100, 600, 500);
        assert_eq!(sized(window, 40, 0), Rect::new(100, 100, 640, 500));
        assert_eq!(sized(window, 0, -40), Rect::new(100, 100, 600, 460));
        assert_eq!(sized(window, -5000, 0), Rect::new(100, 100, 200, 500));
        // The right half of the screen, and one that is almost there.
        assert_eq!(sized(Rect::new(1000, 0, 2000, 1000), 40, 40), Rect::new(960, 0, 2000, 1000));
        assert_eq!(sized(Rect::new(1000, 0, 1990, 500), 40, 0), Rect::new(970, 0, 2000, 500));
        // What hangs over the edge stays there.
        assert_eq!(sized(Rect::new(-50, 0, 2100, 500), 40, 0), Rect::new(-50, 0, 2100, 500));
        assert_eq!(sized(Rect::new(0, 0, 60, 500), -40, 0), Rect::new(0, 0, 60, 500));
    }

    #[test]
    fn invisible_borders_are_added() {
        let out = with_border(Rect::new(0, 0, 500, 500), Rect::new(10, 10, 110, 110), Rect::new(17, 10, 103, 103));
        assert_eq!(out, Rect::new(-7, 0, 507, 507));
    }
}
