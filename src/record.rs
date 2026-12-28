//! Writes down what the user does as the steps of a sequence, see `sequence.rs`. No Windows code.

use crate::config::Hotkey;
use crate::model::Action;
use crate::sequence::{self, Step};

/// Times are in milliseconds.
type Time = u32;

/// Enough for anything useful. More means that the end was forgotten.
const MOST_STEPS: usize = 100;
/// What appears after a click or a shortcut needs a moment before it takes text.
const SETTLE: u32 = 300;
const LONGEST_WAIT: u32 = 10_000;
const DOUBLE_CLICK: u32 = 500;
/// The mouse moves a little while it is clicked.
const SAME_PLACE: i32 = 4;

const ENTER: u16 = 0x0D;
const BACKSPACE: u16 = 0x08;

#[derive(Default)]
pub struct Recorder {
    steps: Vec<Step>,
    /// When the last step was.
    last: Time,
    /// When another window came to the front since then.
    changed: Option<Time>,
    clicked: Option<(Time, (i32, i32))>,
    /// The last press of the mouse button became a step.
    from_mouse: bool,
    left_out: Vec<&'static str>,
}

#[derive(Debug, PartialEq)]
pub struct Recorded {
    pub steps: String,
    pub count: usize,
    /// Such as "a password, dragging".
    pub left_out: String,
}

impl Recorder {
    pub fn is_full(&self) -> bool {
        self.steps.len() >= MOST_STEPS
    }

    pub fn window_changed(&mut self, now: Time) {
        self.changed = Some(now);
    }

    pub fn leave_out(&mut self, what: &'static str) {
        if !self.left_out.contains(&what) {
            self.left_out.push(what);
        }
    }

    pub fn typed(&mut self, c: char, now: Time) {
        self.wait_if_needed(true, now);
        match self.steps.last_mut() {
            Some(Step::Type(text)) => text.push(c),
            _ => self.steps.push(Step::Type(c.into())),
        }
        self.last = now;
    }

    pub fn pressed(&mut self, key: Hotkey, now: Time) {
        let alone = !(key.ctrl || key.alt || key.shift || key.win);
        if let (true, None, Some(Step::Type(text))) = (alone && key.vk == BACKSPACE, self.changed, self.steps.last_mut()) {
            text.pop();
            if text.is_empty() {
                self.steps.pop();
            }
            self.last = now;
            return;
        }
        if Hotkey::parse_any(&key.to_string()) != Ok(key) {
            return self.leave_out("a key that has no name here");
        }
        self.wait_if_needed(false, now);
        self.steps.push(Step::Keys(key));
        self.last = now;
    }

    /// `name` is None if the item has none, or nobody could tell which one is meant.
    pub fn clicked(&mut self, action: Action, name: Option<&str>, at: (i32, i32), now: Time) {
        let near = |(x, y): (i32, i32)| (x - at.0).abs() <= SAME_PLACE && (y - at.1).abs() <= SAME_PLACE;
        let again = self.clicked.replace((now, at)).is_some_and(|(t, place)| now.wrapping_sub(t) <= DOUBLE_CLICK && near(place));
        if again && action == Action::Click {
            // The first one may have changed what is there, so its name is the right one.
            if let (true, Some(Step::Click(kind, _))) = (self.from_mouse, self.steps.last_mut()) {
                *kind = Action::DoubleClick;
            }
            self.last = now;
            return;
        }
        self.from_mouse = false;
        if sequence::click_word(action).is_none() {
            return self.leave_out("a middle-click");
        }
        // Names can have several lines, but a step can't. The first one is enough to find it again.
        let Some(name) = name.and_then(|n| n.lines().map(str::trim).find(|l| !l.is_empty())) else {
            return self.leave_out("a click on something without a clear name");
        };
        // Clicking waits for its item, also in a new window.
        self.changed = None;
        self.steps.push(Step::Click(action, name.into()));
        self.from_mouse = true;
        self.last = now;
    }

    /// The mouse moved before the button went up.
    pub fn dragged(&mut self) {
        if std::mem::take(&mut self.from_mouse) {
            self.steps.pop();
        }
        self.clicked = None;
        self.leave_out("dragging with the mouse");
    }

    fn wait_if_needed(&mut self, typing: bool, now: Time) {
        let changed = self.changed.take();
        let slow = match self.steps.last() {
            None => return,
            Some(Step::Click(..)) => true,
            Some(Step::Keys(k)) => k.ctrl || k.alt || k.win || k.vk == ENTER,
            _ => false,
        };
        let opened = changed.map(|t| {
            let took = (t.wrapping_sub(self.last) as i32).max(0) as u32;
            ((took / 100 + 3) * 100).min(LONGEST_WAIT)
        });
        let settle = (typing && slow && now.wrapping_sub(self.last) >= SETTLE).then_some(SETTLE);
        if let Some(ms) = opened.or(settle) {
            self.steps.push(Step::Wait(ms));
        }
    }

    pub fn finish(self) -> Recorded {
        Recorded { steps: sequence::written(&self.steps), count: self.steps.len(), left_out: self.left_out.join(", ") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Hotkey {
        Hotkey::parse_any(text).unwrap()
    }

    fn write(r: &mut Recorder, text: &str, now: Time) {
        text.chars().for_each(|c| r.typed(c, now));
    }

    #[test]
    fn what_is_done_becomes_steps() {
        let mut r = Recorder::default();
        r.window_changed(500); // before the first step nothing has to be waited for
        r.pressed(key("ctrl+n"), 1000);
        r.window_changed(1420);
        write(&mut r, "Say \"hix", 3000);
        r.pressed(key("backspace"), 3100);
        write(&mut r, "\"", 3200);
        r.pressed(key("enter"), 9000);
        r.pressed(key("shift+up"), 9900);
        r.clicked(Action::Click, Some("Save as...\nCtrl+S"), (5, 5), 10_000);
        r.window_changed(10_200);
        r.clicked(Action::RightClick, Some("File"), (50, 5), 12_000);
        write(&mut r, "a", 12_400);
        let done = r.finish();
        let steps = "ctrl+n wait 700 type \"Say \"\"hi\"\"\" enter shift+up click \"Save as...\" right-click \"File\" wait 300 type \"a\"";
        assert_eq!(done, Recorded { steps: steps.into(), count: 9, left_out: "".into() });
        // It can be played.
        assert_eq!(sequence::Sequence::parse(&format!("n | A | {steps}")).unwrap().steps.len(), 9);
    }

    #[test]
    fn typing_right_after_a_key_needs_no_wait() {
        let mut r = Recorder::default();
        r.pressed(key("ctrl+a"), 1000);
        write(&mut r, "ab", 1100);
        r.pressed(key("backspace"), 1200);
        r.pressed(key("backspace"), 1300);
        r.pressed(key("backspace"), 1400);
        assert_eq!(r.finish().steps, "ctrl+a backspace");
    }

    #[test]
    fn two_quick_clicks_are_a_double_click() {
        let mut r = Recorder::default();
        r.clicked(Action::Click, Some("Notes"), (5, 5), 1000);
        r.clicked(Action::Click, None, (6, 5), 1300);
        r.clicked(Action::Click, Some("Notes"), (6, 5), 5000);
        r.clicked(Action::Click, Some("Other"), (90, 5), 5200);
        assert_eq!(r.finish().steps, "double-click \"Notes\" click \"Notes\" click \"Other\"");
    }

    #[test]
    fn what_cannot_be_played_is_left_out_and_said() {
        let mut r = Recorder::default();
        r.clicked(Action::Click, Some("Text"), (5, 5), 1000);
        r.dragged();
        r.clicked(Action::Click, Some(" \n"), (300, 5), 2000);
        r.clicked(Action::Click, None, (300, 5), 2100);
        r.dragged();
        r.clicked(Action::MiddleClick, Some("Link"), (400, 5), 4000);
        r.pressed(Hotkey { vk: 0xE9, ..key("enter") }, 5000);
        let done = r.finish();
        assert_eq!((done.steps.as_str(), done.count), ("", 0));
        assert_eq!(done.left_out, "dragging with the mouse, a click on something without a clear name, a middle-click, a key that has no name here");
    }

    #[test]
    fn it_ends_when_the_user_forgets_to() {
        let mut r = Recorder::default();
        (0..99).for_each(|i| r.pressed(key("down"), i));
        assert!(!r.is_full());
        r.pressed(key("down"), 100);
        assert!(r.is_full());
    }
}
