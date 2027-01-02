//! The settings window. Runs as its own process, so the resident app stays small.
//! It shows a local page in the web view built into Windows; all checks and files are handled here.

use crate::app::{MSG_PAUSE, MSG_RELOAD};
use crate::extension_host;
use crate::config::Config;
use crate::{apps, files};
use crate::tray_icons;
use crate::webview::{self, reply, tell_app, Page};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const READ_AGAIN: std::time::Duration = std::time::Duration::from_millis(100);

/// From another process of ours: steps of a sequence were recorded.
const MSG_RECORDED: u32 = WM_APP + 2;
/// The list of apps was read.
const MSG_APPS: u32 = WM_APP + 3;

static PAGE: Page = Page {
    class: w!("wJumpSettings"),
    title: w!("wJump settings"),
    size: (980, 780),
    html: include_str!("settings.html"),
    handle,
    event,
};

#[derive(Default)]
struct State {
    path: PathBuf,
    unsaved: bool,
    /// The page waits for the keys of a shortcut.
    recording: bool,
    /// It has shown the settings, so it can take more.
    ready: bool,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

pub fn is_open(config: &Path) -> bool {
    PAGE.find(config).is_some()
}

pub fn run(path: PathBuf) -> Result<()> {
    STATE.with_borrow_mut(|s| s.path = path.clone());
    if files::has_recorded(&path) {
        // If it is open already, it doesn't look for them by itself.
        unsafe {
            if let Some(open) = PAGE.find(&path) {
                let _ = PostMessageW(Some(open), MSG_RECORDED, WPARAM(0), LPARAM(0));
            }
        }
    }
    let Err(e) = webview::run(&PAGE, &path) else { return Ok(()) };
    let text = format!(
        "The settings window needs Microsoft Edge WebView2, which could not start.\n\nYou can edit the settings in Notepad instead.\n\n{e}"
    );
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("wJump"), MB_ICONWARNING) };
    edit_in_notepad(&path)
}

fn edit_in_notepad(path: &Path) -> Result<()> {
    if !path.exists() {
        let _ = files::save(path, &Config::default());
    }
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    Ok(())
}

/// True if the message needs nothing more.
fn event(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    match msg {
        // Alt+F4, which the page is waiting for. Without a mouse position it can't be the X button.
        WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_CLOSE && lp.0 == 0 && STATE.with_borrow(|s| s.recording) => {
            reply("pressed", "alt+f4");
            true
        }
        MSG_RECORDED => {
            if STATE.with_borrow(|s| s.ready) {
                show_recorded();
            }
            true
        }
        MSG_APPS => {
            let names: Vec<_> = apps::now().iter().map(|(_, a)| a.name.clone()).filter(|n| !n.contains(',')).collect();
            reply("apps", &names.join("\n"));
            true
        }
        WM_CLOSE if STATE.with_borrow(|s| s.unsaved) => {
            let text = w!("Close without saving your changes?");
            let style = MB_OKCANCEL | MB_ICONQUESTION;
            unsafe { MessageBoxW(Some(hwnd), text, w!("wJump settings"), style) != IDOK }
        }
        _ => false,
    }
}

/// Adds the steps to the form. Nothing changes until the user saves.
fn show_recorded() {
    let path = STATE.with_borrow(|s| s.path.clone());
    if let Some(text) = files::take_recorded(&path) {
        reply("recorded", &text);
    }
}

fn show_extensions(path: &Path) {
    let examples = extension_host::EXAMPLES.iter().filter(|e| !extension_host::folder(path).join(e.0).exists());
    reply("examples", &examples.map(|e| format!("{}\t{}", e.0, e.1)).collect::<Vec<_>>().join("\n"));
    reply("extensions", &extension_host::overview(path));
}

fn extensions_changed(path: &Path, result: std::io::Result<()>) {
    match result {
        Ok(()) => tell_app(MSG_RELOAD, 0),
        Err(e) => reply("bad", &format!("That did not work: {e}")),
    }
    show_extensions(path);
}

fn handle(hwnd: HWND, kind: &str, body: &str) {
    let path = STATE.with_borrow(|s| s.path.clone());
    match kind {
        "ready" => {
            // Another program may have it open for a moment.
            let read = (0..10).find_map(|_| files::read(&path).inspect_err(|_| std::thread::sleep(READ_AGAIN)).ok());
            let Some((config, problems)) = read.or_else(|| files::read(&path).ok()) else {
                // Showing the defaults would mean that the next save replaces everything with them.
                let text = format!("The settings can't be read now. Another program may be using this file:\n\n{}", path.display());
                unsafe {
                    MessageBoxW(Some(hwnd), &HSTRING::from(text), w!("wJump settings"), MB_ICONWARNING);
                    let _ = DestroyWindow(hwnd);
                }
                return;
            };
            reply("defaults", &Config::default().to_string());
            reply("load", &config.to_string());
            if !problems.is_empty() {
                reply("bad", &format!("Please check your settings:\n{}", problems.join("\n")));
            }
            STATE.with_borrow_mut(|s| s.ready = true);
            show_recorded();
        }
        "apps" => {
            // Takes most of a second, and the window must not hang.
            let hwnd = hwnd.0 as isize;
            std::thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                apps::now();
                let _ = unsafe { PostMessageW(Some(HWND(hwnd as _)), MSG_APPS, WPARAM(0), LPARAM(0)) };
            });
        }
        "extensions" => show_extensions(&path),
        "allow" => {
            let (id, sum) = body.split_once('\n').unwrap_or((body, ""));
            extensions_changed(&path, extension_host::allow(&path, id, Some(sum).filter(|s| !s.is_empty())));
        }
        "example" => {
            let added = extension_host::add_example(&path, body);
            if added.is_ok() {
                reply("info", "Added. Look at what it runs, then allow it");
            }
            extensions_changed(&path, added);
        }
        "folder" => {
            let folder = extension_host::folder(&path);
            let _ = std::fs::create_dir_all(&folder);
            let _ = std::process::Command::new("explorer.exe").arg(folder).spawn();
        }
        "icons" => reply("icons", &tray_icons::names().join("\n")),
        "layouts" => reply("layouts", &files::load_scenes(&path).letters().iter().collect::<String>()),
        "dirty" => STATE.with_borrow_mut(|s| s.unsaved = body == "1"),
        "pause" => {
            let on = body == "1";
            STATE.with_borrow_mut(|s| s.recording = on);
            tell_app(MSG_PAUSE, on as usize);
        }
        "reset" => {
            reply("fill", &Config::default().to_string());
            reply("info", "Defaults restored. Save to keep them");
        }
        "save" => {
            if let Some(config) = checked(body) {
                match files::save(&path, &config) {
                    Ok(()) => {
                        reply("saved", &config.to_string());
                        webview::set_skin(hwnd, &config);
                        // Also done by the resident app, but that may not be running.
                        if let Err(e) = files::apply_start_with_windows(&path, &config) {
                            reply("bad", &format!("Saved, but \"Start with Windows\" failed: {e}"));
                        }
                        tell_app(MSG_RELOAD, 0);
                    }
                    Err(e) => reply("bad", &format!("Could not save: {e}")),
                }
            }
        }
        "export" => {
            let Some(config) = checked(body) else { return };
            let Some(file) = pick_file(hwnd, true) else { return };
            match files::save(&file, &config) {
                Ok(()) => reply("good", &format!("Exported to {}", file.display())),
                Err(e) => reply("bad", &format!("Could not export: {e}")),
            }
        }
        "import" => {
            let Some(file) = pick_file(hwnd, false) else { return };
            import(&file);
        }
        _ => {}
    }
}

/// Shows an imported file in the form. Nothing changes until the user saves.
fn import(file: &Path) {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let text = match std::fs::read(file) {
        Ok(bytes) if bytes.len() < 100_000 => String::from_utf8_lossy(&bytes).into_owned(),
        Ok(_) => return reply("bad", &format!("{name} is too large to be a settings file")),
        Err(e) => return reply("bad", &format!("Could not read {name}: {e}")),
    };
    let (config, problems) = Config::parse(&text);
    if problems.len() > 5 {
        return reply("bad", &format!("{name} does not look like a wJump settings file"));
    }
    reply("fill", &config.to_string());
    if problems.is_empty() {
        reply("info", &format!("Loaded {name}. Save to use it"));
    } else {
        reply("bad", &format!("Loaded {name}, except:\n{}", problems.join("\n")));
    }
}

/// Parses what the form holds, and shows what is wrong with it.
fn checked(text: &str) -> Option<Config> {
    let (config, problems) = Config::parse(text);
    if problems.is_empty() {
        return Some(config);
    }
    reply("bad", &problems.join("\n"));
    None
}

fn pick_file(hwnd: HWND, saving: bool) -> Option<PathBuf> {
    unsafe {
        let class = if saving { &FileSaveDialog } else { &FileOpenDialog };
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER).ok()?;
        let filter = [
            COMDLG_FILTERSPEC { pszName: w!("wJump settings"), pszSpec: w!("*.ini") },
            COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
        ];
        dialog.SetFileTypes(&filter).ok()?;
        dialog.SetDefaultExtension(w!("ini")).ok()?;
        if saving {
            dialog.SetFileName(w!("wjump-settings.ini")).ok()?;
        }
        dialog.Show(Some(hwnd)).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.as_ptr().cast()));
        path
    }
}
