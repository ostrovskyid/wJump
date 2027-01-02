//! Where settings live, and the "start with Windows" entry.

use crate::config::{self, Config};
use crate::habits::Habits;
use crate::letters::Letters;
use crate::report;
use crate::scenes::Scenes;
use crate::today::Tasks;
use crate::training::Progress;
use crate::usage::Usage;
use std::io;
use std::path::{Path, PathBuf};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_NAME: PCWSTR = w!("wJump");

fn folder(variable: &str) -> PathBuf {
    std::env::var_os(variable).map_or_else(std::env::temp_dir, PathBuf::from).join("wJump")
}

pub fn default_config() -> PathBuf {
    folder("APPDATA").join("config.ini")
}

/// Private cache of the settings window.
pub fn webview_data() -> PathBuf {
    folder("LOCALAPPDATA").join("settings-window")
}

/// Reads the settings, and what is wrong with them. A missing file means defaults.
pub fn read(path: &Path) -> io::Result<(Config, Vec<String>)> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Config::parse(&String::from_utf8_lossy(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((Config::default(), vec![])),
        Err(e) => Err(e),
    }
}

/// The same, with defaults for a file that can't be read. Not where they could be saved over it.
pub fn load(path: &Path) -> (Config, Vec<String>) {
    read(path).unwrap_or_else(|e| (Config::default(), vec![format!("{}: {e}", path.display())]))
}

/// Which hint letters items had. Next to the settings, so another settings file has its own.
fn letters(config: &Path) -> PathBuf {
    config.with_extension("letters")
}

pub fn load_letters(config: &Path) -> Letters {
    Letters::parse(&std::fs::read_to_string(letters(config)).unwrap_or_default())
}

pub fn save_letters(config: &Path, known: &mut Letters) -> io::Result<()> {
    write(&letters(config), &known.saved())
}

/// Saved window layouts, also next to the settings.
fn scenes(config: &Path) -> PathBuf {
    config.with_extension("windows")
}

pub fn load_scenes(config: &Path) -> Scenes {
    Scenes::parse(&std::fs::read_to_string(scenes(config)).unwrap_or_default())
}

pub fn save_scenes(config: &Path, all: &Scenes) -> io::Result<()> {
    write(&scenes(config), &all.to_string())
}

/// What is to do, also next to the settings. The user can change it with any editor.
pub fn load_tasks(config: &Path) -> Tasks {
    Tasks::parse(&std::fs::read_to_string(config.with_extension("todo")).unwrap_or_default())
}

pub fn save_tasks(config: &Path, all: &Tasks) -> io::Result<()> {
    write(&config.with_extension("todo"), &all.to_string())
}

/// How often commands were used, also next to the settings.
fn usage(config: &Path) -> PathBuf {
    config.with_extension("usage")
}

pub fn load_usage(config: &Path) -> Usage {
    Usage::parse(&std::fs::read_to_string(usage(config)).unwrap_or_default())
}

pub fn save_usage(config: &Path, all: &mut Usage) -> io::Result<()> {
    all.changed = false;
    write(&usage(config), &all.to_string())
}

/// What was started in the launcher, also next to the settings.
fn habits(config: &Path) -> PathBuf {
    config.with_extension("launcher")
}

pub fn load_habits(config: &Path) -> Habits {
    Habits::parse(&std::fs::read_to_string(habits(config)).unwrap_or_default())
}

pub fn save_habits(config: &Path, all: &mut Habits) -> io::Result<()> {
    all.changed = false;
    write(&habits(config), &all.to_string())
}

/// Hints that are missing or wrong, as the user noted them, also next to the settings.
fn reports(config: &Path) -> PathBuf {
    config.with_extension("reports")
}

pub fn add_report(config: &Path, line: &str) -> io::Result<()> {
    let path = reports(config);
    let before = match std::fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    write(&path, &report::add(&before, line))
}

/// The steps of a sequence on their way to the settings window, which takes them away.
fn recorded(config: &Path) -> PathBuf {
    config.with_extension("recorded")
}

pub fn save_recorded(config: &Path, text: &str) -> io::Result<()> {
    write(&recorded(config), text)
}

pub fn has_recorded(config: &Path) -> bool {
    recorded(config).exists()
}

pub fn take_recorded(config: &Path) -> Option<String> {
    let path = recorded(config);
    let text = std::fs::read_to_string(&path).ok();
    let _ = std::fs::remove_file(path);
    text
}

/// What was learned in the tutor, also next to the settings.
fn progress(config: &Path) -> PathBuf {
    config.with_extension("training")
}

pub fn load_progress(config: &Path) -> Progress {
    Progress::parse(&std::fs::read_to_string(progress(config)).unwrap_or_default())
}

pub fn save_progress(config: &Path, all: &Progress) -> io::Result<()> {
    write(&progress(config), &all.to_string())
}

pub fn save(path: &Path, config: &Config) -> io::Result<()> {
    write(path, &config.to_string())
}

/// Changes a single setting and leaves the rest of the file alone.
pub fn save_setting(path: &Path, name: &str, value: &str) -> io::Result<()> {
    write(path, &config::with_setting(&std::fs::read_to_string(path)?, name, value))
}

/// Writes to a temporary file first, so a crash can't leave half a file.
fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temporary = path.with_added_extension("tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(temporary, path)
}

/// Makes Windows start wJump, or stop doing so, as the settings say. Settings from another place
/// (`--config`) are for trying things out and leave this alone.
pub fn apply_start_with_windows(path: &Path, config: &Config) -> Result<()> {
    if path != default_config() {
        return Ok(());
    }
    set_start_with_windows(config.start_with_windows)
}

fn set_start_with_windows(on: bool) -> Result<()> {
    unsafe {
        if !on {
            let result = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
            return if result == ERROR_FILE_NOT_FOUND { Ok(()) } else { result.ok() };
        }
        let exe = std::env::current_exe().unwrap_or_default();
        let command = HSTRING::from(format!("\"{}\"", exe.display()));
        let size = (command.len() as u32 + 1) * 2;
        let data = Some(command.as_ptr().cast());
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, data, size).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_load_again() {
        let dir = std::env::temp_dir().join(format!("wjump-test-{}", std::process::id()));
        let path = dir.join("sub").join("config.ini");
        assert_eq!(load(&path), (Config::default(), vec![]));
        let config = Config { font_size: 21, ..Default::default() };
        save(&path, &config).unwrap();
        save(&path, &config).unwrap();
        assert_eq!(load(&path), (config, vec![]));
        // A folder can't be read as a file. That must not pass for "no settings yet".
        assert!(read(&dir).is_err());
        assert_eq!(load(&dir).1.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
