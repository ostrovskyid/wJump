//! The panel for the day: what plays, a timer, what was copied, what is to do, and the month. No Windows code.

use crate::board::{Shape, Tile};
use crate::canvas::Image;
use crate::commands::Command;
use crate::input::{Key, Press};
use crate::pointer::Under;
use std::sync::Arc;
use std::time::Duration;

pub const HELP: &str = "1-9  done    Left Right  month    Esc";
pub const HELP_TYPING: &str = "Enter  keep it    Esc  back";
/// For what was copied, the newest first.
const COPIED: &str = "QWE";
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const LONGEST: usize = 100;

/// Days since 1970-01-01, as in the algorithm of Howard Hinnant.
pub fn day_of(year: i32, month: u32, day: u32) -> i32 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((month as i32 + 9) % 12) + 2) / 5 + day as i32 - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

pub fn date_of(day: i32) -> (i32, u32, u32) {
    let z = day + 719_468;
    let (era, rest) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let of_era = (rest - rest / 1460 + rest / 36_524 - rest / 146_096) / 365;
    let of_year = rest - (365 * of_era + of_era / 4 - of_era / 100);
    let m = (5 * of_year + 2) / 153;
    let month = (m + 2) % 12 + 1;
    (of_era + era * 400 + (month <= 2) as i32, month as u32, (of_year - (153 * m + 2) / 5 + 1) as u32)
}

/// 0 is Monday.
fn weekday(day: i32) -> i32 {
    (day + 3).rem_euclid(7)
}

/// What it is now, where the user is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub day: i32,
    /// Since midnight.
    pub minute: u16,
    pub second: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// When it was written down.
    day: i32,
    /// In minutes since midnight. wJump reminds of it then.
    time: Option<u16>,
    pub text: String,
    pub done: bool,
}

/// What is to do, in the order it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tasks(Vec<Task>);

fn time_of(word: &str) -> Option<u16> {
    let (h, m) = word.split_once(':')?;
    let number = |t: &str, most: u16| {
        let digits = (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| t.parse::<u16>().ok()).flatten().filter(|n| *n < most)
    };
    (m.len() == 2).then_some(())?;
    Some(number(h, 24)? * 60 + number(m, 60)?)
}

fn time(minutes: u16) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

impl Tasks {
    /// One line each, as in "[x] 2027-01-02 13:00 lunch". Lines that are not like this are left out.
    pub fn parse(text: &str) -> Self {
        let line = |l: &str| {
            let (done, rest) = l.strip_prefix("[x] ").map(|r| (true, r)).or_else(|| l.strip_prefix("[ ] ").map(|r| (false, r)))?;
            let (date, rest) = rest.split_once(' ')?;
            let mut date = date.splitn(3, '-').map(|p| p.parse::<u32>().ok());
            let (y, m, d) = (date.next()??, date.next()??, date.next()??);
            if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
                return None;
            }
            let first = rest.split_once(' ').and_then(|(t, text)| Some((time_of(t)?, text)));
            let text = first.map_or(rest, |f| f.1).trim();
            (!text.is_empty()).then(|| Task { day: day_of(y as i32, m, d), time: first.map(|f| f.0), text: text.into(), done })
        };
        Self(text.trim_start_matches('\u{FEFF}').lines().filter_map(line).collect())
    }

    /// "lunch 13:00" or "13:00 lunch" is one with a time. False if there is nothing to do in it.
    pub fn add(&mut self, text: &str, now: Clock) -> bool {
        let words: Vec<&str> = text.split_whitespace().collect();
        let (time, words) = match words.as_slice() {
            [all @ .., last] if !all.is_empty() && time_of(last).is_some() => (time_of(last), all),
            [first, all @ ..] if !all.is_empty() && time_of(first).is_some() => (time_of(first), all),
            all => (None, all),
        };
        if words.is_empty() {
            return false;
        }
        self.0.push(Task { day: now.day, time, text: words.join(" "), done: false });
        self.sort();
        true
    }

    /// Those with a time first. The others stay as they were written.
    fn sort(&mut self) {
        self.0.sort_by_key(|t| t.time.unwrap_or(u16::MAX));
    }

    /// What was done before today is gone. True if something is.
    pub fn tidy(&mut self, today: i32) -> bool {
        let before = self.0.len();
        self.0.retain(|t| !t.done || t.day >= today);
        before != self.0.len()
    }

    fn toggle(&mut self, index: usize, today: i32) -> bool {
        let Some(task) = self.0.get_mut(index) else { return false };
        task.done = !task.done;
        // It stays on the list for the day on which it was done.
        if task.done && task.day < today {
            (task.day, task.time) = (today, None);
        }
        true
    }

    /// What to remind of after one minute of today and until another.
    pub fn due(&self, today: i32, after: Option<u16>, until: u16) -> Vec<String> {
        let is_due = |t: &&Task| !t.done && t.day == today && t.time.is_some_and(|m| m <= until && after.is_none_or(|a| m > a));
        self.0.iter().filter(is_due).map(|t| format!("{}  {}", time(t.time.unwrap_or(0)), t.text)).collect()
    }

    /// How long until the next one that has a time today.
    pub fn next(&self, now: Clock) -> Option<Duration> {
        let times = self.0.iter().filter(|t| !t.done && t.day == now.day).filter_map(|t| t.time).filter(|m| *m > now.minute);
        times.min().map(|m| Duration::from_secs(((m - now.minute) * 60).saturating_sub(now.second).into()))
    }
}

impl std::fmt::Display for Tasks {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for t in &self.0 {
            let (y, m, d) = date_of(t.day);
            let at = t.time.map(|m| time(m) + " ").unwrap_or_default();
            writeln!(f, "[{}] {y}-{m:02}-{d:02} {at}{}", if t.done { 'x' } else { ' ' }, t.text)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Music {
    pub title: String,
    pub artist: String,
    pub plays: bool,
    /// How far it is, and how long all of it is. A live stream has neither.
    pub at: Option<(Duration, Duration)>,
    pub cover: Option<Arc<Image>>,
}

#[derive(Debug, Default)]
pub struct Today {
    pub now: Clock,
    /// As the user has it in Windows.
    pub clock: String,
    /// The day a week starts with. 0 is Monday.
    pub week_starts: i32,
    pub music: Option<Music>,
    /// What is left of the timer.
    pub timer: Option<String>,
    /// The last ones, with how long ago that was. None if wJump doesn't keep them.
    pub copied: Option<Vec<(u32, String, String)>>,
    pub tasks: Tasks,
    /// How many months from this one.
    pub month: i32,
    pub typing: Option<(For, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    Task,
    Timer,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Ignore,
    Redraw,
    Cancel,
    /// The tasks are different now.
    Save,
    Do(Command),
    /// Starts one as it was typed, or stops it if this is empty.
    Timer(String),
    /// 25 minutes without notifications.
    Focus,
    /// One of those copied before.
    Paste(u32),
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn key(letter: char) -> Option<Under> {
    Some(Under::Key(Key::Letter(letter), false))
}

impl Today {
    pub fn key(&mut self, press: Press) -> Outcome {
        if let Some((what, text)) = &mut self.typing {
            let what = *what;
            match press.key {
                Key::Escape => self.typing = None,
                Key::Backspace => _ = text.pop(),
                Key::Enter if press.repeat => return Outcome::Ignore,
                Key::Enter => {
                    let text = std::mem::take(text);
                    self.typing = None;
                    return match what {
                        For::Timer if !text.trim().is_empty() => Outcome::Timer(text),
                        For::Task if self.tasks.add(&text, self.now) => Outcome::Save,
                        _ => Outcome::Redraw,
                    };
                }
                _ if press.types() && !press.mods.ctrl && text.chars().count() < LONGEST => text.extend(press.text),
                _ => return Outcome::Ignore,
            }
            return Outcome::Redraw;
        }
        match press.key {
            Key::Left => self.month -= 1,
            Key::Right => self.month += 1,
            _ if press.repeat => return Outcome::Ignore,
            Key::Escape | Key::Backspace => return Outcome::Cancel,
            Key::Letter('N') => self.typing = Some((For::Task, String::new())),
            Key::Letter('T') => self.typing = Some((For::Timer, String::new())),
            Key::Digit(n) if self.tasks.toggle(n as usize - 1, self.now.day) => return Outcome::Save,
            Key::Letter(c) => return self.letter(c),
            _ => return Outcome::Ignore,
        }
        Outcome::Redraw
    }

    fn letter(&self, c: char) -> Outcome {
        let copied = COPIED.find(c).and_then(|i| self.copied.as_ref()?.get(i));
        match c {
            _ if copied.is_some() => Outcome::Paste(copied.map_or(0, |c| c.0)),
            'H' if self.music.is_some() => Outcome::Do(Command::PreviousTrack),
            'P' if self.music.is_some() => Outcome::Do(Command::PlayPause),
            'L' if self.music.is_some() => Outcome::Do(Command::NextTrack),
            'A' => Outcome::Timer("5".into()),
            'S' => Outcome::Timer("15".into()),
            'D' => Outcome::Focus,
            'F' if self.timer.is_some() => Outcome::Timer(String::new()),
            'V' if self.copied.is_some() => Outcome::Do(Command::Clipboard),
            'I' => Outcome::Do(Command::History),
            'C' => Outcome::Do(Command::Controls),
            _ => Outcome::Ignore,
        }
    }

    pub fn help(&self) -> &'static str {
        if self.typing.is_some() { HELP_TYPING } else { HELP }
    }

    /// All of it, row by row. Without the month if the screen is too small for it.
    pub fn rows(&self, with_month: bool) -> Vec<Vec<Tile>> {
        let button = |letter, picture: Option<char>, name: &str| Tile {
            shape: Shape::Button, pick: key(letter), picture, key: Some(letter), name: name.into(), ..Default::default()
        };
        let (_, month, day) = date_of(self.now.day);
        let date = format!("{}, {} {day}", DAYS[weekday(self.now.day) as usize], MONTHS[month as usize - 1]);
        let mut rows = vec![vec![Tile { shape: Shape::Head, name: date, note: self.clock.clone(), ..Default::default() }]];
        if let Some(m) = &self.music {
            let times = m.at.map(|(at, all)| format!("{} / {}", clock(at.min(all)), clock(all))).unwrap_or_default();
            let level = m.at.filter(|a| !a.1.is_zero()).map(|(at, all)| ((at.as_millis() * 100 / all.as_millis()).min(100) as u8, m.plays));
            let name = if m.title.is_empty() { "Something plays".into() } else { m.title.clone() };
            rows.push(vec![Tile { shape: Shape::Music, image: m.cover.clone(), name, note: format!("{}\t{times}", m.artist), level, ..Default::default() }]);
            let play = if m.plays { button('P', Some('\u{E769}'), "Pause") } else { button('P', Some('\u{E768}'), "Play") };
            rows.push(vec![button('H', Some('\u{E892}'), "Previous"), play, button('L', Some('\u{E893}'), "Next")]);
        }
        let timer = match &self.timer {
            Some(left) => Tile { on: true, ..button('F', Some('\u{E71A}'), left) },
            None => button('T', Some('\u{E916}'), "Timer"),
        };
        rows.push(vec![timer, button('A', None, "5 min"), button('S', None, "15 min"), button('D', None, "Focus 25")]);
        let line = |what, hint: &str, letter, picture| {
            let typed = self.typing.as_ref().filter(|t| t.0 == what).map(|t| &t.1);
            Tile {
                pick: key(letter),
                picture: Some(picture),
                key: typed.is_none().then_some(letter),
                name: typed.map_or(hint.into(), |t| format!("{t}\u{2502}")),
                dim: typed.is_none(),
                on: typed.is_some(),
                ..Default::default()
            }
        };
        if matches!(self.typing, Some((For::Timer, _))) {
            rows.push(vec![line(For::Timer, "", 'T', '\u{E916}')]);
        }
        for (i, task) in self.tasks.0.iter().take(9).enumerate() {
            let number = i as u8 + 1;
            rows.push(vec![Tile {
                pick: Some(Under::Key(Key::Digit(number), false)),
                picture: Some(if task.done { '\u{E73A}' } else { '\u{E739}' }),
                key: Some((b'0' + number) as char),
                name: task.text.clone(),
                note: task.time.map(time).unwrap_or_default(),
                dim: task.done,
                ..Default::default()
            }]);
        }
        rows.push(vec![line(For::Task, "Add to do, as in: lunch 13:00", 'N', '\u{E710}')]);
        for ((_, title, age), letter) in self.copied.iter().flatten().zip(COPIED.chars()) {
            rows.push(vec![Tile { pick: key(letter), picture: Some('\u{E8C8}'), key: Some(letter), name: title.clone(), note: age.clone(), ..Default::default() }]);
        }
        let mut more = vec![button('I', Some('\u{EA8F}'), "Notifications")];
        more.extend(self.copied.is_some().then(|| button('V', Some('\u{E8C8}'), "Copied")));
        more.push(button('C', Some('\u{E713}'), "Controls"));
        rows.push(more);
        if with_month {
            rows.extend(self.month());
        }
        rows
    }

    fn month(&self) -> Vec<Vec<Tile>> {
        let (year, month, _) = date_of(self.now.day);
        let months = year * 12 + month as i32 - 1 + self.month;
        let (year, month) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
        let first = day_of(year, month, 1);
        let next = if month == 12 { day_of(year + 1, 1, 1) } else { day_of(year, month + 1, 1) };
        let start = first - (weekday(first) - self.week_starts).rem_euclid(7);
        let go = |picture, to| Tile { shape: Shape::Button, pick: Some(Under::Key(to, false)), picture: Some(picture), ..Default::default() };
        let title = Tile { shape: Shape::Button, name: format!("{} {year}", MONTHS[month as usize - 1]), ..Default::default() };
        let day = |name: String, dim, on| Tile { shape: Shape::Day, name, dim, on, ..Default::default() };
        let mut rows = vec![vec![go('\u{E76B}', Key::Left), title, go('\u{E76C}', Key::Right)]];
        rows.push((0..7).map(|i| day(DAYS[(self.week_starts + i).rem_euclid(7) as usize][..2].into(), true, false)).collect());
        // Always six weeks, so the panel keeps its size.
        for week in 0..6 {
            let days = (start + week * 7..).take(7);
            rows.push(days.map(|d| day(date_of(d).2.to_string(), !(first..next).contains(&d), d == self.now.day)).collect());
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Mods;

    fn press(key: Key) -> Press {
        Press { key, text: None, mods: Mods::default(), repeat: false }
    }

    fn type_text(t: &mut Today, text: &str) {
        text.chars().for_each(|c| _ = t.key(Press { text: Some(c), ..press(Key::Other) }));
    }

    /// Saturday, 2027-01-02, 12:30:20.
    fn now() -> Clock {
        Clock { day: day_of(2027, 1, 2), minute: 750, second: 20 }
    }

    #[test]
    fn days_are_counted_right() {
        assert_eq!((day_of(1970, 1, 1), day_of(2000, 3, 1), weekday(0)), (0, 11_017, 3));
        assert_eq!(DAYS[weekday(now().day) as usize], "Saturday");
        (-200_000..200_000).step_by(7).for_each(|d| {
            let (y, m, day) = date_of(d);
            assert_eq!(day_of(y, m, day), d);
        });
        assert_eq!((date_of(day_of(2028, 2, 28) + 1), date_of(day_of(2100, 2, 28) + 1)), ((2028, 2, 29), (2100, 3, 1)));
    }

    #[test]
    fn tasks_are_read_as_people_type_them() {
        let mut t = Tasks::default();
        assert!(t.add("call the bank", now()) && t.add(" lunch 13:00 ", now()) && t.add("9:05 tea with 2 friends", now()));
        assert!(!t.add("  ", now()) && t.add("13:00", now()), "only a time is a text");
        assert_eq!(t.to_string(), "[ ] 2027-01-02 9:05 tea with 2 friends\n[ ] 2027-01-02 13:00 lunch\n[ ] 2027-01-02 call the bank\n[ ] 2027-01-02 13:00\n");
        assert_eq!(Tasks::parse(&t.to_string()), t);
        assert_eq!(Tasks::parse("hello\n[ ] 2027-13-02 x\n[x] 2027-01-02 \n[x] 2027-01-02 25:00 x").0.len(), 1);
        assert_eq!(["24:00", "1:5", "1:60", "x:10", "123:00", "-1:00", "+1:00"].map(time_of), [None; 7]);
    }

    #[test]
    fn it_reminds_once_and_only_today() {
        let mut t = Tasks::parse("[ ] 2027-01-01 12:00 old\n[ ] 2027-01-02 12:30 now\n[ ] 2027-01-02 13:00 lunch\n[x] 2027-01-02 12:40 done");
        let today = now().day;
        assert_eq!(t.due(today, Some(749), 750), ["12:30  now"]);
        assert_eq!(t.due(today, Some(750), 760), [""; 0]);
        assert_eq!(t.next(now()), Some(Duration::from_secs(29 * 60 + 40)));
        assert!(t.toggle(2, today));
        assert_eq!(t.next(now()), None);
    }

    #[test]
    fn what_was_done_is_gone_the_next_day() {
        let mut t = Tasks::parse("[ ] 2027-01-01 old\n[x] 2027-01-01 done");
        assert!(t.tidy(now().day) && !t.tidy(now().day));
        t.toggle(0, now().day);
        assert!(!t.tidy(now().day), "it stays for today");
        assert!(t.tidy(now().day + 1) && t.0.is_empty());
    }

    #[test]
    fn keys_do_what_the_panel_shows() {
        let mut t = Today { now: now(), ..Default::default() };
        let letter = |t: &mut Today, c| t.key(press(Key::Letter(c)));
        assert_eq!("HPLFQV".chars().map(|c| letter(&mut t, c)).filter(|o| *o != Outcome::Ignore).count(), 0, "there is nothing for them");
        t.copied = Some(vec![(7, "text".into(), "now".into())]);
        t.music = Some(Music::default());
        t.timer = Some("3 min".into());
        assert_eq!((letter(&mut t, 'Q'), letter(&mut t, 'W')), (Outcome::Paste(7), Outcome::Ignore));
        assert_eq!((letter(&mut t, 'P'), letter(&mut t, 'F')), (Outcome::Do(Command::PlayPause), Outcome::Timer(String::new())));
        assert_eq!(t.key(press(Key::Digit(1))), Outcome::Ignore);
        letter(&mut t, 'N');
        type_text(&mut t, "tea 14:00x");
        t.key(press(Key::Backspace));
        assert_eq!(t.key(press(Key::Enter)), Outcome::Save);
        assert_eq!(t.key(press(Key::Digit(1))), Outcome::Save);
        assert_eq!(t.tasks.to_string(), "[x] 2027-01-02 14:00 tea\n");
        letter(&mut t, 'T');
        type_text(&mut t, "10 tea");
        assert_eq!(t.key(press(Key::Enter)), Outcome::Timer("10 tea".into()));
        letter(&mut t, 'N');
        assert_eq!((t.key(press(Key::Escape)), t.key(press(Key::Escape))), (Outcome::Redraw, Outcome::Cancel));
    }

    #[test]
    fn every_key_is_there_once_and_a_click_does_the_same() {
        let t = Today {
            now: now(),
            music: Some(Music::default()),
            copied: Some(vec![(1, "a".into(), String::new()); 5]),
            tasks: Tasks::parse(&"[ ] 2027-01-02 x\n".repeat(12)),
            ..Default::default()
        };
        let all: Vec<Tile> = t.rows(true).concat();
        let mut keys: Vec<char> = all.iter().filter_map(|t| t.key).collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();
        assert_eq!((keys.len(), count), (23, 23));
        for tile in all.iter().filter(|t| t.key.is_some()) {
            let (Some(Under::Key(k, false)), c) = (tile.pick, tile.key) else { panic!("{tile:?}") };
            assert_eq!(k.label(), c);
        }
    }

    #[test]
    fn the_month_starts_on_the_right_day() {
        let mut t = Today { now: now(), ..Default::default() };
        let names = |t: &Today| t.month().iter().map(|r| r.iter().map(|d| d.name.clone()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
        // January 2027 starts on a Friday.
        assert_eq!(names(&t)[..3], [" January 2027 ", "Mo Tu We Th Fr Sa Su", "28 29 30 31 1 2 3"]);
        assert!(t.month()[2][5].on && t.month()[2][0].dim && !t.month()[2][4].dim);
        t.week_starts = 6;
        assert_eq!(names(&t)[1..3], ["Su Mo Tu We Th Fr Sa", "27 28 29 30 31 1 2"]);
        t.key(press(Key::Left));
        assert_eq!(names(&t)[0], " December 2026 ");
        (0..2).for_each(|_| _ = t.key(press(Key::Right)));
        assert_eq!((names(&t)[0].as_str(), t.month().len()), (" February 2027 ", 8));
    }
}
