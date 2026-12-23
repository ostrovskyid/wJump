//! The CapsLock layer: what keys do while CapsLock is held. No Windows code.
//! Keys go by their place on the keyboard, named as on a US one, so every layout works the same.

use crate::config::Hotkey;

pub const CAPSLOCK: u16 = 0x3A;
pub const RIGHT_SHIFT: u16 = 0x36;
const VK_BACKSPACE: u16 = 0x08;
const VK_ESCAPE: u16 = 0x1B;
/// Let go of within this time, CapsLock is Esc.
const TAP_MS: u32 = 200;
/// Held keys repeat all the time. After such a silence, letting go was missed: that happens when an
/// administrator window or the lock screen got it.
const LOST_MS: u32 = 10_000;

/// First scan code of a row and its keys, in order.
const ROWS: &[(u16, &str)] = &[(0x02, "1234567890-="), (0x10, "qwertyuiop[]"), (0x1E, "asdfghjkl;'`"), (0x2B, "\\zxcvbnm,./")];
const NAMED: &[(&str, u16)] =
    &[("space", 0x39), ("backspace", 0x0E), ("tab", 0x0F), ("enter", 0x1C), ("rshift", RIGHT_SHIFT)];

const DEFAULT: &str = "h=left j=down k=up l=right a=left s=down w=up d=right space=enter \
    backspace=ctrl+backspace q=ctrl+w e=alt+f4 c=shift+f10 rshift=menu g=google t=layout \
    1=f1 2=f2 3=f3 4=f4 5=f5 6=f6 7=f7 8=f8 9=f9 0=f10 -=f11 ==f12";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Keys(Hotkey),
    /// Looks up the selected text.
    Google,
    /// Fixes the selected text if it was typed in the wrong keyboard layout.
    Layout,
}

impl Action {
    /// A key without Ctrl and the like. It goes down and up together with the real one, and what
    /// is held with it counts, so Shift + Left selects.
    fn single(self) -> Option<u16> {
        match self {
            Action::Keys(k) if !(k.ctrl || k.alt || k.shift || k.win) => Some(k.vk),
            _ => None,
        }
    }

    /// Holding the key for too long must not close all tabs, but may delete more words.
    fn repeats(self) -> bool {
        matches!(self, Action::Keys(k) if k.vk == VK_BACKSPACE)
    }
}

/// Which key does what. Written as "h=left q=ctrl+w".
#[derive(Clone, Debug, PartialEq)]
pub struct Map(Vec<(u16, Action)>);

impl Default for Map {
    fn default() -> Self {
        Self::parse(DEFAULT).expect("the default is valid")
    }
}

impl Map {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut map: Vec<(u16, Action)> = vec![];
        for part in text.to_lowercase().split_whitespace() {
            // From the second character on, because "=" is a key too.
            let second = part.chars().next().map_or(0, char::len_utf8);
            let at = part[second..].find('=').ok_or(format!("\"{part}\" should look like h=left"))? + second;
            let (name, action) = (&part[..at], &part[at + 1..]);
            let key = key_named(name).ok_or(format!("\"{part}\": \"{name}\" can't be used with CapsLock"))?;
            if map.iter().any(|m| m.0 == key) {
                return Err(format!("\"{name}\" is used twice"));
            }
            let action = match action {
                "google" => Action::Google,
                "layout" => Action::Layout,
                keys => Action::Keys(Hotkey::parse_any(keys)?),
            };
            map.push((key, action));
        }
        Ok(Self(map))
    }

    fn get(&self, key: u16) -> Option<Action> {
        self.0.iter().find(|m| m.0 == key).map(|m| m.1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (String, Action)> + '_ {
        self.0.iter().map(|&(key, action)| (name_of(key), action))
    }
}

impl std::fmt::Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Action::Keys(k) => k.fmt(f),
            Action::Google => f.write_str("google"),
            Action::Layout => f.write_str("layout"),
        }
    }
}

impl std::fmt::Display for Map {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let all: Vec<_> = self.iter().map(|(key, action)| format!("{key}={action}")).collect();
        f.write_str(&all.join(" "))
    }
}

fn key_named(name: &str) -> Option<u16> {
    let in_rows = || ROWS.iter().find_map(|(first, keys)| (name.len() == 1).then(|| keys.find(name))?.map(|i| first + i as u16));
    NAMED.iter().find(|n| n.0 == name).map(|n| n.1).or_else(in_rows)
}

fn name_of(key: u16) -> String {
    let in_rows = || ROWS.iter().find_map(|(first, keys)| keys.chars().nth(key.checked_sub(*first)? as usize));
    match NAMED.iter().find(|n| n.1 == key) {
        Some(n) => n.0.into(),
        None => in_rows().map_or(String::new(), String::from),
    }
}

/// Something happened to a key.
#[derive(Clone, Copy)]
pub struct Event {
    /// Scan code.
    pub key: u16,
    pub up: bool,
    /// The app knows it as down already.
    pub was_down: bool,
    /// Ctrl, Alt, Shift or Win is held.
    pub modifiers: bool,
    pub insert: bool,
    /// Milliseconds, starting over now and then.
    pub time: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Down(u16),
    Up(u16),
    /// All of it, down and up, without anything else that is held.
    Press(Hotkey),
    ToggleCapsLock,
    Google,
    Layout,
}

#[derive(Debug, Default, PartialEq)]
pub struct Answer {
    /// The app must not see the key.
    pub take: bool,
    pub steps: Vec<Step>,
}

struct Caps {
    since: u32,
    /// Nothing else was pressed so far, so this can still become Esc.
    tap: bool,
}

pub struct Layer {
    map: Map,
    caps: Option<Caps>,
    /// Keys pressed in the layer. They keep their meaning until they go up, also without CapsLock.
    held: Vec<(u16, Action)>,
    last: u32,
}

impl Layer {
    pub fn new(map: Map) -> Self {
        Self { map, caps: None, held: vec![], last: 0 }
    }

    fn is_lost(&self, time: u32) -> bool {
        time.wrapping_sub(self.last) > LOST_MS
    }

    /// True if `key` is going to take this.
    pub fn claims(&self, e: &Event) -> bool {
        let fresh = !e.up && !e.was_down && self.caps.is_some() && self.map.get(e.key).is_some();
        e.key == CAPSLOCK || (!self.is_lost(e.time) && (fresh || self.held.iter().any(|h| h.0 == e.key)))
    }

    /// Forgets what is held. The steps let go of it.
    pub fn reset(&mut self) -> Vec<Step> {
        self.caps = None;
        self.held.drain(..).filter_map(|(_, a)| a.single()).map(Step::Up).collect()
    }

    pub fn key(&mut self, e: Event) -> Answer {
        let mut steps = if self.is_lost(e.time) { self.reset() } else { vec![] };
        self.last = e.time;
        let take = self.decide(e, &mut steps);
        Answer { take, steps }
    }

    fn decide(&mut self, e: Event, steps: &mut Vec<Step>) -> bool {
        if e.key == CAPSLOCK {
            return match (&self.caps, e.up) {
                // It went down before the layer was there.
                (None, true) => false,
                (None, false) => {
                    if e.insert {
                        steps.push(Step::ToggleCapsLock);
                    }
                    self.caps = Some(Caps { since: e.time, tap: !e.modifiers && !e.insert });
                    true
                }
                (Some(_), false) => true,
                (Some(c), true) => {
                    if c.tap && e.time.wrapping_sub(c.since) < TAP_MS {
                        steps.extend([Step::Down(VK_ESCAPE), Step::Up(VK_ESCAPE)]);
                    }
                    self.caps = None;
                    true
                }
            };
        }
        if let Some(i) = self.held.iter().position(|h| h.0 == e.key) {
            let action = self.held[i].1;
            if e.up {
                self.held.remove(i);
                steps.extend(action.single().map(Step::Up));
            } else if action.single().is_some() || action.repeats() {
                steps.push(start(action));
            }
            return true;
        }
        let Some(caps) = &mut self.caps else { return false };
        if e.up || e.was_down {
            return false; // still being typed when CapsLock went down
        }
        caps.tap = false;
        let Some(action) = self.map.get(e.key) else { return false };
        self.held.push((e.key, action));
        steps.push(start(action));
        true
    }
}

fn start(action: Action) -> Step {
    match (action, action.single()) {
        (_, Some(vk)) => Step::Down(vk),
        (Action::Keys(k), None) => Step::Press(k),
        (Action::Google, None) => Step::Google,
        (Action::Layout, None) => Step::Layout,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: u16 = 0x25;

    /// Feeds keys like "caps h -h -caps", 10 ms apart, where "-" is going up.
    fn feed(layer: &mut Layer, from: u32, keys: &str) -> (Vec<Step>, Vec<bool>) {
        let (mut steps, mut taken) = (vec![], vec![]);
        for (i, k) in keys.split(' ').enumerate() {
            let (up, name) = k.strip_prefix('-').filter(|n| !n.is_empty()).map_or((false, k), |n| (true, n));
            let key = if name == "caps" { CAPSLOCK } else { key_named(name).unwrap() };
            let e = Event { key, up, was_down: false, modifiers: false, insert: false, time: from + i as u32 * 10 };
            let claimed = layer.claims(&e);
            let a = layer.key(e);
            assert_eq!(claimed, a.take || (key == CAPSLOCK), "{k}");
            steps.extend(a.steps);
            taken.push(a.take);
        }
        (steps, taken)
    }

    fn layer() -> Layer {
        Layer::new(Map::default())
    }

    #[test]
    fn a_tap_is_escape_but_not_after_another_key_or_a_long_time() {
        let esc = vec![Step::Down(VK_ESCAPE), Step::Up(VK_ESCAPE)];
        assert_eq!(feed(&mut layer(), 0, "caps caps -caps").0, esc);
        assert_eq!(feed(&mut layer(), 0, "caps x -x -caps"), (vec![], vec![true, false, false, true]));
        let mut l = layer();
        feed(&mut l, 0, "caps");
        assert_eq!(feed(&mut l, 500, "-caps").0, vec![]);
        let shifted = Event { key: CAPSLOCK, up: false, was_down: false, modifiers: true, insert: false, time: 600 };
        l.key(shifted);
        assert_eq!(feed(&mut l, 610, "-caps").0, vec![]);
    }

    #[test]
    fn a_key_goes_down_repeats_and_goes_up_even_after_capslock() {
        let (steps, taken) = feed(&mut layer(), 0, "caps h h -caps h -h h");
        let left = Step::Down(LEFT);
        assert_eq!(steps, [left, left, left, Step::Up(LEFT)]);
        assert_eq!(taken, [true, true, true, true, true, true, false], "the last one is typed");
    }

    #[test]
    fn combinations_fire_once_but_deleting_words_repeats() {
        let count = |keys| feed(&mut layer(), 0, keys).0.len();
        assert_eq!(count("caps q q q -q -caps"), 1);
        assert_eq!(count("caps g g -g -caps"), 1);
        assert_eq!(count("caps backspace backspace -backspace -caps"), 2);
        assert_eq!(feed(&mut layer(), 0, "caps e").0, [Step::Press(Hotkey::parse("alt+f4").unwrap())]);
    }

    #[test]
    fn a_key_typed_before_capslock_stays_a_letter() {
        let mut l = layer();
        feed(&mut l, 0, "caps");
        let repeat = Event { key: key_named("a").unwrap(), up: false, was_down: true, modifiers: false, insert: false, time: 5 };
        assert!(!l.claims(&repeat) && !l.key(repeat).take);
        assert_eq!(feed(&mut l, 20, "-a").1, [false]);
    }

    #[test]
    fn a_missed_release_does_not_turn_typing_into_arrows() {
        let mut l = layer();
        feed(&mut l, 0, "caps h");
        assert_eq!(feed(&mut l, 20_000, "j"), (vec![Step::Up(LEFT)], vec![false]));
        // The clock starting over is no silence.
        let mut l = layer();
        l.last = u32::MAX - 5;
        feed(&mut l, u32::MAX - 5, "caps");
        assert_eq!(l.key(Event { key: 0x23, up: false, was_down: false, modifiers: false, insert: false, time: 10 }).steps, [Step::Down(LEFT)]);
    }

    #[test]
    fn insert_and_capslock_is_the_real_capslock() {
        let mut l = layer();
        let e = Event { key: CAPSLOCK, up: false, was_down: false, modifiers: false, insert: true, time: 0 };
        assert_eq!(l.key(e).steps, [Step::ToggleCapsLock]);
        assert_eq!(l.key(e).steps, [], "only once while held");
        assert_eq!(feed(&mut l, 20, "-caps").0, []);
    }

    #[test]
    fn keys_can_be_changed_and_mistakes_are_explained() {
        let m = Map::parse("H=Home ==f12 -=google \\=win+d").unwrap();
        assert_eq!(m.to_string(), "h=home ==f12 -=google \\=win+d");
        assert_eq!(Map::parse(&Map::default().to_string()).unwrap(), Map::default());
        assert_eq!(Map::parse("").unwrap().iter().count(), 0);
        for bad in ["h", "h=", "h=wat", "=", "h=left h=right", "f5=left", "capslock=a", "é=left", "h=ctrl", "12=left"] {
            assert!(Map::parse(bad).is_err(), "{bad}");
        }
    }
}
