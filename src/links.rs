//! Links with a gap, such as `g rust` for a web search. The user adds them in the settings. No Windows code.

use std::fmt;

const GAP: &str = "%s";

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// Typed first.
    pub word: String,
    pub name: String,
    pub address: String,
}

impl Link {
    /// "g | Google | https://www.google.com/search?q=%s"
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts = text.splitn(3, '|').map(str::trim);
        let (Some(word), Some(name), Some(address)) = (parts.next(), parts.next(), parts.next()) else {
            return Err("should be: word | name | address with %s".into());
        };
        if word.is_empty() || word.contains(char::is_whitespace) {
            return Err(format!("\"{word}\" should be a single word"));
        }
        let rest = address.strip_prefix("https://").or(address.strip_prefix("http://"));
        // What is typed must never choose the site.
        let site = rest.and_then(|r| r.split(['/', '?', '#']).next()).filter(|s| !s.is_empty() && !s.contains(GAP));
        if site.is_none() || !address.contains(GAP) || address.contains(char::is_whitespace) {
            return Err(format!("\"{word}\" needs an address with https:// and %s where the text goes"));
        }
        let name = if name.is_empty() { word } else { name };
        Ok(Self { word: word.to_lowercase(), name: name.into(), address: address.into() })
    }

    pub fn with(&self, text: &str) -> String {
        self.address.replace(GAP, &encoded(text))
    }
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} | {} | {}", self.word, self.name, self.address)
    }
}

/// So that no character means something else in an address.
pub fn encoded(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_goes_into_the_gap() {
        let link = Link::parse("G | Google | https://www.google.com/search?q=%s&hl=en").unwrap();
        assert_eq!(link.with("a&b %s \u{444}"), "https://www.google.com/search?q=a%26b%20%25s%20%D1%84&hl=en");
        assert_eq!(Link::parse(&link.to_string()), Ok(link));
        assert_eq!(Link::parse("w||https://en.wikipedia.org/wiki/%s").unwrap().name, "w");
    }

    #[test]
    fn only_web_addresses_with_a_gap_are_taken() {
        let bad = ["g", "g | Google", "g h | G | https://a.b/%s", "g | G | https://a.b/", "g | G | file:///c:/%s", "g | G | https://%s/", "g | G | https://a.%s", " | G | https://a.b/%s", "g | G | https:///%s"];
        assert!(bad.iter().all(|b| Link::parse(b).is_err()), "{:?}", bad.map(|b| Link::parse(b).is_ok()));
    }
}
