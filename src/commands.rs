//! What can follow the leader key. One table feeds the leader, its panel, the command palette and
//! the settings. No Windows code.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Hints,
    Input,
    Repeat,
    Search,
    Palette,
    Launcher,
    Switch,
    Scroll,
    Several,
    Copy,
    CopyLink,
    /// The list of what was copied before, and the snippets.
    Clipboard,
    Notifications,
    CopyCode,
    History,
    HiddenIcons,
    Taskbar,
    Controls,
    Today,
    Load,
    CopyArea,
    DragTo,
    SelectText,
    GoogleText,
    ReplaceText,
    PutCursor,
    Hover,
    MiddleClick,
    Mouse,
    Grid,
    FixLayout,
    Back,
    /// What the dock shows as important right now.
    Now,
    /// To the last window that flashed.
    Waiting,
    GiveKey,
    ClickBack,
    Part,
    Report,
    Record,
    Windows,
    Jump,
    FocusLeft,
    FocusDown,
    FocusUp,
    FocusRight,
    SnapLeft,
    SnapRight,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LeftThird,
    MiddleThird,
    RightThird,
    Center,
    SideBySide,
    SnapLayouts,
    NextScreen,
    /// Also maximizes it there.
    FillNextScreen,
    SwapScreens,
    FocusScreen,
    Adjust,
    Maximize,
    Minimize,
    OnTop,
    Close,
    Mark,
    SaveScene,
    Scene,
    Sound,
    VolumeDown,
    VolumeUp,
    PreviousTrack,
    NextTrack,
    PlayPause,
    Mute,
    Desktops,
    DesktopLeft,
    DesktopRight,
    TakeLeft,
    TakeRight,
    SendAway,
    AddDesktop,
    CloseDesktop,
    /// Only in the palette, without a key.
    Tutor,
    ForgetCopied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Right after the leader key.
    Main,
    /// After the key for `Command::Windows`.
    Windows,
    /// After the key for `Command::Desktops`. The keys 1 to 9 go to a desktop, too.
    Desktops,
    /// After the key for `Command::Sound`. Stays open, as the volume needs several steps.
    Sound,
}

pub struct Info {
    pub command: Command,
    pub group: Group,
    /// Its name in the settings file.
    pub setting: &'static str,
    pub label: &'static str,
    /// Lowercase for the plain key, uppercase with Shift.
    pub key: char,
}

const fn info(command: Command, group: Group, setting: &'static str, key: char, label: &'static str) -> Info {
    Info { command, group, setting, label, key }
}

/// `settings.html` has the same list, for its form.
pub const COMMANDS: &[Info] = &[
    info(Command::Hints, Group::Main, "key_hints", 'f', "Click with a hint"),
    info(Command::Input, Group::Main, "key_input", 'i', "Go to a text field"),
    info(Command::Repeat, Group::Main, "key_repeat", '.', "Repeat the last action"),
    info(Command::Search, Group::Main, "key_search", '/', "Search this window"),
    info(Command::Palette, Group::Main, "key_palette", 'p', "Find a window or action"),
    info(Command::Launcher, Group::Main, "key_launch", 'A', "Start an app"),
    info(Command::Switch, Group::Main, "key_switch", 'b', "Switch to another window"),
    info(Command::Scroll, Group::Main, "key_scroll", 's', "Scroll"),
    info(Command::Several, Group::Main, "key_several", 'r', "Click several, one after another"),
    info(Command::Copy, Group::Main, "key_copy", 'y', "Copy the text of an item"),
    info(Command::CopyLink, Group::Main, "key_link", 'l', "Copy the address of a link"),
    info(Command::Clipboard, Group::Main, "key_clipboard", 'V', "Paste something copied before"),
    info(Command::Notifications, Group::Main, "key_notifications", 'n', "Click in a notification"),
    info(Command::CopyCode, Group::Main, "key_code", 'C', "Copy the login code in a notification"),
    info(Command::History, Group::Main, "key_history", 'H', "Click in the list of last notifications"),
    info(Command::HiddenIcons, Group::Main, "key_icons", 'u', "Click an icon next to the clock"),
    info(Command::Taskbar, Group::Main, "key_taskbar", 'T', "Show the hidden taskbar, or hide it again"),
    info(Command::SelectText, Group::Main, "key_select", 'v', "Select and copy text"),
    info(Command::CopyArea, Group::Main, "key_area", 'Y', "Copy text from a part of the screen"),
    info(Command::GoogleText, Group::Main, "key_google", 'q', "Select text and Google it"),
    info(Command::ReplaceText, Group::Main, "key_replace", 'e', "Select text to replace it"),
    info(Command::PutCursor, Group::Main, "key_cursor", 'a', "Put the cursor at a word"),
    info(Command::Hover, Group::Main, "key_hover", 'h', "Move the mouse to an item"),
    info(Command::DragTo, Group::Main, "key_drag", 'D', "Drag an item to another window"),
    info(Command::MiddleClick, Group::Main, "key_middle", 'c', "Middle-click"),
    info(Command::Mouse, Group::Main, "key_mouse", 'm', "Move the mouse with keys"),
    info(Command::Grid, Group::Main, "key_grid", 'g', "Click anywhere with a grid"),
    info(Command::FixLayout, Group::Main, "key_layout", 't', "Fix text typed in the wrong layout"),
    info(Command::Back, Group::Main, "key_back", 'o', "Go back to the last window or field"),
    info(Command::Now, Group::Main, "key_now", 'I', "Act on the status on the dock"),
    info(Command::Waiting, Group::Main, "key_waiting", 'W', "Go to the app that wants you"),
    info(Command::GiveKey, Group::Main, "key_give", 'k', "Give an item a key of its own"),
    info(Command::ClickBack, Group::Main, "key_click_back", 'O', "Click something and come back"),
    info(Command::Part, Group::Main, "key_part", 'F', "Hints in one part of the window"),
    info(Command::Report, Group::Main, "key_report", 'R', "Report a missing or wrong hint"),
    info(Command::Record, Group::Main, "key_record", 'Q', "Record a sequence, or stop"),
    info(Command::Windows, Group::Main, "key_windows", 'w', "Windows..."),
    info(Command::Desktops, Group::Main, "key_desktops", 'd', "Desktops..."),
    info(Command::Controls, Group::Main, "key_controls", 'J', "Control panel: volume, brightness, power, quiet"),
    info(Command::Today, Group::Main, "key_today", 'E', "Today: music, timer, things to do, calendar"),
    info(Command::Load, Group::Main, "key_load", 'M', "What needs processor and memory"),
    info(Command::Sound, Group::Main, "key_sound", 'j', "Music and volume..."),
    info(Command::Jump, Group::Main, "key_jump", '\'', "Go to a marked window"),
    info(Command::FocusLeft, Group::Windows, "key_focus_left", 'h', "Go to the window on the left"),
    info(Command::FocusDown, Group::Windows, "key_focus_down", 'j', "Go to the window below"),
    info(Command::FocusUp, Group::Windows, "key_focus_up", 'k', "Go to the window above"),
    info(Command::FocusRight, Group::Windows, "key_focus_right", 'l', "Go to the window on the right"),
    info(Command::SnapLeft, Group::Windows, "key_snap_left", 'H', "Snap to the left half"),
    info(Command::SnapRight, Group::Windows, "key_snap_right", 'L', "Snap to the right half"),
    info(Command::TopLeft, Group::Windows, "key_top_left", 'y', "Top left quarter"),
    info(Command::TopRight, Group::Windows, "key_top_right", 'u', "Top right quarter"),
    info(Command::BottomLeft, Group::Windows, "key_bottom_left", 'b', "Bottom left quarter"),
    info(Command::BottomRight, Group::Windows, "key_bottom_right", 'n', "Bottom right quarter"),
    info(Command::LeftThird, Group::Windows, "key_left_third", 'a', "Left third"),
    info(Command::MiddleThird, Group::Windows, "key_middle_third", 's', "Middle third"),
    info(Command::RightThird, Group::Windows, "key_right_third", 'd', "Right third"),
    info(Command::Center, Group::Windows, "key_center", 'c', "Center"),
    info(Command::SideBySide, Group::Windows, "key_beside", 'v', "Put another window beside this one"),
    info(Command::SnapLayouts, Group::Windows, "key_layouts", 'z', "Choose one of Windows' layouts"),
    info(Command::NextScreen, Group::Windows, "key_next_screen", 'o', "Move to the other screen"),
    info(Command::FillNextScreen, Group::Windows, "key_fill_screen", 'O', "Move to the other screen and maximize"),
    info(Command::SwapScreens, Group::Windows, "key_swap_screens", 'i', "Swap the windows of two screens"),
    info(Command::FocusScreen, Group::Windows, "key_focus_screen", 'e', "Go to the other screen"),
    info(Command::Adjust, Group::Windows, "key_adjust", 'r', "Move and resize in steps"),
    info(Command::Maximize, Group::Windows, "key_maximize", 'K', "Maximize or restore"),
    info(Command::Minimize, Group::Windows, "key_minimize", 'J', "Minimize"),
    info(Command::OnTop, Group::Windows, "key_on_top", 't', "Keep the window on top, or no longer"),
    info(Command::Close, Group::Windows, "key_close", 'x', "Close the window"),
    info(Command::Mark, Group::Windows, "key_mark", 'm', "Mark this window with a letter"),
    info(Command::SaveScene, Group::Windows, "key_save_windows", 'S', "Save where all windows are"),
    info(Command::Scene, Group::Windows, "key_put_windows", 'w', "Put all windows back as saved"),
    info(Command::DesktopLeft, Group::Desktops, "key_desktop_left", 'h', "Go to the desktop on the left"),
    info(Command::DesktopRight, Group::Desktops, "key_desktop_right", 'l', "Go to the desktop on the right"),
    info(Command::TakeLeft, Group::Desktops, "key_take_left", 'H', "Take this window to the left"),
    info(Command::TakeRight, Group::Desktops, "key_take_right", 'L', "Take this window to the right"),
    info(Command::SendAway, Group::Desktops, "key_send_away", 's', "Send this window away, stay here"),
    info(Command::AddDesktop, Group::Desktops, "key_add_desktop", 'n', "New desktop"),
    info(Command::CloseDesktop, Group::Desktops, "key_close_desktop", 'x', "Close this desktop, keep its windows"),
    info(Command::VolumeDown, Group::Sound, "key_volume_down", 'j', "Quieter"),
    info(Command::VolumeUp, Group::Sound, "key_volume_up", 'k', "Louder"),
    info(Command::PreviousTrack, Group::Sound, "key_previous_track", 'h', "Previous track"),
    info(Command::NextTrack, Group::Sound, "key_next_track", 'l', "Next track"),
    info(Command::PlayPause, Group::Sound, "key_play", 'p', "Play or pause"),
    info(Command::Mute, Group::Sound, "key_mute", 'm', "Sound off or on"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// The keys in use, in the order of `COMMANDS`.
    keys: Vec<char>,
    /// Listed before all others.
    first: Vec<Command>,
}

impl Default for Keys {
    fn default() -> Self {
        Self { keys: COMMANDS.iter().map(|i| i.key).collect(), first: vec![] }
    }
}

impl Keys {
    pub fn iter(&self) -> impl Iterator<Item = (&'static Info, char)> + '_ {
        COMMANDS.iter().zip(self.keys.iter().copied())
    }

    /// One list, as it is shown.
    pub fn group(&self, group: Group) -> impl Iterator<Item = (&'static Info, char)> + '_ {
        let part = move |first: bool| self.iter().filter(move |(i, _)| i.group == group && self.first.contains(&i.command) == first);
        part(true).chain(part(false))
    }

    /// Has these listed before all others.
    pub fn starting_with(mut self, first: Vec<Command>) -> Self {
        self.first = first;
        self
    }

    /// How many of a list are there because of that.
    pub fn first(&self, group: Group) -> usize {
        self.iter().filter(|(i, _)| i.group == group && self.first.contains(&i.command)).count()
    }

    pub fn find(&self, group: Group, key: char) -> Option<Command> {
        self.group(group).find(|&(_, k)| k == key).map(|(i, _)| i.command)
    }

    /// None if there is no such setting.
    pub fn set(&mut self, setting: &str, text: &str) -> Option<Result<(), String>> {
        let at = COMMANDS.iter().position(|i| i.setting == setting)?;
        let mut chars = text.chars();
        Some(match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphabetic() || matches!(c, '\'' | '/' | '.') => {
                self.keys[at] = c;
                Ok(())
            }
            _ => Err(format!("\"{text}\" should be one letter, ' / or a period. A capital means with Shift")),
        })
    }

    /// Gives commands whose key the user never chose another one, where a chosen key or one in `taken`
    /// (of the main list) is the same. New commands come with a key that may be in use already.
    /// Returns what was moved: the command, its usual key and the new one.
    pub fn make_room(&mut self, chosen: &[&str], taken: &[char]) -> Vec<(&'static Info, char, char)> {
        let mut moved = vec![];
        for (at, info) in COMMANDS.iter().enumerate().filter(|(_, i)| !chosen.contains(&i.setting)) {
            let old = self.keys[at];
            let own = |k: char| info.group == Group::Main && taken.contains(&k);
            if !own(old) && !self.group(info.group).any(|(i, k)| k == old && chosen.contains(&i.setting)) {
                continue;
            }
            let free = |k: &char| !own(*k) && self.find(info.group, *k).is_none();
            if let Some(new) = ('a'..='z').chain('A'..='Z').find(free) {
                self.keys[at] = new;
                moved.push((info, old, new));
            }
        }
        moved
    }

    /// Two commands that can't be told apart, if any.
    pub fn clash(&self) -> Option<(&'static Info, &'static Info)> {
        let all: Vec<_> = self.iter().collect();
        all.iter().enumerate().find_map(|(n, (a, k))| {
            let same = all[n + 1..].iter().find(|(b, other)| k == other && a.group == b.group);
            same.map(|(b, _)| (*a, *b))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keys_are_all_different() {
        assert!(Keys::default().clash().is_none());
    }

    #[test]
    fn shift_makes_another_key() {
        let keys = Keys::default();
        assert_eq!(keys.find(Group::Windows, 'h'), Some(Command::FocusLeft));
        assert_eq!(keys.find(Group::Windows, 'H'), Some(Command::SnapLeft));
        assert_eq!(keys.find(Group::Main, 'X'), None);
    }

    #[test]
    fn some_can_be_listed_first() {
        let usual = Keys::default();
        let keys = usual.clone().starting_with(vec![Command::Grid, Command::Scroll]);
        let list = |k: &Keys| k.group(Group::Main).map(|(i, _)| i.command).collect::<Vec<_>>();
        assert_eq!(list(&keys)[..3], [Command::Scroll, Command::Grid, list(&usual)[0]]);
        assert_eq!((list(&keys).len(), keys.first(Group::Main), keys.first(Group::Windows)), (list(&usual).len(), 2, 0));
        assert!(keys.iter().map(|(i, k)| (i.setting, k)).eq(usual.iter().map(|(i, k)| (i.setting, k))), "the file keeps its order");
    }

    #[test]
    fn keys_can_be_changed_and_clashes_are_found() {
        let mut keys = Keys::default();
        assert_eq!(keys.set("key_hints", "g"), Some(Ok(())));
        assert_eq!((keys.find(Group::Main, 'g'), keys.find(Group::Main, 'f')), (Some(Command::Hints), None));
        assert!(matches!(keys.set("key_hints", "gg"), Some(Err(_))));
        assert_eq!(keys.set("nonsense", "g"), None);
        keys.set("key_hints", "p");
        assert!(keys.clash().is_some());
    }

    #[test]
    fn the_settings_page_knows_every_command() {
        let page = include_str!("settings.html");
        for i in COMMANDS {
            assert!(page.contains(&format!("'{}'", i.setting)), "{} is missing in settings.html", i.setting);
        }
    }
}
