//! Extensions: small programs of the user for the launcher and the dock. What `extension.ini` says, and what the lines
//! mean that such a program prints. No Windows code.

use crate::sequence::words;

pub const FILE: &str = "extension.ini";
/// More lines than this are left out.
pub const MAX_LINES: usize = 10_000;
/// Longer ones are cut.
const MAX_LINE: usize = 300;
const MAX_BAR: usize = 30;
/// Seconds. Each run starts a program.
const EVERY: std::ops::RangeInclusive<u32> = 5..=86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// It does something. The first line it prints is shown for a moment.
    Nothing,
    List,
    Text,
}

/// What the program can read on its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Nothing,
    /// What was typed after its word.
    Typed,
    /// The selected text.
    Selected,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Extension {
    /// The name of its folder.
    pub id: String,
    pub name: String,
    /// Typed first in the launcher, it means this one, and what follows is for it.
    pub word: Option<String>,
    /// The program and what it is started with. None if it is only for the dock.
    pub command: Option<Vec<String>>,
    pub shows: Shows,
    pub input: Input,
    /// Prints the line for the dock.
    pub bar: Option<Vec<String>>,
    /// Seconds.
    pub every: u32,
}

impl Extension {
    pub fn parse(id: &str, text: &str) -> Result<Self, String> {
        let mut e = Self { id: id.into(), name: id.into(), word: None, command: None, shows: Shows::Nothing, input: Input::Nothing, bar: None, every: 60 };
        let command = |v: &str| {
            let all: Vec<_> = words(v)?.into_iter().map(|w| w.0).collect();
            if all.first().is_none_or(|w| w.is_empty()) { Err("there is no program".to_string()) } else { Ok(Some(all)) }
        };
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (key, value) = line.split_once('=').ok_or(format!("\"{line}\" should look like name = value"))?;
            let (key, value) = (key.trim(), value.trim());
            let fail = |why: String| format!("{key}: {why}");
            match key {
                "name" if value.is_empty() => return Err(fail("is empty".into())),
                "name" => e.name = clean(value, MAX_LINE),
                "word" if value.contains(char::is_whitespace) => return Err(fail("should be a single word".into())),
                "word" => e.word = Some(value.to_lowercase()).filter(|w| !w.is_empty()),
                "command" => e.command = command(value).map_err(fail)?,
                "bar" => e.bar = command(value).map_err(fail)?,
                "shows" => {
                    e.shows = match value {
                        "nothing" => Shows::Nothing,
                        "list" => Shows::List,
                        "text" => Shows::Text,
                        _ => return Err(fail("should be nothing, list or text".into())),
                    }
                }
                "input" => {
                    e.input = match value {
                        "nothing" => Input::Nothing,
                        "typed" => Input::Typed,
                        "selected" => Input::Selected,
                        _ => return Err(fail("should be nothing, typed or selected".into())),
                    }
                }
                "every" => {
                    let seconds = value.trim_end_matches('s').trim_end().parse().ok().filter(|n| EVERY.contains(n));
                    e.every = seconds.ok_or(fail(format!("should be seconds, from {} to {}", EVERY.start(), EVERY.end())))?;
                }
                _ => return Err(format!("\"{key}\" is no setting of an extension")),
            }
        }
        if e.command.is_none() && e.bar.is_none() {
            return Err("it needs a command, a bar or both".into());
        }
        Ok(e)
    }
}

/// What happens when a line is chosen.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    /// An address or a file.
    Open(String),
    Copy(String),
    /// Copies all lines.
    CopyAll,
    /// Starts the extension again and hands this over.
    Run(String),
}

impl Does {
    fn parse(text: &str) -> Option<Self> {
        let (verb, what) = text.trim().split_once(' ')?;
        let what = what.trim().to_string();
        match verb {
            _ if what.is_empty() => None,
            "open" => Some(Does::Open(what)),
            "copy" => Some(Does::Copy(what)),
            "run" => Some(Does::Run(what)),
            _ => None,
        }
    }

    /// For the line of help below the list.
    pub fn label(&self) -> &str {
        match self {
            Does::Open(_) => "open",
            Does::Copy(_) => "copy",
            Does::CopyAll => "copy all",
            Does::Run(what) => what.split(' ').next().unwrap_or("run"),
        }
    }
}

/// `title <Tab> detail <Tab> action <Tab> second action`. Only the title has to be there.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// For Enter, and for Shift+Enter.
    pub does: [Option<Does>; 2],
}

impl Line {
    /// None for one that shows nothing.
    pub fn parse(line: &str, shows: Shows) -> Option<Self> {
        if shows == Shows::Text {
            let text = clean(line, MAX_LINE);
            let copy = (!line.trim().is_empty()).then(|| Does::Copy(line.trim().into()));
            return Some(Self { text, does: [copy, Some(Does::CopyAll)] });
        }
        let mut parts = line.trim_end().split('\t');
        let title = clean(parts.next()?, MAX_LINE);
        if title.is_empty() {
            return None;
        }
        let detail = clean(parts.next().unwrap_or(""), MAX_LINE);
        let first = parts.next().and_then(Does::parse).unwrap_or_else(|| Does::Copy(title.clone()));
        let second = parts.next().and_then(Does::parse);
        Some(Self { text: if detail.is_empty() { title } else { format!("{title}   {detail}") }, does: [Some(first), second] })
    }
}

/// How the text on the dock is colored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Usual,
    Good,
    Warning,
    Bad,
}

/// `text <Tab> color`, as an extension prints it for the dock. Without a text it is not there.
pub fn bar_line(line: &str) -> (String, Tone) {
    let (text, tone) = line.split_once('\t').unwrap_or((line, ""));
    let tone = match tone.trim() {
        "green" => Tone::Good,
        "yellow" => Tone::Warning,
        "red" => Tone::Bad,
        _ => Tone::Usual,
    };
    (clean(text, MAX_BAR), tone)
}

/// On one line, without anything that can't be drawn, and not too long.
pub fn clean(text: &str, most: usize) -> String {
    let text = text.trim().replace(char::is_control, " ");
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text,
    }
}

/// Which extensions the user allowed, and what was in them then: one `checksum folder` on each line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Allowed(Vec<(String, String)>);

impl Allowed {
    pub fn parse(text: &str) -> Self {
        Self(text.lines().filter_map(|l| l.split_once(' ')).map(|(sum, id)| (id.into(), sum.into())).collect())
    }
    pub fn has(&self, id: &str, sum: &str) -> bool {
        self.0.iter().any(|a| a.0 == id && a.1 == sum)
    }
    /// Allowed before, but maybe not as it is now.
    pub fn knows(&self, id: &str) -> bool {
        self.0.iter().any(|a| a.0 == id)
    }
    pub fn set(&mut self, id: &str, sum: Option<&str>) {
        self.0.retain(|a| a.0 != id);
        self.0.extend(sum.map(|s| (id.into(), s.into())));
    }
}

impl std::fmt::Display for Allowed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.0.iter().try_for_each(|(id, sum)| writeln!(f, "{sum} {id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file() {
        let e = Extension::parse("ps", "\u{feff}# mine\nname = Close a process\r\ncommand = pwsh -File \"my list.ps1\"\nword = Kill\nshows = list\ninput = typed\nbar = count.cmd\nevery = 30s\n").unwrap();
        assert_eq!((e.name.as_str(), e.word.as_deref(), e.shows, e.input, e.every), ("Close a process", Some("kill"), Shows::List, Input::Typed, 30));
        assert_eq!(e.command.unwrap(), ["pwsh", "-File", "my list.ps1"]);
        assert_eq!(e.bar.unwrap(), ["count.cmd"]);
        assert_eq!(Extension::parse("x", "command = a.exe").unwrap().name, "x", "the folder's name will do");
    }

    #[test]
    fn says_what_is_wrong() {
        let why = |text| Extension::parse("x", text).unwrap_err();
        assert_eq!(why("name = A"), "it needs a command, a bar or both");
        assert_eq!(why("command ="), "command: there is no program");
        assert_eq!(why("command = \"\" a"), "command: there is no program");
        assert_eq!(why("command = \"a"), "command: a closing quote is missing");
        assert_eq!(why("shows = page"), "shows: should be nothing, list or text");
        assert_eq!(why("every = 1"), "every: should be seconds, from 5 to 86400");
        assert_eq!(why("word = two words"), "word: should be a single word");
        assert_eq!(why("color = red"), "\"color\" is no setting of an extension");
    }

    #[test]
    fn lines_have_a_title_a_detail_and_actions() {
        let line = |text| Line::parse(text, Shows::List);
        let full = line("Notepad\t12 MB\trun close 7\trun kill 7").unwrap();
        assert_eq!(full.text, "Notepad   12 MB");
        assert_eq!(full.does, [Some(Does::Run("close 7".into())), Some(Does::Run("kill 7".into()))]);
        assert_eq!(full.does.each_ref().map(|d| d.as_ref().unwrap().label()), ["close", "kill"]);
        assert_eq!(line("Only this").unwrap().does, [Some(Does::Copy("Only this".into())), None]);
        assert_eq!(line("Site\t\topen https://example.com/a b").unwrap().does[0], Some(Does::Open("https://example.com/a b".into())));
        assert_eq!(line("Odd\t\terase all").unwrap().does[0], Some(Does::Copy("Odd".into())), "an unknown action is none");
        assert_eq!(line("\tdetail"), None);
        assert_eq!(line("a\u{7}b").unwrap().text, "a b");
        assert_eq!(line(&"ж".repeat(900)).unwrap().text.chars().count(), MAX_LINE + 1);
    }

    #[test]
    fn text_keeps_empty_lines() {
        let empty = Line::parse("", Shows::Text).unwrap();
        assert_eq!(empty, Line { text: String::new(), does: [None, Some(Does::CopyAll)] });
        assert_eq!(Line::parse("  a\tb", Shows::Text).unwrap().text, "a b");
    }

    #[test]
    fn the_dock_gets_a_text_and_a_color() {
        assert_eq!(bar_line("3 new\tred"), ("3 new".into(), Tone::Bad));
        assert_eq!(bar_line("awake"), ("awake".into(), Tone::Usual));
        assert_eq!(bar_line("a\tpink").1, Tone::Usual);
        assert_eq!(bar_line("").0, "");
    }

    #[test]
    fn only_what_was_allowed_counts() {
        let mut allowed = Allowed::parse("abc my list\nbroken\n");
        assert!(allowed.has("my list", "abc") && !allowed.has("my list", "abd") && allowed.knows("my list"));
        allowed.set("other", Some("12"));
        allowed.set("my list", Some("def"));
        assert_eq!(allowed.to_string(), "12 other\ndef my list\n");
        allowed.set("other", None);
        assert_eq!(Allowed::parse(&allowed.to_string()), allowed);
        assert!(!allowed.knows("other"));
    }
}
