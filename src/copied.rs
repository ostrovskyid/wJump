//! What was copied before: what is kept, for how long, and how it is written to the file. No Windows code.

use std::fmt;

/// Longer texts are not kept, in bytes.
pub const LONGEST: usize = 200_000;
/// All texts together. They are in memory while wJump runs.
const ROOM: usize = 1_000_000;
const MOST_PICTURES: usize = 20;
/// So much of a text is shown and searched.
const TITLE: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Text(String),
    Files(Vec<String>),
    /// The picture itself is in a file with this name.
    Picture { width: u32, height: u32, file: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    /// When it was copied last, in seconds.
    pub at: u64,
    pub what: What,
}

impl Entry {
    /// One line that says what it is.
    pub fn title(&self) -> String {
        match &self.what {
            What::Text(text) => {
                let mut title = String::new();
                for word in text.split_whitespace() {
                    if title.len() > TITLE {
                        break;
                    }
                    title.extend((!title.is_empty()).then_some(' '));
                    title.extend(word.chars().take(TITLE));
                }
                title
            }
            What::Files(files) => {
                let name = |f: &String| f.rsplit(['\\', '/']).find(|p| !p.is_empty()).unwrap_or(f).to_string();
                files.iter().take(5).map(name).collect::<Vec<_>>().join(", ")
            }
            What::Picture { width, height, .. } => format!("Picture  {width} \u{D7} {height}"),
        }
    }

    /// How long ago that was.
    pub fn age(&self, now: u64) -> String {
        match now.saturating_sub(self.at) / 60 {
            0 => "now".into(),
            m @ 1..60 => format!("{m} min"),
            m @ 60..1440 => format!("{} h", m / 60),
            m if m < 2880 => "1 day".into(),
            m => format!("{} days", m / 1440),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub most: usize,
    pub days: u64,
}

/// The newest first.
#[derive(Debug, Default)]
pub struct History {
    entries: Vec<Entry>,
    last_id: u32,
}

impl History {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn get(&self, id: u32) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The same once more only moves to the front. False if this is nothing to keep.
    pub fn add(&mut self, what: What, now: u64) -> bool {
        let keep = match &what {
            What::Text(text) => !text.trim().is_empty() && text.len() <= LONGEST,
            What::Files(files) => !files.is_empty(),
            What::Picture { .. } => true,
        };
        if keep {
            self.entries.retain(|e| e.what != what);
            self.last_id += 1;
            self.entries.insert(0, Entry { id: self.last_id, at: now, what });
        }
        keep
    }

    pub fn remove(&mut self, id: u32) {
        self.entries.retain(|e| e.id != id);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Takes away what is too old or too much. True if there was something.
    pub fn tidy(&mut self, limits: Limits, now: u64) -> bool {
        let before = self.entries.len();
        let oldest = now.saturating_sub(limits.days * 24 * 60 * 60);
        let (mut room, mut pictures) = (ROOM, MOST_PICTURES);
        self.entries.truncate(limits.most);
        self.entries.retain(|e| {
            let (left, needed) = match &e.what {
                What::Text(text) => (&mut room, text.len()),
                What::Files(files) => (&mut room, files.iter().map(String::len).sum()),
                What::Picture { .. } => (&mut pictures, 1),
            };
            let fits = e.at >= oldest && *left >= needed;
            *left -= if fits { needed } else { 0 };
            fits
        });
        self.entries.len() != before
    }

    pub fn has_picture(&self, name: &str) -> bool {
        self.entries.iter().any(|e| matches!(&e.what, What::Picture { file, .. } if file == name))
    }

    pub fn parse(text: &str) -> Self {
        let mut all = Self::default();
        for line in text.lines() {
            let mut parts = line.splitn(3, ' ');
            let (Some(at), Some(kind), Some(rest)) = (parts.next().and_then(|a| a.parse().ok()), parts.next(), parts.next()) else { continue };
            let what = match kind {
                "t" => What::Text(unescaped(rest)),
                "f" => What::Files(rest.split('\t').map(unescaped).collect()),
                "p" => {
                    let mut p = rest.split(' ');
                    let mut size = || p.next()?.parse().ok();
                    let (Some(width), Some(height)) = (size(), size()) else { continue };
                    // It becomes part of a path.
                    let Some(file) = p.next().filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_hexdigit())) else { continue };
                    What::Picture { width, height, file: file.into() }
                }
                _ => continue,
            };
            all.last_id += 1;
            all.entries.push(Entry { id: all.last_id, at, what });
        }
        all
    }
}

impl fmt::Display for History {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.entries.iter().try_for_each(|e| match &e.what {
            What::Text(text) => writeln!(f, "{} t {}", e.at, escaped(text)),
            What::Files(files) => writeln!(f, "{} f {}", e.at, files.iter().map(|p| escaped(p)).collect::<Vec<_>>().join("\t")),
            What::Picture { width, height, file } => writeln!(f, "{} p {width} {height} {file}", e.at),
        })
    }
}

/// In one line, without tabs.
fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some(other) => other,
                None => '\\',
            },
            c => c,
        });
    }
    out
}

/// Formats by which an app says that others must not keep what it copied. Password managers do.
pub const EXCLUDE: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const CAN_INCLUDE: &str = "CanIncludeInClipboardHistory";
const IGNORE: &str = "Clipboard Viewer Ignore";

/// `formats` has the names, and for `CAN_INCLUDE` its number, if it could be read.
pub fn is_private(formats: &[(String, Option<u32>)]) -> bool {
    formats.iter().any(|(name, number)| match name.as_str() {
        EXCLUDE | IGNORE => true,
        CAN_INCLUDE => *number != Some(1),
        _ => false,
    })
}

/// A text that the user saved under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Snippet {
    pub name: String,
    pub text: String,
}

impl Snippet {
    /// "Address | Main Street 1\nSome City"
    pub fn parse(text: &str) -> Result<Self, String> {
        let (name, text) = text.split_once('|').ok_or("should be: name | text")?;
        let (name, text) = (name.trim(), unescaped(text.trim()));
        if name.is_empty() || text.is_empty() {
            return Err("needs a name and a text".into());
        }
        Ok(Self { name: name.into(), text })
    }
}

impl fmt::Display for Snippet {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} | {}", self.name, escaped(&self.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60;
    fn text(t: &str) -> What {
        What::Text(t.into())
    }
    fn titles(h: &History) -> Vec<String> {
        h.entries().iter().map(Entry::title).collect()
    }

    #[test]
    fn the_newest_is_first_and_nothing_is_there_twice() {
        let mut h = History::default();
        assert!(h.add(text("a"), 1) && h.add(text("b"), 2) && h.add(text("a"), 3));
        assert!(!h.add(text(" \n"), 4) && !h.add(text(&"x".repeat(LONGEST + 1)), 4));
        assert_eq!(titles(&h), ["a", "b"]);
        let b = h.entries()[1].id;
        h.remove(b);
        assert_eq!((titles(&h), h.get(b)), (vec!["a".to_string()], None));
    }

    #[test]
    fn what_is_old_or_too_much_goes() {
        let mut h = History::default();
        (0..10).for_each(|i| _ = h.add(text(&i.to_string()), i * DAY));
        assert!(h.tidy(Limits { most: 100, days: 3 }, 10 * DAY));
        assert_eq!(titles(&h), ["9", "8", "7"]);
        assert!(!h.tidy(Limits { most: 100, days: 3 }, 10 * DAY));
        h.tidy(Limits { most: 2, days: 3 }, 10 * DAY);
        assert_eq!(titles(&h), ["9", "8"]);
        (0..30).for_each(|i| _ = h.add(What::Picture { width: 1, height: 1, file: format!("{i:x}") }, 10 * DAY));
        (0..9).for_each(|i| _ = h.add(text(&i.to_string().repeat(LONGEST)), 10 * DAY));
        h.tidy(Limits { most: 1000, days: 30 }, 10 * DAY);
        assert_eq!((h.has_picture("1d"), h.has_picture("9")), (true, false));
        assert_eq!(h.entries().iter().filter(|e| matches!(e.what, What::Text(_))).count(), 5);
    }

    #[test]
    fn it_comes_back_from_the_file_as_it_was() {
        let mut h = History::default();
        h.add(text("C:\\new\r\n\ttab | \u{444}"), 5);
        h.add(What::Files(vec!["C:\\a b\\c.txt".into(), "D:\\".into()]), 6);
        h.add(What::Picture { width: 3, height: 4, file: "ab12".into() }, 7);
        let again = History::parse(&h.to_string());
        let all = |h: &History| h.entries().iter().map(|e| (e.at, e.what.clone())).collect::<Vec<_>>();
        assert_eq!(all(&again), all(&h));
        assert_eq!(titles(&h), ["Picture  3 \u{D7} 4", "c.txt, D:", "C:\\new tab | \u{444}"]);
        assert!(History::parse("x\n5 p 1 1 ..\\a\n5 p 1\n5 z a\n").entries().is_empty());
    }

    #[test]
    fn ages_are_short() {
        let e = Entry { id: 1, at: 0, what: text("") };
        assert_eq!([30, 90, 7200, DAY, 3 * DAY].map(|now| e.age(now)), ["now", "1 min", "2 h", "1 day", "3 days"]);
    }

    #[test]
    fn what_an_app_marks_as_private_is_noticed() {
        let has = |all: &[(&str, Option<u32>)]| is_private(&all.iter().map(|(n, v)| (n.to_string(), *v)).collect::<Vec<_>>());
        assert!(has(&[("", None), (EXCLUDE, None)]) && has(&[(IGNORE, None)]) && has(&[(CAN_INCLUDE, Some(0))]));
        assert!(has(&[(CAN_INCLUDE, None)]), "if in doubt, it is");
        assert!(!has(&[("HTML Format", None), (CAN_INCLUDE, Some(1))]));
    }

    #[test]
    fn snippets_can_have_several_lines() {
        let s = Snippet::parse("Address | Main Street 1\\nCity | C:\\\\new").unwrap();
        assert_eq!((s.name.as_str(), s.text.as_str()), ("Address", "Main Street 1\nCity | C:\\new"));
        assert_eq!(Snippet::parse(&s.to_string()), Ok(s));
        assert!(Snippet::parse("a").is_err() && Snippet::parse("a | ").is_err() && Snippet::parse(" | b").is_err());
    }
}
