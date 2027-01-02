//! The signs for network, volume and battery on the dock: which picture each has. They come from the font that
//! Windows has for its own. No Windows code.

use crate::extension::Tone;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    Nothing,
    /// There is one, but it doesn't lead to the internet.
    NoInternet,
    Cable,
    /// How strong it is, 0 to 5.
    Wifi(u8),
    Mobile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    pub percent: u8,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub plugged_in: bool,
}

/// None for what isn't there, isn't known yet or has no place on the dock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signs {
    pub network: Option<Network>,
    pub volume: Option<Volume>,
    pub battery: Option<Battery>,
}

impl Network {
    pub fn picture(self) -> char {
        match self {
            Self::Nothing => '\u{F384}',
            Self::NoInternet => '\u{E774}',
            Self::Cable => '\u{E839}',
            Self::Wifi(0..=1) => '\u{E872}',
            Self::Wifi(2) => '\u{E873}',
            Self::Wifi(3) => '\u{E874}',
            Self::Wifi(_) => '\u{E701}',
            Self::Mobile => '\u{E870}',
        }
    }

    pub fn tone(self) -> Tone {
        if matches!(self, Self::Nothing | Self::NoInternet) { Tone::Warning } else { Tone::Usual }
    }
}

impl Volume {
    pub fn picture(self) -> char {
        match self.percent {
            _ if self.muted => '\u{E74F}',
            0 => '\u{E992}',
            1..=33 => '\u{E993}',
            34..=66 => '\u{E994}',
            _ => '\u{E995}',
        }
    }
}

impl Battery {
    /// One for every tenth. The last of each row is somewhere else in the font.
    pub fn picture(self) -> char {
        let tenth = (self.percent.min(100) as u32 + 5) / 10;
        let code = match (self.plugged_in, tenth) {
            (false, 10) => 0xE83F,
            (false, n) => 0xE850 + n,
            (true, 10) => 0xEA93,
            (true, 9) => 0xE83E,
            (true, n) => 0xE85A + n,
        };
        char::from_u32(code).unwrap_or(' ')
    }

    pub fn tone(self) -> Tone {
        match self.percent {
            _ if self.plugged_in => Tone::Usual,
            0..=10 => Tone::Bad,
            11..=20 => Tone::Warning,
            _ => Tone::Usual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_follow_the_level() {
        let volume = |percent, muted| Volume { percent, muted }.picture();
        assert_eq!([volume(0, false), volume(33, false), volume(34, false), volume(100, false)], ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}']);
        assert_eq!(volume(80, true), '\u{E74F}');
        let battery = |percent, plugged_in| Battery { percent, plugged_in }.picture();
        assert_eq!([battery(0, false), battery(84, false), battery(94, false), battery(95, false)], ['\u{E850}', '\u{E858}', '\u{E859}', '\u{E83F}']);
        assert_eq!([battery(3, true), battery(84, true), battery(90, true), battery(100, true)], ['\u{E85A}', '\u{E862}', '\u{E83E}', '\u{EA93}']);
    }

    #[test]
    fn only_what_needs_the_user_has_a_color() {
        let battery = |percent, plugged_in| Battery { percent, plugged_in }.tone();
        assert_eq!([battery(21, false), battery(20, false), battery(10, false), battery(5, true)], [Tone::Usual, Tone::Warning, Tone::Bad, Tone::Usual]);
        assert_eq!([Network::Wifi(0).tone(), Network::Cable.tone(), Network::NoInternet.tone()], [Tone::Usual, Tone::Usual, Tone::Warning]);
    }
}
