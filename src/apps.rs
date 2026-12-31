//! All apps that can be started, as the Start menu knows them, and starting them. The list is read in the
//! background and kept, as that takes long.

use crate::clipboard::Problem;
use crate::desktop;
use crate::launcher::PAGES;
use crate::model::{FileHow, How, MenuItem, Power, Run};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, HWND, LPARAM, PROPERTYKEY, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, PostThreadMessageW, ASFW_ANY, SW_SHOWNORMAL};

/// The list is read again when it is older than this and the launcher opens.
const FRESH: Duration = Duration::from_secs(20);
/// Under this, Windows keeps the program that a link in the Start menu starts.
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };

#[derive(Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// What Windows calls it, the same as for its windows.
    pub id: String,
    /// The program, unless it is an app from the Store.
    pub program: Option<String>,
}

struct List {
    /// Every app ever seen. They keep their number, as a list on the screen can be older than this one.
    all: Vec<Arc<App>>,
    /// Those that are there now, by name.
    now: Vec<usize>,
    read: Option<Instant>,
}

static LIST: Mutex<List> = Mutex::new(List { all: vec![], now: vec![], read: None });
static FIRST: Once = Once::new();

fn list() -> std::sync::MutexGuard<'static, List> {
    LIST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An app by its number. Never waits for the list being read.
pub fn get(index: usize) -> Option<Arc<App>> {
    list().all.get(index).cloned()
}

/// An app by its name in the Start menu. Never waits: none is there until the list was read.
pub fn find(name: &str) -> Option<usize> {
    let list = list();
    list.now.iter().copied().find(|&i| list.all[i].name.eq_ignore_ascii_case(name))
}

/// Reads the list for the first time, so the launcher has it when it opens.
pub fn prepare() {
    std::thread::spawn(|| {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        FIRST.call_once(|| _ = read_again());
    });
}

/// All apps by name. Waits if the list is being read for the first time. COM must be initialised.
pub fn now() -> Vec<(usize, Arc<App>)> {
    FIRST.call_once(|| _ = read_again());
    let list = list();
    list.now.iter().map(|&i| (i, list.all[i].clone())).collect()
}

/// Looks for apps that were installed since the list was read. They are sent for the search with this number,
/// then `message` is posted.
pub fn look_for_new(scan: u32, found: Sender<(u32, Vec<MenuItem>)>, ui_thread: u32, message: u32) {
    if list().read.is_none_or(|at| at.elapsed() < FRESH) {
        return;
    }
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let new = read_again();
        if !new.is_empty() && found.send((scan, new.into_iter().map(|(i, app)| item(i, &app, None)).collect())).is_ok() {
            let _ = unsafe { PostThreadMessageW(ui_thread, message, WPARAM(0), LPARAM(0)) };
        }
    });
}

pub fn item(index: usize, app: &App, window: Option<isize>) -> MenuItem {
    MenuItem { path: app.name.clone(), run: Run::App { index, window } }
}

/// Returns those that were not there before.
fn read_again() -> Vec<(usize, Arc<App>)> {
    let Ok(mut found) = read() else { return vec![] };
    found.sort_by_cached_key(|a| a.name.to_lowercase());
    let mut list = list();
    let before = std::mem::take(&mut list.now);
    for app in found {
        let known = list.all.iter().position(|a| **a == app);
        let index = known.unwrap_or_else(|| {
            list.all.push(Arc::new(app));
            list.all.len() - 1
        });
        list.now.push(index);
    }
    list.read = Some(Instant::now());
    let new = list.now.iter().filter(|i| !before.contains(i));
    new.map(|&i| (i, list.all[i].clone())).collect()
}

fn read() -> Result<Vec<App>> {
    let mut apps = vec![];
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            // One that can't be read ends the list, as there is no way to skip it.
            if all.Next(&mut next, None).is_err() {
                break;
            }
            let [Some(item)] = next else { break };
            let text = |kind| item.GetDisplayName(kind).map(|t| taken(t));
            let (Ok(name), Ok(id)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING)) else { continue };
            let program = item.cast::<IShellItem2>().and_then(|i| i.GetString(&TARGET)).map(|t| taken(t));
            let program = program.ok().filter(|p| p.to_lowercase().ends_with(".exe"));
            apps.push(App { name, id, program });
        }
    }
    Ok(apps)
}

/// Copies a text that the shell made for us, and gives it back.
unsafe fn taken(text: PWSTR) -> String {
    let copy = String::from_utf16_lossy(text.as_wide());
    CoTaskMemFree(Some(text.0 as _));
    copy
}

fn of_window(apps: &[(usize, Arc<App>)], window: HWND) -> Option<&(usize, Arc<App>)> {
    let ids = desktop::app_ids(window);
    let by_id = ids.iter().find_map(|id| apps.iter().find(|a| a.1.id.eq_ignore_ascii_case(id)));
    by_id.or_else(|| {
        let program = desktop::program(window)?;
        apps.iter().find(|a| a.1.program.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(&program)))
    })
}

/// What the user calls the app of a window: its name in the Start menu, or else that of its program.
/// Waits if the list is being read for the first time. COM must be initialised.
pub fn name_of(window: HWND) -> String {
    let program = || {
        let name = desktop::app_name(window);
        let mut letters = name.chars();
        letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
    };
    of_window(&now(), window).map_or_else(program, |a| a.1.name.clone())
}

/// The same for a program such as "chrome", also for a part of it without a window. COM must be initialised.
pub fn name_of_program(program: &str) -> String {
    let window = desktop::window_list().into_iter().find(|&h| desktop::app_name(h) == program);
    let mut letters = program.chars();
    window.map_or_else(|| letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect()), name_of)
}

/// The app that each of these windows belongs to, once for every app: the first window is the one to go to.
/// COM must be initialised.
pub fn of_windows(apps: &[(usize, Arc<App>)], windows: &[HWND]) -> Vec<(usize, HWND)> {
    let mut open: Vec<(usize, HWND)> = vec![];
    for &window in windows {
        if let Some(app) = of_window(apps, window).filter(|a| open.iter().all(|o| o.0 != a.0)) {
            open.push((app.0, window));
        }
    }
    open
}

/// Runs something on a thread of its own, as the shell can take long. A problem is shown to the user.
fn in_background(work: impl FnOnce() -> Result<()> + Send + 'static) {
    // What is started may come to the front.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        match work() {
            // The user said no to the question of Windows.
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => {}
            Err(_) => Problem::NotStarted.tell(),
            Ok(()) => {}
        }
    });
}

pub fn start(index: usize, how: How) {
    let Some(app) = get(index) else { return Problem::NotStarted.tell() };
    match (how, &app.program) {
        (How::Folder, None) => Problem::NoFolder.tell(),
        (How::Folder, Some(_)) => in_background(move || show_in_folder(app.program.as_deref().unwrap_or_default())),
        _ => in_background(move || open(&format!("shell:AppsFolder\\{}", app.id), how == How::Admin)),
    }
}

/// A file or folder that was found.
pub fn open_file(path: String, how: FileHow) {
    in_background(move || match how {
        FileHow::Show => show_in_folder(&path),
        FileHow::Terminal => open_terminal(std::path::Path::new(&path)),
        _ => open(&path, false),
    });
}

fn open_terminal(path: &std::path::Path) -> Result<()> {
    let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    use std::os::windows::process::CommandExt;
    const NEW_CONSOLE: u32 = 0x10;
    let start = |program: &str| std::process::Command::new(program).current_dir(folder).creation_flags(NEW_CONSOLE).spawn();
    // Windows Terminal starts in the folder that it is started in with this. Not every PC has it.
    let terminal = std::process::Command::new("wt.exe").args(["-d", "."]).current_dir(folder).spawn();
    terminal.or_else(|_| start("powershell.exe")).map(|_| ()).map_err(windows::core::Error::from)
}

pub fn open_page(index: usize) {
    if let Some((_, address)) = PAGES.get(index) {
        in_background(|| open(address, false));
    }
}

/// Opens an address or a file, as an extension wants.
pub fn open_with_windows(what: String) {
    in_background(move || open(&what, false));
}

fn open(what: &str, as_admin: bool) -> Result<()> {
    let what = HSTRING::from(what);
    // Not our own folder.
    let folder = HSTRING::from(std::env::var_os("USERPROFILE").unwrap_or_default().as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: if as_admin { w!("runas") } else { PCWSTR::null() },
        lpFile: PCWSTR(what.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }?;
    if info.hProcess != HANDLE::default() {
        let _ = unsafe { CloseHandle(info.hProcess) };
    }
    Ok(())
}

fn show_in_folder(program: &str) -> Result<()> {
    unsafe {
        let mut item = std::ptr::null_mut();
        SHParseDisplayName(&HSTRING::from(program), None, &mut item, 0, None)?;
        let result = SHOpenFolderAndSelectItems(item, None, 0);
        CoTaskMemFree(Some(item as _));
        result
    }
}

/// Apps can still ask to save something, and so stop it.
pub fn power(power: Power) {
    in_background(move || {
        let shutdown = |how: &str| {
            let program = std::path::Path::new(&std::env::var_os("SystemRoot").unwrap_or_default()).join("System32\\shutdown.exe");
            let how: Vec<_> = how.split(' ').collect();
            use std::os::windows::process::CommandExt;
            const NO_WINDOW: u32 = 0x0800_0000;
            std::process::Command::new(program).args(how).creation_flags(NO_WINDOW).spawn().map(|_| ()).map_err(windows::core::Error::from)
        };
        match power {
            Power::Lock => unsafe { LockWorkStation() },
            Power::Sleep => unsafe { SetSuspendState(false, false, false) }.then_some(()).ok_or_else(windows::core::Error::from_thread),
            Power::SignOut => shutdown("/l"),
            Power::Restart => shutdown("/r /t 0"),
            Power::ShutDown => shutdown("/s /t 0"),
        }
    });
}
