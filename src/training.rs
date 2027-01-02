//! Training: it asks for an action, you press its keys. What is wrong or slow comes up more often.
//! No Windows code.

use crate::commands::{Group, Keys};
use crate::config::{Config, Hotkey};
use crate::dock::Shown;
use crate::help::shown;
use crate::layer;
use std::collections::{HashMap, VecDeque};

/// Reviews in a round, and about how many questions a round has.
const REVIEWS: usize = 10;
const TURNS: usize = 16;
/// Days until a card comes up again, by its level.
const DAYS: [u32; 6] = [0, 1, 2, 4, 8, 16];
/// From this level on, a card counts as known.
pub const KNOWN: usize = 3;
/// Reading the question, and then each key.
const FAST_MS: (u32, u32) = (1200, 600);

/// What the page saw being pressed.
#[derive(Clone, Debug, Default)]
pub struct Pressed {
    pub vk: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// CapsLock is held.
    pub caps: bool,
    /// Its place on the keyboard, named as in the CapsLock layer.
    pub place: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    /// One of these, with exactly these modifiers.
    Exactly(Vec<Hotkey>),
    /// This key, with Shift or not. Ctrl may still be held from the leader key.
    Key { vk: u16, shift: bool },
    /// One of these places while CapsLock is held.
    Layer(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// As it is shown: "Ctrl+Space".
    pub text: String,
    hit: Hit,
}

impl Step {
    fn hotkey(k: Hotkey) -> Self {
        Self { text: shown(k), hit: Hit::Exactly(vec![k]) }
    }

    /// Keys written as in the settings, with a space between those that do the same. The first is shown.
    fn fixed(keys: &str) -> Option<Self> {
        let all: Vec<_> = keys.split(' ').filter_map(|k| Hotkey::parse_any(k).ok()).collect();
        Some(Self { text: shown(*all.first()?), hit: Hit::Exactly(all) })
    }

    /// Lowercase for the plain key, uppercase with Shift.
    fn key(c: char) -> Self {
        let vk = match c {
            '\'' => 0xDE,
            '/' => 0xBF,
            '.' => 0xBE,
            c => c.to_ascii_uppercase() as u16,
        };
        let shift = c.is_ascii_uppercase();
        let text = if shift { format!("Shift+{c}") } else { c.to_ascii_uppercase().to_string() };
        Self { text, hit: Hit::Key { vk, shift } }
    }

    fn is(&self, p: &Pressed) -> bool {
        match &self.hit {
            Hit::Exactly(all) => !p.caps && all.contains(&Hotkey { ctrl: p.ctrl, alt: p.alt, shift: p.shift, win: p.win, vk: p.vk }),
            Hit::Key { vk, shift } => *vk == p.vk && *shift == p.shift && !p.alt && !p.win && !p.caps,
            Hit::Layer(places) => p.caps && places.contains(&p.place),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Card {
    /// Its name in the file with the progress. Never a name the user gave.
    pub id: String,
    pub topic: &'static str,
    pub ask: String,
    pub steps: Vec<Step>,
}

impl Card {
    /// "Ctrl+Space W H"
    pub fn answer(&self) -> String {
        self.steps.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

/// The steps to a command, or None if there is no leader key.
pub fn way_to(c: &Config, setting: &str) -> Option<Vec<Step>> {
    let mut steps = vec![Step::hotkey(c.leader.filter(|k| !k.win)?)];
    let (info, key) = c.keys.iter().find(|(i, _)| i.setting == setting)?;
    let opens = match info.group {
        Group::Main => None,
        Group::Windows => Some("key_windows"),
        Group::Desktops => Some("key_desktops"),
        Group::Sound => Some("key_sound"),
    };
    steps.extend(opens.map(|o| Step::key(key_of(&c.keys, o))));
    steps.push(Step::key(key));
    Some(steps)
}

fn key_of(keys: &Keys, setting: &str) -> char {
    keys.iter().find(|(i, _)| i.setting == setting).map_or(' ', |(_, k)| k)
}

/// A name for the file, what is asked, and the keys that do it. " then " is between keys that follow each other.
type Fixed = &'static [(&'static str, &'static str, &'static str)];

/// The hint that the questions are about has the first of the letters: "*" in the keys.
const HINTS: Fixed = &[
    ("right", "Right-click the item *", "shift+*"),
    ("double", "Double-click the item *", "ctrl+*"),
    ("tab", "Change to double-click, right-click or drag", "tab"),
    ("search", "Search by name", "/"),
    ("read", "Read the text on the screen", "space"),
    ("peek", "Hide the hints for a moment (hold it)", "'"),
    ("help", "Show all keys", "shift+/"),
];
/// The same where typing searches at once.
const HINTS_BY_NAME: Fixed = &[
    ("n_click", "Click the item *", "shift+*"),
    ("n_double", "Double-click the item *", "ctrl+*"),
    ("n_best", "Click the best match", "enter"),
    ("n_best_right", "Right-click the best match", "shift+enter"),
    ("n_best_double", "Double-click the best match", "ctrl+enter"),
    ("tab", "Change to double-click, right-click or drag", "tab"),
    ("read", "Read the text on the screen", "space"),
    ("peek", "Hide the hints for a moment (hold it)", "'"),
    ("help", "Show all keys", "shift+/"),
];
/// The first window of the list has the first of the letters here.
const SWITCHER: Fixed = &[
    ("go", "Go to the window *", "*"),
    ("close", "Close the window *, the list stays", "shift+*"),
    ("close_chosen", "Close the window that is chosen", "shift+enter shift+space"),
    ("send", "Send the window * to desktop 2", "2 then *"),
    ("find", "Search by name", "/"),
];
/// The grid for copying a part of the screen, and for dropping something in a window.
const AREA: Fixed = &[
    ("one", "Copy the text of this part", "enter"),
    ("start", "Start here, and choose where it ends", "space"),
    ("back", "Take the start back", "backspace"),
];
/// Choosing the part of the window that gets hints.
const PART: Fixed = &[
    ("corner", "Hints only in the top left", "q"),
    ("middle", "Hints only in the middle", "s"),
    ("left", "Hints only in the left half", "left"),
    ("bottom", "Hints only in the bottom half", "down"),
];
const TEXT: Fixed = &[
    ("line", "Take the rest of the line", "enter"),
    ("paragraph", "Take the rest of the paragraph", "shift+enter"),
    ("back", "Go back one step", "backspace"),
];
const SCROLL: Fixed = &[
    ("down", "Down a little", "j down"),
    ("up", "Up a little", "k up"),
    ("page_down", "A page down", "d space"),
    ("page_up", "A page up", "u"),
    ("top", "To the top", "g"),
    ("end", "To the end", "shift+g"),
    ("right", "To the right", "l right"),
    ("left", "To the left", "h left"),
    ("next", "Go on in the next area", "tab"),
    ("second", "Go on in area 2", "2"),
];
/// The parts are where the keys are on the keyboard.
const GRID: Fixed = &[
    ("q", "Zoom into the top left", "q"),
    ("w", "Zoom into the top", "w up"),
    ("e", "Zoom into the top right", "e"),
    ("a", "Zoom into the left", "a left"),
    ("s", "Zoom into the middle", "s"),
    ("d", "Zoom into the right", "d right"),
    ("z", "Zoom into the bottom left", "z"),
    ("x", "Zoom into the bottom", "x down"),
    ("c", "Zoom into the bottom right", "c"),
    ("click", "Click there", "space enter"),
    ("right_click", "Right-click there", "shift+space shift+enter"),
    ("double", "Double-click there", "ctrl+space ctrl+enter"),
    ("back", "Zoom out", "backspace"),
    ("mouse", "Go on in mouse mode", "m"),
];
const MOUSE: Fixed = &[
    ("left", "Move left", "h left"),
    ("down", "Move down", "j down"),
    ("up", "Move up", "k up"),
    ("right", "Move right", "l right"),
    ("far", "Move far to the right", "shift+l shift+right"),
    ("little", "Move a little to the right", "ctrl+l ctrl+right"),
    ("click", "Click", "space"),
    ("leave", "Click and leave", "enter"),
    ("double", "Double-click", "d"),
    ("right_click", "Right-click", "r"),
    ("middle", "Middle-click", "c"),
    ("hold", "Hold the button, or let go", "v"),
    ("color", "Copy the color at the mouse", "p"),
];
/// Walking along the dock.
const DOCK: Fixed = &[
    ("right", "Go right", "l right tab"),
    ("left", "Go left", "h left shift+tab"),
    ("open", "Open it", "enter space"),
    ("menu", "Open the menu of this window", "shift+enter"),
    ("sort_right", "Move this window to the right", "shift+l shift+right"),
    ("sort_left", "Move this window to the left", "shift+h shift+left"),
];
/// What needs processor and memory.
const LOAD: Fixed = &[("choose", "Choose the second app", "2"), ("go", "Go to it", "enter"), ("close", "Close it", "x then enter")];
/// The control panel.
const CONTROLS: Fixed = &[
    ("less", "Turn it down", "h left"),
    ("more", "Turn it up", "l right"),
    ("mute", "Mute it", "m"),
    ("exact", "Set it to 30 percent", "3"),
    ("next", "Go to the next line", "j down"),
    ("dark", "Choose dark mode", "d"),
    ("wifi", "Choose Wi-Fi", "w"),
    ("bluetooth", "Choose Bluetooth", "t"),
    ("power", "Choose the power mode", "r"),
    ("quiet", "Choose quiet: no notifications", "q"),
    ("night", "Choose the night light", "n"),
    ("output", "Choose where the sound goes", "o"),
    ("color", "Copy a color from the screen", "c"),
    ("screenshot", "Take a screenshot", "s"),
];
const TODAY: Fixed = &[
    ("add", "Add something to do", "n"),
    ("done", "Tick off the second thing to do", "2"),
    ("five", "Start a timer of 5 minutes", "a"),
    ("focus", "25 minutes without notifications", "d"),
    ("timer", "Type how long a timer runs", "t"),
    ("play", "Pause what plays", "p"),
    ("month", "Show the next month", "right"),
    ("missed", "Go to the last notifications", "i"),
];
const STEPS: Fixed = &[
    ("left", "Move the window left", "h left"),
    ("down", "Move it down", "j down"),
    ("up", "Move it up", "k up"),
    ("right", "Move it right", "l right"),
    ("wider", "Make it wider", "shift+l shift+right"),
    ("narrower", "Make it narrower", "shift+h shift+left"),
    ("taller", "Make it taller", "shift+j shift+down"),
    ("shorter", "Make it shorter", "shift+k shift+up"),
    ("little", "Move it right in a small step", "ctrl+l ctrl+right"),
];

/// Everything that can be trained with these settings, in the order to learn it.
/// Keys with Win are left out: Windows would act on them.
pub fn cards(c: &Config) -> Vec<Card> {
    let mut all = vec![];
    let mut add = |topic, id: String, ask: &str, steps| all.push(Card { id, topic, ask: ask.into(), steps });
    let hotkeys = [
        ("hotkey", Some(c.hotkey), "Show hints"),
        ("leader", c.leader, "Leader key"),
        ("switch_hotkey", c.switch_hotkey, "Switch windows"),
        ("launch_hotkey", c.launch_hotkey, "Start an app"),
        ("scroll_hotkey", c.scroll_hotkey, "Scroll"),
        ("desktop_key_2", c.desktop_keys.hotkey(2), "Go to desktop 2 at once"),
    ];
    for (id, key, ask) in hotkeys {
        if let Some(k) = key.filter(|k| !k.win) {
            add("Hotkeys", id.into(), ask, vec![Step::hotkey(k)]);
        }
    }
    for (info, _) in c.keys.iter().filter(|(i, _)| !matches!(i.setting, "key_windows" | "key_desktops" | "key_sound")) {
        let topic = match info.group {
            Group::Main => "Leader key",
            Group::Windows => "Windows",
            Group::Desktops => "Desktops",
            Group::Sound => "Music and volume",
        };
        if let Some(steps) = way_to(c, info.setting) {
            add(topic, info.setting.into(), info.label, steps);
        }
    }
    if let Some(mut steps) = way_to(c, "key_desktops") {
        steps.push(Step { text: "2".into(), hit: Hit::Key { vk: 0x32, shift: false } });
        add("Desktops", "desktop_2".into(), "Go to desktop 2", steps.clone());
        steps.pop();
        steps.push(Step { text: "Shift+2".into(), hit: Hit::Key { vk: 0x32, shift: true } });
        add("Desktops", "take_2".into(), "Take this window to desktop 2", steps);
    }
    let has_dock = c.dock != Shown::Never;
    if let Some(leader) = c.leader.filter(|k| has_dock && !k.win) {
        let after = |key| Some(vec![Step::hotkey(leader)]).zip(Step::fixed(key)).map(|(mut all, next)| { all.push(next); all });
        after("2").into_iter().for_each(|s| add("Dock", "dock_2".into(), "Go to window 2 on the dock", s));
        after("tab").into_iter().for_each(|s| add("Dock", "dock_walk".into(), "Walk along the dock", s));
    }
    let modes = [
        ("Dock", "dock", if has_dock { DOCK } else { &[] }),
        ("Control panel", "controls", CONTROLS),
        ("Today", "today", TODAY),
        ("What needs processor and memory", "load", LOAD),
        ("While hints show", "hints", if c.type_names { HINTS_BY_NAME } else { HINTS }),
        ("List of windows", "list", SWITCHER),
        ("Choosing text", "text", TEXT),
        ("While scrolling", "scroll", SCROLL),
        ("Grid", "grid", GRID),
        ("Copying a part of the screen", "area", AREA),
        ("Hints in one part", "part", PART),
        ("Mouse mode", "mouse", MOUSE),
        ("Moving a window in steps", "steps", STEPS),
    ];
    let letter = c.letters.get(..1).unwrap_or("S");
    for (topic, name, mode) in modes {
        for (id, ask, keys) in mode {
            let keys = keys.replace('*', letter);
            let steps: Option<Vec<_>> = keys.split(" then ").map(Step::fixed).collect();
            steps.into_iter().for_each(|s| add(topic, format!("{name}_{id}"), &ask.replace('*', letter), s));
        }
    }
    if c.layer {
        let mut keys: Vec<(layer::Action, Vec<String>)> = vec![];
        for (key, action) in c.layer_keys.iter() {
            match keys.iter_mut().find(|k| k.0 == action) {
                Some(k) => k.1.push(key),
                None => keys.push((action, vec![key])),
            }
        }
        for (action, places) in keys {
            let ask = match action {
                layer::Action::Google => "Google the selected text".into(),
                layer::Action::Layout => "Fix the layout of the selected text".into(),
                layer::Action::Keys(k) => shown(k),
            };
            let name = if places[0].len() == 1 { places[0].to_uppercase() } else { places[0].clone() };
            let step = Step { text: format!("CapsLock+{name}"), hit: Hit::Layer(places) };
            add("CapsLock layer", format!("layer_{action}"), &ask, vec![step]);
        }
    }
    if let Some(leader) = c.leader.filter(|k| !k.win) {
        for s in &c.sequences {
            let steps = vec![Step::hotkey(leader), Step::key(s.key)];
            add("Your sequences", format!("own_{}", s.key), &s.name, steps);
        }
    }
    all
}

/// How well a card is known.
#[derive(Clone, Debug, PartialEq)]
struct Known {
    level: usize,
    /// The day it should come up again.
    due: u32,
    ms: u32,
    /// The keys it had. With others it has to be learned again.
    answer: String,
}

/// What was learned so far, as kept in a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    cards: HashMap<String, Known>,
    lessons: Vec<String>,
}

pub struct Topic {
    pub name: &'static str,
    pub all: usize,
    pub learned: usize,
    pub known: usize,
    pub due: usize,
}

impl Progress {
    /// Lines that make no sense are left out.
    pub fn parse(text: &str) -> Self {
        let mut p = Self::default();
        for line in text.lines() {
            let mut parts = line.splitn(6, ' ');
            let mut next = || parts.next();
            match next() {
                Some("lesson") => p.lessons.extend(next().map(String::from)),
                Some("card") => {
                    let card = (|| {
                        let id = next()?.to_string();
                        let level = next()?.parse::<usize>().ok()?.min(DAYS.len() - 1);
                        let (due, ms) = (next()?.parse().ok()?, next()?.parse().ok()?);
                        Some((id, Known { level, due, ms, answer: next()?.into() }))
                    })();
                    p.cards.extend(card);
                }
                _ => {}
            }
        }
        p
    }

    pub fn lessons(&self) -> &[String] {
        &self.lessons
    }

    pub fn finish_lesson(&mut self, id: &str) {
        let valid = !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase());
        if valid && !self.lessons.iter().any(|l| l == id) {
            self.lessons.push(id.into());
        }
    }

    fn known(&self, card: &Card) -> Option<&Known> {
        self.cards.get(&card.id).filter(|k| k.answer == card.answer())
    }

    fn level(&self, card: &Card) -> usize {
        self.known(card).map_or(0, |k| k.level)
    }

    pub fn topics(&self, cards: &[Card], today: u32) -> Vec<Topic> {
        let mut topics: Vec<Topic> = vec![];
        for card in cards {
            let at = topics.iter().position(|t| t.name == card.topic).unwrap_or_else(|| {
                topics.push(Topic { name: card.topic, all: 0, learned: 0, known: 0, due: 0 });
                topics.len() - 1
            });
            let (t, level) = (&mut topics[at], self.level(card));
            t.all += 1;
            t.learned += (level > 0) as usize;
            t.known += (level >= KNOWN) as usize;
            t.due += self.known(card).is_some_and(|k| k.level > 0 && k.due <= today) as usize;
        }
        topics
    }

    fn answered(&mut self, card: &Card, level: usize, ms: Option<u32>, today: u32) {
        let ms = ms.or(self.known(card).map(|k| k.ms)).unwrap_or(0);
        self.cards.insert(card.id.clone(), Known { level, due: today + DAYS[level], ms, answer: card.answer() });
    }
}

impl std::fmt::Display for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.lessons.iter().try_for_each(|l| writeln!(f, "lesson {l}"))?;
        let mut cards: Vec<_> = self.cards.iter().collect();
        cards.sort_by_key(|c| c.0);
        cards.iter().try_for_each(|(id, k)| writeln!(f, "card {id} {} {} {} {}", k.level, k.due, k.ms, k.answer))
    }
}

#[derive(Clone, Copy, Debug)]
struct Turn {
    card: usize,
    /// It is new: the keys are shown.
    shown: bool,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Right so far.
    Step,
    /// The card is finished; whether that was fast.
    Done { fast: bool },
    /// Not these keys. The card starts again, with the answer.
    Wrong,
}

#[derive(Default)]
struct Result {
    /// Its level was changed already.
    counted: bool,
    missed: u32,
    /// The last time it was asked without the answer.
    ms: Option<u32>,
}

/// One round of training.
pub struct Round {
    cards: Vec<Card>,
    queue: VecDeque<Turn>,
    results: HashMap<usize, Result>,
    step: usize,
    /// There was a mistake in this turn, so the answer is showing.
    missed: bool,
    pub turns: usize,
}

impl Round {
    /// None if there is nothing to train.
    pub fn new(cards: Vec<Card>, progress: &Progress, today: u32, seed: u32) -> Option<Self> {
        let learned = |i: &usize| progress.known(&cards[*i]).filter(|k| k.level > 0);
        let mut old: Vec<usize> = (0..cards.len()).filter(|i| learned(i).is_some()).collect();
        // Those that are due, the weakest first, and then the others.
        old.sort_by_key(|i| learned(i).map(|k| (k.due > today, k.level, u32::MAX - k.ms)));
        let due = old.iter().filter(|i| learned(i).is_some_and(|k| k.due <= today)).count().min(REVIEWS);
        // Each new one is asked three times.
        let new: Vec<usize> = (0..cards.len()).filter(|i| learned(i).is_none()).take((TURNS - due) / 3).take(4).collect();
        let room = TURNS - 3 * new.len();
        old.truncate(due.max(room.min(REVIEWS)));
        old.sort_by_key(|&i| mix(seed, i as u32));

        let mut queue = VecDeque::new();
        let (mut old, mut new) = (old.into_iter(), new.into_iter());
        loop {
            let (a, b, c) = (new.next(), old.next(), old.next());
            queue.extend(a.map(|card| Turn { card, shown: true }));
            queue.extend(b.into_iter().chain(c).map(|card| Turn { card, shown: false }));
            if a.is_none() && b.is_none() {
                break;
            }
        }
        (!queue.is_empty()).then(|| Self { cards, queue, results: HashMap::new(), step: 0, missed: false, turns: 0 })
    }

    /// The card that is asked for, and whether its keys are shown. None at the end.
    pub fn current(&self) -> Option<(&Card, bool)> {
        self.queue.front().map(|t| (&self.cards[t.card], t.shown || self.missed))
    }

    /// At least this many are left.
    pub fn left(&self) -> usize {
        let shown = self.queue.iter().filter(|t| t.shown).count();
        self.queue.len() + 2 * shown
    }

    /// The same question again, from its first key.
    pub fn again(&mut self) {
        self.step = 0;
    }

    /// `ms` is the time since the question was shown.
    pub fn press(&mut self, p: &Pressed, ms: u32, today: u32, progress: &mut Progress) -> Option<Outcome> {
        let turn = *self.queue.front()?;
        let card = &self.cards[turn.card];
        if !card.steps[self.step].is(p) {
            self.step = 0;
            if !turn.shown && !std::mem::replace(&mut self.missed, true) {
                let result = self.results.entry(turn.card).or_default();
                result.missed += 1;
                result.counted = true;
                progress.answered(card, progress.level(card).saturating_sub(2), None, today);
            }
            return Some(Outcome::Wrong);
        }
        self.step += 1;
        if self.step < card.steps.len() {
            return Some(Outcome::Step);
        }
        let fast = ms <= FAST_MS.0 + FAST_MS.1 * card.steps.len() as u32;
        let result = self.results.entry(turn.card).or_default();
        let mut again = None;
        if turn.shown {
            again = Some(2);
        } else if self.missed {
            // Not for ever, if it just doesn't work today.
            again = (result.missed < 3).then_some(2);
        } else {
            let level = progress.level(card);
            let counted = std::mem::replace(&mut result.counted, true);
            if level == 0 && !counted {
                again = Some(4); // new, so once more
            }
            let better = if fast && !counted { level + 1 } else { level.max(1) };
            result.ms = Some(ms);
            progress.answered(card, better.min(DAYS.len() - 1), Some(ms), today);
        }
        self.queue.pop_front();
        if let Some(behind) = again {
            self.queue.insert(behind.min(self.queue.len()), Turn { card: turn.card, shown: false });
        }
        self.step = 0;
        self.missed = false;
        self.turns += 1;
        Some(Outcome::Done { fast })
    }

    /// Cards of this round, the hardest first: how often it was wrong, and the time it took at last.
    pub fn summary(&self) -> Vec<(&Card, u32, Option<u32>)> {
        let mut all: Vec<_> = self.results.iter().map(|(&i, r)| (i, r.missed, r.ms)).collect();
        all.retain(|r| r.1 > 0 || r.2.is_some());
        all.sort_by_key(|&(i, missed, ms)| (u32::MAX - missed, u32::MAX - ms.unwrap_or(0), i));
        all.into_iter().map(|(i, missed, ms)| (&self.cards[i], missed, ms)).collect()
    }
}

/// Another order for every seed.
fn mix(seed: u32, i: u32) -> u32 {
    let n = (seed ^ i.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B);
    (n ^ (n >> 13)).wrapping_mul(0xC2B2_AE35)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrange::Change;
    use crate::dock::{self, Go};
    use crate::grid::Grid;
    use crate::hints::HintMode;
    use crate::input::{Key, Mods, Press};
    use crate::{adjust, grid, hints, mouse, scroll, switcher};

    fn config(text: &str) -> Config {
        let (c, problems) = Config::parse(text);
        assert!(problems.is_empty(), "{problems:?}");
        c
    }

    /// Presses what a step asks for.
    fn right(step: &Step) -> Pressed {
        match &step.hit {
            Hit::Exactly(k) => Pressed { vk: k[0].vk, ctrl: k[0].ctrl, alt: k[0].alt, shift: k[0].shift, win: k[0].win, ..Default::default() },
            Hit::Key { vk, shift } => Pressed { vk: *vk, shift: *shift, ..Default::default() },
            Hit::Layer(places) => Pressed { caps: true, place: places[0].clone(), ..Default::default() },
        }
    }

    fn answer(round: &mut Round, progress: &mut Progress, ms: u32, today: u32) -> Outcome {
        let steps = round.current().unwrap().0.steps.clone();
        steps.iter().map(|s| round.press(&right(s), ms, today, progress).unwrap()).last().unwrap()
    }

    #[test]
    fn every_command_has_a_card_with_the_keys_that_are_set() {
        let c = config("leader = ctrl+k\nkey_windows = z\nkey_snap_left = Z\nlayer = on\nsequence = N | New note | ctrl+n");
        let all = cards(&c);
        let find = |id: &str| all.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id}")).answer();
        assert_eq!(find("key_snap_left"), "Ctrl+K Z Shift+Z");
        assert_eq!(find("hotkey"), "Ctrl+;");
        assert_eq!(find("desktop_2"), "Ctrl+K D 2");
        assert_eq!(find("layer_left"), "CapsLock+H");
        assert_eq!(find("own_N"), "Ctrl+K Shift+N");
        for i in crate::commands::COMMANDS {
            let opens = matches!(i.setting, "key_windows" | "key_desktops" | "key_sound");
            assert_eq!(all.iter().any(|c| c.id == i.setting), !opens, "{}", i.setting);
        }
        let ids: std::collections::HashSet<_> = all.iter().map(|c| &c.id).collect();
        assert_eq!(ids.len(), all.len());
        assert!(all.iter().all(|c| !c.id.contains(' ')), "the file is split at spaces");
        assert!(!all.iter().any(|c| c.id == "own_N" && c.id.contains("note")));
    }

    #[test]
    fn without_a_leader_key_only_the_rest_is_trained() {
        let all = cards(&config("leader = none\nswitch_hotkey = win+j"));
        assert!(!all.iter().any(|c| c.topic == "Leader key" || c.topic == "Desktops"));
        assert!(!all.iter().any(|c| c.id == "switch_hotkey"), "Windows would act on it");
        assert!(all.iter().any(|c| c.id == "scroll_down"));
    }

    /// What the keys of a card are to a mode, each of them.
    fn presses(mode: Fixed, id: &str) -> Vec<Press> {
        let keys = mode.iter().find(|f| f.0 == id).unwrap_or_else(|| panic!("{id}")).2;
        let press = |k: &str| {
            let k = Hotkey::parse_any(&k.replace('*', "s")).unwrap();
            let key = match k.vk {
                0x08 => Key::Backspace,
                0x09 => Key::Tab,
                0x0D => Key::Enter,
                0x20 => Key::Space,
                0x25 => Key::Left,
                0x26 => Key::Up,
                0x27 => Key::Right,
                0x28 => Key::Down,
                0xBF => Key::Slash,
                vk @ 0x31..=0x39 => Key::Digit(vk as u8 - 0x30),
                vk => Key::Letter(vk as u8 as char),
            };
            Press { key, text: None, mods: Mods { ctrl: k.ctrl, shift: k.shift }, repeat: false }
        };
        keys.split(' ').map(press).collect()
    }

    /// All keys of each card must do what is expected, and no card may be forgotten here.
    fn check<T: PartialEq + std::fmt::Debug>(mode: Fixed, does: impl Fn(Press) -> T, expected: &[(&str, T)]) {
        assert_eq!(mode.len(), expected.len());
        for (id, outcome) in expected {
            presses(mode, id).into_iter().for_each(|p| assert_eq!(does(p), *outcome, "{id}"));
        }
    }

    #[test]
    fn the_keys_of_the_modes_do_what_the_cards_say() {
        use crate::model::{Action, Rect};
        use scroll::Outcome::*;
        check(SCROLL, |p| scroll::key(p, 3), &[
            ("down", Vertical(3)), ("up", Vertical(-3)), ("page_down", Vertical(12)), ("page_up", Vertical(-12)),
            ("top", Vertical(-200)), ("end", Vertical(200)), ("right", Horizontal(3)), ("left", Horizontal(-3)),
            ("next", Other(1)), ("second", Area(1)),
        ]);
        use switcher::Outcome as W;
        let list = |p| {
            let window = |id, letter| switcher::Window { id, letter: Some(letter), name: String::new(), closing: false };
            switcher::Switcher::new(vec![window(2, 'A'), window(1, 'S')], switcher::Wanted::Go, (3, 0)).key(p)
        };
        let alone: Vec<_> = SWITCHER.iter().filter(|f| f.0 != "send").copied().collect();
        check(alone.leak(), list, &[("go", W::Go(1)), ("close", W::Close(1)), ("close_chosen", W::Close(2)), ("find", W::Search)]);
        let send = cards(&Config::default()).into_iter().find(|c| c.id == "list_send").map(|c| c.steps.len());
        assert_eq!(send, Some(2), "the number, then the letter");
        let whole = Rect::new(0, 0, 900, 900);
        let area = |p: Press| {
            let mut a = grid::Area::new(whole);
            a.key(Press { key: Key::Space, ..p });
            // Only the last card is about what comes after the start.
            if p.key != Key::Backspace {
                a = grid::Area::new(whole);
            }
            (a.key(p), a.start.is_some())
        };
        check(AREA, area, &[
            ("one", (grid::Chosen::Done(whole), false)), ("start", (grid::Chosen::Redraw, true)),
            ("back", (grid::Chosen::Redraw, false)),
        ]);
        use mouse::Outcome as M;
        check(MOUSE, mouse::key, &[
            ("left", M::Move(-20, 0)), ("down", M::Move(0, 20)), ("up", M::Move(0, -20)), ("right", M::Move(20, 0)),
            ("far", M::Move(120, 0)), ("little", M::Move(2, 0)), ("click", M::Click(Action::Click)), ("leave", M::ClickAndEnd),
            ("double", M::Click(Action::DoubleClick)), ("right_click", M::Click(Action::RightClick)),
            ("middle", M::Click(Action::MiddleClick)), ("hold", M::ToggleHold), ("color", M::Color),
        ]);
        use crate::today::{Music, Outcome as T, Tasks, Today};
        let today = |p| {
            let tasks = Tasks::parse("[ ] 2027-01-02 a\n[ ] 2027-01-02 b");
            Today { tasks, music: Some(Music::default()), ..Default::default() }.key(p)
        };
        use crate::commands::Command;
        check(TODAY, today, &[
            ("add", T::Redraw), ("done", T::Save), ("five", T::Timer("5".into())), ("focus", T::Focus), ("timer", T::Redraw),
            ("play", T::Do(Command::PlayPause)), ("month", T::Redraw), ("missed", T::Do(Command::History)),
        ]);
        let on_dock = |p| {
            let item = |go| dock::Item { go, number: None, keys: String::new(), text: String::new(), active: false };
            dock::key(&[Go::Language, Go::Window(1), Go::Clock].map(item), Go::Window(1), p)
        };
        check(DOCK, on_dock, &[
            ("right", dock::Outcome::Select(Go::Clock)), ("left", dock::Outcome::Select(Go::Language)), ("open", dock::Outcome::Open(Go::Window(1))), ("menu", dock::Outcome::Menu(Go::Window(1))),
            ("sort_right", dock::Outcome::Move { right: true }), ("sort_left", dock::Outcome::Move { right: false }),
        ]);
        let count = |file| cards(&config(file)).iter().filter(|c| c.topic == "Dock").count();
        assert_eq!((count("dock = on"), count("")), (DOCK.len() + 2, 0));
        let change = adjust::Outcome::Change;
        check(STEPS, adjust::key, &[
            ("left", change(Change::Move(-40, 0))), ("down", change(Change::Move(0, 40))), ("up", change(Change::Move(0, -40))),
            ("right", change(Change::Move(40, 0))), ("wider", change(Change::Size(40, 0))), ("narrower", change(Change::Size(-40, 0))),
            ("taller", change(Change::Size(0, 40))), ("shorter", change(Change::Size(0, -40))), ("little", change(Change::Move(4, 0))),
        ]);
        // The grid: what it does, and the middle of what is left. It starts zoomed into the middle.
        let grid = |p| {
            let mut g = Grid::new(Rect::new(0, 0, 900, 900));
            g.key(Press { key: Key::Letter('S'), ..presses(GRID, "s")[0] });
            (g.key(p), g.area().center())
        };
        let at = |x, y| (grid::Outcome::Redraw, (x, y));
        let click = |a| (grid::Outcome::Click(a, (450, 450)), (450, 450));
        check(GRID, grid, &[
            ("q", at(350, 350)), ("w", at(450, 350)), ("e", at(550, 350)), ("a", at(350, 450)), ("s", at(450, 450)),
            ("d", at(550, 450)), ("z", at(350, 550)), ("x", at(450, 550)), ("c", at(550, 550)),
            ("click", click(Action::Click)), ("right_click", click(Action::RightClick)), ("double", click(Action::DoubleClick)),
            ("back", at(450, 450)), ("mouse", (grid::Outcome::Mouse((450, 450)), (450, 450))),
        ]);
        let hint = |p| HintMode::new(vec!["S".into(), "A".into()]).key(p);
        let run = |action| hints::Outcome::Run { index: 0, action };
        for (id, does) in [
            ("right", run(Action::RightClick)), ("double", run(Action::DoubleClick)), ("tab", hints::Outcome::Redraw),
            ("search", hints::Outcome::Search), ("read", hints::Outcome::ReadText),
        ] {
            assert_eq!(hint(presses(HINTS, id)[0]), does, "{id}");
        }
        assert!(crate::help::is_asked(&presses(HINTS, "help")[0]));
    }

    #[test]
    fn hints_are_asked_as_they_are_set() {
        let find = |c: &Config, id: &str| cards(c).into_iter().find(|c| c.id == id).map(|c| (c.ask.clone(), c.answer()));
        let c = config("letters = FJDK");
        assert_eq!(find(&c, "hints_right"), Some(("Right-click the item F".into(), "Shift+F".into())));
        assert_eq!(find(&c, "hints_n_click"), None);
        let c = config("type_names = on");
        assert_eq!(find(&c, "hints_n_click"), Some(("Click the item S".into(), "Shift+S".into())));
        assert_eq!(find(&c, "hints_right"), None);
        // A key that could not be read would leave its card out.
        let fixed = [HINTS_BY_NAME, TEXT, SCROLL, GRID, MOUSE, STEPS].iter().map(|m| m.len()).sum::<usize>();
        let modes = ["hints_", "text_", "scroll_", "grid_", "mouse_", "steps_"];
        assert_eq!(cards(&c).iter().filter(|c| c.topic != "Hotkeys" && modes.iter().any(|m| c.id.starts_with(m))).count(), fixed);
    }

    #[test]
    fn keys_are_told_apart() {
        let snap = Step::key('H');
        let p = |shift, ctrl| Pressed { vk: b'H' as u16, shift, ctrl, ..Default::default() };
        assert!(snap.is(&p(true, false)) && !snap.is(&p(false, false)));
        assert!(snap.is(&p(true, true)), "Ctrl can still be held from the leader key");
        let hotkey = Step::hotkey(Hotkey::parse("ctrl+h").unwrap());
        assert!(hotkey.is(&p(false, true)) && !hotkey.is(&p(true, true)));
    }

    #[test]
    fn a_new_card_is_shown_first_and_then_asked_twice() {
        let mut progress = Progress::default();
        let all = cards(&Config::default());
        let mut round = Round::new(all.clone(), &progress, 100, 1).unwrap();
        assert!(round.current().unwrap().1);
        let mut asked: HashMap<String, Vec<bool>> = HashMap::new();
        while let Some((card, shown)) = round.current() {
            asked.entry(card.id.clone()).or_default().push(shown);
            assert_eq!(answer(&mut round, &mut progress, 900, 100), Outcome::Done { fast: true });
        }
        assert_eq!(asked.len(), 4);
        assert!(asked.values().all(|a| a == &[true, false, false]), "{asked:?}");
        assert_eq!(round.turns, 12);
        assert_eq!(progress.level(&all[0]), 1);
        assert_eq!(round.summary().len(), 4);
        let topics = progress.topics(&all, 100);
        assert_eq!((topics[0].learned, topics[0].known, topics[0].due), (4, 0, 0));
        assert_eq!(progress.topics(&all, 101)[0].due, 4);
    }

    #[test]
    fn a_mistake_shows_the_answer_and_costs_two_levels() {
        let card = cards(&Config::default()).into_iter().find(|c| c.id == "key_snap_left").unwrap();
        let mut progress = Progress::default();
        progress.answered(&card, 4, Some(1000), 90);
        let mut round = Round::new(vec![card.clone()], &progress, 100, 1).unwrap();
        assert!(!round.current().unwrap().1);
        assert_eq!(round.press(&right(&card.steps[0]), 500, 100, &mut progress), Some(Outcome::Step));
        assert_eq!(round.press(&right(&card.steps[0]), 600, 100, &mut progress), Some(Outcome::Wrong));
        assert_eq!(round.press(&right(&card.steps[1]), 700, 100, &mut progress), Some(Outcome::Wrong), "it starts again");
        assert!(round.current().unwrap().1);
        assert_eq!(progress.level(&card), 2, "only once");
        answer(&mut round, &mut progress, 900, 100);
        assert!(!round.current().unwrap().1, "asked again without the answer");
        answer(&mut round, &mut progress, 900, 100);
        assert!(round.current().is_none());
        assert_eq!(progress.level(&card), 2, "not up again on the same day");
        assert_eq!(round.summary()[0].1, 1);
    }

    #[test]
    fn what_never_works_does_not_go_on_for_ever() {
        let card = cards(&Config::default()).remove(0);
        let mut progress = Progress::default();
        let mut round = Round::new(vec![card], &progress, 1, 1).unwrap();
        let mut turns = 0;
        while round.current().is_some() {
            round.press(&Pressed::default(), 1, 1, &mut progress);
            answer(&mut round, &mut progress, 9000, 1);
            turns += 1;
            assert!(turns < 10);
        }
    }

    #[test]
    fn slow_answers_do_not_go_up() {
        let card = cards(&Config::default()).remove(0);
        let mut progress = Progress::default();
        progress.answered(&card, 2, Some(1000), 90);
        let mut round = Round::new(vec![card.clone()], &progress, 100, 1).unwrap();
        assert_eq!(answer(&mut round, &mut progress, 60_000, 100), Outcome::Done { fast: false });
        assert_eq!(progress.level(&card), 2);
    }

    #[test]
    fn what_is_due_comes_before_new_cards() {
        let all = cards(&Config::default());
        let mut progress = Progress::default();
        all.iter().take(20).for_each(|c| progress.answered(c, 1, Some(1000), 90));
        let round = Round::new(all.clone(), &progress, 100, 1).unwrap();
        let shown = round.queue.iter().filter(|t| t.shown).count();
        assert_eq!((round.queue.len() - shown, shown), (REVIEWS, 2));
        assert_eq!(round.left(), TURNS);
        // Nothing is due and nothing new: the weakest are trained anyway.
        all.iter().for_each(|c| progress.answered(c, 5, Some(1000), 100));
        assert_eq!(Round::new(all, &progress, 100, 1).unwrap().queue.len(), REVIEWS);
        assert!(Round::new(vec![], &progress, 100, 1).is_none());
    }

    #[test]
    fn progress_is_kept_until_the_keys_change() {
        let all = cards(&Config::default());
        let find = |all: &[Card], id: &str| all.iter().find(|c| c.id == id).unwrap().clone();
        let mut progress = Progress::default();
        progress.answered(&find(&all, "key_snap_left"), 3, Some(1234), 100);
        progress.answered(&find(&all, "key_scroll"), 3, Some(900), 100);
        progress.finish_lesson("hints");
        progress.finish_lesson("hints");
        progress.finish_lesson("no\nsense");
        let read = Progress::parse(&progress.to_string());
        assert_eq!(read, progress);
        assert_eq!(read.lessons(), ["hints"]);
        assert_eq!(Progress::parse("card x\nnonsense\ncard a 1 b 3 k\n"), Progress::default());
        let changed = cards(&config("key_scroll = z"));
        assert_eq!(read.level(&find(&changed, "key_scroll")), 0);
        assert_eq!(read.level(&find(&changed, "key_snap_left")), 3);
    }
}
