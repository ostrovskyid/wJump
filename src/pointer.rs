//! What a click of the mouse on something of ours means. Pure logic, no Windows calls.

use crate::controls::What;
use crate::input::Key;
use std::ops::Range;

/// What is under the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    /// The hint with this number.
    Hint(usize),
    /// A row of the list after the leader key, or of a list of letters.
    Row(usize),
    /// One of the matches of a search.
    Match(usize),
    /// A window of the switcher, by its number in the list.
    Window(usize),
    /// A tile of the control panel.
    Tile(What),
    /// A place on one of its sliders, in percent.
    Level(What, u8),
    /// The same as pressing this key, with Shift if true.
    Key(Key, bool),
}

/// The keys that a line of help names, and which characters belong to each. There, keys and what they do have at
/// least two spaces between them: "Scroll:  J K  lines    Esc". What a single key does belongs to it.
pub fn keys_in(help: &str) -> Vec<(Range<usize>, Key, bool)> {
    let chars: Vec<char> = help.chars().collect();
    let mut out: Vec<(Range<usize>, Key, bool)> = vec![];
    // True after a single key, which the next words are about.
    let mut open = false;
    for part in split(&chars, 2) {
        let words = split(&chars[part.clone()], 1);
        let word = |w: &Range<usize>| chars[part.start + w.start..part.start + w.end].iter().collect::<String>();
        let keys: Vec<_> = words.iter().map(|w| key_of(word(w).trim_end_matches(','))).collect();
        // "A letter goes there" is not about the key A.
        let is_keys = words.iter().zip(&keys).all(|(w, k)| k.is_some() || word(w) == "1-9");
        if is_keys {
            let found = words.iter().zip(&keys).filter_map(|(w, k)| k.map(|(key, shift)| (part.start + w.start..part.start + w.end, key, shift)));
            out.extend(found);
            open = words.len() == 1;
        } else if std::mem::take(&mut open) {
            if let Some(last) = out.last_mut() {
                last.0.end = part.end;
            }
        }
    }
    out
}

/// The parts between at least so many spaces.
fn split(chars: &[char], spaces: usize) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for (i, _) in chars.iter().enumerate().filter(|(_, c)| **c != ' ') {
        match out.last_mut() {
            Some(last) if i - last.end < spaces => last.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

fn key_of(word: &str) -> Option<(Key, bool)> {
    if let Some(rest) = word.strip_prefix("Shift+") {
        return key_of(rest).map(|(key, _)| (key, true));
    }
    let key = match word {
        "Esc" => Key::Escape,
        "Enter" => Key::Enter,
        "Space" => Key::Space,
        "Backspace" => Key::Backspace,
        "Tab" => Key::Tab,
        _ => {
            let mut chars = word.chars();
            match (chars.next()?, chars.next()) {
                (c @ 'A'..='Z', None) => Key::Letter(c),
                (c @ '1'..='9', None) => Key::Digit(c as u8 - b'0'),
                _ => return None,
            }
        }
    };
    Some((key, false))
}

/// Adds up the turns of a wheel. A touchpad sends many small ones, which would all count as a whole one.
#[derive(Default)]
pub struct Wheel(i32);

impl Wheel {
    /// How many whole steps that makes, negative for down.
    pub fn turn(&mut self, by: i16, touchpad: bool) -> i32 {
        let whole = if touchpad { 60 } else { 120 };
        if self.0.signum() != (by as i32).signum() {
            self.0 = 0;
        }
        self.0 += by as i32;
        let steps = self.0 / whole;
        self.0 %= whole;
        steps
    }
}

/// True if the mouse was really moved since it was at `from`, not only touched.
pub fn has_moved(from: (i32, i32), to: (i32, i32)) -> bool {
    (from.0 - to.0).abs().max((from.1 - to.1).abs()) > 3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(help: &str) -> Vec<(String, Key, bool)> {
        let text = |r: Range<usize>| help.chars().skip(r.start).take(r.len()).collect();
        keys_in(help).into_iter().map(|(r, key, shift)| (text(r), key, shift)).collect()
    }

    #[test]
    fn help_names_its_keys() {
        let letter = |c: char| (c.to_string(), Key::Letter(c), false);
        assert_eq!(
            found("Scroll:  J K  lines    G  top    Shift+G  end    Tab, 1-9  other area    Esc"),
            [
                letter('J'),
                letter('K'),
                ("G  top".into(), Key::Letter('G'), false),
                ("Shift+G  end".into(), Key::Letter('G'), true),
                ("Tab,".into(), Key::Tab, false),
                ("Esc".into(), Key::Escape, false),
            ]
        );
        assert_eq!(found("Send to desktop:  1 3    Esc").len(), 3);
        assert_eq!(found("Space  copy   Backspace   Esc").len(), 3);
    }

    #[test]
    fn sentences_have_no_keys() {
        for text in ["A letter sends its window to desktop 2", "With Shift, a letter closes its window", "", "   "] {
            assert!(found(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn every_help_line_can_be_left_with_the_mouse() {
        use crate::{adjust, grid, hints, mouse, scroll};
        for help in [adjust::HELP, adjust::HELP_FIXED, grid::HELP, grid::HELP_AREA, grid::HELP_AREA_END, grid::HELP_DROP, grid::HELP_MISSING, grid::HELP_PART, hints::HELP_REPORT, mouse::HELP, scroll::HELP, scroll::HELP_MANY] {
            assert_eq!(keys_in(help).last().map(|k| k.1), Some(Key::Escape), "{help}");
        }
    }

    #[test]
    fn small_turns_add_up() {
        let mut w = Wheel::default();
        assert_eq!([120, 240, -120].map(|t| w.turn(t, false)), [1, 2, -1]);
        assert_eq!([20, 20, 20, 50, -20, -40].map(|t| w.turn(t, true)), [0, 0, 1, 0, 0, -1]);
    }
}
