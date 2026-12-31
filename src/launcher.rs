//! What the launcher lists besides apps, and what comes first when it opens. No Windows code.

use crate::habits::Known;
use crate::model::{MenuItem, Power, Run};
use std::cmp::Reverse;

/// Opens our own settings instead of a page of Windows. The icon next to the clock may be hidden.
pub const OURS: &str = "wjump";

/// Pages of Windows' settings. The names have the words that people look for.
pub const PAGES: &[(&str, &str)] = &[
    ("wJump settings", OURS),
    ("Windows settings", "ms-settings:"),
    ("Display, resolution and scaling", "ms-settings:display"),
    ("Night light", "ms-settings:nightlight"),
    ("Sound and microphone", "ms-settings:sound"),
    ("Volume of each app", "ms-settings:apps-volume"),
    ("Notifications", "ms-settings:notifications"),
    ("Focus, do not disturb", "ms-settings:quiethours"),
    ("Power, battery and sleep", "ms-settings:powersleep"),
    ("Storage, free up space", "ms-settings:storagesense"),
    ("Clipboard settings", "ms-settings:clipboard"),
    ("About this PC", "ms-settings:about"),
    ("Bluetooth and devices", "ms-settings:bluetooth"),
    ("Printers and scanners", "ms-settings:printers"),
    ("Mouse", "ms-settings:mousetouchpad"),
    ("Touchpad", "ms-settings:devices-touchpad"),
    ("Network and internet", "ms-settings:network-status"),
    ("Wi-Fi", "ms-settings:network-wifi"),
    ("VPN", "ms-settings:network-vpn"),
    ("Mobile hotspot", "ms-settings:network-mobilehotspot"),
    ("Proxy", "ms-settings:network-proxy"),
    ("Wallpaper, background", "ms-settings:personalization-background"),
    ("Colors, dark mode", "ms-settings:colors"),
    ("Themes", "ms-settings:themes"),
    ("Lock screen", "ms-settings:lockscreen"),
    ("Taskbar settings", "ms-settings:taskbar"),
    ("Installed apps, uninstall", "ms-settings:appsfeatures"),
    ("Default apps", "ms-settings:defaultapps"),
    ("Startup apps", "ms-settings:startupapps"),
    ("Accounts, your info", "ms-settings:yourinfo"),
    ("Sign-in options, password and PIN", "ms-settings:signinoptions"),
    ("Date and time", "ms-settings:dateandtime"),
    ("Language, region and keyboard layouts", "ms-settings:regionlanguage"),
    ("Text cursor and keyboard accessibility", "ms-settings:easeofaccess-keyboard"),
    ("Camera privacy", "ms-settings:privacy-webcam"),
    ("Microphone privacy", "ms-settings:privacy-microphone"),
    ("Windows Update", "ms-settings:windowsupdate"),
];

pub const POWER: &[(&str, Power)] = &[
    ("Lock the PC", Power::Lock),
    ("Sleep", Power::Sleep),
    ("Sign out", Power::SignOut),
    ("Restart the PC", Power::Restart),
    ("Shut down the PC", Power::ShutDown),
];

/// The keys for an app, below the list. Two lines, or they would be cut off with a wide font.
pub const HELP: [&str; 2] = ["Shift+Enter  new    Ctrl+Enter  folder", "Ctrl+Shift+Enter  as administrator"];

/// The same for a file.
pub const HELP_FILE: [&str; 2] = ["Ctrl+Enter  folder    Shift+Enter  copy path", "Ctrl+Shift+Enter  terminal in its folder"];

/// The same for something copied before, and for a snippet.
pub const HELP_COPIED: [&str; 2] = ["Enter  paste    Shift+Enter  only copy", "Ctrl+Enter  forget it"];

/// So many of the last used come first.
const RECENT: usize = 3;
/// From this score on it is a favorite: about three uses in the last weeks.
const FAVORITE: u32 = 250;

/// Puts what the user is likely to want first: what was used last, then favorites, then the rest as it is.
/// The active app is not among the last used, as nobody wants to go where they are.
/// Returns the order, and what to call those at the top.
pub fn arrange(items: &[MenuItem], known: &[Known]) -> Vec<(usize, &'static str)> {
    let can_be_first = |i: &usize| matches!(items[*i].run, Run::App { .. } | Run::Page(_) | Run::Extension(_));
    let mut recent: Vec<_> = (0..items.len()).filter(can_be_first).filter(|&i| known[i].last > 0 && !known[i].is_active).collect();
    recent.sort_by_key(|&i| Reverse(known[i].last));
    recent.truncate(RECENT);
    let mut liked: Vec<_> = (0..items.len()).filter(can_be_first).filter(|i| known[*i].score > 0 && !recent.contains(i)).collect();
    liked.sort_by_key(|&i| Reverse(known[i].score));
    let rest = (0..items.len()).filter(|i| !recent.contains(i) && !liked.contains(i));
    let liked_as = |i: usize| (i, if known[i].score >= FAVORITE { "favorite" } else { "" });
    recent.iter().map(|&i| (i, "last used")).chain(liked.iter().map(|&i| liked_as(i))).chain(rest.map(|i| (i, ""))).collect()
}

/// What kind of thing it is, shown at the end of its line.
pub fn kind(run: Run) -> &'static str {
    match run {
        Run::App { window: Some(_), .. } => "open",
        Run::Page(_) => "settings",
        Run::Extension(_) => "extension",
        Run::Power(_) => "Windows",
        Run::Command(_) | Run::Sequence(_) | Run::Timer => "wJump",
        Run::Link(_) => "link",
        Run::Snippet(_) => "snippet",
        Run::Sum => "Enter  copy",
        // Those say it in their name.
        Run::App { window: None, .. } | Run::Menu(_) | Run::Window(_) | Run::Tab { .. } | Run::Line(_) | Run::File(_) | Run::Copied(_) => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;

    #[test]
    fn last_used_and_favorites_come_first() {
        let app = |index| Run::App { index, window: None };
        let runs = [app(0), app(1), app(2), app(3), app(4), app(5), Run::Page(3), Run::Command(Command::Scroll)];
        let items: Vec<_> = runs.iter().map(|&run| MenuItem { path: String::new(), run }).collect();
        let used = |score, last| Known { score, last, ..Default::default() };
        let mut known = [used(900, 10), used(0, 0), used(300, 20), used(90, 50), used(80, 5), used(100, 60), used(100, 40), used(500, 70)];
        let order = arrange(&items, &known);
        let expected = [(5, "last used"), (3, "last used"), (6, "last used"), (0, "favorite"), (2, "favorite"), (4, ""), (1, ""), (7, "")];
        assert_eq!(order, expected, "commands of ours keep their place");
        known[5].is_active = true;
        assert_eq!(arrange(&items, &known)[..3].iter().map(|o| o.0).collect::<Vec<_>>(), [3, 6, 2]);
        assert_eq!(arrange(&items, &vec![Known::default(); 8])[0], (0, ""), "nothing is known at first");
    }

    #[test]
    fn pages_are_all_different() {
        for (i, a) in PAGES.iter().enumerate() {
            assert!(PAGES[i + 1..].iter().all(|b| a.0 != b.0 && a.1 != b.1), "{}", a.0);
            assert!(a.1 == OURS || a.1.starts_with("ms-settings:"));
        }
    }
}
