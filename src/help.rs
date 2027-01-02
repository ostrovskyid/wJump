//! The cheat sheet: every key on one screen, as they are set now. No Windows code.

use crate::commands::{Command, Group};
use crate::dock::Shown;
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
const TYPING: [(&str, &str); 10] = [
    ("a-z", "Search by name"),
    ("Enter", "Click, with Shift right, with Ctrl double"),
    ("Shift+a-z", "Click by hint"),
    ("Ctrl+a-z", "Double-click by hint, links in a new tab"),
    ("Tab", "Double-click, right-click, drag; next match"),
    ("Space", "Read the text on the screen"),
    ("Arrows", "Choose a match, or go on in the app"),
    ("'", "While held: hide the hints"),
    ("?", "This help"),
    ("Esc", "Close"),
];

/// Commands that share a line, or the sheet would not fit on a small screen.
const TOGETHER: [(&[Command], &str); 21] = [
    (&[Command::Palette, Command::Launcher], "Find a window or action, start an app"),
    (&[Command::Hover, Command::MiddleClick], "Move the mouse to an item, middle-click"),
    (&[Command::Copy, Command::CopyLink], "Copy the text of an item, the address of a link"),
    (&[Command::CopyCode, Command::Clipboard], "Copy a login code, paste something copied before"),
    (&[Command::Back, Command::Waiting], "Go back to the last window or field, to the app that wants you"),
    (&[Command::Now, Command::HiddenIcons, Command::Taskbar], "Status on the dock, icons next to the clock, hidden taskbar"),
    (&[Command::Controls, Command::Today, Command::Load], "Control panel, the day, what needs processor and memory"),
    (&[Command::Notifications, Command::History], "Click in a notification, in the last ones"),
    (&[Command::FocusLeft, Command::FocusDown, Command::FocusUp, Command::FocusRight], "Go to the window left, below, above, right"),
    (&[Command::SnapLeft, Command::SnapRight], "Left half, right half"),
    (&[Command::TopLeft, Command::TopRight, Command::BottomLeft, Command::BottomRight], "Quarter: top left, right, bottom left, right"),
    (&[Command::LeftThird, Command::MiddleThird, Command::RightThird], "Left, middle, right third"),
    (&[Command::NextScreen, Command::FillNextScreen], "Move to the other screen, maximize there"),
    (&[Command::SwapScreens, Command::FocusScreen], "Swap windows with the other screen, go there"),
    (&[Command::SaveScene, Command::Scene], "Save where all windows are, put them back"),
    (&[Command::DesktopLeft, Command::DesktopRight], "Go to the desktop on the left, right"),
    (&[Command::TakeLeft, Command::TakeRight], "Take this window to the left, right"),
    (&[Command::AddDesktop, Command::CloseDesktop], "New desktop, close this one"),
    (&[Command::VolumeDown, Command::VolumeUp], "Quieter, louder"),
    (&[Command::PreviousTrack, Command::NextTrack], "Previous track, next track"),
    (&[Command::PlayPause, Command::Mute], "Play or pause, sound off or on"),
];
/// Their lists have a section each, whose title has the key.
const LISTS: [Command; 3] = [Command::Windows, Command::Desktops, Command::Sound];

fn commands(c: &Config, group: Group) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = vec![];
    for (info, key) in c.keys.group(group).filter(|(i, _)| !LISTS.contains(&i.command)) {
        let text = TOGETHER.iter().find(|t| t.0.contains(&info.command)).map_or(info.label, |t| t.1);
        match rows.iter_mut().find(|r| r.1 == text) {
            Some(row) => row.0 += &format!(" {key}"),
            None => rows.push((key.to_string(), text.to_string())),
        }
    }
    rows
}

const LAUNCH: &str = "Start an app";

pub fn sections(c: &Config) -> Vec<Section> {
    let section = |title: &str, rows: &[(&str, &str)]| Section {
        title: title.into(),
        rows: rows.iter().map(|&(k, t)| (k.into(), t.into())).collect(),
    };
    let with_alt = c.switch_hotkey.is_some_and(|k| k.alt);
    let hotkeys = [
        (Some(c.hotkey), "Show hints"),
        (c.leader, "Leader: all other commands"),
        (c.switch_hotkey, if with_alt { "Switch windows, again: go on" } else { "Switch windows, twice: go back" }),
        (c.launch_hotkey, LAUNCH),
        (c.scroll_hotkey, "Scroll"),
    ];
    let hotkeys = hotkeys.into_iter().filter_map(|(k, text)| {
        let win = (text == LAUNCH && c.launch_win).then(|| "Win".to_string());
        let keys: Vec<_> = win.into_iter().chain(k.map(shown)).collect();
        (!keys.is_empty()).then(|| (keys.join(" "), text.to_string()))
    });
    let group = |title: String, group: Group| Section {
        title,
        rows: commands(c, group),
    };
    // The key that opens a group, as it is set now.
    let opens = |setting: &str| c.keys.iter().find(|(i, _)| i.setting == setting).map_or(' ', |(_, k)| k);
    let mut desktops = group(format!("Leader, {}: desktops", opens("key_desktops")), Group::Desktops);
    let direct = c.desktop_keys.hotkey(1).map_or(String::new(), |k| format!(", as {}-9", shown(k)));
    desktops.rows.push(("1-9".into(), format!("Go to that desktop{direct}")));
    desktops.rows.push(("Shift+1-9".into(), "Take this window there".into()));
    let mut list = vec![("a-z", "Go to that window"), ("Shift+a-z", "Close it"), ("1-9 a-z", "Send it to that desktop")];
    if c.alt_tab {
        list.push(("Alt+Tab", "Opens the list, too"));
    }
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
                ("'", "While held: hide the hints"),
                ("?", "This help"),
                ("Esc", "Close"),
            ] },
        ),
        section(
            "Grid",
            &[("q w e a s d z x c", "Zoom in"), ("Space", "Click"), ("m", "Go on with the mouse")],
        ),
        desktops,
        group("Leader".into(), Group::Main),
        group(format!("Leader, {}: windows", opens("key_windows")), Group::Windows),
        section("List of windows", &list),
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
        section(
            "Scroll",
            &[("j k h l", "Down, up, left, right"), ("d u g G", "Page down, up, top, end"), ("Tab 1-9", "Another area")],
        ),
        group(format!("Leader, {}: sound", opens("key_sound")), Group::Sound),
    ];
    if c.dock != Shown::Never {
        all.push(section(
            "Leader: the dock",
            &[
                ("1-9", "Go to that window, with Shift its menu"),
                ("Tab h l", "Walk along it, with Shift move the item"),
                ("Tab Enter", "Open the item, with Shift its menu"),
            ],
        ));
    }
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

    #[test]
    fn every_command_is_there_with_the_key_that_is_set() {
        let (c, _) = Config::parse("key_hints = e\nkey_windows = q\nscroll_hotkey = none");
        let all = sections(&c);
        let rows: Vec<_> = all.iter().flat_map(|s| &s.rows).collect();
        for (i, key) in c.keys.iter().filter(|(i, _)| !LISTS.contains(&i.command)) {
            let text = TOGETHER.iter().find(|t| t.0.contains(&i.command)).map_or(i.label, |t| t.1);
            assert!(rows.iter().any(|r| r.1 == text && r.0.split(' ').any(|k| k == key.to_string())), "{}", i.label);
        }
        assert!(rows.contains(&&("h j k l".to_string(), "Go to the window left, below, above, right".to_string())));
        assert!(rows.contains(&&("e".to_string(), "Click with a hint".to_string())));
        assert!(all.iter().any(|s| s.title == "Leader, q: windows"));
        assert_eq!(all[0].rows.len(), 4, "a hotkey that is off is left out");
        assert_eq!(all[0].rows[1].0, "Ctrl+Space");
        let launch = |file: &str| sections(&Config::parse(file).0)[0].rows.iter().find(|r| r.1 == LAUNCH).map(|r| r.0.clone());
        assert_eq!(launch("launch_win = on").unwrap(), "Win Ctrl+Shift+Space");
        assert_eq!(launch("launch_win = on\nlaunch_hotkey = none").unwrap(), "Win");
        assert_eq!(launch("launch_hotkey = none"), None);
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
        let all = sections(&Config::parse("layer = on\nalt_tab = on\ndock = on").0);
        let titles: Vec<_> = all.iter().map(|s| s.title.clone()).collect();
        let split = columns(all, 4);
        assert!(split.len() <= 4 && split.iter().all(|c| !c.is_empty()));
        let tallest = split.iter().map(|c| c.iter().map(Section::height).sum::<usize>()).max().unwrap();
        assert!(tallest <= 32, "{tallest} lines are too many for a small screen: {:?}", split.iter().map(|c| c.iter().map(|s| (&s.title, s.height())).collect::<Vec<_>>()).collect::<Vec<_>>());
        assert_eq!(split.iter().flatten().map(|s| s.title.clone()).collect::<Vec<_>>(), titles);
    }
}
