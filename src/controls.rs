//! The control panel: volume, brightness and switches, each with its letter. No Windows code.

use crate::input::{Key, Press};

pub const HELP: &str = "H L  less, more    M  mute    1-9 and 0: percent    Esc";

/// Held H and L should get there soon, but still stop where they should.
const STEP: u8 = 5;
/// For apps. H, J, K, L and M do something else, and E, R are for screens that are found later.
const FREE: &str = "ASFGCQUXYZ";
/// Below that some screens are black.
const DARKEST: u8 = 1;

/// What a line is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Volume,
    Microphone,
    /// The volume of an app, by its number in the list that was read.
    App(usize),
    Play,
    /// The screen of a laptop.
    Brightness,
    /// Another screen, by its number.
    Screen(usize),
    Dark,
    Wifi,
    Bluetooth,
    Output,
    NightLight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    /// In percent.
    Level { at: u8, muted: bool },
    Switch(bool),
    /// Only does something.
    Button,
    /// Only Windows can change it, on this page of its settings.
    Page(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub what: What,
    pub name: String,
    pub value: Value,
}

impl Control {
    pub fn new(what: What, name: impl Into<String>, value: Value) -> Self {
        Self { what, name: name.into(), value }
    }
}

#[derive(Debug)]
pub struct Panel {
    /// In the order they are shown.
    pub controls: Vec<Control>,
    pub selected: What,
    /// Such as the battery.
    pub about: String,
    /// Keys that were pressed before the first lines were there.
    early: Vec<Press>,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    Set(What, Value),
    Page(&'static str),
}

/// Where a line belongs, as some are found later than others.
fn order(what: What) -> (u8, usize) {
    match what {
        What::Volume => (0, 0),
        What::Microphone => (1, 0),
        What::App(n) => (2, n),
        What::Play => (3, 0),
        What::Brightness => (4, 0),
        What::Screen(n) => (5, n),
        What::Dark => (6, 0),
        What::Wifi => (7, 0),
        What::Bluetooth => (8, 0),
        What::Output => (9, 0),
        What::NightLight => (10, 0),
    }
}

/// Always the same, whatever else is in the list.
pub fn letter(what: What) -> Option<char> {
    Some(match what {
        What::Volume => 'V',
        What::Microphone => 'I',
        What::App(n) => return FREE.chars().nth(n),
        What::Play => 'P',
        What::Brightness => 'B',
        What::Screen(n) => return "ER".chars().nth(n),
        What::Dark => 'D',
        What::Wifi => 'W',
        What::Bluetooth => 'T',
        What::Output => 'O',
        What::NightLight => 'N',
    })
}

impl Panel {
    pub fn new(about: String) -> Self {
        Self { controls: vec![], selected: What::Volume, about, early: vec![] }
    }

    pub fn add(&mut self, found: Vec<Control>) {
        self.controls.extend(found);
        self.controls.sort_by_key(|c| order(c.what));
    }

    /// The sound comes in one go, with or without a volume. Brightness can be faster.
    fn is_ready(&self) -> bool {
        self.controls.iter().any(|c| c.what == What::Play)
    }

    /// To be pressed again, once there is something they can be for.
    pub fn take_early(&mut self) -> Vec<Press> {
        if self.is_ready() { std::mem::take(&mut self.early) } else { vec![] }
    }

    pub fn key(&mut self, press: Press) -> Outcome {
        if !self.is_ready() && !matches!(press.key, Key::Escape | Key::Backspace) {
            self.early.push(press);
            return Outcome::Ignore;
        }
        match press.key {
            Key::Letter('H') | Key::Left => return self.change(press, false),
            Key::Letter('L') | Key::Right => return self.change(press, true),
            Key::Down | Key::Letter('J') => return self.walk(1),
            Key::Up | Key::Letter('K') => return self.walk(self.controls.len().saturating_sub(1)),
            _ if press.repeat => return Outcome::Ignore,
            Key::Escape | Key::Backspace => return Outcome::Cancel,
            Key::Enter | Key::Space => return self.act(),
            _ => {}
        }
        match (press.key, self.value()) {
            (Key::Letter('M'), Some(Value::Level { at, muted })) if self.can_mute() => self.set(Value::Level { at, muted: !muted }),
            (Key::Digit(n), Some(Value::Level { .. })) => self.set_level(n * 10),
            (Key::Other, Some(Value::Level { .. })) if press.text == Some('0') => self.set_level(100),
            (Key::Letter(c), _) => match self.controls.iter().find(|l| letter(l.what) == Some(c)) {
                Some(line) => {
                    // Without a keyboard or a network there is no way back, so those need the letter twice.
                    let at_once = matches!(line.value, Value::Button | Value::Page(_));
                    let again = std::mem::replace(&mut self.selected, line.what) == line.what;
                    if at_once || again && matches!(line.value, Value::Switch(_)) { self.act() } else { Outcome::Redraw }
                }
                None => Outcome::Ignore,
            },
            _ => Outcome::Ignore,
        }
    }

    fn value(&self) -> Option<Value> {
        self.controls.iter().find(|c| c.what == self.selected).map(|c| c.value)
    }

    fn can_mute(&self) -> bool {
        matches!(self.selected, What::Volume | What::Microphone | What::App(_))
    }

    fn set(&mut self, value: Value) -> Outcome {
        if let Some(c) = self.controls.iter_mut().find(|c| c.what == self.selected) {
            c.value = value;
        }
        Outcome::Set(self.selected, value)
    }

    fn set_level(&mut self, at: u8) -> Outcome {
        let least = if self.can_mute() { 0 } else { DARKEST };
        self.set(Value::Level { at: at.clamp(least, 100), muted: false })
    }

    /// Down or up, or off and on.
    fn change(&mut self, press: Press, up: bool) -> Outcome {
        match self.value() {
            Some(Value::Level { at, .. }) => {
                let step = if press.mods.shift { 1 } else { STEP };
                self.set_level(if up { at + step } else { at.saturating_sub(step) })
            }
            Some(Value::Switch(on)) if on != up => self.set(Value::Switch(up)),
            _ => Outcome::Ignore,
        }
    }

    fn walk(&mut self, by: usize) -> Outcome {
        let count = self.controls.len();
        if count == 0 {
            return Outcome::Ignore;
        }
        let at = self.controls.iter().position(|c| c.what == self.selected);
        self.selected = self.controls[at.map_or(0, |i| (i + by) % count)].what;
        Outcome::Redraw
    }

    fn act(&mut self) -> Outcome {
        match self.value() {
            Some(Value::Level { at, muted }) if self.can_mute() => self.set(Value::Level { at, muted: !muted }),
            Some(Value::Switch(on)) => self.set(Value::Switch(!on)),
            Some(Value::Button) => self.set(Value::Button),
            Some(Value::Page(page)) => Outcome::Page(page),
            _ => Outcome::Ignore,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    const HALF: Value = Value::Level { at: 50, muted: false };

    fn panel() -> Panel {
        let mut p = Panel::new(String::new());
        p.add(vec![
            Control::new(What::Volume, "Volume", HALF),
            Control::new(What::Dark, "Dark mode", Value::Switch(false)),
            Control::new(What::Play, "Play", Value::Button),
            Control::new(What::Output, "Output", Value::Page("page")),
        ]);
        p.add(vec![Control::new(What::App(0), "Player", HALF)]);
        p.add(vec![Control::new(What::Brightness, "Brightness", HALF), Control::new(What::Wifi, "Wi-Fi", Value::Switch(true))]);
        p
    }

    fn press(key: Key) -> Press {
        Press { key, text: None, mods: Mods::default(), repeat: false }
    }
    fn letter_key(p: &mut Panel, c: char) -> Outcome {
        p.key(press(Key::Letter(c)))
    }
    fn level(at: u8) -> Value {
        Value::Level { at, muted: false }
    }

    #[test]
    fn lines_that_are_found_later_get_to_their_place() {
        let order: Vec<_> = panel().controls.iter().map(|c| c.what).collect();
        assert_eq!(order, [What::Volume, What::App(0), What::Play, What::Brightness, What::Dark, What::Wifi, What::Output]);
    }

    #[test]
    fn a_letter_chooses_and_h_and_l_change() {
        let mut p = panel();
        assert_eq!(letter_key(&mut p, 'L'), Outcome::Set(What::Volume, level(55)));
        assert_eq!(letter_key(&mut p, 'A'), Outcome::Redraw);
        assert_eq!(letter_key(&mut p, 'H'), Outcome::Set(What::App(0), level(45)));
        let small = Press { mods: Mods { shift: true, ctrl: false }, repeat: true, ..press(Key::Letter('H')) };
        assert_eq!(p.key(small), Outcome::Set(What::App(0), level(44)));
        assert_eq!(p.key(press(Key::Digit(3))), Outcome::Set(What::App(0), level(30)));
        assert_eq!(p.key(Press { text: Some('0'), ..press(Key::Other) }), Outcome::Set(What::App(0), level(100)));
        assert_eq!(letter_key(&mut p, 'L'), Outcome::Set(What::App(0), level(100)), "not more than all");
    }

    #[test]
    fn mute_comes_and_goes_and_ends_with_a_change() {
        let mut p = panel();
        assert_eq!(letter_key(&mut p, 'M'), Outcome::Set(What::Volume, Value::Level { at: 50, muted: true }));
        assert_eq!(letter_key(&mut p, 'L'), Outcome::Set(What::Volume, level(55)));
        letter_key(&mut p, 'B');
        assert_eq!(letter_key(&mut p, 'M'), Outcome::Ignore, "a screen can't be muted");
        assert_eq!(p.key(press(Key::Enter)), Outcome::Ignore);
        (0..20).for_each(|_| _ = letter_key(&mut p, 'H'));
        assert_eq!(letter_key(&mut p, 'H'), Outcome::Set(What::Brightness, level(DARKEST)), "it must stay visible");
    }

    #[test]
    fn switches_need_the_letter_twice() {
        let mut p = panel();
        assert_eq!(letter_key(&mut p, 'W'), Outcome::Redraw);
        assert_eq!(letter_key(&mut p, 'L'), Outcome::Ignore, "it is on already");
        assert_eq!(letter_key(&mut p, 'W'), Outcome::Set(What::Wifi, Value::Switch(false)));
        assert_eq!(letter_key(&mut p, 'L'), Outcome::Set(What::Wifi, Value::Switch(true)));
        assert_eq!(letter_key(&mut p, 'O'), Outcome::Page("page"));
        assert_eq!(p.key(Press { repeat: true, ..press(Key::Letter('O')) }), Outcome::Ignore);
    }

    #[test]
    fn walking_goes_around() {
        let mut p = panel();
        p.key(press(Key::Up));
        assert_eq!(p.selected, What::Output);
        letter_key(&mut p, 'J');
        letter_key(&mut p, 'J');
        assert_eq!(p.selected, What::App(0));
        assert_eq!(p.key(press(Key::Escape)), Outcome::Cancel);
    }

    #[test]
    fn keys_wait_for_the_sound() {
        let mut p = Panel::new(String::new());
        assert_eq!(letter_key(&mut p, 'L'), Outcome::Ignore);
        p.add(vec![Control::new(What::Brightness, "Brightness", HALF)]);
        assert!(p.take_early().is_empty());
        p.add(vec![Control::new(What::Volume, "Volume", HALF), Control::new(What::Play, "Play", Value::Button)]);
        let early = p.take_early();
        assert_eq!(early.len(), 1);
        assert_eq!(p.key(early[0]), Outcome::Set(What::Volume, level(55)));
        assert!(p.take_early().is_empty());
        assert_eq!(Panel::new(String::new()).key(press(Key::Escape)), Outcome::Cancel);
    }

    #[test]
    fn letters_are_used_once() {
        let all = [What::Volume, What::Microphone, What::Play, What::Brightness, What::Screen(0), What::Screen(1), What::Dark, What::Wifi,
            What::Bluetooth, What::Output, What::NightLight].into_iter().chain((0..FREE.len()).map(What::App));
        let mut letters: Vec<_> = all.filter_map(letter).chain("HJKLM".chars()).collect();
        let count = letters.len();
        letters.sort_unstable();
        letters.dedup();
        assert_eq!(letters.len(), count);
    }
}
