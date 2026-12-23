//! Remembers which hint letters an item had, so it gets the same ones next time. Pure logic.
//! Items are kept as checksums, never by name: names can be private.

use crate::hints::leaves;
use crate::model::{Element, Find};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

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
}

struct Known {
    label: String,
    seen: u32,
}

impl Letters {
    /// A label for each element, the one it had before if possible.
    pub fn assign(&mut self, app: &str, find: Find, elements: &[Element], alphabet: &str) -> Vec<String> {
        let (n, letters) = (elements.len(), alphabet.chars().count());
        let set = self.sets.entry(format!("{app} {find:?}")).or_default();
        self.clock += 1;
        let few = n <= letters;
        if !few && !(n..=2 * n).contains(&set.size) {
            set.size = size_for(n, letters);
        }
        let pool = leaves(if few { letters } else { set.size }, alphabet);
        let known = if few { &mut set.few } else { &mut set.many };
        let place: HashMap<&str, usize> = pool.iter().enumerate().map(|(i, l)| (l.as_str(), i)).collect();
        let keys = keys(elements);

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
        let labels: Vec<String> = chosen.into_iter().map(|c| pool[c.expect("enough for all")].clone()).collect();
        for (key, label) in keys.into_iter().zip(&labels) {
            known.insert(key, Known { label: label.clone(), seen: self.clock });
        }
        forget(known, KEPT);
        if self.sets.len() > SETS {
            let last_use = |s: &Set| s.few.values().chain(s.many.values()).map(|k| k.seen).max();
            let oldest = self.sets.iter().min_by_key(|(_, s)| last_use(s)).map(|(name, _)| name.clone());
            oldest.map(|name| self.sets.remove(&name));
        }
        labels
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

/// Tells items apart by name and type. Of several equal ones, by which of them it is.
fn keys(elements: &[Element]) -> Vec<u64> {
    let mut seen = HashSet::new();
    let mut count: HashMap<u64, u64> = HashMap::new();
    let key = |e: &Element| {
        let first = checksum(without_counter(&e.name).chain(e.kind.to_le_bytes()));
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
        let item = |name| Element { rect: Rect::new(0, 0, 9, 9), name, kind: 0, invokable: true, opens_menu: false };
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
