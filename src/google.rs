//! Looks up the selected text in the browser.

use crate::clipboard::{self, Problem};
use crate::{action, select};
use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Longer than any sensible search, and short enough for every browser.
const LONGEST: usize = 500;

pub fn search_selection() {
    clipboard::in_background(|| search(selection(), Problem::NotSelected));
}

/// Looks up what was just selected by dragging from here to there, over text with this first and last word.
/// Where nothing can be selected, something else can still be, and must not be sent.
pub fn search_dragged(from: (i32, i32), to: (i32, i32), [first, last]: [String; 2]) {
    clipboard::in_background(move || {
        let ours = |text: &String| {
            select::is_about(text, &first, &last) || {
                // Text that can't be read well. Selecting less of it must give the beginning of it.
                let half = ((from.0 + to.0) / 2, (from.1 + to.1) / 2);
                action::select_now(from, half).is_ok() && selection().is_some_and(|less| is_beginning(&less, text))
            }
        };
        search(selection().filter(ours), Problem::CantBeSelected);
    });
}

fn selection() -> Option<String> {
    clipboard::copied_selection().ok().flatten()
}

fn is_beginning(less: &str, text: &str) -> bool {
    let (less, text) = (less.trim(), text.trim());
    !less.is_empty() && less != text && text.starts_with(less)
}

fn search(text: Option<String>, otherwise: Problem) {
    match text.as_deref().and_then(address) {
        Some(address) => {
            unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL) };
        }
        None => otherwise.tell(),
    }
}

/// None if there is nothing to look up.
fn address(text: &str) -> Option<String> {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let query: String = words.chars().take(LONGEST).collect();
    let mut out = String::from("https://www.google.com/search?q=");
    for b in query.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    (!query.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_selection_is_not_the_dragged_one() {
        assert!(is_beginning("при", "привіт світ") && is_beginning("你好 ", "你好世界"));
        assert!(!is_beginning("old secret", "old secret"));
        assert!(!is_beginning("", "old secret") && !is_beginning("світ", "привіт світ"));
    }

    #[test]
    fn special_characters_survive_in_the_address() {
        let q = |text| address(text).map(|a| a.split_once("?q=").unwrap().1.to_string());
        assert_eq!(q(" C++ &\r\n #1 ").unwrap(), "C%2B%2B%20%26%20%231");
        assert_eq!(q("кіт").unwrap(), "%D0%BA%D1%96%D1%82");
        assert_eq!(q(" \r\n"), None);
        assert_eq!(q(&"a".repeat(9000)).unwrap().len(), LONGEST);
    }
}
