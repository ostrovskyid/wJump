//! The user's own key sequences: one key after the leader does several things. Pure logic.
//! Written as `n | New note | ctrl+n wait 300 type "Hello" click "Save as"`.

use crate::config::Hotkey;
use crate::model::Action;

const MAX_WAIT: u32 = 10_000;
const CLICKS: [(&str, Action); 3] = [("click", Action::Click), ("double-click", Action::DoubleClick), ("right-click", Action::RightClick)];

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Keys(Hotkey),
    Type(String),
    /// Click the item with this name, or run this entry of a classic menu.
    Click(Action, String),
    /// Milliseconds.
    Wait(u32),
    /// Start the extension in this folder.
    Run(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    pub key: char,
    pub name: String,
    pub steps: Vec<Step>,
}

impl Sequence {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts = text.splitn(3, '|').map(str::trim);
        let (Some(key), Some(name), Some(steps)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!("\"{text}\" should look like n | New note | ctrl+n"));
        };
        let mut chars = key.chars();
        let key = match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphabetic() => c,
            _ => return Err(format!("\"{key}\" should be one letter. A capital means with Shift")),
        };
        if name.is_empty() {
            return Err(format!("the one on {key} needs a name"));
        }
        let steps = parse_steps(steps).map_err(|why| format!("{name}: {why}"))?;
        if steps.is_empty() {
            return Err(format!("{name}: there is nothing to do"));
        }
        Ok(Self { key, name: name.into(), steps })
    }
}

fn parse_steps(text: &str) -> Result<Vec<Step>, String> {
    let mut words = words(text)?.into_iter();
    let mut steps = vec![];
    while let Some((word, quoted)) = words.next() {
        if quoted {
            return Err(format!("write type or click before \"{word}\""));
        }
        let mut next = || words.next().map(|w| w.0).filter(|w| !w.is_empty());
        steps.push(match word.to_lowercase().as_str() {
            "type" => Step::Type(next().ok_or("type needs a text, as in type \"Hello\"")?),
            "wait" => {
                let ms = next().and_then(|n| n.parse().ok()).filter(|n| (1..=MAX_WAIT).contains(n));
                Step::Wait(ms.ok_or(format!("wait needs milliseconds, from 1 to {MAX_WAIT}"))?)
            }
            "run" => Step::Run(next().ok_or("run needs the folder of an extension, as in run \"processes\"")?),
            other => match CLICKS.iter().find(|c| c.0 == other) {
                Some(&(kind, action)) => {
                    Step::Click(action, next().ok_or(format!("{kind} needs a name, as in {kind} \"Save as\""))?)
                }
                None => Step::Keys(Hotkey::parse_any(&word)?),
            },
        });
    }
    Ok(steps)
}

/// Splits at spaces, but not inside quotes. Two quotes inside a quoted text are one quote.
pub fn words(text: &str) -> Result<Vec<(String, bool)>, String> {
    let mut out = vec![];
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let Some(mut inside) = rest.strip_prefix('"') else {
            let (word, after) = rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()));
            out.push((word.to_string(), false));
            rest = after.trim_start();
            continue;
        };
        let mut word = String::new();
        loop {
            let (part, after) = inside.split_once('"').ok_or("a closing quote is missing")?;
            word += part;
            let Some(more) = after.strip_prefix('"') else {
                rest = after.trim_start();
                break;
            };
            word.push('"');
            inside = more;
        }
        out.push((word, true));
    }
    Ok(out)
}

impl std::fmt::Display for Sequence {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} | {} | {}", self.key, self.name, written(&self.steps))
    }
}

/// How a sequence names this kind of click.
pub fn click_word(action: Action) -> Option<&'static str> {
    CLICKS.iter().find(|c| c.1 == action).map(|c| c.0)
}

/// The steps as they stand in the settings.
pub fn written(steps: &[Step]) -> String {
    let quoted = |t: &str| t.replace('"', "\"\"");
    let step = |s: &Step| match s {
        Step::Keys(k) => k.to_string(),
        Step::Type(t) => format!("type \"{}\"", quoted(t)),
        Step::Click(action, t) => format!("{} \"{}\"", click_word(*action).unwrap_or("click"), quoted(t)),
        Step::Wait(ms) => format!("wait {ms}"),
        Step::Run(id) => format!("run \"{}\"", quoted(id)),
    };
    steps.iter().map(step).collect::<Vec<_>>().join(" ")
}

#[derive(Debug, PartialEq)]
pub enum Pick {
    One(usize),
    None,
    /// Nobody knows which one is meant, so none is clicked.
    Several,
}

/// The item to click. A name must be the same, or be followed by more, as in "Save (Ctrl+S)".
pub fn pick<'a>(names: impl Iterator<Item = &'a str>, wanted: &str) -> Pick {
    let wanted = simple(wanted);
    let (mut same, mut longer) = (vec![], vec![]);
    for (i, name) in names.enumerate() {
        let name = simple(name);
        match name.strip_prefix(&wanted) {
            Some("") => same.push(i),
            Some(rest) if !rest.starts_with(char::is_alphanumeric) => longer.push(i),
            _ => {}
        }
    }
    match (&same[..], &longer[..]) {
        ([one], _) | ([], [one]) => Pick::One(*one),
        ([], []) => Pick::None,
        _ => Pick::Several,
    }
}

fn simple(name: &str) -> String {
    let name = name.trim().to_lowercase();
    name.trim_end_matches(['.', '…']).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_read_and_written() {
        let text = "n | New note | ctrl+n wait 300 type \"Say \"\"hi\"\" | now\" click \"File > Save as\" double-click OK right-click A";
        let s = Sequence::parse(text).unwrap();
        assert_eq!((s.key, s.name.as_str(), s.steps.len()), ('n', "New note", 6));
        assert_eq!(s.steps[2], Step::Type("Say \"hi\" | now".into()));
        assert_eq!(s.steps[3], Step::Click(Action::Click, "File > Save as".into()));
        assert_eq!(Sequence::parse(&s.to_string()), Ok(s));
    }

    #[test]
    fn mistakes_are_explained() {
        for (bad, why) in [
            ("ctrl+n", "should look like"),
            ("nn | A | enter", "one letter"),
            ("1 | A | enter", "one letter"),
            ("n | | enter", "a name"),
            ("n | A |", "nothing to do"),
            ("n | A | hop", "unknown key"),
            ("n | A | type", "needs a text"),
            ("n | A | type \"x", "closing quote"),
            ("n | A | \"x\"", "before \"x\""),
            ("n | A | wait 99999", "milliseconds"),
            ("n | A | click \"\"", "needs a name"),
            ("n | A | right-click", "right-click needs a name"),
        ] {
            let e = Sequence::parse(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn only_the_item_that_is_meant_is_clicked() {
        let of = |names: &[&str], wanted| pick(names.iter().copied(), wanted);
        assert_eq!(of(&["Saved", "Save As", "Save"], "save"), Pick::One(2));
        assert_eq!(of(&["Open", "Save as..."], "Save As"), Pick::One(1));
        assert_eq!(of(&["Saved", "Save (Ctrl+S)"], "Save"), Pick::One(1));
        assert_eq!(of(&["Delete", "Delete"], "Delete"), Pick::Several);
        assert_eq!(of(&["Delete this", "Delete all"], "Delete"), Pick::Several);
        assert_eq!(of(&["Undelete", ""], "Delete"), Pick::None);
    }
}
