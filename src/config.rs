//! Settings and their file format: `name = value` lines. Pure logic, no Windows calls.
//! The settings window, the config file and import/export all use this one format.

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
    pub letters: String,
    pub font_size: i32,
    pub click_color: u32,
    pub double_color: u32,
    pub right_color: u32,
    pub drag_color: u32,
    pub text_color: u32,
    pub taskbar: bool,
    pub other_windows: bool,
    pub menus_in_search: bool,
    pub ocr_when_empty: bool,
    pub menu_hints: bool,
    pub scroll_step: i32,
    pub start_with_windows: bool,
}

const VK_SEMICOLON: u16 = 0xBA;

impl Default for Config {
    fn default() -> Self {
        let key = |shift| Hotkey { ctrl: true, alt: false, shift, win: false, vk: VK_SEMICOLON };
        Self {
            hotkey: key(false),
            scroll_hotkey: Some(key(true)),
            letters: "SADFJKLEWCMPGH".into(),
            font_size: 13,
            click_color: 0xFFDD57,
            double_color: 0x86EFAC,
            right_color: 0x93C5FD,
            drag_color: 0xFDBA74,
            text_color: 0x141414,
            taskbar: true,
            other_windows: false,
            menus_in_search: true,
            ocr_when_empty: true,
            menu_hints: true,
            scroll_step: 3,
            start_with_windows: false,
        }
    }
}

const NAMED_KEYS: &[(&str, u16)] = &[
    (";", VK_SEMICOLON), ("=", 0xBB), (",", 0xBC), ("-", 0xBD), (".", 0xBE), ("/", 0xBF), ("`", 0xC0),
    ("[", 0xDB), ("\\", 0xDC), ("]", 0xDD), ("'", 0xDE), ("space", 0x20), ("tab", 0x09), ("enter", 0x0D),
    ("insert", 0x2D), ("delete", 0x2E), ("home", 0x24), ("end", 0x23), ("pageup", 0x21), ("pagedown", 0x22),
    ("left", 0x25), ("up", 0x26), ("right", 0x27), ("down", 0x28), ("capslock", 0x14), ("pause", 0x13),
];

impl Hotkey {
    pub fn parse(text: &str) -> Result<Self, String> {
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
        let is_function_key = (0x70..=0x87).contains(&k.vk);
        if !(k.ctrl || k.alt || k.win || is_function_key) {
            return Err(format!("\"{text}\" needs Ctrl, Alt or Win, or it would block normal typing"));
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
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((name, value)) = line.split_once('=') else {
                problems.push(format!("\"{line}\" is not a \"name = value\" line"));
                continue;
            };
            let name = name.trim();
            if let Err(why) = c.set(name, value.trim()) {
                problems.push(format!("{name}: {why}"));
            }
        }
        if c.scroll_hotkey == Some(c.hotkey) {
            problems.push("scroll_hotkey: is the same as hotkey".into());
            c.scroll_hotkey = None;
        }
        (c, problems)
    }

    fn set(&mut self, name: &str, v: &str) -> Result<(), String> {
        match name {
            "hotkey" => self.hotkey = Hotkey::parse(v)?,
            "scroll_hotkey" if v.is_empty() || v == "none" => self.scroll_hotkey = None,
            "scroll_hotkey" => self.scroll_hotkey = Some(Hotkey::parse(v)?),
            "letters" => self.letters = parse_letters(v)?,
            "font_size" => self.font_size = parse_number(v, 8, 32)?,
            "click_color" => self.click_color = parse_color(v)?,
            "double_color" => self.double_color = parse_color(v)?,
            "right_color" => self.right_color = parse_color(v)?,
            "drag_color" => self.drag_color = parse_color(v)?,
            "text_color" => self.text_color = parse_color(v)?,
            "taskbar" => self.taskbar = parse_bool(v)?,
            "other_windows" => self.other_windows = parse_bool(v)?,
            "menus_in_search" => self.menus_in_search = parse_bool(v)?,
            "ocr_when_empty" => self.ocr_when_empty = parse_bool(v)?,
            "menu_hints" => self.menu_hints = parse_bool(v)?,
            "scroll_step" => self.scroll_step = parse_number(v, 1, 20)?,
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
        writeln!(f, "hotkey = {}\nscroll_hotkey = {scroll}\n", self.hotkey)?;
        writeln!(f, "letters = {}\nfont_size = {}", self.letters, self.font_size)?;
        writeln!(f, "click_color = #{:06X}\ndouble_color = #{:06X}", self.click_color, self.double_color)?;
        writeln!(f, "right_color = #{:06X}\ndrag_color = #{:06X}", self.right_color, self.drag_color)?;
        writeln!(f, "text_color = #{:06X}\n", self.text_color)?;
        writeln!(f, "taskbar = {}\nother_windows = {}", self.taskbar, self.other_windows)?;
        writeln!(f, "menus_in_search = {}\nocr_when_empty = {}", self.menus_in_search, self.ocr_when_empty)?;
        writeln!(f, "menu_hints = {}\n", self.menu_hints)?;
        writeln!(f, "scroll_step = {}\nstart_with_windows = {}", self.scroll_step, self.start_with_windows)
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
    }
}
