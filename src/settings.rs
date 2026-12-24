//! The settings window. Runs as its own process, so the resident app stays small.
//! It shows a local page in the web view built into Windows; all checks and files are handled here.

use crate::app::{MSG_PAUSE, MSG_RELOAD};
use crate::config::Config;
use crate::{files, overlay, tray};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Error, Interface, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const READ_AGAIN: std::time::Duration = std::time::Duration::from_millis(100);
const CLASS: PCWSTR = w!("wJumpSettings");
const PAGE: &str = include_str!("settings.html");
/// Page messages are handled from the message loop: dialogs must not open inside the callback.
const MSG_PAGE: u32 = WM_APP + 1;

struct State {
    path: PathBuf,
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
    inbox: Vec<String>,
    unsaved: bool,
    /// The page waits for the keys of a shortcut.
    recording: bool,
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

pub fn is_open() -> bool {
    unsafe { FindWindowW(CLASS, None) }.is_ok()
}

pub fn run(path: PathBuf) -> Result<()> {
    unsafe {
        if let Ok(open) = FindWindowW(CLASS, None) {
            let _ = ShowWindow(open, SW_RESTORE);
            let _ = SetForegroundWindow(open);
            return Ok(());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let hwnd = create_window()?;
        match create_view(hwnd) {
            Ok((controller, view)) => {
                STATE.set(Some(State { path, controller, view: view.clone(), inbox: vec![], unsaved: false, recording: false }));
                resize(hwnd);
                view.NavigateToString(&HSTRING::from(PAGE))?;
            }
            Err(e) => {
                let text = format!(
                    "The settings window needs Microsoft Edge WebView2, which could not start.\n\nYou can edit the settings in Notepad instead.\n\n{e}"
                );
                MessageBoxW(Some(hwnd), &HSTRING::from(text), w!("wJump"), MB_ICONWARNING);
                return edit_in_notepad(&path);
            }
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        // The view was created in a hidden window, and stays hidden until told otherwise.
        STATE.with_borrow(|s| s.as_ref().map_or(Ok(()), |s| s.controller.SetIsVisible(true)))?;
        let _ = SetForegroundWindow(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        tell_app(MSG_PAUSE, 0);
        Ok(())
    }
}

fn edit_in_notepad(path: &Path) -> Result<()> {
    if !path.exists() {
        let _ = files::save(path, &Config::default());
    }
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    Ok(())
}

/// Sends a message to the resident app, if it runs.
fn tell_app(msg: u32, value: usize) {
    unsafe {
        if let Ok(app) = FindWindowW(overlay::CLASS, None) {
            let _ = PostMessageW(Some(app), msg, WPARAM(value), LPARAM(0));
        }
    }
}

fn dark_theme() -> bool {
    let (mut light, mut size) = (1u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let out = Some(&mut light as *mut _ as *mut _);
    let _ = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, out, Some(&mut size))
    };
    light == 0
}

unsafe fn create_window() -> Result<HWND> {
    let dark = dark_theme();
    let instance = GetModuleHandleW(None)?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: CLASS,
        hIcon: tray::load_icon(false).unwrap_or_default(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: CreateSolidBrush(COLORREF(if dark { 0x211A17 } else { 0xF9F6F5 })),
        ..Default::default()
    };
    RegisterClassW(&class);
    let style = WS_OVERLAPPEDWINDOW;
    let (x, title) = (CW_USEDEFAULT, w!("wJump settings"));
    let hwnd =
        CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, title, style, x, x, 0, 0, None, None, Some(instance), None)?;
    let on = windows::core::BOOL::from(dark);
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as *const _, 4);

    // Centre it, scaled for the display, but never larger than the screen.
    let px = |v: i32| v * GetDpiForWindow(hwnd) as i32 / 96;
    let mut area = RECT::default();
    let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as *mut _), Default::default());
    let (w, h) = (px(980).min(area.right - area.left), px(780).min(area.bottom - area.top));
    let (x, y) = ((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2);
    SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER)?;
    Ok(hwnd)
}

fn create_view(hwnd: HWND) -> webview2_com::Result<(ICoreWebView2Controller, ICoreWebView2)> {
    let data = HSTRING::from(files::webview_data().as_os_str());
    let (tx, rx) = channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            Ok(CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &data, None, &handler)?)
        }),
        Box::new(move |result, environment| {
            let _ = tx.send(result.and_then(|_| environment.ok_or(Error::from(E_POINTER))));
            Ok(())
        }),
    )?;
    let environment = rx.recv().map_err(|_| webview2_com::Error::SendError)??;

    let (tx, rx) = channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe { Ok(environment.CreateCoreWebView2Controller(hwnd, &handler)?) }),
        Box::new(move |result, controller| {
            let _ = tx.send(result.and_then(|_| controller.ok_or(Error::from(E_POINTER))));
            Ok(())
        }),
    )?;
    let controller = rx.recv().map_err(|_| webview2_com::Error::SendError)??;

    unsafe {
        let view = controller.CoreWebView2()?;
        let options = view.Settings()?;
        options.SetAreDefaultContextMenusEnabled(false)?;
        options.SetAreDevToolsEnabled(false)?;
        options.SetIsStatusBarEnabled(false)?;
        options.SetIsZoomControlEnabled(false)?;
        // F5 would drop unsaved changes without asking.
        options.cast::<ICoreWebView2Settings3>()?.SetAreBrowserAcceleratorKeysEnabled(false)?;
        let on_message = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut text = PWSTR::null();
            args.TryGetWebMessageAsString(&mut text)?;
            let text = CoTaskMemPWSTR::from(text).to_string();
            STATE.with_borrow_mut(|s| s.as_mut().map(|s| s.inbox.push(text)));
            PostMessageW(Some(hwnd), MSG_PAGE, WPARAM(0), LPARAM(0))
        }));
        let mut token = 0;
        view.add_WebMessageReceived(&on_message, &mut token)?;
        Ok((controller, view))
    }
}

fn resize(hwnd: HWND) {
    STATE.with_borrow(|s| {
        let Some(s) = s else { return };
        let mut area = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut area);
            let _ = s.controller.SetBounds(area);
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => resize(hwnd),
        WM_SETFOCUS => STATE.with_borrow(|s| {
            if let Some(s) = s {
                let _ = s.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }),
        MSG_PAGE => {
            let messages = STATE.with_borrow_mut(|s| s.as_mut().map(|s| std::mem::take(&mut s.inbox)));
            for m in messages.unwrap_or_default() {
                let (kind, body) = m.split_once('\n').unwrap_or((&m, ""));
                handle(hwnd, kind, body);
            }
        }
        // Alt+F4, which the page is waiting for. Without a mouse position it can't be the X button.
        WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_CLOSE && lp.0 == 0 && is_recording() => reply("pressed", "alt+f4"),
        WM_CLOSE => {
            let unsaved = STATE.with_borrow(|s| s.as_ref().is_some_and(|s| s.unsaved));
            let ask = || {
                let text = w!("Close without saving your changes?");
                MessageBoxW(Some(hwnd), text, w!("wJump settings"), MB_OKCANCEL | MB_ICONQUESTION) == IDOK
            };
            if !unsaved || ask() {
                let _ = DestroyWindow(hwnd);
            }
        }
        WM_DESTROY => {
            if let Some(s) = STATE.take() {
                let _ = s.controller.Close();
            }
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

fn is_recording() -> bool {
    STATE.with_borrow(|s| s.as_ref().is_some_and(|s| s.recording))
}

fn reply(kind: &str, body: &str) {
    let view = STATE.with_borrow(|s| s.as_ref().map(|s| s.view.clone()));
    if let Some(view) = view {
        let _ = unsafe { view.PostWebMessageAsString(&HSTRING::from(format!("{kind}\n{body}"))) };
    }
}

fn handle(hwnd: HWND, kind: &str, body: &str) {
    let path = STATE.with_borrow(|s| s.as_ref().map(|s| s.path.clone())).unwrap_or_default();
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
        }
        "dirty" => STATE.with_borrow_mut(|s| {
            if let Some(s) = s {
                s.unsaved = body == "1";
            }
        }),
        "pause" => {
            let on = body == "1";
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.recording = on;
                }
            });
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
