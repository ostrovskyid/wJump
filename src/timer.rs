//! What `timer 10 tea` means, and how the time left is shown. No Windows code.

use std::time::Duration;

/// The word for it in the launcher and the palette.
pub const WORD: &str = "timer";
/// What the list calls it.
pub const NAME: &str = "Timer, as in: timer 10";
pub const HELP: &str = "Type how long after it: timer 10, timer 90s, timer 1h, timer 5 tea";
const LONGEST: u64 = 24 * 60 * 60;

/// "10", "90s", "1:30" or "1h", with what it is for behind it. None without a time.
pub fn parse(text: &str) -> Option<(Duration, String)> {
    let (time, label) = text.trim().split_once(char::is_whitespace).unwrap_or((text.trim(), ""));
    let number = |t: &str| t.parse::<u64>().ok();
    let seconds = if let Some((minutes, seconds)) = time.split_once(':') {
        number(minutes)?.checked_mul(60)?.checked_add(number(seconds).filter(|s| *s < 60)?)?
    } else {
        let digits = time.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let unit = match time[digits.len()..].to_lowercase().as_str() {
            "" | "m" | "min" => 60,
            "s" | "sec" => 1,
            "h" => 3600,
            _ => return None,
        };
        number(digits)?.checked_mul(unit)?
    };
    (1..=LONGEST).contains(&seconds).then(|| (Duration::from_secs(seconds), label.trim().to_string()))
}

/// In minutes, and in seconds only at the end, so it rarely has to be drawn again.
pub fn left(time: Duration) -> String {
    // Started just now, all of it is left.
    let seconds = time.as_millis().div_ceil(1000);
    match seconds {
        0..=59 => format!("{seconds} s"),
        60..=3599 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{}:{:02} h", seconds.div_ceil(60) / 60, seconds.div_ceil(60) % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_people_type_them() {
        let seconds = |text| parse(text).map(|t| t.0.as_secs());
        assert_eq!(["10", "90s", "1:30", "2h", " 5 min", "15min"].map(seconds), [600, 90, 90, 7200, 300, 900].map(Some));
        assert_eq!(["", "tea", "0", "1:75", "10x", "25h", "99999999999999999999", "-5"].map(seconds), [None; 8]);
        assert_eq!(parse("5 green tea").unwrap().1, "green tea");
    }

    #[test]
    fn the_time_left_is_short() {
        let show = |s| left(Duration::from_secs(s));
        assert_eq!([600, 599, 541, 540, 60, 59, 0].map(show), ["10 min", "10 min", "10 min", "9 min", "1 min", "59 s", "0 s"]);
        assert_eq!([3600, 5400].map(show), ["1:00 h", "1:30 h"]);
        assert_eq!(left(Duration::from_millis(59_900)), "1 min");
    }
}
