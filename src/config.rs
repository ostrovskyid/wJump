//! Settings and their file format: `name = value` lines. Pure logic, no Windows calls.
//! The settings window, the config file and import/export all use this one format.

use crate::commands::{Group, Keys};
use crate::dock::{self, Button, Edge, Names, Part, Shown, Style};
use crate::layer;
use crate::model::{BarPlace, ListPlace, Place};
use crate::select::By;
use crate::copied::Snippet;
use crate::links::Link;
use crate::sequence::Sequence;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual key code.
    pub vk: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub hotkey: Hotkey,
    pub scroll_hotkey: Option<Hotkey>,
    pub leader: Option<Hotkey>,
    /// So many of the most used commands come first in its list.
    pub leader_first: i32,
    pub switch_hotkey: Option<Hotkey>,
    pub launch_hotkey: Option<Hotkey>,
    /// Alt+Tab opens our list of windows instead of Windows' own.
    /// A tap on the Win key opens the launcher, too.
    pub launch_win: bool,
    pub alt_tab: bool,
    /// With 1 to 9: goes to that desktop.
    pub desktop_keys: DesktopKeys,
    pub keys: Keys,
    pub sequences: Vec<Sequence>,
    pub links: Vec<Link>,
    pub snippets: Vec<Snippet>,
    /// Keep what is copied: how many, for how many days, and not from these apps.
    pub clipboard_history: bool,
    pub clipboard_most: i32,
    pub clipboard_days: i32,
    pub clipboard_not_in: Vec<String>,
    /// The launcher finds files, too.
    pub find_files: bool,
    pub letters: String,
    pub font_size: i32,
    pub click_color: u32,
    pub double_color: u32,
    pub right_color: u32,
    pub drag_color: u32,
    pub text_color: u32,
    pub border_color: u32,
    pub hint_font: String,
    pub hint_bold: bool,
    pub hint_corners: i32,
    pub hint_opacity: i32,
    /// Around the letters, in pixels at 100%, as all sizes.
    pub hint_padding: i32,
    pub hint_border: i32,
    pub hint_shadow: bool,
    pub hint_lowercase: bool,
    pub hint_place: Place,
    pub outline_color: u32,
    pub outline_width: i32,
    pub outline_corners: i32,
    pub bar_place: BarPlace,
    pub list_place: ListPlace,
    pub bar_width: i32,
    pub bar_rows: i32,
    /// The same for the launcher and the palette, in the middle of the screen.
    pub launch_rows: i32,
    pub bar_font: String,
    pub bar_font_size: i32,
    pub bar_color: u32,
    pub bar_text_color: u32,
    pub bar_selected_color: u32,
    pub bar_corners: i32,
    pub bar_opacity: i32,
    pub bar_border: i32,
    pub bar_border_color: u32,
    /// Added to the font size for the height of a line.
    pub bar_spacing: i32,
    pub bar_shadow: bool,
    /// Keys in lists look like keys of a keyboard.
    pub bar_key_caps: bool,
    /// Icons of apps in lists of windows.
    pub bar_icons: bool,
    /// The bar with open windows at the top of the screen.
    /// Hides the taskbar of Windows for as long as wJump runs.
    pub hide_taskbar: bool,
    pub dock: Shown,
    pub dock_place: Edge,
    pub dock_height: i32,
    pub dock_style: Style,
    pub dock_names: Names,
    /// Names of pinned apps, as in the Start menu.
    pub dock_apps: Vec<String>,
    /// Icons next to the clock of the taskbar that are on the dock, by the start of their names.
    pub dock_tray: Vec<String>,
    pub dock_buttons: Vec<Button>,
    pub dock_left: Vec<Part>,
    pub dock_middle: Vec<Part>,
    pub dock_right: Vec<Part>,
    pub taskbar: bool,
    pub other_windows: bool,
    pub menus_in_search: bool,
    pub ocr_when_empty: bool,
    /// Letters typed over hints search by name; with Shift they choose a hint.
    pub type_names: bool,
    pub menu_hints: bool,
    pub select_by: By,
    pub scroll_step: i32,
    pub start_with_windows: bool,
    /// What keys do while CapsLock is held.
    pub layer: bool,
    pub layer_keys: layer::Map,
    /// Apps where wJump is off, such as "chrome" for chrome.exe.
    pub off_in: Vec<String>,
    pub apps: Vec<AppRules>,
}

/// Settings that differ in one app. They were checked when read.
#[derive(Clone, Debug, PartialEq)]
pub struct AppRules {
    app: String,
    lines: Vec<(String, String)>,
}

/// These work outside of any app.
const NOT_PER_APP: &[&str] = &[
    "hotkey", "scroll_hotkey", "leader", "leader_first", "switch_hotkey", "launch_hotkey", "launch_win", "alt_tab", "desktop_keys", "start_with_windows", "off_in", "clipboard_history", "clipboard_most", "clipboard_days", "clipboard_not_in", "layer", "layer_keys",
    "hide_taskbar", "dock", "dock_place", "dock_height", "dock_style", "dock_names", "dock_apps", "dock_buttons", "dock_tray", "dock_left", "dock_middle", "dock_right",
];

/// "Chrome.exe" -> "chrome"
fn parse_app(v: &str) -> Result<String, String> {
    let name = v.trim().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    if name.is_empty() || name.contains(['\\', '/', '[', ']', '=']) {
        return Err(format!("\"{v}\" should be a program name like chrome.exe"));
    }
    Ok(name.into())
}

const VK_SEMICOLON: u16 = 0xBA;
const VK_SPACE: u16 = 0x20;
const VK_QUOTE: u16 = 0xDE;
const VK_CAPSLOCK: u16 = 0x14;

impl Default for Config {
    fn default() -> Self {
        let key = |shift| Hotkey { ctrl: true, alt: false, shift, win: false, vk: VK_SEMICOLON };
        Self {
            hotkey: key(false),
            scroll_hotkey: Some(key(true)),
            leader: Some(Hotkey { vk: VK_SPACE, ..key(false) }),
            leader_first: 5,
            switch_hotkey: Some(Hotkey { vk: VK_QUOTE, ..key(false) }),
            launch_hotkey: Some(Hotkey { vk: VK_SPACE, ..key(true) }),
            launch_win: false,
            alt_tab: false,
            desktop_keys: DesktopKeys::Never,
            keys: Keys::default(),
            sequences: vec![],
            links: vec![],
            snippets: vec![],
            clipboard_history: false,
            clipboard_most: 200,
            clipboard_days: 7,
            clipboard_not_in: vec![],
            find_files: true,
            letters: "SADFJKLEWCMPGH".into(),
            font_size: 13,
            click_color: 0xFFDD57,
            double_color: 0x86EFAC,
            right_color: 0x93C5FD,
            drag_color: 0xFDBA74,
            text_color: 0x141414,
            border_color: 0x463C14,
            hint_font: "Consolas".into(),
            hint_bold: true,
            hint_corners: 0,
            hint_opacity: 100,
            hint_padding: 3,
            hint_border: 1,
            hint_shadow: false,
            hint_lowercase: false,
            hint_place: Place::TopLeft,
            outline_color: 0xFFDD57,
            outline_width: 1,
            outline_corners: 0,
            bar_place: BarPlace::Bottom,
            list_place: ListPlace::Center,
            bar_width: 460,
            bar_rows: 8,
            launch_rows: 15,
            bar_font: "Segoe UI".into(),
            bar_font_size: 14,
            bar_color: 0x1E2230,
            bar_text_color: 0xE8ECF8,
            bar_selected_color: 0x3B4A78,
            bar_corners: 0,
            bar_opacity: 100,
            bar_border: 1,
            bar_border_color: 0x3B4A78,
            bar_spacing: 12,
            bar_shadow: false,
            bar_key_caps: false,
            bar_icons: true,
            hide_taskbar: false,
            dock: Shown::Never,
            dock_place: Edge::Top,
            dock_height: 24,
            dock_style: Style::Modern,
            dock_names: Names::App,
            dock_apps: vec![],
            dock_tray: vec![],
            dock_buttons: vec![],
            dock_left: vec![Part::Apps, Part::Windows],
            dock_middle: vec![Part::Desktops],
            dock_right: vec![Part::Status, Part::Buttons, Part::Extensions, Part::Tray, Part::Language, Part::Clock],
            taskbar: true,
            other_windows: false,
            menus_in_search: true,
            ocr_when_empty: true,
            type_names: false,
            menu_hints: true,
            select_by: By::Line,
            scroll_step: 3,
            start_with_windows: false,
            layer: false,
            layer_keys: layer::Map::default(),
            off_in: vec![],
            apps: vec![],
        }
    }
}

const NAMED_KEYS: &[(&str, u16)] = &[
    (";", VK_SEMICOLON), ("=", 0xBB), (",", 0xBC), ("-", 0xBD), (".", 0xBE), ("/", 0xBF), ("`", 0xC0),
    ("[", 0xDB), ("\\", 0xDC), ("]", 0xDD), ("'", VK_QUOTE), ("space", 0x20), ("tab", 0x09), ("enter", 0x0D),
    ("insert", 0x2D), ("delete", 0x2E), ("home", 0x24), ("end", 0x23), ("pageup", 0x21), ("pagedown", 0x22),
    ("left", 0x25), ("up", 0x26), ("right", 0x27), ("down", 0x28), ("capslock", VK_CAPSLOCK), ("pause", 0x13),
    ("backspace", 0x08), ("esc", 0x1B), ("menu", 0x5D),
];

const PLACES: &[(&str, Place)] = &[
    ("top-left", Place::TopLeft),
    ("top-right", Place::TopRight),
    ("bottom-left", Place::BottomLeft),
    ("bottom-right", Place::BottomRight),
    ("center", Place::Center),
    ("above", Place::Above),
    ("beside", Place::Beside),
];
const SELECT_BY: &[(&str, By)] = &[("line", By::Line), ("letters", By::Letters), ("word", By::Word)];
const DOCK: &[(&str, Shown)] = &[("off", Shown::Never), ("on", Shown::Always), ("auto", Shown::Auto), ("leader", Shown::Leader)];
const DOCK_PLACES: &[(&str, Edge)] = &[("top", Edge::Top), ("bottom", Edge::Bottom)];
const DOCK_STYLE: &[(&str, Style)] = &[("modern", Style::Modern), ("classic", Style::Classic)];
const DOCK_NAMES: &[(&str, Names)] = &[("app", Names::App), ("title", Names::Title), ("none", Names::Nothing)];
const LIST_PLACES: &[(&str, ListPlace)] = &[("center", ListPlace::Center), ("dock", ListPlace::Dock)];
const BAR_PLACES: &[(&str, BarPlace)] =
    &[("top", BarPlace::Top), ("center", BarPlace::Center), ("bottom", BarPlace::Bottom)];

/// What is held for the shortcuts to desktops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopKeys {
    Never,
    Alt,
    CtrlAlt,
}

const DESKTOP_KEYS: &[(&str, DesktopKeys)] = &[("none", DesktopKeys::Never), ("alt", DesktopKeys::Alt), ("ctrl+alt", DesktopKeys::CtrlAlt)];

impl DesktopKeys {
    /// `number` is 1 to 9.
    pub fn hotkey(self, number: u8) -> Option<Hotkey> {
        let ctrl = self == DesktopKeys::CtrlAlt;
        (self != DesktopKeys::Never).then_some(Hotkey { ctrl, alt: true, shift: false, win: false, vk: 0x30 + number as u16 })
    }
}

/// The text of a file with another value for one setting, and all else as it was. Not for settings of single apps.
pub fn with_setting(text: &str, name: &str, value: &str) -> String {
    let line = format!("{name} = {value}");
    let mut lines: Vec<&str> = text.lines().collect();
    let general = lines.iter().position(|l| l.trim_start().starts_with('[')).unwrap_or(lines.len());
    // Of several the last one counts.
    match lines[..general].iter().rposition(|l| l.split_once('=').is_some_and(|(n, _)| n.trim_start_matches('\u{feff}').trim() == name)) {
        Some(at) => lines[at] = &line,
        None => lines.insert(general, &line),
    }
    lines.join("\n") + "\n"
}

impl Hotkey {
    /// A combination that can start something, so not one that is needed for typing.
    pub fn parse(text: &str) -> Result<Self, String> {
        let k = Self::parse_any(text)?;
        let is_function_key = (0x70..=0x87).contains(&k.vk);
        if !(k.ctrl || k.alt || k.win || is_function_key) {
            return Err(format!("\"{text}\" needs Ctrl, Alt or Win, or it would block normal typing"));
        }
        Ok(k)
    }

    /// Any key, with or without others.
    pub fn parse_any(text: &str) -> Result<Self, String> {
        let mut k = Hotkey { ctrl: false, alt: false, shift: false, win: false, vk: 0 };
        for part in text.to_lowercase().split('+').map(str::trim) {
            match part {
                "ctrl" => k.ctrl = true,
                "alt" => k.alt = true,
                "shift" => k.shift = true,
                "win" => k.win = true,
                _ if k.vk != 0 => return Err(format!("\"{text}\" has more than one key")),
                _ => k.vk = key_code(part).ok_or(format!("\"{text}\": unknown key \"{part}\""))?,
            }
        }
        if k.vk == 0 {
            return Err(format!("\"{text}\" has no key besides Ctrl, Alt, Shift or Win"));
        }
        Ok(k)
    }
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (on, name) in [(self.ctrl, "ctrl+"), (self.alt, "alt+"), (self.shift, "shift+"), (self.win, "win+")] {
            if on {
                f.write_str(name)?;
            }
        }
        match self.vk {
            0x30..=0x39 | 0x41..=0x5A => f.write_char((self.vk as u8 as char).to_ascii_lowercase()),
            0x70..=0x87 => write!(f, "f{}", self.vk - 0x6F),
            vk => f.write_str(NAMED_KEYS.iter().find(|k| k.1 == vk).map_or("?", |k| k.0)),
        }
    }
}

fn key_code(name: &str) -> Option<u16> {
    if let Some(k) = NAMED_KEYS.iter().find(|k| k.0 == name) {
        return Some(k.1);
    }
    if let [c] = name.as_bytes() {
        return c.is_ascii_alphanumeric().then(|| c.to_ascii_uppercase() as u16);
    }
    let n: u16 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(0x6F + n)
}

fn parse_bool(v: &str) -> Result<bool, String> {
    match v.to_lowercase().as_str() {
        "true" | "yes" | "on" => Ok(true),
        "false" | "no" | "off" => Ok(false),
        _ => Err(format!("\"{v}\" should be true or false")),
    }
}

fn parse_choice<T: Copy>(v: &str, choices: &[(&str, T)]) -> Result<T, String> {
    choices.iter().find(|c| c.0 == v.to_lowercase()).map(|c| c.1).ok_or_else(|| {
        let names: Vec<_> = choices.iter().map(|c| c.0).collect();
        format!("\"{v}\" should be one of: {}", names.join(", "))
    })
}

fn choice_name<T: PartialEq>(value: T, choices: &[(&'static str, T)]) -> &'static str {
    choices.iter().find(|c| c.1 == value).map_or("", |c| c.0)
}

/// Windows takes font names of up to 31 characters. An unknown font is replaced by a similar one.
fn parse_font(v: &str) -> Result<String, String> {
    if v.is_empty() || v.encode_utf16().count() > 31 {
        return Err("should be a font name of 1 to 31 characters".into());
    }
    Ok(v.into())
}

fn parse_color(v: &str) -> Result<u32, String> {
    v.strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .ok_or(format!("\"{v}\" should be a color like #FFDD57"))
}

fn parse_number(v: &str, min: i32, max: i32) -> Result<i32, String> {
    let n = v.parse().ok().filter(|n| (min..=max).contains(n));
    n.ok_or(format!("\"{v}\" should be a number from {min} to {max}"))
}

fn parse_letters(v: &str) -> Result<String, String> {
    let v = v.to_uppercase();
    if !v.bytes().all(|c| c.is_ascii_uppercase()) {
        return Err("use only the letters A-Z".into());
    }
    if v.char_indices().any(|(i, c)| v[..i].contains(c)) {
        return Err("a letter is used twice".into());
    }
    if v.len() < 4 {
        return Err("use at least 4 letters".into());
    }
    Ok(v)
}

impl Config {
    /// Reads settings. Bad lines are reported and keep their default value.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut c = Self::default();
        let mut problems = Vec::new();
        // The app whose rules are being read, and a copy to try them on.
        let mut section: Option<(AppRules, Self)> = None;
        let mut named = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(app) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                c.apps.extend(section.take().map(|s| s.0));
                match parse_app(app) {
                    Ok(app) => section = Some((AppRules { app, lines: vec![] }, c.clone())),
                    Err(why) => {
                        problems.push(why);
                        section = Some((AppRules { app: String::new(), lines: vec![] }, c.clone()));
                    }
                }
                continue;
            }
            let Some((name, value)) = line.split_once('=') else {
                problems.push(format!("\"{line}\" is not a \"name = value\" line"));
                continue;
            };
            let (name, value) = (name.trim(), value.trim());
            if let Some((rules, trial)) = &mut section {
                let result = match name {
                    _ if NOT_PER_APP.contains(&name) => Err("can't differ between apps".into()),
                    _ => trial.set(name, value),
                };
                match result {
                    Ok(()) => rules.lines.push((name.into(), value.into())),
                    Err(why) => problems.push(format!("[{}] {name}: {why}", rules.app)),
                }
                continue;
            }
            // In an app's rules this is how to have another one there.
            let taken = |s: Sequence| c.sequences.iter().any(|o| o.key == s.key).then_some(s.key);
            if let Some(key) = Sequence::parse(value).ok().filter(|_| name == "sequence").and_then(taken) {
                problems.push(format!("sequence: two of them have the key {key}"));
                continue;
            }
            if let Some(link) = Link::parse(value).ok().filter(|l| name == "link" && c.links.iter().any(|o| o.word == l.word)) {
                problems.push(format!("link: two of them have the word {}", link.word));
                continue;
            }
            match c.set(name, value) {
                Ok(()) => named.push(name),
                Err(why) => problems.push(format!("{name}: {why}")),
            }
        }
        // Before it had a setting of its own, the border had the colour of the selected line.
        if named.contains(&"bar_selected_color") && !named.contains(&"bar_border_color") {
            c.bar_border_color = c.bar_selected_color;
        }
        c.apps.extend(section.map(|s| s.0));
        c.apps.retain(|a| !a.app.is_empty());
        if c.scroll_hotkey == Some(c.hotkey) {
            problems.push("scroll_hotkey: is the same as hotkey".into());
            c.scroll_hotkey = None;
        }
        if c.leader.is_some() && (c.leader == Some(c.hotkey) || c.leader == c.scroll_hotkey) {
            problems.push("leader: is the same as another hotkey".into());
            c.leader = None;
        }
        let others = [Some(c.hotkey), c.scroll_hotkey, c.leader];
        if c.switch_hotkey.is_some() && others.contains(&c.switch_hotkey) {
            problems.push("switch_hotkey: is the same as another hotkey".into());
            c.switch_hotkey = None;
        }
        let others = [Some(c.hotkey), c.scroll_hotkey, c.leader, c.switch_hotkey];
        if c.launch_hotkey.is_some() && others.contains(&c.launch_hotkey) {
            // Those of before the launcher keep theirs.
            if named.contains(&"launch_hotkey") {
                problems.push("launch_hotkey: is the same as another hotkey".into());
            }
            c.launch_hotkey = None;
        }
        let hotkeys = [Some(c.hotkey), c.scroll_hotkey, c.leader, c.switch_hotkey, c.launch_hotkey];
        if let Some(k) = hotkeys.into_iter().flatten().find(|k| c.layer && k.vk == VK_CAPSLOCK) {
            problems.push(format!("layer: CapsLock is already part of the hotkey {k}"));
            c.layer = false;
        }
        // An item that is there twice could not be chosen with keys.
        let mut there = vec![];
        for (side, parts) in [("left", &mut c.dock_left), ("middle", &mut c.dock_middle), ("right", &mut c.dock_right)] {
            parts.retain(|part| {
                let again = there.contains(part);
                if again {
                    problems.push(format!("dock_{side}: {} is on another side, too", dock::part_names(&[*part])));
                }
                there.push(*part);
                !again
            });
        }
        let own: Vec<_> = c.sequences.iter().map(|s| s.key).collect();
        for (info, old, new) in c.keys.make_room(&named, &own) {
            problems.push(format!("\"{}\" has the key {new} now, because {old} was already in use", info.label));
        }
        if let Some((a, b)) = c.keys.clash() {
            problems.push(format!("\"{}\" and \"{}\" have the same key", a.label, b.label));
            c.keys = Keys::default();
        }
        if let Some((s, label)) = c.sequence_clash() {
            problems.push(format!("sequence: \"{}\" and \"{label}\" have the same key", s.name));
        }
        c.drop_clashing_sequences();
        let mut apps: Vec<_> = c.apps.iter().map(|a| a.app.as_str()).collect();
        apps.sort();
        apps.dedup();
        for app in apps {
            let there = c.with_rules(app);
            if let Some((a, b)) = there.keys.clash() {
                problems.push(format!("[{app}] \"{}\" and \"{}\" have the same key", a.label, b.label));
            }
            // One for all apps rightly gives way to a rule.
            if let Some((s, label)) = there.sequence_clash().filter(|(s, _)| !c.sequences.contains(s)) {
                problems.push(format!("[{app}] sequence: \"{}\" and \"{label}\" have the same key", s.name));
            }
        }
        (c, problems)
    }

    /// A sequence with the key of a command, and that command.
    fn sequence_clash(&self) -> Option<(&Sequence, &'static str)> {
        let command = |s: &Sequence| self.keys.group(Group::Main).find(|(_, k)| *k == s.key).map(|(i, _)| i.label);
        self.sequences.iter().find_map(|s| Some((s, command(s)?)))
    }

    fn drop_clashing_sequences(&mut self) {
        while let Some(key) = self.sequence_clash().map(|(s, _)| s.key) {
            self.sequences.retain(|s| s.key != key);
        }
    }

    /// Commands whose key the rules take get another one there. Not reported: the rules stay as they are
    /// in the file, so it would be again and again, and the settings can't be saved with a problem.
    fn with_rules(&self, app: &str) -> Self {
        let mut c = self.clone();
        let rules = || self.apps.iter().filter(|a| a.app == app).flat_map(|a| &a.lines);
        for (name, value) in rules() {
            let _ = c.set(name, value);
        }
        let named: Vec<_> = rules().map(|(name, _)| name.as_str()).collect();
        let own: Vec<_> = c.sequences.iter().map(|s| s.key).collect();
        c.keys.make_room(&named, &own);
        c
    }

    /// The settings to use in an app.
    pub fn for_app(&self, app: &str) -> Self {
        let mut c = self.with_rules(app);
        if c.keys.clash().is_some() {
            c.keys = self.keys.clone();
        }
        c.drop_clashing_sequences();
        c
    }

    fn set(&mut self, name: &str, v: &str) -> Result<(), String> {
        if let Some(result) = self.keys.set(name, v) {
            return result;
        }
        match name {
            "hotkey" => self.hotkey = Hotkey::parse(v)?,
            "scroll_hotkey" if v.is_empty() || v == "none" => self.scroll_hotkey = None,
            "scroll_hotkey" => self.scroll_hotkey = Some(Hotkey::parse(v)?),
            "leader" if v.is_empty() || v == "none" => self.leader = None,
            "leader" => self.leader = Some(Hotkey::parse(v)?),
            "leader_first" => self.leader_first = parse_number(v, 0, 10)?,
            "switch_hotkey" if v.is_empty() || v == "none" => self.switch_hotkey = None,
            "switch_hotkey" => self.switch_hotkey = Some(Hotkey::parse(v)?),
            "launch_hotkey" if v.is_empty() || v == "none" => self.launch_hotkey = None,
            "launch_hotkey" => self.launch_hotkey = Some(Hotkey::parse(v)?),
            "sequence" => {
                let new = Sequence::parse(v)?;
                match self.sequences.iter_mut().find(|s| s.key == new.key) {
                    Some(old) => *old = new,
                    None => self.sequences.push(new),
                }
            }
            "find_files" => self.find_files = parse_bool(v)?,
            "link" => {
                let new = Link::parse(v)?;
                match self.links.iter_mut().find(|l| l.word == new.word) {
                    Some(old) => *old = new,
                    None => self.links.push(new),
                }
            }
            "snippet" => self.snippets.push(Snippet::parse(v)?),
            "clipboard_history" => self.clipboard_history = parse_bool(v)?,
            "clipboard_most" => self.clipboard_most = parse_number(v, 10, 1000)?,
            "clipboard_days" => self.clipboard_days = parse_number(v, 1, 365)?,
            "clipboard_not_in" => {
                let names = v.split(',').filter(|n| !n.trim().is_empty());
                self.clipboard_not_in = names.map(parse_app).collect::<Result<_, _>>()?;
            }
            "off_in" => {
                let names = v.split(',').filter(|n| !n.trim().is_empty());
                self.off_in = names.map(parse_app).collect::<Result<_, _>>()?;
            }
            "letters" => self.letters = parse_letters(v)?,
            "font_size" => self.font_size = parse_number(v, 8, 32)?,
            "click_color" => self.click_color = parse_color(v)?,
            "double_color" => self.double_color = parse_color(v)?,
            "right_color" => self.right_color = parse_color(v)?,
            "drag_color" => self.drag_color = parse_color(v)?,
            "text_color" => self.text_color = parse_color(v)?,
            "border_color" => self.border_color = parse_color(v)?,
            "hint_font" => self.hint_font = parse_font(v)?,
            "hint_bold" => self.hint_bold = parse_bool(v)?,
            "hint_corners" => self.hint_corners = parse_number(v, 0, 12)?,
            "hint_opacity" => self.hint_opacity = parse_number(v, 30, 100)?,
            "hint_padding" => self.hint_padding = parse_number(v, 1, 10)?,
            "hint_border" => self.hint_border = parse_number(v, 0, 3)?,
            "hint_shadow" => self.hint_shadow = parse_bool(v)?,
            "hint_lowercase" => self.hint_lowercase = parse_bool(v)?,
            "hint_place" => self.hint_place = parse_choice(v, PLACES)?,
            "outline_color" => self.outline_color = parse_color(v)?,
            "outline_width" => self.outline_width = parse_number(v, 1, 4)?,
            "outline_corners" => self.outline_corners = parse_number(v, 0, 12)?,
            "list_place" => self.list_place = parse_choice(v, LIST_PLACES)?,
            "bar_place" => self.bar_place = parse_choice(v, BAR_PLACES)?,
            "bar_width" => self.bar_width = parse_number(v, 250, 1200)?,
            "launch_rows" => self.launch_rows = parse_number(v, 3, 30)?,
            "bar_rows" => self.bar_rows = parse_number(v, 1, 20)?,
            "bar_font" => self.bar_font = parse_font(v)?,
            "bar_font_size" => self.bar_font_size = parse_number(v, 10, 32)?,
            "bar_color" => self.bar_color = parse_color(v)?,
            "bar_text_color" => self.bar_text_color = parse_color(v)?,
            "bar_selected_color" => self.bar_selected_color = parse_color(v)?,
            "bar_corners" => self.bar_corners = parse_number(v, 0, 20)?,
            "bar_opacity" => self.bar_opacity = parse_number(v, 30, 100)?,
            "bar_border" => self.bar_border = parse_number(v, 0, 3)?,
            "bar_border_color" => self.bar_border_color = parse_color(v)?,
            "bar_spacing" => self.bar_spacing = parse_number(v, 4, 24)?,
            "bar_shadow" => self.bar_shadow = parse_bool(v)?,
            "bar_key_caps" => self.bar_key_caps = parse_bool(v)?,
            "bar_icons" => self.bar_icons = parse_bool(v)?,
            "hide_taskbar" => self.hide_taskbar = parse_bool(v)?,
            "dock" => self.dock = parse_choice(v, DOCK)?,
            "dock_place" => self.dock_place = parse_choice(v, DOCK_PLACES)?,
            "dock_height" => self.dock_height = parse_number(v, 20, 40)?,
            "dock_style" => self.dock_style = parse_choice(v, DOCK_STYLE)?,
            "dock_names" => self.dock_names = parse_choice(v, DOCK_NAMES)?,
            "dock_tray" => self.dock_tray = dock::parse_apps(v),
            "dock_apps" => self.dock_apps = dock::parse_apps(v),
            "dock_buttons" => self.dock_buttons = dock::parse_buttons(v)?,
            "dock_left" => self.dock_left = dock::parse_parts(v)?,
            "dock_middle" => self.dock_middle = dock::parse_parts(v)?,
            "dock_right" => self.dock_right = dock::parse_parts(v)?,
            "taskbar" => self.taskbar = parse_bool(v)?,
            "other_windows" => self.other_windows = parse_bool(v)?,
            "menus_in_search" => self.menus_in_search = parse_bool(v)?,
            "ocr_when_empty" => self.ocr_when_empty = parse_bool(v)?,
            "type_names" => self.type_names = parse_bool(v)?,
            "menu_hints" => self.menu_hints = parse_bool(v)?,
            "select_by" => self.select_by = parse_choice(v, SELECT_BY)?,
            "scroll_step" => self.scroll_step = parse_number(v, 1, 20)?,
            "launch_win" => self.launch_win = parse_bool(v)?,
            "desktop_keys" => self.desktop_keys = parse_choice(v, DESKTOP_KEYS)?,
            "alt_tab" => self.alt_tab = parse_bool(v)?,
            "layer" => self.layer = parse_bool(v)?,
            "layer_keys" => self.layer_keys = layer::Map::parse(v)?,
            "start_with_windows" => self.start_with_windows = parse_bool(v)?,
            _ => return Err("unknown setting".into()),
        }
        Ok(())
    }
}

impl std::fmt::Display for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let scroll = self.scroll_hotkey.map_or("none".into(), |k| k.to_string());
        writeln!(f, "# wJump settings\n")?;
        let leader = self.leader.map_or("none".into(), |k| k.to_string());
        writeln!(f, "hotkey = {}\nscroll_hotkey = {scroll}\nleader = {leader}\nleader_first = {}", self.hotkey, self.leader_first)?;
        let switch = self.switch_hotkey.map_or("none".into(), |k| k.to_string());
        let launch = self.launch_hotkey.map_or("none".into(), |k| k.to_string());
        writeln!(f, "switch_hotkey = {switch}\nlaunch_hotkey = {launch}\nlaunch_win = {}\nalt_tab = {}\ndesktop_keys = {}\n", self.launch_win, self.alt_tab, choice_name(self.desktop_keys, DESKTOP_KEYS))?;
        for (info, key) in self.keys.iter() {
            writeln!(f, "{} = {key}", info.setting)?;
        }
        self.sequences.iter().try_for_each(|s| writeln!(f, "sequence = {s}"))?;
        self.links.iter().try_for_each(|l| writeln!(f, "link = {l}"))?;
        writeln!(f, "find_files = {}\n", self.find_files)?;
        writeln!(f, "clipboard_history = {}\nclipboard_most = {}\nclipboard_days = {}\nclipboard_not_in = {}", self.clipboard_history, self.clipboard_most, self.clipboard_days, self.clipboard_not_in.join(", "))?;
        self.snippets.iter().try_for_each(|s| writeln!(f, "snippet = {s}"))?;
        writeln!(f)?;
        writeln!(f, "letters = {}\nfont_size = {}", self.letters, self.font_size)?;
        writeln!(f, "click_color = #{:06X}\ndouble_color = #{:06X}", self.click_color, self.double_color)?;
        writeln!(f, "right_color = #{:06X}\ndrag_color = #{:06X}", self.right_color, self.drag_color)?;
        writeln!(f, "text_color = #{:06X}\nborder_color = #{:06X}", self.text_color, self.border_color)?;
        writeln!(f, "hint_font = {}\nhint_bold = {}", self.hint_font, self.hint_bold)?;
        writeln!(f, "hint_corners = {}\nhint_opacity = {}", self.hint_corners, self.hint_opacity)?;
        writeln!(f, "hint_padding = {}\nhint_border = {}", self.hint_padding, self.hint_border)?;
        writeln!(f, "hint_shadow = {}\nhint_lowercase = {}", self.hint_shadow, self.hint_lowercase)?;
        writeln!(f, "hint_place = {}", choice_name(self.hint_place, PLACES))?;
        writeln!(f, "outline_color = #{:06X}", self.outline_color)?;
        writeln!(f, "outline_width = {}\noutline_corners = {}\n", self.outline_width, self.outline_corners)?;
        writeln!(f, "bar_place = {}", choice_name(self.bar_place, BAR_PLACES))?;
        writeln!(f, "list_place = {}", choice_name(self.list_place, LIST_PLACES))?;
        writeln!(f, "bar_width = {}\nbar_rows = {}\nlaunch_rows = {}", self.bar_width, self.bar_rows, self.launch_rows)?;
        writeln!(f, "bar_font = {}\nbar_font_size = {}", self.bar_font, self.bar_font_size)?;
        writeln!(f, "bar_color = #{:06X}\nbar_text_color = #{:06X}", self.bar_color, self.bar_text_color)?;
        writeln!(f, "bar_selected_color = #{:06X}", self.bar_selected_color)?;
        writeln!(f, "bar_corners = {}\nbar_opacity = {}", self.bar_corners, self.bar_opacity)?;
        writeln!(f, "bar_border = {}\nbar_border_color = #{:06X}", self.bar_border, self.bar_border_color)?;
        writeln!(f, "bar_spacing = {}\nbar_shadow = {}", self.bar_spacing, self.bar_shadow)?;
        writeln!(f, "bar_key_caps = {}\nbar_icons = {}\n", self.bar_key_caps, self.bar_icons)?;
        writeln!(f, "hide_taskbar = {}", self.hide_taskbar)?;
        writeln!(f, "dock = {}\ndock_height = {}", choice_name(self.dock, DOCK), self.dock_height)?;
        writeln!(f, "dock_place = {}", choice_name(self.dock_place, DOCK_PLACES))?;
        writeln!(f, "dock_style = {}", choice_name(self.dock_style, DOCK_STYLE))?;
        writeln!(f, "dock_names = {}", choice_name(self.dock_names, DOCK_NAMES))?;
        let buttons: Vec<_> = self.dock_buttons.iter().map(Button::to_string).collect();
        writeln!(f, "dock_apps = {}\ndock_buttons = {}", self.dock_apps.join(", "), buttons.join(", "))?;
        writeln!(f, "dock_tray = {}", self.dock_tray.join(", "))?;
        for (side, parts) in [("left", &self.dock_left), ("middle", &self.dock_middle), ("right", &self.dock_right)] {
            writeln!(f, "dock_{side} = {}", dock::part_names(parts))?;
        }
        writeln!(f, "\ntaskbar = {}\nother_windows = {}", self.taskbar, self.other_windows)?;
        writeln!(f, "menus_in_search = {}\nocr_when_empty = {}", self.menus_in_search, self.ocr_when_empty)?;
        writeln!(f, "type_names = {}", self.type_names)?;
        writeln!(f, "menu_hints = {}", self.menu_hints)?;
        writeln!(f, "select_by = {}\n", choice_name(self.select_by, SELECT_BY))?;
        writeln!(f, "scroll_step = {}\nstart_with_windows = {}", self.scroll_step, self.start_with_windows)?;
        writeln!(f, "layer = {}\nlayer_keys = {}", self.layer, self.layer_keys)?;
        writeln!(f, "off_in = {}", self.off_in.join(", "))?;
        for rules in &self.apps {
            writeln!(f, "\n[{}]", rules.app)?;
            for (name, value) in &rules.lines {
                writeln!(f, "{name} = {value}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_survives_a_round_trip() {
        let c = Config::default();
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
    }

    #[test]
    fn changed_settings_survive_a_round_trip() {
        let text = "\u{feff}hotkey = win+alt+F12\r\nscroll_hotkey = none\r\nletters = asdfg\nfont_size=20\nclick_color = #00ff7f\ntaskbar = off";
        let (c, problems) = Config::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!((c.hotkey.vk, c.hotkey.win, c.scroll_hotkey), (0x7B, true, None));
        assert_eq!((c.letters.as_str(), c.font_size, c.click_color, c.taskbar), ("ASDFG", 20, 0x00FF7F, false));
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
    }

    #[test]
    fn the_dock_survives_a_round_trip() {
        let text = "dock = on\ndock_place = bottom\ndock_height = 30\ndock_style = classic\ndock_names = title\ndock_apps = Edge, My mail\ndock_buttons = mute: Quiet, sequence x\ndock_tray = Mail, Cloud\ndock_left = desktops, windows\ndock_middle =\ndock_right = date, clock";
        let (c, problems) = Config::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!((c.dock, c.dock_place, c.dock_height, c.dock_style, c.dock_names), (Shown::Always, Edge::Bottom, 30, Style::Classic, Names::Title));
        assert_eq!((c.dock_left.as_slice(), c.dock_middle.len()), (&[Part::Desktops, Part::Windows][..], 0));
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        let (c, problems) = Config::parse("dock = leader\ndock_left = clock");
        assert_eq!((c.dock, c.dock_right.as_slice()), (Shown::Leader, &[Part::Status, Part::Buttons, Part::Extensions, Part::Tray, Part::Language][..]));
        assert_eq!(problems, ["dock_right: clock is on another side, too"]);
        assert_eq!(Config::parse("dock = auto").0.dock, Shown::Auto);
        assert_eq!(Config::parse("[chrome]\ndock = on").1.len(), 1);
    }

    #[test]
    fn one_setting_can_be_changed_in_the_file() {
        let text = "# mine\r\ndock = on\r\ndock_apps = A, B\r\n[chrome]\r\nfont_size = 20\r\n";
        assert_eq!(with_setting(text, "dock_apps", "B, A"), "# mine\ndock = on\ndock_apps = B, A\n[chrome]\nfont_size = 20\n");
        assert_eq!(with_setting("dock = on\n[chrome]\ndock_apps = x", "dock_apps", "A"), "dock = on\ndock_apps = A\n[chrome]\ndock_apps = x\n");
        assert_eq!(with_setting("", "dock_apps", "A"), "dock_apps = A\n");
    }

    #[test]
    fn desktops_have_shortcuts_if_wanted() {
        assert_eq!(Config::default().desktop_keys.hotkey(1), None);
        let (c, _) = Config::parse("desktop_keys = alt");
        assert_eq!(c.desktop_keys.hotkey(5).unwrap().to_string(), "alt+5");
        let (again, _) = Config::parse(&Config::parse("desktop_keys = ctrl+alt").0.to_string());
        assert_eq!(again.desktop_keys.hotkey(2).unwrap().to_string(), "ctrl+alt+2");
    }

    #[test]
    fn the_look_survives_a_round_trip() {
        let text = "hint_font = Segoe UI Black\nhint_bold = no\nhint_corners = 6\nhint_opacity = 80\nhint_place = Bottom-Right\nbar_place = top\nlist_place = dock\nbar_width = 700\nbar_rows = 12\nlaunch_rows = 20\nbar_corners = 9\nhint_padding = 5\nhint_border = 0\nhint_shadow = on\nhint_lowercase = yes\noutline_width = 2\noutline_corners = 4\nbar_border = 2\nbar_border_color = #123456\nbar_spacing = 20\nbar_shadow = on\nbar_key_caps = on\nbar_icons = off";
        let (c, problems) = Config::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!((c.hint_font.as_str(), c.hint_bold, c.hint_corners), ("Segoe UI Black", false, 6));
        assert_eq!((c.hint_place, c.bar_place, c.list_place), (Place::BottomRight, BarPlace::Top, ListPlace::Dock));
        assert_eq!((c.bar_rows, c.launch_rows), (12, 20));
        assert_eq!((c.hint_padding, c.hint_border, c.hint_shadow, c.hint_lowercase), (5, 0, true, true));
        assert_eq!((c.outline_width, c.outline_corners, c.bar_border, c.bar_border_color), (2, 4, 2, 0x123456));
        assert_eq!((c.bar_spacing, c.bar_shadow, c.bar_key_caps, c.bar_icons), (20, true, true, false));
        let (old, _) = Config::parse("bar_selected_color = #654321");
        assert_eq!(old.bar_border_color, 0x654321, "older files must look as before");
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        let bad = "hint_place = left\nselect_by = 2\nbar_place = 3\nhint_opacity = 5\nbar_font =\nbar_width = 9000";
        let (c, problems) = Config::parse(bad);
        assert_eq!((c, problems.len()), (Config::default(), 6));
        for (text, by) in [("line", By::Line), ("letters", By::Letters), ("word", By::Word)] {
            let (c, problems) = Config::parse(&format!("select_by = {text}\nhint_place = beside"));
            assert_eq!((c.select_by, c.hint_place, problems.len()), (by, Place::Beside, 0));
            assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        }
    }

    #[test]
    fn an_app_can_have_its_own_settings() {
        let text = "font_size = 15\noff_in = Game.exe, mstsc\n[Chrome.exe]\nletters = asdf\nfont_size = 20\n[code]\nkey_hints = z";
        let (c, problems) = Config::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(c.off_in, ["game", "mstsc"]);
        assert_eq!((c.font_size, c.letters.len()), (15, 14), "the rules must not change other apps");
        let chrome = c.for_app("chrome");
        assert_eq!((chrome.font_size, chrome.letters.as_str()), (20, "ASDF"));
        assert_ne!(c.for_app("code").keys, c.keys);
        assert_eq!(c.for_app("other"), c);
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
    }

    #[test]
    fn the_layer_can_be_set() {
        let (c, problems) = Config::parse("layer = on\nlayer_keys = ==f12 h=left g=google");
        assert_eq!((c.layer, c.layer_keys.to_string().as_str()), (true, "==f12 h=left g=google"));
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        let (c, problems) = Config::parse("layer_keys = h=nope\n[chrome]\nlayer = on");
        assert_eq!((c.layer_keys, problems.len()), (layer::Map::default(), 2));
        let (c, problems) = Config::parse("leader = ctrl+capslock\nlayer = on");
        assert_eq!((c.layer, problems.len()), (false, 1), "the layer would take the key from the hotkey");
        assert!(Config::parse("leader = ctrl+capslock").1.is_empty());
    }

    #[test]
    fn bad_app_rules_are_reported() {
        let bad = "[chrome]\nhotkey = alt+j\nfont_size = 900\n[a/b]\nfont_size = 20\n[]\noff_in = x";
        let (c, problems) = Config::parse(bad);
        assert_eq!(problems.len(), 5, "{problems:?}");
        assert_eq!((c.for_app("chrome").font_size, c.hotkey), (13, Config::default().hotkey));
    }

    #[test]
    fn keys_after_the_leader_can_be_changed_but_not_doubled() {
        let (c, problems) = Config::parse("leader = alt+space\nkey_hints = z\nkey_snap_left = q");
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        let (c, problems) = Config::parse("key_hints = p\nkey_palette = p\nleader = ctrl+;");
        assert_eq!((c.keys, c.leader, problems.len()), (Keys::default(), None, 2));
    }

    /// As after an update, when the file knows nothing of a new command.
    #[test]
    fn a_new_command_does_not_take_a_key_in_use() {
        use crate::commands::Command;
        let (c, problems) = Config::parse("key_hover = n\nkey_hints = z");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(c.keys.find(Group::Main, 'n'), Some(Command::Hover));
        assert_eq!(c.keys.find(Group::Main, 'z'), Some(Command::Hints));
        assert_eq!(c.keys.find(Group::Main, 'f'), Some(Command::Notifications));
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        let (c, problems) = Config::parse("sequence = n | Note | ctrl+n");
        assert_eq!((c.sequences.len(), problems.len()), (1, 1), "{problems:?}");
        assert_eq!(c.keys.find(Group::Main, 'x'), Some(Command::Notifications));
        assert_eq!(c.keys.find(Group::Desktops, 'n'), Some(Command::AddDesktop), "another list");
    }

    #[test]
    fn the_rules_of_an_app_win_over_other_keys() {
        use crate::commands::Command;
        let (c, problems) = Config::parse("[code]\nkey_hints = e\nsequence = q | Note | ctrl+n");
        assert_eq!(problems, Vec::<String>::new());
        let code = c.for_app("code");
        assert_eq!((code.keys.find(Group::Main, 'e'), code.sequences.len()), (Some(Command::Hints), 1));
        assert!(code.keys.clash().is_none());
        assert_eq!(c.keys, Keys::default(), "other apps keep theirs");
        let (_, problems) = Config::parse("[code]\nkey_hints = e\nsequence = e | Note | ctrl+n");
        assert!(problems.len() == 1 && problems[0].contains("Note"), "{problems:?}");
        assert!(Config::parse("sequence = z | Note | ctrl+n\n[code]\nkey_hints = z").1.is_empty());
        let (_, problems) = Config::parse("[code]\nkey_hints = p\nkey_scroll = p");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with("[code] "));
        assert!(Config::parse("[code]\nkey_hints = p\nkey_palette = f").1.is_empty(), "swapping is fine");
    }

    /// A setting that is missing in the page would be lost with every save.
    #[test]
    fn the_settings_page_knows_every_setting() {
        let page = include_str!("settings.html");
        let text = Config::default().to_string();
        for name in text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" =")).map(|l| l.0) {
            assert!(page.contains(&format!("'{name}'")), "{name} is missing in settings.html");
        }
    }

    #[test]
    fn links_are_read_and_written() {
        let text = "find_files = false\nlink = g | Google | https://a.b/?q=%s\nlink = W | Wiki | https://w.org/%s";
        let (c, problems) = Config::parse(text);
        assert_eq!((c.links.len(), c.find_files, problems.len()), (2, false, 0), "{problems:?}");
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        let (c, problems) = Config::parse("clipboard_history = on\nclipboard_most = 50\nclipboard_days = 3\nclipboard_not_in = KeePass.exe, bank\nsnippet = Address | Street 1\\nCity");
        assert_eq!((c.clipboard_history, c.clipboard_most, c.clipboard_days, c.clipboard_not_in.join(" "), problems.len()), (true, 50, 3, "keepass bank".into(), 0));
        assert_eq!(c.snippets[0].text, "Street 1\nCity");
        assert_eq!(Config::parse(&c.to_string()), (c, vec![]));
        assert!(!Config::default().clipboard_history, "off until switched on");
        let (c, problems) = Config::parse("link = g | A | https://a.b/%s\nlink = G | B | https://b.c/%s\nlink = x | C | https://b.c/");
        assert_eq!((c.links.len(), problems.len()), (1, 2), "{problems:?}");
        assert!(problems.iter().all(|p| p.starts_with("link: ")), "{problems:?}");
        assert!(include_str!("settings.html").contains("'link = '"));
    }

    #[test]
    fn sequences_can_be_added_also_for_one_app() {
        let text = "sequence = N | Note | ctrl+n type \"a = b\"\nsequence = x | Undo | ctrl+z\n[code]\nsequence = x | Undo twice | ctrl+z ctrl+z\nkey_hints = N";
        let (c, problems) = Config::parse(text);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(Config::parse(&c.to_string()), (c.clone(), vec![]));
        let names = |c: &Config| c.sequences.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&c), ["Note", "Undo"]);
        assert_eq!(names(&c.for_app("code")), ["Undo twice"], "N is a command there");
        let (c, problems) = Config::parse("sequence = f | A | enter\nsequence = N | B | tab\nsequence = N | C | esc\nsequence = x | D | hop");
        assert_eq!((names(&c).join(" "), problems.len()), ("A B".into(), 3), "{problems:?}");
        let about_sequences = problems.iter().filter(|p| p.starts_with("sequence: ")).count();
        assert_eq!(about_sequences, 2, "the other one is about the command that made room");
    }

    #[test]
    fn bad_lines_are_reported_and_keep_defaults() {
        let bad = "hotkey = j\nletters = aab\nfont_size = 900\nclick_color = red\ntaskbar = maybe\nnope = 1\nhello";
        let (c, problems) = Config::parse(bad);
        assert_eq!(c, Config::default());
        assert_eq!(problems.len(), 7, "{problems:?}");
    }

    #[test]
    fn every_named_key_round_trips() {
        for (name, vk) in NAMED_KEYS {
            let k = Hotkey::parse(&format!("ctrl+{name}")).unwrap();
            assert_eq!(k.vk, *vk);
            assert_eq!(k.to_string(), format!("ctrl+{name}"));
        }
        for bad in ["", "ctrl", "ctrl+a+b", "shift+a", "ctrl+f25", "ctrl+wat"] {
            assert!(Hotkey::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn both_hotkeys_must_differ() {
        let (c, problems) = Config::parse("hotkey = alt+j\nscroll_hotkey = alt+j");
        assert_eq!((c.scroll_hotkey, problems.len()), (None, 1));
        let (c, problems) = Config::parse("hotkey = ctrl+shift+space");
        assert_eq!((c.launch_hotkey, problems.len()), (None, 0), "it is newer than the choice of the user");
        assert_eq!(Config::parse("launch_hotkey = ctrl+space").1.len(), 1);
    }
}
