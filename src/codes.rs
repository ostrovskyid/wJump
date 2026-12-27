//! Finds a login code in the texts of a notification. No Windows code.

/// Parts of words that say a code is near, in lowercase.
const SIGNS: [&str; 22] = [
    "code", "passcode", "password", "otp", "pin", "verif", "2fa", "authenticat", "one-time", "login", "log in", "sign in",
    "код", "пароль", "підтвер", "подтвер", "kod", "hasło", "código", "codice", "heslo", "sicherheitscode",
];

/// The first code in the texts of one notification, without spaces and dashes in it.
pub fn find(texts: &[String]) -> Option<String> {
    // The text that has both first: another line can have a number of its own.
    let alone = texts.iter().find_map(|t| in_text(t));
    // Often the title says that it is a code and the text is only the code.
    alone.or_else(|| in_text(&texts.join("\n")))
}

fn in_text(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    // By characters, as lowercase letters can take another number of bytes.
    let at = |sign: &str| lower.match_indices(sign).map(|(i, _)| lower[..i].chars().count()).collect::<Vec<_>>();
    let signs: Vec<_> = SIGNS.iter().flat_map(|s| at(s)).collect();
    let far = |c: &Candidate| {
        // Behind the word is more usual than before it.
        signs.iter().map(|&s| if c.start >= s { c.start - s } else { 2 * (s - c.start) }).min()
    };
    let all: Vec<_> = candidates(text).into_iter().filter_map(|c| Some((far(&c)?, c))).collect();
    all.into_iter().min_by_key(|(far, c)| (!c.only_digits, *far)).map(|(_, c)| c.code)
}

struct Candidate {
    code: String,
    start: usize,
    only_digits: bool,
}

/// Everything that is written like a code.
fn candidates(text: &str) -> Vec<Candidate> {
    let chars: Vec<char> = text.chars().collect();
    let mut words: Vec<(usize, usize)> = vec![];
    for (i, c) in chars.iter().enumerate() {
        match words.last_mut() {
            _ if !c.is_ascii_alphanumeric() => {}
            Some((_, end)) if *end == i => *end = i + 1,
            _ => words.push((i, i + 1)),
        }
    }
    let digits = |&(a, b): &(usize, usize)| chars[a..b].iter().all(char::is_ascii_digit);
    let mut found = vec![];
    let mut i = 0;
    while i < words.len() {
        let (start, mut end) = words[i];
        // "482 913" and "482-913"
        let halves = words.get(i + 1).filter(|next| {
            let same = next.1 - next.0 == end - start && matches!(end - start, 3 | 4);
            same && next.0 == end + 1 && matches!(chars[end], ' ' | '-' | '\u{a0}') && digits(&(start, end)) && digits(next)
        });
        let together = halves.is_some();
        if let Some(next) = halves {
            end = next.1;
            i += 1;
        }
        i += 1;
        let before = start.checked_sub(1).map(|b| chars[b]);
        let after = |n: usize| chars.get(end + n).copied();
        let number = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        // Part of a price, time, date, phone number, card or address.
        let part = before.is_some_and(|c| "+$€£₴#*•…/@_.:,".contains(c) && (c != ':' && c != '.' && c != ',' || number(start.checked_sub(2).map(|b| chars[b]))))
            || after(0).is_some_and(|c| "$€£₴%/@_".contains(c) || ("-.:,".contains(c) && number(after(1))))
            || (before == Some('-') && number(start.checked_sub(2).map(|b| chars[b])));
        let code: String = chars[start..end].iter().filter(|c| c.is_ascii_alphanumeric()).collect();
        let only_digits = code.bytes().all(|b| b.is_ascii_digit());
        let mixed = code.bytes().any(|b| b.is_ascii_digit())
            && code.bytes().any(|b| b.is_ascii_uppercase())
            && !code.bytes().any(|b| b.is_ascii_lowercase());
        let fits = if only_digits { (4..=8).contains(&code.len()) } else { mixed && (5..=8).contains(&code.len()) };
        if fits && (!part || together) {
            found.push(Candidate { code, start, only_digits });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(texts: &[&str]) -> Option<String> {
        find(&texts.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn codes_are_found_as_they_are_usually_written() {
        for (texts, code) in [
            (&["Messages", "Your verification code is 482913."][..], "482913"),
            (&["482 913 is your login code"], "482913"),
            (&["Bank", "Code: 482-913. Don't share it"], "482913"),
            (&["G-482913 is your Google verification code"], "482913"),
            (&["Your security code", "7315"], "7315"),
            (&["Ваш код підтвердження: 90210"], "90210"),
            (&["Код для входа 5521, никому не сообщайте"], "5521"),
            (&["Use X7K29P to sign in"], "X7K29P"),
            (&["Your code is 481516. It works until 12:30, 05.01.2027"], "481516"),
            (&["Pay $1200 at shop 4455 with code 993311"], "993311"),
        ] {
            assert_eq!(found(texts).as_deref(), Some(code), "{texts:?}");
        }
    }

    #[test]
    fn other_numbers_are_no_codes() {
        for texts in [
            &["Meeting at 1530", "Room 4021"][..],
            &["Your code review starts at 15:30"],
            &["Password changed", "Card *4455, 1200.50 left"],
            &["Call +380501234567 about the code"],
            &["PIN changed on 05.01.2027"],
            &[],
        ] {
            assert_eq!(found(texts), None, "{texts:?}");
        }
    }
}
