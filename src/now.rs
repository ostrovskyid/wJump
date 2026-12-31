//! What matters right now, for one place on the dock. No Windows code.

use crate::extension::Tone;
use std::time::Duration;

/// The most important one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Now {
    /// The keys and clicks of the user are recorded.
    Recording,
    /// wJump is off in this app.
    Off,
    /// A login code came. The code itself is never shown.
    Code,
    CapsLock,
    /// An app listens.
    Microphone,
    Playing,
    /// We paused it, and can go on.
    Paused,
}

/// A code is not valid for much longer.
pub const CODE_LASTS: Duration = Duration::from_secs(3 * 60);
/// After that nobody waits for the music.
pub const PAUSE_LASTS: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, Debug, Default)]
pub struct Signs {
    pub recording: bool,
    pub off: bool,
    /// How long ago it came.
    pub code: Option<Duration>,
    pub capslock: bool,
    pub microphone: bool,
    pub playing: bool,
    pub paused: Option<Duration>,
}

impl Signs {
    pub fn first(&self) -> Option<Now> {
        let all = [
            (self.recording, Now::Recording),
            (self.off, Now::Off),
            (self.code.is_some_and(|t| t < CODE_LASTS), Now::Code),
            (self.capslock, Now::CapsLock),
            (self.microphone, Now::Microphone),
            (self.playing, Now::Playing),
            (self.paused.is_some_and(|t| t < PAUSE_LASTS), Now::Paused),
        ];
        all.into_iter().find(|a| a.0).map(|a| a.1)
    }
}

impl Now {
    pub fn text(self) -> &'static str {
        match self {
            Now::Recording => "REC",
            Now::Off => "off here",
            Now::Code => "code",
            Now::CapsLock => "CAPS",
            Now::Microphone => "mic",
            Now::Playing => "playing",
            Now::Paused => "paused",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Now::Recording => Tone::Bad,
            Now::Off | Now::CapsLock | Now::Microphone => Tone::Warning,
            Now::Code => Tone::Good,
            Now::Playing | Now::Paused => Tone::Usual,
        }
    }
}

/// The program that Windows notes for the microphone, as "C:#Apps#call.exe".
pub fn program(noted: &str) -> String {
    noted.replace('#', "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_most_important_one_shows() {
        let mut all = Signs { recording: true, off: true, code: Some(Duration::ZERO), capslock: true, microphone: true, playing: true, paused: Some(Duration::ZERO) };
        let mut order = vec![];
        while let Some(now) = all.first() {
            order.push(now);
            match now {
                Now::Recording => all.recording = false,
                Now::Off => all.off = false,
                Now::Code => all.code = None,
                Now::CapsLock => all.capslock = false,
                Now::Microphone => all.microphone = false,
                Now::Playing => all.playing = false,
                Now::Paused => all.paused = None,
            }
        }
        assert_eq!(order.len(), 7);
        assert!(order.is_sorted());
    }

    #[test]
    fn a_code_and_a_pause_do_not_stay() {
        assert_eq!(Signs { code: Some(Duration::from_secs(60)), ..Default::default() }.first(), Some(Now::Code));
        assert_eq!(Signs { code: Some(CODE_LASTS), ..Default::default() }.first(), None);
        assert_eq!(Signs { paused: Some(PAUSE_LASTS), ..Default::default() }.first(), None);
    }

    #[test]
    fn programs_are_found_by_their_path() {
        assert_eq!(program("C:#Program Files#Call#call.exe"), "C:\\Program Files\\Call\\call.exe");
    }
}
