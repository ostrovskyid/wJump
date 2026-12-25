//! Remembers which hint letters an item had, so it gets the same ones next time. Pure logic.
//! Items are kept as checksums, never by name: names can be private.

use crate::hints::leaves;
use crate::model::{Element, Find};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

/// With fewer letters than this the others would get very long labels.
const FEWEST: usize = 4;
/// Items remembered for each app and kind of scan, and written to the file.
const KEPT: usize = 3000;
const SAVED: usize = 600;
const SETS: usize = 50;

#[derive(Default)]
pub struct Letters {
    /// By app and kind of scan.
    sets: HashMap<String, Set>,
    /// Counts uses, to tell what was seen last.
    clock: u32,
    /// Something was learned since `saved` was called.
    pub changed: bool,
}

#[derive(Default)]
struct Set {
    /// How many labels to share out once one letter each is not enough. It stays the same while the
    /// number of items goes up and down a little: another number means other labels.
    size: usize,
    /// Labels in windows with few items, and in those with many. They have different lengths.
    few: HashMap<u64, Known>,
    many: HashMap<u64, Known>,
    /// The keys the user gave to items: letters or numbers. By name and type alone.
    fixed: HashMap<u64, char>,
}

struct Known {
    label: String,
    seen: u32,
}

impl Letters {
    /// A label for each element, the one it had before if possible.
    pub fn assign(&mut self, app: &str, find: Find, elements: &[Element], alphabet: &str) -> Vec<String> {
        let set = self.sets.entry(format!("{app} {find:?}")).or_default();
        self.clock += 1;
        let keys = keys(elements);
        // No other label may begin with a letter that is given away, also while its item is not there:
        // the others would get different labels each time it comes and goes.
        let left: String = alphabet.chars().filter(|c| !set.fixed.values().any(|k| k == c)).collect();
        // Fewer than two are only left if other hint letters were chosen since.
        let enough = left.chars().count() >= 2;
        let given = |item: Option<u64>| {
            let c = set.fixed.get(&item?).filter(|&&c| enough || !alphabet.contains(c))?;
            Some(c.to_string())
        };
        let mut labels: Vec<Option<String>> = if set.fixed.is_empty() {
            vec![None; keys.len()]
        } else {
            unique(elements).into_iter().map(given).collect()
        };
        let alphabet = if enough { &left } else { alphabet };
        let keys: Vec<u64> = keys.into_iter().zip(&labels).filter(|(_, l)| l.is_none()).map(|(k, _)| k).collect();
        let (n, letters) = (keys.len(), alphabet.chars().count());
        let few = n <= letters;
        if !few && !(n..=2 * n).contains(&set.size) {
            set.size = size_for(n, letters);
        }
        let pool = leaves(if few { letters } else { set.size }, alphabet);
        let known = if few { &mut set.few } else { &mut set.many };
        let place: HashMap<&str, usize> = pool.iter().enumerate().map(|(i, l)| (l.as_str(), i)).collect();

        let mut taken = vec![false; pool.len()];
        let mut chosen: Vec<Option<usize>> = keys
            .iter()
            .map(|key| {
                let i = *place.get(known.get(key)?.label.as_str())?;
                (!std::mem::replace(&mut taken[i], true)).then_some(i)
            })
            .collect();
        if chosen.iter().any(Option::is_none) {
            // New items get letters nobody had, then those of items not seen for the longest time.
            // With few items there are not enough letters for that, so the best ones come first.
            let mut last_use = vec![0; pool.len()];
            for k in known.values().filter(|_| !few) {
                if let Some(&i) = place.get(k.label.as_str()) {
                    last_use[i] = k.seen.max(last_use[i]);
                }
            }
            let mut free: Vec<usize> = (0..pool.len()).filter(|&i| !taken[i]).collect();
            free.sort_by_key(|&i| (last_use[i], i));
            let mut free = free.into_iter();
            chosen.iter_mut().filter(|c| c.is_none()).for_each(|c| *c = free.next());
            self.changed = true;
        }
        let mut chosen = chosen.into_iter().map(|c| pool[c.expect("enough for all")].clone());
        for (key, open) in keys.into_iter().zip(labels.iter_mut().filter(|l| l.is_none())) {
            let label = chosen.next().expect("one for each");
            known.insert(key, Known { label: label.clone(), seen: self.clock });
            *open = Some(label);
        }
        forget(known, KEPT);
        if self.sets.len() > SETS {
            let last_use = |s: &Set| s.few.values().chain(s.many.values()).map(|k| k.seen).max();
            // What the user chose is never forgotten.
            let sets = self.sets.iter().filter(|(_, s)| s.fixed.is_empty());
            let oldest = sets.min_by_key(|(_, s)| last_use(s)).map(|(name, _)| name.clone());
            oldest.map(|name| self.sets.remove(&name));
        }
        labels.into_iter().flatten().collect()
    }

    /// Gives the item at `index` a key that is always its label, or takes it away again.
    pub fn fix(&mut self, app: &str, find: Find, elements: &[Element], index: usize, key: Option<char>, alphabet: &str) -> Result<(), &'static str> {
        if elements[index].outside {
            return Err("Only items of the active window can have a key");
        }
        if key.is_some() && unique(elements)[index].is_none() {
            return Err("Another item here has the same name, so this one can't have a key");
        }
        let item = name_and_type(&elements[index]);
        let set = self.sets.entry(format!("{app} {find:?}")).or_default();
        let mut fixed = set.fixed.clone();
        fixed.remove(&item);
        if let Some(key) = key {
            fixed.retain(|_, k| *k != key);
            fixed.insert(item, key);
        }
        let left = alphabet.chars().filter(|c| !fixed.values().any(|k| k == c)).count();
        if key.is_some_and(|k| alphabet.contains(k)) && left < FEWEST {
            return Err("Too few letters are left for the other hints. Use a number");
        }
        set.fixed = fixed;
        self.changed = true;
        Ok(())
    }

    pub fn parse(text: &str) -> Self {
        let mut all = Self::default();
        let mut set = None;
        for line in text.lines() {
            if let Some((name, size)) = line.strip_prefix('[').and_then(|l| l.rsplit_once("] ")) {
                let s = all.sets.entry(name.into()).or_default();
                s.size = size.parse().unwrap_or(0);
                set = Some(s);
                continue;
            }
            let parts: Vec<_> = line.split(' ').collect();
            let (Some(set), [kind, key, label, seen]) = (&mut set, &parts[..]) else { continue };
            let (Ok(key), Ok(seen)) = (u64::from_str_radix(key, 16), seen.parse()) else { continue };
            if *kind == "3" {
                set.fixed.extend(label.chars().next().map(|c| (key, c)));
                continue;
            }
            let known = if *kind == "1" { &mut set.few } else { &mut set.many };
            known.insert(key, Known { label: label.to_string(), seen });
            all.clock = all.clock.max(seen);
        }
        all
    }

    /// What to write to the file.
    pub fn saved(&mut self) -> String {
        self.changed = false;
        let mut out = String::new();
        for (name, set) in &self.sets {
            let _ = writeln!(out, "[{name}] {}", set.size);
            let mut fixed: Vec<_> = set.fixed.iter().collect();
            fixed.sort();
            for (key, c) in fixed {
                let _ = writeln!(out, "3 {key:x} {c} 0");
            }
            for (kind, known) in [(1, &set.few), (2, &set.many)] {
                let mut newest: Vec<_> = known.iter().collect();
                newest.sort_by_key(|(key, k)| (u32::MAX - k.seen, **key));
                for (key, k) in newest.into_iter().take(SAVED) {
                    let _ = writeln!(out, "{kind} {key:x} {} {}", k.label, k.seen);
                }
            }
        }
        out
    }
}

/// In large steps, so windows with about as many items share their labels. All labels of two letters
/// are one of the steps: with more, some would get longer without need.
fn size_for(n: usize, letters: usize) -> usize {
    let mut size = letters;
    while size < n {
        let next = size + size / 2 + 1;
        size = if size < letters * letters { next.min(letters * letters) } else { next };
    }
    size
}

/// Drops what was not seen for the longest time.
fn forget(known: &mut HashMap<u64, Known>, most: usize) {
    if known.len() > most {
        let mut seen: Vec<_> = known.values().map(|k| k.seen).collect();
        seen.sort_unstable();
        let oldest = seen[seen.len() - most / 2];
        known.retain(|_, k| k.seen >= oldest);
    }
}

fn name_and_type(e: &Element) -> u64 {
    checksum(without_counter(&e.name).chain(e.kind.to_le_bytes()))
}

/// Items by name and type. None for those that have the same as another one: which of them is which
/// changes when one goes away, and a key that is known by heart would click the wrong one. Also None
/// outside the active window: a key belongs to an app, and another one can have an item of that name.
fn unique(elements: &[Element]) -> Vec<Option<u64>> {
    let all: Vec<u64> = elements.iter().map(name_and_type).collect();
    let mut count: HashMap<u64, usize> = HashMap::new();
    for (&item, _) in all.iter().zip(elements).filter(|(_, e)| !e.outside) {
        *count.entry(item).or_default() += 1;
    }
    let only = |(item, e): (u64, &Element)| (!e.outside && count[&item] == 1).then_some(item);
    all.into_iter().zip(elements).map(only).collect()
}

/// Tells items apart by name and type. Of several equal ones, by which of them it is.
fn keys(elements: &[Element]) -> Vec<u64> {
    let mut seen = HashSet::new();
    let mut count: HashMap<u64, u64> = HashMap::new();
    let key = |e: &Element| {
        let first = name_and_type(e);
        let n = count.entry(first).or_default();
        *n += 1;
        let mut key = first.wrapping_add((*n - 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        while !seen.insert(key) {
            key = key.wrapping_add(1);
        }
        key
    };
    elements.iter().map(key).collect()
}

/// "Inbox (3)" is the same item as "Inbox (4)".
fn without_counter(name: &str) -> impl Iterator<Item = u8> + '_ {
    let mut rest = name;
    std::iter::from_fn(move || {
        while let Some(inside) = rest.strip_prefix('(') {
            let after = inside.trim_start_matches(|c: char| c.is_ascii_digit() || c == '+');
            match after.strip_prefix(')') {
                Some(after) if inside.starts_with(|c: char| c.is_ascii_digit()) => rest = after,
                _ => break,
            }
        }
        let c = rest.chars().next()?;
        rest = &rest[c.len_utf8()..];
        Some(c)
    })
    .flat_map(|c| (c as u32).to_le_bytes())
}

/// To recognise a text without keeping it.
pub fn checksum_of(text: &str) -> u64 {
    checksum(text.bytes())
}

/// FNV-1a. It has to stay the same between versions, because it is in the file.
fn checksum(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rect;

    const ABC: &str = "SADFJKLEWCMPGH";

    fn items(names: impl IntoIterator<Item = String>) -> Vec<Element> {
        let item = |name| Element { rect: Rect::new(0, 0, 9, 9), name, kind: 0, invokable: true, opens_menu: false, outside: false };
        names.into_iter().map(item).collect()
    }
    fn numbered(from: usize, to: usize) -> Vec<Element> {
        items((from..to).map(|i| format!("item {i}")))
    }
    /// How many of these items have the same label in both.
    fn same(a: &[String], b: &[String]) -> usize {
        a.iter().zip(b).filter(|(a, b)| a == b).count()
    }

    #[test]
    fn labels_are_unique_and_never_start_with_each_other() {
        let mut l = Letters::default();
        for abc in [ABC, "ASDF"] {
            for (from, to) in [(0, 0), (0, 5), (3, 40), (0, 200), (100, 320), (0, 14), (0, 1500), (7, 60)] {
                let mut labels = l.assign("app", Find::Clickable, &numbered(from, to), abc);
                assert_eq!(labels.len(), to - from);
                labels.sort();
                assert!(labels.windows(2).all(|w| !w[1].starts_with(w[0].as_str())), "{from}..{to}");
            }
        }
    }

    #[test]
    fn few_items_get_the_best_letters_first() {
        assert_eq!(Letters::default().assign("app", Find::Clickable, &numbered(0, 3), ABC), ["S", "A", "D"]);
    }

    #[test]
    fn items_keep_their_letters_when_others_come_and_go() {
        let mut l = Letters::default();
        let before = l.assign("app", Find::Clickable, &numbered(0, 100), ABC);
        // Ten are gone from the start, twenty are new at the end.
        assert_eq!(same(&before[10..], &l.assign("app", Find::Clickable, &numbered(10, 120), ABC)), 90);
        // A dialog of the same app, and back.
        let dialog = l.assign("app", Find::Clickable, &numbered(500, 505), ABC);
        assert!(dialog.iter().all(|d| d.len() == 1));
        assert_eq!(l.assign("app", Find::Clickable, &numbered(0, 100), ABC), before);
        assert_eq!(l.assign("app", Find::Clickable, &numbered(500, 505), ABC), dialog);
        // A dialog with many items, and back.
        l.assign("app", Find::Clickable, &numbered(700, 740), ABC);
        assert_eq!(l.assign("app", Find::Clickable, &numbered(0, 100), ABC), before);
        // Another app has its own.
        assert_eq!(l.assign("other", Find::Clickable, &numbered(0, 3), ABC), ["S", "A", "D"]);
    }

    #[test]
    fn a_counter_in_the_name_changes_nothing() {
        let mut l = Letters::default();
        let of = |l: &mut Letters, names: [&str; 3]| l.assign("app", Find::Clickable, &items(names.map(String::from)), ABC);
        let before = of(&mut l, ["Home", "Inbox (3)", "Inbox (old)"]);
        let after = of(&mut l, ["Inbox (99+)", "Inbox (old)", "Home"]);
        assert_eq!([&after[2], &after[0], &after[1]], [&before[0], &before[1], &before[2]]);
        of(&mut l, ["(", "()", "(1"]);
    }

    #[test]
    fn letters_survive_a_restart_and_no_name_is_written() {
        let mut l = Letters::default();
        let (few, many) = (l.assign("app", Find::Clickable, &numbered(3, 9), ABC), l.assign("app", Find::Clickable, &numbered(0, 300), ABC));
        assert!(l.changed);
        let text = l.saved();
        assert!(!l.changed && !text.contains("item"));
        let mut l = Letters::parse(&text);
        assert_eq!(l.assign("app", Find::Clickable, &numbered(0, 300), ABC), many);
        assert_eq!(l.assign("app", Find::Clickable, &numbered(3, 9), ABC), few);
        assert!(!l.changed, "nothing new was learned");
        Letters::parse("junk\n1 2\n[x\n[app Clickable] many\n1 zz A 1\n1 a b c d");
    }

    #[test]
    fn an_item_keeps_the_key_it_was_given() {
        let mut l = Letters::default();
        let of = |l: &mut Letters, from, to| l.assign("app", Find::Clickable, &numbered(from, to), ABC);
        let fix = |l: &mut Letters, item, key| l.fix("app", Find::Clickable, &numbered(0, 100), item, key, ABC);
        let before = of(&mut l, 0, 100);
        // A number changes nothing else.
        fix(&mut l, 7, Some('1')).unwrap();
        let after = of(&mut l, 0, 100);
        assert_eq!((after[7].as_str(), same(&before, &after)), ("1", 99));
        // With a letter no other label begins with it, also in a window without that item.
        fix(&mut l, 8, Some('S')).unwrap();
        for (from, to) in [(0, 100), (20, 100), (20, 25), (0, 10)] {
            let mut labels = of(&mut l, from, to);
            if from == 0 {
                assert_eq!((labels[7].as_str(), labels[8].as_str()), ("1", "S"));
            }
            labels.sort();
            assert!(labels.windows(2).all(|w| !w[1].starts_with(w[0].as_str())));
            assert_eq!(labels.iter().filter(|l| l.starts_with('S')).count(), (from == 0) as usize);
        }
        // It moves to another item, and survives a restart.
        fix(&mut l, 9, Some('1')).unwrap();
        let labels = of(&mut l, 0, 100);
        let mut l = Letters::parse(&l.saved());
        assert_eq!(of(&mut l, 0, 100), labels);
        assert_eq!(labels[9], "1");
        assert_ne!(labels[7], "1");
        // Taken away.
        fix(&mut l, 9, None).unwrap();
        fix(&mut l, 8, None).unwrap();
        assert!(!of(&mut l, 0, 100).contains(&"1".to_string()));
    }

    #[test]
    fn enough_letters_are_left_for_the_others() {
        let mut l = Letters::default();
        let items = numbered(0, 9);
        l.fix("app", Find::Clickable, &items, 0, Some('A'), "ASDFG").unwrap();
        assert!(l.fix("app", Find::Clickable, &items, 1, Some('S'), "ASDFG").is_err());
        l.fix("app", Find::Clickable, &items, 0, Some('S'), "ASDFG").unwrap();
        l.fix("app", Find::Clickable, &items, 1, Some('2'), "ASDFG").unwrap();
        l.fix("app", Find::Clickable, &items, 2, Some('Q'), "ASDFG").unwrap();
        // Other hint letters were chosen since.
        let labels = l.assign("app", Find::Clickable, &items, "SQDF");
        assert_eq!(labels[1], "2");
        assert_eq!((labels[0].as_str(), labels[2].as_str()), ("S", "Q"), "they keep theirs");
        assert!(labels[3..].iter().all(|l| !l.starts_with(['S', 'Q'])));
        // Not possible any more. The number and what is no hint letter still are.
        let labels = l.assign("app", Find::Clickable, &items, "SB");
        assert_eq!((labels[1].as_str(), labels[2].as_str()), ("2", "Q"));
        assert_eq!(labels.iter().collect::<HashSet<_>>().len(), 9);
    }

    #[test]
    fn a_key_never_goes_to_another_item_of_that_name() {
        let mut l = Letters::default();
        let of = |names: &[&str]| items(names.iter().map(|n| n.to_string()));
        let two = of(&["report (1).pdf", "report (2).pdf", "Save"]);
        assert!(l.fix("app", Find::Clickable, &two, 1, Some('1'), ABC).is_err());
        l.fix("app", Find::Clickable, &two, 2, Some('1'), ABC).unwrap();
        assert_eq!(l.assign("app", Find::Clickable, &two, ABC)[2], "1");
        // Now there are two, and it could be either.
        assert!(!l.assign("app", Find::Clickable, &of(&["Save", "x", "Save"]), ABC).contains(&"1".to_string()));
        // In another window it is another item, and does not count.
        let mut windows = of(&["Save", "x", "Save"]);
        windows[2].outside = true;
        assert_eq!(l.assign("app", Find::Clickable, &windows, ABC)[0], "1");
        assert!(l.fix("app", Find::Clickable, &windows, 2, Some('2'), ABC).is_err());
        assert!(!l.assign("app", Find::Clickable, &windows[1..], ABC).contains(&"1".to_string()));
        // It can be taken away also while there are two.
        l.fix("app", Find::Clickable, &of(&["Save", "x", "Save"]), 2, None, ABC).unwrap();
        assert!(!l.assign("app", Find::Clickable, &of(&["Save"]), ABC).contains(&"1".to_string()));
    }

    #[test]
    fn it_is_fast_and_does_not_grow_forever() {
        let mut l = Letters::default();
        for i in 0..20 {
            l.assign("app", Find::Clickable, &numbered(i * 1000, i * 1000 + 1500), ABC);
        }
        assert!(l.sets["app Clickable"].many.len() <= KEPT);
        let page = numbered(0, 1500);
        let start = std::time::Instant::now();
        l.assign("app", Find::Clickable, &page, ABC);
        println!("1500 items: {:?}", start.elapsed());
    }
}
