//! Keys as the modes see them. Pure data.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A letter key by position, A-Z, whatever the keyboard layout.
    Letter(char),
    Slash,
    Space,
    Enter,
    Backspace,
    Tab,
    Escape,
    Up,
    Down,
    Other,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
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
