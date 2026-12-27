//! The cheat sheet: every key on one screen, as they are set now. No Windows code.

use crate::commands::Group;
use crate::config::{Config, Hotkey};
use crate::input::{Key, Press};
use crate::layer::{Action, Map};

pub struct Section {
    pub title: String,
    /// Key and what it does.
    pub rows: Vec<(String, String)>,
}

impl Section {
    /// Lines it takes, with the title and an empty line after it.
    fn height(&self) -> usize {
        self.rows.len() + 2
    }
}

/// True for "?", also where the layout has something else on that key.
pub fn is_asked(p: &Press) -> bool {
    !p.repeat && ((p.key == Key::Slash && p.mods.shift) || (p.key == Key::Other && p.text == Some('?')))
}

/// While hints show, if typing searches at once.
const TYPING: [(&str, &str); 9] = [
    ("a-z", "Search by name"),
    ("Enter", "Click, with Shift right, with Ctrl double"),
    ("Shift+a-z", "Click by hint"),
    ("Ctrl+a-z", "Double-click by hint, links in a new tab"),
    ("Tab", "Double-click, right-click, drag; next match"),
    ("Space", "Read the text on the screen"),
    ("Arrows", "Choose a match, or go on in the app"),
    ("?", "This help"),
    ("Esc", "Close"),
];

pub fn sections(c: &Config) -> Vec<Section> {
    let section = |title: &str, rows: &[(&str, &str)]| Section {
        title: title.into(),
        rows: rows.iter().map(|&(k, t)| (k.into(), t.into())).collect(),
    };
    let hotkeys = [
        (Some(c.hotkey), "Show hints"),
        (c.leader, "Leader: all other commands"),
        (c.switch_hotkey, "Switch windows, twice: go back"),
        (c.scroll_hotkey, "Scroll"),
    ];
    let hotkeys = hotkeys.into_iter().filter_map(|(k, text)| Some((shown(k?), text.to_string())));
    let group = |title: String, group: Group| Section {
        title,
        rows: c.keys.group(group).map(|(info, key)| (key.to_string(), info.label.to_string())).collect(),
    };
    // The key that opens a group, as it is set now.
    let opens = |setting: &str| c.keys.iter().find(|(i, _)| i.setting == setting).map_or(' ', |(_, k)| k);
    let mut desktops = group(format!("Leader, {}: desktops", opens("key_desktops")), Group::Desktops);
    desktops.rows.push(("1-9".into(), "Go to that desktop".into()));
    desktops.rows.push(("Shift+1-9".into(), "Take this window there".into()));
    // In an order that makes columns of about the same height, or they would not fit on a small screen.
    let mut all = vec![
        Section { title: "Anywhere".into(), rows: hotkeys.collect() },
        section(
            "While hints show",
            if c.type_names { &TYPING } else { &[
                ("a-z", "Click"),
                ("Shift", "with the last letter: right-click"),
                ("Ctrl", "with the last letter: double-click, links in a new tab"),
                ("Tab", "Double-click, right-click, drag"),
                ("/", "Search by name"),
                ("Space", "Read the text on the screen"),
                ("Arrows", "Close, and go on in the app"),
                ("?", "This help"),
                ("Esc", "Close"),
            ] },
        ),
        section(
            "Scroll",
            &[("j k", "Down, up"), ("d u", "Page down, up"), ("h l", "Left, right"), ("g G", "Top, end"), ("Tab 1-9", "Another area")],
        ),
        section(
            "Grid",
            &[("q w e a s d z x c", "Zoom in"), ("Space", "Click"), ("m", "Go on with the mouse")],
        ),
        group("Leader".into(), Group::Main),
        group(format!("Leader, {}: windows", opens("key_windows")), Group::Windows),
        section(
            "Mouse",
            &[
                ("h j k l", "Move"),
                ("Shift Ctrl", "Move far, move a little"),
                ("Space", "Click"),
                ("Enter", "Click and leave"),
                ("d r c", "Double, right, middle click"),
                ("v", "Hold the button, let go"),
            ],
        ),
        desktops,
    ];
    let own = c.sequences.iter().map(|s| (s.key.to_string(), s.name.clone()));
    if !c.sequences.is_empty() {
        all.push(Section { title: "Leader: your sequences".into(), rows: own.collect() });
    }
    if c.layer {
        all.push(layer(&c.layer_keys));
    }
    all
}

/// Keys that do the same share a line, and so do all function keys.
fn layer(map: &Map) -> Section {
    let mut rows = vec![("tap".to_string(), "Esc".to_string())];
    let mut functions: Vec<(String, String)> = vec![];
    for (key, action) in map.iter() {
        let text = match action {
            Action::Google => "Google the selection".into(),
            Action::Layout => "Fix the layout of the selection".into(),
            Action::Keys(k) => shown(k),
        };
        if matches!(action, Action::Keys(k) if (0x70..=0x87).contains(&k.vk) && text.len() <= 3) {
            functions.push((key, text));
        } else if let Some(row) = rows.iter_mut().find(|r| r.1 == text) {
            row.0 += &format!(" {key}");
        } else {
            rows.push((key, text));
        }
    }
    if let [first, .., last] = &functions[..] {
        rows.push((format!("{} .. {}", first.0, last.0), format!("{} .. {}", first.1, last.1)));
    } else {
        rows.append(&mut functions);
    }
    rows.push(("insert".into(), "The usual CapsLock".into()));
    Section { title: "CapsLock, held".into(), rows }
}

/// "ctrl+space" -> "Ctrl+Space"
pub fn shown(key: Hotkey) -> String {
    let upper = |part: &str| {
        let mut c = part.chars();
        c.next().map_or(String::new(), |first| first.to_uppercase().chain(c).collect())
    };
    key.to_string().split('+').map(upper).collect::<Vec<_>>().join("+")
}

/// Spreads the sections over at most `most` columns, in order and as evenly as that allows.
pub fn columns(sections: Vec<Section>, most: usize) -> Vec<Vec<Section>> {
    let heights: Vec<_> = sections.iter().map(Section::height).collect();
    let count = |limit: usize| {
        let (mut columns, mut used) = (1, 0);
        for h in &heights {
            if used + h > limit {
                columns += 1;
                used = 0;
            }
            used += h;
        }
        columns
    };
    let longest = heights.iter().copied().max().unwrap_or(0);
    let limit = (longest..).find(|&l| count(l) <= most.max(1)).unwrap_or(longest);
    let (mut out, mut used) = (vec![vec![]], 0);
    for s in sections {
        if used + s.height() > limit {
            out.push(vec![]);
            used = 0;
        }
        used += s.height();
        out.last_mut().expect("never empty").push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::COMMANDS;

    #[test]
    fn every_command_is_there_with_the_key_that_is_set() {
        let (c, _) = Config::parse("key_hints = e\nkey_windows = q\nscroll_hotkey = none");
        let all = sections(&c);
        let rows: Vec<_> = all.iter().flat_map(|s| &s.rows).collect();
        for i in COMMANDS {
            assert!(rows.iter().any(|r| r.1 == i.label), "{}", i.label);
        }
        assert!(rows.contains(&&("e".to_string(), "Click with a hint".to_string())));
        assert!(all.iter().any(|s| s.title == "Leader, q: windows"));
        assert_eq!(all[0].rows.len(), 3, "a hotkey that is off is left out");
        assert_eq!(all[0].rows[1].0, "Ctrl+Space");
    }

    #[test]
    fn the_layer_is_there_when_it_is_on() {
        let titles = |c: &Config| sections(c).iter().map(|s| s.title.clone()).collect::<Vec<_>>();
        assert!(!titles(&Config::default()).contains(&"CapsLock, held".to_string()));
        let (c, _) = Config::parse("layer = on");
        let rows = sections(&c).pop().unwrap().rows;
        for (key, text) in [("h a", "Left"), ("q", "Ctrl+W"), ("1 .. =", "F1 .. F12"), ("g", "Google the selection")] {
            assert!(rows.contains(&(key.into(), text.into())), "{key} in {rows:?}");
        }
    }

    #[test]
    fn sections_stay_whole_and_in_order() {
        let all = sections(&Config::parse("layer = on").0);
        let titles: Vec<_> = all.iter().map(|s| s.title.clone()).collect();
        let split = columns(all, 4);
        assert!(split.len() <= 4 && split.iter().all(|c| !c.is_empty()));
        let tallest = split.iter().map(|c| c.iter().map(Section::height).sum::<usize>()).max().unwrap();
        assert!(tallest <= 32, "{tallest} lines are too many for a small screen");
        assert_eq!(split.iter().flatten().map(|s| s.title.clone()).collect::<Vec<_>>(), titles);
    }
}
