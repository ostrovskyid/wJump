//! Choosing a place in a text, or a piece of it: its first word, then its last. Pure logic, no Windows calls.

use crate::hints::{labels, rooted};
use crate::input::{Key, Press};
use crate::layouts::{self, Layout};
use crate::model::{Element, Rect};
use std::ops::Range;
use std::rc::Rc;

/// How a word is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// A hint for each line, then for each word in it.
    Line,
    /// The first two letters of the word, then a hint if there are several.
    Letters,
    /// A hint for each word on the screen.
    Word,
}

/// What the text is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Copy,
    Google,
    /// Only select it, so that typing or pasting replaces it.
    Replace,
    /// Put the cursor there. One word is enough for that.
    Cursor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Line(usize),
    Word(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub label: String,
    pub target: Target,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignore,
    /// Other hints than before.
    NewHints,
    Redraw,
    Cancel,
    /// From this word to that one, in the order of the text.
    Done(usize, usize),
    /// The cursor goes before this word, or behind it.
    Cursor { word: usize, behind: bool },
}

struct Line {
    words: Range<usize>,
    rect: Rect,
}

pub struct Select {
    by: By,
    purpose: Purpose,
    words: Vec<Rect>,
    /// How each word starts, as `plain` has it. Two characters, or one if there are no more.
    starts: Vec<String>,
    lines: Vec<Line>,
    letters: String,
    layouts: Rc<[Layout]>,
    /// The line whose words have hints.
    open: Option<usize>,
    from: Option<usize>,
    /// The letters of the word typed so far.
    query: String,
    matches: Vec<usize>,
    hints: Vec<Hint>,
    /// The letters of a hint typed so far.
    typed: String,
}

/// Lowercase, and without differences that are easy to misread on the screen.
fn plain(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'l' | '1' | '|' => 'i',
        '0' => 'o',
        c => c,
    }
}

fn start_of(word: &str) -> String {
    // "(the" is typed as "the", "I'm" as "im" and "a," as "a".
    let letters: String = word.chars().filter(|c| c.is_alphanumeric()).take(2).map(plain).collect();
    if letters.is_empty() { word.chars().take(2).map(plain).collect() } else { letters }
}

/// True if `text` begins and ends about like these words, which were read from the screen and may have
/// wrong letters. If not, it can be something else that was selected.
pub fn is_about(text: &str, first: &str, last: &str) -> bool {
    let letters = |word: &str| -> Vec<char> { word.chars().filter(|c| c.is_alphanumeric()).map(plain).collect() };
    let is_like = |a: Option<&str>, b: &str| {
        let (a, b) = (letters(a.unwrap_or_default()), letters(b));
        // The longest row of letters that both have, with others in between.
        let mut row = vec![0; b.len() + 1];
        for x in &a {
            let mut before = 0;
            for (j, y) in b.iter().enumerate() {
                let best = if x == y { before + 1 } else { row[j].max(row[j + 1]) };
                before = std::mem::replace(&mut row[j + 1], best);
            }
        }
        !b.is_empty() && 3 * row[b.len()] >= 2 * a.len().max(b.len())
    };
    is_like(text.split_whitespace().next(), first) && is_like(text.split_whitespace().last(), last)
}

/// Words next to each other. A wide gap starts a new line, as between columns.
fn lines(words: &[Rect]) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    for (i, r) in words.iter().enumerate() {
        match out.last_mut() {
            Some(l)
                if (l.rect.top..l.rect.bottom).contains(&r.center().1)
                    && r.left >= l.rect.left
                    && r.left - l.rect.right <= l.rect.height().max(r.height()) =>
            {
                l.words.end = i + 1;
                l.rect = l.rect.union(r);
            }
            _ => out.push(Line { words: i..i + 1, rect: *r }),
        }
    }
    out
}

impl Select {
    pub fn new(words: &[Element], by: By, purpose: Purpose, letters: &str, layouts: Rc<[Layout]>) -> Self {
        let rects: Vec<_> = words.iter().map(|w| w.rect).collect();
        let lines = lines(&rects);
        let mut new = Self {
            by,
            purpose,
            open: (by == By::Line && lines.len() == 1).then_some(0),
            starts: words.iter().map(|w| start_of(&w.name)).collect(),
            words: rects,
            lines,
            letters: letters.into(),
            layouts,
            from: None,
            query: String::new(),
            matches: vec![],
            hints: vec![],
            typed: String::new(),
        };
        new.refresh();
        new
    }

    pub fn hints(&self) -> &[Hint] {
        &self.hints
    }
    pub fn typed(&self) -> &str {
        &self.typed
    }
    /// True if this place is on no line, not even in a gap between its words.
    pub fn is_free(&self, place: &Rect) -> bool {
        self.lines.iter().all(|l| l.rect.intersect(place).is_none())
    }
    pub fn rect(&self, target: Target) -> Rect {
        match target {
            Target::Line(i) => self.lines[i].rect,
            Target::Word(i) => self.words[i],
        }
    }
    pub fn from(&self) -> Option<Rect> {
        self.from.map(|w| self.words[w])
    }
    pub fn open_line(&self) -> Option<Rect> {
        self.open.map(|l| self.lines[l].rect)
    }
    /// The words that match what is typed so far.
    pub fn matches(&self) -> impl Iterator<Item = Rect> + '_ {
        self.matches.iter().map(|&w| self.words[w])
    }

    /// What can be done next. None where the hints say enough.
    pub fn help(&self) -> Option<String> {
        if self.purpose == Purpose::Cursor {
            let ends = "Shift  behind the word    Enter  end of the line    Shift+Enter  end of the paragraph";
            return Some(match self.by {
                By::Letters if !self.query.is_empty() => format!("Word:  {}", self.query),
                By::Letters => "Cursor:  type the first two letters of a word    Shift  behind it".into(),
                By::Line if self.open.is_none() => return None,
                By::Line => format!("Cursor    {ends}"),
                By::Word => return None,
            });
        }
        let start = self.from.is_none();
        let ends = "Enter  to the end of the line    Shift+Enter  to the end of the paragraph";
        Some(match self.by {
            By::Letters if !self.query.is_empty() => format!("Word:  {}", self.query),
            By::Letters if start => "First word:  type its first two letters".into(),
            By::Letters => format!("Last word:  type its first two letters    {ends}"),
            By::Line if start && self.open.is_none() => return None,
            By::Line if start => "First word    Enter  the whole line    Shift+Enter  the paragraph".into(),
            By::Word if start => return None,
            By::Line | By::Word => format!("Last word    {ends}"),
        })
    }

    pub fn key(&mut self, p: Press) -> Outcome {
        if p.repeat && p.key != Key::Backspace {
            return Outcome::Ignore;
        }
        match p.key {
            Key::Escape => Outcome::Cancel,
            Key::Backspace => self.back(),
            Key::Enter if self.typed.is_empty() && self.query.is_empty() => self.rest(p.mods.shift),
            _ if self.by == By::Letters && self.hints.is_empty() => self.letter(p),
            Key::Letter(c) => {
                let next = format!("{}{c}", self.typed);
                if let Some(hint) = self.hints.iter().find(|h| h.label == next) {
                    return self.pick(hint.target, p.mods.shift);
                }
                if !self.hints.iter().any(|h| h.label.starts_with(&next)) {
                    return Outcome::Ignore;
                }
                self.typed = next;
                Outcome::Redraw
            }
            _ => Outcome::Ignore,
        }
    }

    fn back(&mut self) -> Outcome {
        if self.typed.pop().is_some() {
            return Outcome::Redraw;
        }
        if self.query.pop().is_some() {
            self.matches = self.matching(&self.query);
        } else if self.open != self.from.map(|w| self.line_of(w)) && self.from.is_some() && self.by == By::Line {
            self.open = self.from.map(|w| self.line_of(w));
        } else if self.from.take().is_none() && (self.lines.len() == 1 || self.open.take().is_none()) {
            return Outcome::Ignore;
        }
        self.refresh();
        Outcome::NewHints
    }

    /// Another letter of the word that is looked for. Space ends a word of one letter.
    fn letter(&mut self, p: Press) -> Outcome {
        let Some(c) = p.text.filter(|_| p.types()) else { return Outcome::Ignore };
        let found = if c == ' ' {
            let mut exact = self.matches.clone();
            exact.retain(|&w| self.starts[w].chars().count() == 1);
            (self.query.clone(), exact)
        } else {
            let query: String = self.query.chars().chain(c.to_lowercase()).collect();
            let matches = self.matching(&query);
            (query, matches)
        };
        // No word goes on like that, so it was a slip.
        if found.1.is_empty() {
            return Outcome::Ignore;
        }
        let complete = c == ' ' || found.0.chars().count() == 2;
        (self.query, self.matches) = found;
        match self.matches[..] {
            [only] if complete => self.pick(Target::Word(only), p.mods.shift),
            _ if complete => {
                let labels = labels(self.matches.len(), &self.letters);
                self.hints = labels.into_iter().zip(&self.matches).map(|(label, &w)| Hint { label, target: Target::Word(w) }).collect();
                Outcome::NewHints
            }
            _ => Outcome::NewHints,
        }
    }

    /// The words that start like this, or if there are none, as it would be in another keyboard layout.
    fn matching(&self, query: &str) -> Vec<usize> {
        if query.is_empty() {
            return vec![];
        }
        let find = |text: &str| -> Vec<usize> {
            let start: String = text.chars().map(plain).collect();
            (0..self.words.len()).filter(|&w| self.starts[w].starts_with(&start)).collect()
        };
        let found = find(query);
        if !found.is_empty() {
            return found;
        }
        let others = layouts::readings(query, &self.layouts);
        others.iter().map(|(text, _)| find(text)).find(|f| !f.is_empty()).unwrap_or_default()
    }

    /// The hint with this number was clicked.
    pub fn pick_hint(&mut self, index: usize, shift: bool) -> Outcome {
        let target = self.hints.get(index).map(|h| h.target);
        target.map_or(Outcome::Ignore, |t| self.pick(t, shift))
    }

    fn pick(&mut self, target: Target, shift: bool) -> Outcome {
        match (target, self.from) {
            (Target::Word(word), _) if self.purpose == Purpose::Cursor => return Outcome::Cursor { word, behind: shift },
            (Target::Line(line), _) => self.open = Some(line),
            (Target::Word(word), None) => self.from = Some(word),
            (Target::Word(word), Some(from)) => return self.done(from, word),
        }
        self.query.clear();
        self.matches.clear();
        self.refresh();
        Outcome::NewHints
    }

    /// The whole line or paragraph, or what is left of it after the first word.
    fn rest(&self, paragraph: bool) -> Outcome {
        let Some(line) = self.open.or(self.from.map(|w| self.line_of(w))) else { return Outcome::Ignore };
        let (first, last) = if paragraph { self.paragraph(line) } else { (line, line) };
        let (first, last) = (self.lines[first].words.start, self.lines[last].words.end - 1);
        if self.purpose == Purpose::Cursor {
            return Outcome::Cursor { word: last, behind: true };
        }
        match self.from {
            None => Outcome::Done(first, last),
            // A line above the first word: from its start.
            Some(from) if self.is_before(last, from) => Outcome::Done(first, from),
            Some(from) => Outcome::Done(from, last),
        }
    }

    fn done(&self, a: usize, b: usize) -> Outcome {
        if self.is_before(b, a) { Outcome::Done(b, a) } else { Outcome::Done(a, b) }
    }

    /// Words of one line differ a little in height.
    fn is_before(&self, a: usize, b: usize) -> bool {
        let (a, b) = (self.words[a], self.words[b]);
        a.center().1 < b.top || (a.center().1 <= b.bottom && a.left < b.left)
    }

    fn line_of(&self, word: usize) -> usize {
        self.lines.iter().position(|l| l.words.contains(&word)).unwrap_or(0)
    }

    /// The next line above or below in the same column, and how far it is.
    fn neighbor(&self, line: usize, below: bool) -> Option<(i32, usize)> {
        let r = self.lines[line].rect;
        let steps = self.lines.iter().enumerate().filter_map(|(i, l)| {
            let step = (l.rect.center().1 - r.center().1) * if below { 1 } else { -1 };
            let height = l.rect.height().max(r.height());
            let same_column = l.rect.left < r.right && r.left < l.rect.right;
            (same_column && step > height / 2 && step <= 2 * height).then_some((step, i))
        });
        steps.min()
    }

    /// The first and last line of the paragraph around a line: as long as lines are equally far apart.
    fn paragraph(&self, line: usize) -> (usize, usize) {
        let near = [false, true].into_iter().filter_map(|below| self.neighbor(line, below));
        let Some(usual) = near.map(|n| n.0).min() else { return (line, line) };
        let end = |below| {
            let mut at = line;
            while let Some((_, next)) = self.neighbor(at, below).filter(|n| n.0 * 10 <= usual * 13) {
                at = next;
            }
            at
        };
        (end(false), end(true))
    }

    fn refresh(&mut self) {
        self.typed.clear();
        let hint = |(label, target)| Hint { label, target };
        let abc = &self.letters;
        self.hints = match (self.by, self.open) {
            (By::Letters, _) => vec![],
            (By::Word, _) => labels(self.words.len(), abc).into_iter().zip((0..).map(Target::Word)).map(hint).collect(),
            (By::Line, None) => labels(self.lines.len(), abc).into_iter().zip((0..).map(Target::Line)).map(hint).collect(),
            (By::Line, Some(open)) => {
                // Words and lines start with different letters, so the words keep theirs when the lines
                // are shown again for the last word. Words get the better letters.
                let count = abc.len();
                let for_lines = self.lines.len().div_ceil(count).clamp(2, count / 2);
                let (first, rest) = abc.split_at(count - for_lines);
                let words = self.lines[open].words.clone();
                let mut hints: Vec<_> = rooted(words.len(), first, abc).into_iter().zip(words.map(Target::Word)).map(hint).collect();
                if self.from.is_some() {
                    let others = (0..self.lines.len()).filter(|&l| l != open).map(Target::Line);
                    hints.extend(rooted(self.lines.len() - 1, rest, abc).into_iter().zip(others).map(hint));
                }
                hints
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    const ABC: &str = "SADFJKLEWCMPGH";

    /// Words 10 pixels a letter and 20 high, with one space between them, at these places.
    fn page(lines: &[(i32, i32, &str)]) -> Vec<Element> {
        let mut out = vec![];
        for &(mut x, y, text) in lines {
            for word in text.split(' ') {
                let right = x + 10 * word.chars().count() as i32;
                out.push(Element { rect: Rect::new(x, y, right, y + 20), name: word.into(), kind: 0, invokable: false, opens_menu: false, outside: false });
                x = right + 10;
            }
        }
        out
    }
    /// Two paragraphs, and a column on the right.
    fn text() -> Vec<Element> {
        page(&[(0, 0, "The quick brown fox"), (400, 0, "Side bar"), (0, 30, "jumps over the"), (0, 60, "lazy dog."), (0, 110, "A new one")])
    }
    fn select(by: By) -> Select {
        Select::new(&text(), by, Purpose::Copy, ABC, Rc::new([]))
    }
    fn press(c: char) -> Press {
        let (key, shift) = match c {
            '\n' => (Key::Enter, false),
            '⏎' => (Key::Enter, true),
            '\x08' => (Key::Backspace, false),
            ' ' => (Key::Space, false),
            c => (Key::Letter(c.to_ascii_uppercase()), false),
        };
        Press { key, text: (!c.is_control()).then_some(c), mods: Mods { shift, ctrl: false }, repeat: false }
    }
    fn type_all(s: &mut Select, text: &str) -> Outcome {
        text.chars().map(|c| s.key(press(c))).last().unwrap()
    }
    fn label(s: &Select, target: Target) -> String {
        s.hints.iter().find(|h| h.target == target).unwrap().label.clone()
    }
    fn pick(s: &mut Select, target: Target) -> Outcome {
        let label = label(s, target);
        type_all(s, &label)
    }

    #[test]
    fn words_make_lines_and_columns_stay_apart() {
        let s = select(By::Line);
        let lines: Vec<_> = s.lines.iter().map(|l| l.words.clone()).collect();
        assert_eq!(lines, [0..4, 4..6, 6..9, 9..11, 11..14]);
        assert_eq!(s.hints.len(), 5);
    }

    #[test]
    fn signs_are_not_letters_of_a_word() {
        let starts = ["(the", "I'm", "C,", "a.", "l0ng", "--"].map(start_of);
        assert_eq!(starts, ["th", "im", "c", "a", "io", "--"]);
    }

    #[test]
    fn other_text_than_the_chosen_one_is_noticed() {
        assert!(is_about("Hello, big world", "Hello,", "world"));
        assert!(is_about("Hello, big world", "HeIIo", "vvorld"), "misread");
        assert!(is_about("the quick fox.", "tne", "fox"));
        assert!(!is_about("the password is hunter", "the", "fox"));
        assert!(!is_about("my secret password", "File", "Edit"));
        assert!(!is_about("", "File", "Edit"));
        assert!(!is_about("--", "--", "--"));
        assert!(!is_about("a", "banana", "cabbage"));
    }

    #[test]
    fn a_line_then_its_words() {
        let mut s = select(By::Line);
        assert_eq!(pick(&mut s, Target::Line(2)), Outcome::NewHints);
        assert_eq!(s.hints.iter().map(|h| h.target).collect::<Vec<_>>(), [6, 7, 8].map(Target::Word));
        let last = label(&s, Target::Word(8));
        assert_eq!(pick(&mut s, Target::Word(6)), Outcome::NewHints);
        assert_eq!(label(&s, Target::Word(8)), last, "words keep their letters");
        assert_eq!(s.hints.len(), 3 + 4, "now the other lines can be chosen too");
        assert_eq!(type_all(&mut s, &last), Outcome::Done(6, 8));
        // The end is in a line above, so it is the start.
        let mut s = select(By::Line);
        for t in [Target::Line(2), Target::Word(7), Target::Line(0)] {
            assert_eq!(pick(&mut s, t), Outcome::NewHints);
        }
        assert_eq!(pick(&mut s, Target::Word(1)), Outcome::Done(1, 7));
    }

    #[test]
    fn labels_never_start_another_one() {
        for abc in [ABC, "ASDF"] {
            for lines in [1, 2, 30, 150] {
                for words in [1, 9, 40] {
                    let text = vec!["w"; words].join(" ");
                    let page = page(&(0..lines).map(|i| (0, i * 30, text.as_str())).collect::<Vec<_>>());
                    let mut s = Select::new(&page, By::Line, Purpose::Copy, abc, Rc::new([]));
                    if lines > 1 {
                        pick(&mut s, Target::Line(0));
                    }
                    pick(&mut s, Target::Word(0));
                    assert_eq!(s.hints.len(), words + lines as usize - 1);
                    for (i, a) in s.hints.iter().enumerate() {
                        assert!(s.hints.iter().enumerate().all(|(j, b)| i == j || !b.label.starts_with(&a.label)));
                    }
                }
            }
        }
    }

    #[test]
    fn enter_takes_the_line_or_the_paragraph() {
        let after = |targets: &[Target], key: &str| {
            let mut s = select(By::Line);
            targets.iter().for_each(|&t| assert_eq!(pick(&mut s, t), Outcome::NewHints));
            type_all(&mut s, key)
        };
        assert_eq!(after(&[], "\n"), Outcome::Ignore);
        assert_eq!(after(&[Target::Line(2)], "\n"), Outcome::Done(6, 8));
        for line in [0, 2, 3] {
            assert_eq!(after(&[Target::Line(line)], "⏎"), Outcome::Done(0, 10));
        }
        assert_eq!(after(&[Target::Line(4)], "⏎"), Outcome::Done(11, 13));
        assert_eq!(after(&[Target::Line(1)], "⏎"), Outcome::Done(4, 5));
        // After the first word, what is left.
        assert_eq!(after(&[Target::Line(0), Target::Word(2)], "\n"), Outcome::Done(2, 3));
        assert_eq!(after(&[Target::Line(0), Target::Word(2)], "⏎"), Outcome::Done(2, 10));
        assert_eq!(after(&[Target::Line(2), Target::Word(7), Target::Line(0)], "\n"), Outcome::Done(0, 7));
        assert_eq!(after(&[Target::Line(0), Target::Word(3)], "\n"), Outcome::Done(3, 3));
    }

    #[test]
    fn the_cursor_needs_one_word() {
        let cursor = |by| Select::new(&text(), by, Purpose::Cursor, ABC, Rc::new([]));
        let at = |word, behind| Outcome::Cursor { word, behind };
        let mut s = cursor(By::Line);
        pick(&mut s, Target::Line(2));
        let word = label(&s, Target::Word(7));
        let shift = |c: char| Press { mods: Mods { shift: true, ctrl: false }, ..press(c) };
        assert_eq!((word.len(), s.key(shift(word.chars().next().unwrap()))), (1, at(7, true)));
        assert_eq!(pick(&mut s, Target::Word(7)), at(7, false));
        assert_eq!(type_all(&mut s, "\n"), at(8, true), "the end of the line");
        assert_eq!(type_all(&mut s, "⏎"), at(10, true), "the end of the paragraph");
        assert_eq!(type_all(&mut cursor(By::Letters), "br"), at(2, false));
        assert_eq!(pick(&mut cursor(By::Word), Target::Word(9)), at(9, false));
        assert_eq!(type_all(&mut cursor(By::Word), "\n"), Outcome::Ignore);
    }

    #[test]
    fn backspace_goes_back_one_step_at_a_time() {
        let mut s = select(By::Line);
        for t in [Target::Line(2), Target::Word(7), Target::Line(0)] {
            pick(&mut s, t);
        }
        assert_eq!((s.open, s.from), (Some(0), Some(7)));
        type_all(&mut s, "\x08");
        assert_eq!((s.open, s.from), (Some(2), Some(7)));
        type_all(&mut s, "\x08");
        assert_eq!((s.open, s.from), (Some(2), None));
        type_all(&mut s, "\x08");
        assert_eq!((s.open, s.from), (None, None));
        assert_eq!(type_all(&mut s, "\x08"), Outcome::Ignore);
        // With a single line there is nothing to choose first.
        let mut s = Select::new(&page(&[(0, 0, "one two")]), By::Line, Purpose::Copy, ABC, Rc::new([]));
        assert_eq!((s.open, type_all(&mut s, "\x08")), (Some(0), Outcome::Ignore));
    }

    #[test]
    fn words_by_their_first_letters() {
        let mut s = select(By::Letters);
        assert!(s.hints.is_empty());
        assert_eq!(type_all(&mut s, "q"), Outcome::NewHints);
        assert_eq!(s.matches().count(), 1);
        assert_eq!(type_all(&mut s, "x"), Outcome::Ignore, "no word starts with it");
        assert_eq!(type_all(&mut s, "u"), Outcome::NewHints);
        assert_eq!((s.from, s.query.as_str()), (Some(1), ""));
        // Two words start with "th", so they get hints.
        assert_eq!(type_all(&mut s, "th"), Outcome::NewHints);
        assert_eq!(s.hints.iter().map(|h| h.target).collect::<Vec<_>>(), [Target::Word(0), Target::Word(8)]);
        assert_eq!(pick(&mut s, Target::Word(8)), Outcome::Done(1, 8));
        // A word of one letter, then the rest of its line.
        assert_eq!(type_all(&mut select(By::Letters), "a \n"), Outcome::Done(11, 13));
        // Backspace takes back a letter, and the hints with it.
        let mut s = select(By::Letters);
        type_all(&mut s, "th\x08");
        assert_eq!((s.hints.len(), s.matches().count()), (0, 2));
        // Easily misread letters are the same, and signs before a word don't count.
        let mut s = Select::new(&page(&[(0, 0, "(1ist 0ne")]), By::Letters, Purpose::Copy, ABC, Rc::new([]));
        assert_eq!((type_all(&mut s, "li"), type_all(&mut s, "on")), (Outcome::NewHints, Outcome::Done(0, 1)));
    }

    #[test]
    fn first_letters_in_the_wrong_layout() {
        let layout = |keys: &str| -> Layout { keys.chars().map(|c| [Some(c), c.to_uppercase().next()]).collect() };
        let layouts: Rc<[Layout]> = Rc::new([layout("qwertyuiop"), layout("йцукенгшщз")]);
        let mut s = Select::new(&text(), By::Letters, Purpose::Copy, ABC, layouts);
        type_all(&mut s, "йг");
        assert_eq!(s.from, Some(1));
    }

    #[test]
    fn a_hint_for_every_word() {
        let mut s = select(By::Word);
        assert_eq!(s.hints.len(), 14);
        assert_eq!(pick(&mut s, Target::Word(7)), Outcome::NewHints);
        assert_eq!(s.hints.len(), 14);
        assert_eq!(pick(&mut s, Target::Word(2)), Outcome::Done(2, 7));
    }
}
