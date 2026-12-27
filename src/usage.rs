//! Which commands are used most, so the list after the leader key can begin with them. No Windows code.

use crate::commands::{Command, Group, COMMANDS};
use std::collections::BTreeMap;
use std::fmt;

/// Used less often than this, a command is not a habit yet.
const FEWEST: u32 = 3;
/// Beyond this all counts are halved, so what is used now wins over what was used long ago.
const MOST: u32 = 300;

#[derive(Default)]
pub struct Usage {
    /// By the name of the setting for its key.
    counts: BTreeMap<&'static str, u32>,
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

    /// The `most` that are used most. In the order of the whole list, or they would swap places all the time.
    pub fn top(&self, most: usize) -> Vec<Command> {
        let count = |setting| self.counts.get(setting).copied().unwrap_or(0);
        let mut all: Vec<_> = COMMANDS.iter().enumerate().filter(|(_, i)| count(i.setting) >= FEWEST).collect();
        all.sort_by_key(|(at, i)| (std::cmp::Reverse(count(i.setting)), *at));
        all.truncate(most);
        all.sort_by_key(|(at, _)| *at);
        all.into_iter().map(|(_, i)| i.command).collect()
    }

    pub fn parse(text: &str) -> Self {
        let line = |l: &str| {
            let (name, count) = l.split_once(' ')?;
            let info = COMMANDS.iter().find(|i| i.setting == name && i.group == Group::Main)?;
            Some((info.setting, count.trim().parse::<u32>().ok()?.min(MOST)))
        };
        Self { counts: text.lines().filter_map(line).collect(), changed: false }
    }
}

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.counts.iter().filter(|(_, &n)| n > 0).try_for_each(|(name, n)| writeln!(f, "{name} {n}"))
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
