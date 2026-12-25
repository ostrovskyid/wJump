//! Keys as the modes see them. Pure data.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A letter key by position, A-Z, whatever the keyboard layout.
    Letter(char),
    /// 1 to 9.
    Digit(u8),
    Slash,
    Quote,
    Period,
    Space,
    Enter,
    Backspace,
    Tab,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Other,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
}

impl Key {
    /// What it is in a hint.
    pub fn label(self) -> Option<char> {
        match self {
            Key::Letter(c) => Some(c),
            Key::Digit(n) => char::from_digit(n as u32, 10),
            _ => None,
        }
    }

    pub fn is_arrow(self) -> bool {
        matches!(self, Key::Up | Key::Down | Key::Left | Key::Right)
    }
}

impl Press {
    /// True if it adds a character to a text.
    pub fn types(&self) -> bool {
        self.text.is_some_and(|c| !c.is_control())
    }

    /// The key as the leader sees it: lowercase, or uppercase with Shift.
    pub fn command_key(&self) -> Option<char> {
        match self.key {
            Key::Letter(c) if self.mods.shift => Some(c),
            Key::Letter(c) => Some(c.to_ascii_lowercase()),
            Key::Slash => Some('/'),
            Key::Quote => Some('\''),
            Key::Period => Some('.'),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Press {
    pub key: Key,
    /// What the key types in the active keyboard layout.
    pub text: Option<char>,
    pub mods: Mods,
    /// Auto-repeat of a held key.
    pub repeat: bool,
}
