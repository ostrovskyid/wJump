//! Which commands are used most, so the list after the leader key can begin with them. No Windows code.

use crate::commands::{Command, Group, Info, COMMANDS};
use std::collections::BTreeMap;
use std::fmt;

/// Used less often than this, a command is not a habit yet.
const FEWEST: u32 = 3;
/// Beyond this all counts are halved, so what is used now wins over what was used long ago.
const MOST: u32 = 300;

/// With fewer uses than this, nothing can be said about habits.
pub const ENOUGH: u32 = 10;
/// So many tips at a time.
const TIPS_SHOWN: usize = 3;

/// What a command is good for, for those who never use it. The most useful ones first.
const TIPS: &[(&str, &str)] = &[
    ("key_hints", "Click anything you see by typing its letters"),
    ("key_switch", "Go to any open window with one letter"),
    ("key_launch", "Start any app with two or three letters. It learns which ones you use"),
    ("key_scroll", "Read a long page without the mouse"),
    ("key_select", "Copy any text on the screen without the mouse"),
    ("key_back", "Return to where you were typing before"),
    ("key_repeat", "Click the same item again without looking for its letters"),
    ("key_click_back", "Pause a video in another window and go on typing"),
    ("key_part", "Shorter hints where a window is full of them"),
    ("key_windows", "Put windows side by side, move or close them"),
    ("key_input", "Start typing in a field at once"),
    ("key_search", "Click something by its name when there are many hints"),
    ("key_palette", "Forgot a key? Every action can be found by name"),
    ("key_grid", "For places that get no hint, such as maps and pictures"),
    ("key_code", "The code from a message, ready to paste"),
    ("key_give", "A button you use often keeps the letter you choose"),
    ("key_now", "Paste a login code or pause the music, with the same key"),
    ("key_waiting", "An app is amber on the dock? This goes there"),
    ("key_cursor", "Fix a word in the middle of a text"),
    ("key_several", "Tick many boxes in one go"),
    ("key_link", "Share a link without opening it"),
    ("key_copy", "The name of a file or button as text"),
    ("key_clipboard", "What you copied an hour ago is still there"),
    ("key_area", "Text from pictures and videos"),
    ("key_replace", "Type over a sentence without selecting it first"),
    ("key_google", "Look up words where you read them"),
    ("key_middle", "Open a link in a new tab, or close a tab"),
    ("key_desktops", "Go to another desktop, or take the window there"),
    ("key_controls", "Turn down one loud app, or the brightness"),
    ("key_today", "Write down what to do, and be reminded of it"),
    ("key_load", "See why the PC is slow, and close what makes it slow"),
    ("key_sound", "Pause the music without leaving your work"),
    ("key_notifications", "Answer or dismiss a message while it shows"),
    ("key_history", "Open a message you missed"),
    ("key_icons", "Reach apps behind the arrow next to the clock"),
    ("key_taskbar", "For the rare thing that only the taskbar can do"),
    ("key_jump", "One letter for a window you always go back to"),
    ("key_hover", "For buttons that show up only under the mouse"),
    ("key_drag", "Drop a file in another window"),
    ("key_layout", "For text typed with the wrong keyboard layout"),
    ("key_mouse", "Small moves, and holding the button"),
    ("key_record", "Do something once, and one key does it from then on"),
    ("key_report", "Hints that are missing or wrong can then be fixed"),
];

/// Before the lines in the file about hotkeys.
const HOTKEY: &str = "hotkey ";

#[derive(Default)]
pub struct Usage {
    /// By the name of the setting for its key.
    counts: BTreeMap<&'static str, u32>,
    /// The same for those that were started with a hotkey. They don't need a place in the list, and would push
    /// all others out of `counts`.
    hotkeys: BTreeMap<&'static str, u32>,
    /// Something was counted since it was last written to the file.
    pub changed: bool,
}

impl Usage {
    /// Only what is in the first list counts: the others are short.
    pub fn add(&mut self, command: Command) {
        let Some(info) = COMMANDS.iter().find(|i| i.command == command && i.group == Group::Main) else { return };
        *self.counts.entry(info.setting).or_default() += 1;
        if self.counts.values().sum::<u32>() > MOST {
            self.counts.values_mut().for_each(|n| *n /= 2);
        }
        self.changed = true;
    }

    /// A command was started with its own hotkey.
    pub fn add_hotkey(&mut self, command: Command) {
        let Some(info) = COMMANDS.iter().find(|i| i.command == command) else { return };
        let count = self.hotkeys.entry(info.setting).or_default();
        // More would only write the file for nothing.
        if *count < MOST {
            *count += 1;
            self.changed = true;
        }
    }

    /// The `most` that are used most. In the order of the whole list, or they would swap places all the time.
    pub fn top(&self, most: usize) -> Vec<Command> {
        let count = |setting| self.counts.get(setting).copied().unwrap_or(0);
        let mut all: Vec<_> = COMMANDS.iter().enumerate().filter(|(_, i)| count(i.setting) >= FEWEST).collect();
        all.sort_by_key(|(at, i)| (std::cmp::Reverse(count(i.setting)), *at));
        all.truncate(most);
        all.sort_by_key(|(at, _)| *at);
        all.into_iter().map(|(_, i)| i.command).collect()
    }

    /// How many more uses it takes until there are tips.
    pub fn until_tips(&self) -> u32 {
        ENOUGH.saturating_sub(self.counts.values().chain(self.hotkeys.values()).sum())
    }

    /// A few commands that are not in use, and what they are good for. Others every day.
    pub fn tips(&self, today: u32) -> Vec<(&'static Info, &'static str)> {
        if self.until_tips() > 0 {
            return vec![];
        }
        let unused = |name| [&self.counts, &self.hotkeys].iter().all(|all| all.get(name).is_none_or(|&n| n == 0));
        let all: Vec<_> = TIPS.iter().filter(|t| unused(t.0)).filter_map(|t| Some((COMMANDS.iter().find(|i| i.setting == t.0)?, t.1))).collect();
        let days = all.len().div_ceil(TIPS_SHOWN).max(1);
        all.chunks(TIPS_SHOWN).nth(today as usize % days).unwrap_or_default().to_vec()
    }

    pub fn parse(text: &str) -> Self {
        let count = |l: &str| {
            let (name, count) = l.split_once(' ')?;
            let info = COMMANDS.iter().find(|i| i.setting == name && i.group == Group::Main)?;
            Some((info.setting, count.trim().parse::<u32>().ok()?.min(MOST)))
        };
        let (hotkeys, counts): (Vec<_>, Vec<_>) = text.lines().partition(|l| l.starts_with(HOTKEY));
        let hotkeys = hotkeys.iter().filter_map(|l| count(l.strip_prefix(HOTKEY)?)).collect();
        Self { counts: counts.into_iter().filter_map(count).collect(), hotkeys, changed: false }
    }
}

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.counts.iter().filter(|(_, &n)| n > 0).try_for_each(|(name, n)| writeln!(f, "{name} {n}"))?;
        self.hotkeys.iter().try_for_each(|(name, n)| writeln!(f, "{HOTKEY}{name} {n}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(all: &[(Command, u32)]) -> Usage {
        let mut usage = Usage::default();
        all.iter().for_each(|&(c, n)| (0..n).for_each(|_| usage.add(c)));
        usage
    }

    #[test]
    fn the_most_used_come_first_in_the_usual_order() {
        let usage = used(&[(Command::Grid, 9), (Command::Input, 4), (Command::Scroll, 5), (Command::Mouse, 2), (Command::SnapLeft, 20)]);
        assert_eq!(usage.top(2), used(&[(Command::Scroll, 9), (Command::Grid, 5)]).top(2), "the same places whichever leads");
        assert_eq!(usage.top(9).len(), 3, "neither rare ones nor those of other lists");
        assert!(usage.top(0).is_empty());
    }

    #[test]
    fn every_command_has_a_tip() {
        let main = COMMANDS.iter().filter(|i| i.group == Group::Main);
        let mut names: Vec<_> = main.map(|i| i.setting).collect();
        let mut tips: Vec<_> = TIPS.iter().map(|t| t.0).collect();
        names.sort();
        tips.sort();
        assert_eq!(names, tips);
    }

    #[test]
    fn tips_are_about_what_is_not_used() {
        assert!(used(&[(Command::SelectText, 9)]).tips(0).is_empty(), "too early to tell");
        let usage = used(&[(Command::SelectText, 9), (Command::Repeat, 1)]);
        let names = |day| usage.tips(day).iter().map(|t| t.0.setting).collect::<Vec<_>>();
        assert_eq!(names(0), ["key_hints", "key_switch", "key_launch"]);
        let mut all: Vec<_> = (0..20).flat_map(names).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), TIPS.len() - 2, "each has its day");
        let everything: Vec<_> = COMMANDS.iter().map(|i| (i.command, 1)).collect();
        assert!(used(&everything).tips(3).is_empty());
    }

    #[test]
    fn hotkeys_count_for_tips_but_not_for_the_list() {
        let mut usage = used(&[(Command::Grid, 5)]);
        (0..400).for_each(|_| usage.add_hotkey(Command::Hints));
        assert_eq!((usage.until_tips(), usage.top(9)), (0, vec![Command::Grid]));
        let read = Usage::parse(&usage.to_string());
        assert_eq!(read.to_string(), usage.to_string());
        let all: Vec<_> = (0..20).flat_map(|day| read.tips(day)).map(|t| t.0.setting).collect();
        assert!(all.contains(&"key_scroll") && !all.contains(&"key_hints") && !all.contains(&"key_grid"));
        usage.changed = false;
        usage.add_hotkey(Command::Hints);
        assert!(!usage.changed, "often enough to know");
    }

    #[test]
    fn new_habits_replace_old_ones() {
        let mut usage = used(&[(Command::Grid, 200)]);
        (0..250).for_each(|_| usage.add(Command::Scroll));
        assert_eq!(usage.top(1), [Command::Scroll]);
    }

    #[test]
    fn it_is_the_same_after_saving() {
        let usage = used(&[(Command::Grid, 4), (Command::Scroll, 3)]);
        let read = Usage::parse(&format!("{usage}nonsense\nkey_nothing 9\nkey_mouse x\n"));
        assert_eq!((read.to_string(), read.top(5)), (usage.to_string(), usage.top(5)));
    }
}
