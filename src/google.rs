//! Looks up the selected text in the browser.

use crate::clipboard;
use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Longer than any sensible search, and short enough for every browser.
const LONGEST: usize = 500;

pub fn search_selection() {
    clipboard::in_background(|| {
        let text = clipboard::copied_selection();
        if let Some(address) = text.ok().flatten().as_deref().and_then(address) {
            unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL) };
        }
    });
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
    fn special_characters_survive_in_the_address() {
        let q = |text| address(text).map(|a| a.split_once("?q=").unwrap().1.to_string());
        assert_eq!(q(" C++ &\r\n #1 ").unwrap(), "C%2B%2B%20%26%20%231");
        assert_eq!(q("кіт").unwrap(), "%D0%BA%D1%96%D1%82");
        assert_eq!(q(" \r\n"), None);
        assert_eq!(q(&"a".repeat(9000)).unwrap().len(), LONGEST);
    }
}
