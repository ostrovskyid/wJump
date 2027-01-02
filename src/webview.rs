//! A window that shows a local page in the web view built into Windows, for the settings and the tutor.
//! Each runs as a process of its own, so there is only one of these windows per process.

use crate::app::MSG_PAUSE;
use crate::config::Config;
use crate::skin::{skin, Skin};
use crate::{files, overlay, tray};
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::mpsc::channel;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Error, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Page messages are handled from the message loop: dialogs must not open inside the callback.
const MSG_PAGE: u32 = WM_APP + 1;

pub struct Page {
    pub class: PCWSTR,
    pub title: PCWSTR,
    /// At 100% display scaling.
    pub size: (i32, i32),
    pub html: &'static str,
    /// Gets what the page sends: the first line, and the rest.
    pub handle: fn(HWND, &str, &str),
    /// Sees window messages first. True if there is nothing more to do.
    pub event: fn(HWND, u32, WPARAM, LPARAM) -> bool,
}

// The names in it are constants.
unsafe impl Sync for Page {}

/// Windows keep here which file of settings they are for.
const FILE: PCWSTR = w!("wJumpFile");

fn number_of(config: &Path) -> isize {
    let mut all = DefaultHasher::new();
    config.canonicalize().unwrap_or_else(|_| config.into()).hash(&mut all);
    // 0 means that there is none.
    (all.finish() | 1) as isize
}

impl Page {
    /// Its window for this file of settings.
    pub fn find(&self, config: &Path) -> Option<HWND> {
        let (mut last, file) = (None, number_of(config));
        unsafe {
            while let Ok(window) = FindWindowExW(None, last, self.class, None) {
                if GetPropW(window, FILE).0 as isize == file {
                    return Some(window);
                }
                last = Some(window);
            }
        }
        None
    }
}

struct State {
    page: &'static Page,
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
    inbox: Vec<String>,
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

/// Shows the page until its window closes. If it is open already, that one comes to the front.
pub fn run(page: &'static Page, config: &Path) -> webview2_com::Result<()> {
    unsafe {
        if let Some(open) = page.find(config) {
            if IsIconic(open).as_bool() {
                let _ = ShowWindow(open, SW_RESTORE);
            }
            let _ = SetForegroundWindow(open);
            return Ok(());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let skin = skin(&files::load(config).0);
        let hwnd = create_window(page, &skin)?;
        let _ = SetPropW(hwnd, FILE, Some(HANDLE(number_of(config) as _)));
        let (controller, view) = create_view(hwnd).inspect_err(|_| {
            let _ = DestroyWindow(hwnd);
        })?;
        STATE.set(Some(State { page, controller, view: view.clone(), inbox: vec![] }));
        resize(hwnd);
        view.NavigateToString(&HSTRING::from(page.html.replacen("/*skin*/", &skin.css, 1)))?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        // The view was created in a hidden window, and stays hidden until told otherwise.
        STATE.with_borrow(|s| s.as_ref().map_or(Ok(()), |s| s.controller.SetIsVisible(true)))?;
        let _ = SetForegroundWindow(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

/// Sends a message to the resident app, if it runs.
pub fn tell_app(msg: u32, value: usize) {
    unsafe {
        if let Ok(app) = FindWindowW(overlay::CLASS, None) {
            let _ = PostMessageW(Some(app), msg, WPARAM(value), LPARAM(0));
        }
    }
}

/// Shows the page in the colors of these settings.
pub fn set_skin(hwnd: HWND, config: &Config) {
    let skin = skin(config);
    paint_title(hwnd, &skin);
    reply("skin", &skin.css);
}

fn colorref(rgb: u32) -> COLORREF {
    COLORREF(rgb.swap_bytes() >> 8)
}

/// Windows 10 only knows dark and light.
fn paint_title(hwnd: HWND, skin: &Skin) {
    let all = [(DWMWA_USE_IMMERSIVE_DARK_MODE, skin.dark as u32), (DWMWA_CAPTION_COLOR, colorref(skin.back).0), (DWMWA_TEXT_COLOR, colorref(skin.text).0)];
    for (what, value) in all {
        let _ = unsafe { DwmSetWindowAttribute(hwnd, what, (&raw const value).cast(), 4) };
    }
}

/// Sends a message to the page.
pub fn reply(kind: &str, body: &str) {
    let view = STATE.with_borrow(|s| s.as_ref().map(|s| s.view.clone()));
    if let Some(view) = view {
        let _ = unsafe { view.PostWebMessageAsString(&HSTRING::from(format!("{kind}\n{body}"))) };
    }
}

unsafe fn create_window(page: &Page, skin: &Skin) -> Result<HWND> {
    let instance = GetModuleHandleW(None)?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: page.class,
        hIcon: tray::load_icon(false).unwrap_or_default(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: CreateSolidBrush(colorref(skin.back)),
        ..Default::default()
    };
    RegisterClassW(&class);
    let style = WS_OVERLAPPEDWINDOW;
    let x = CW_USEDEFAULT;
    let hwnd =
        CreateWindowExW(WINDOW_EX_STYLE(0), page.class, page.title, style, x, x, 0, 0, None, None, Some(instance), None)?;
    paint_title(hwnd, skin);

    // Centre it, scaled for the display, but never larger than the screen.
    let px = |v: i32| v * GetDpiForWindow(hwnd) as i32 / 96;
    let mut area = RECT::default();
    let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as *mut _), Default::default());
    let (w, h) = (px(page.size.0).min(area.right - area.left), px(page.size.1).min(area.bottom - area.top));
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
    let page = STATE.with_borrow(|s| s.as_ref().map(|s| s.page));
    if page.is_some_and(|p| (p.event)(hwnd, msg, wp, lp)) {
        return LRESULT(0);
    }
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
                if let Some(page) = page {
                    (page.handle)(hwnd, kind, body);
                }
            }
        }
        WM_CLOSE => {
            // Before another window gets the focus: a tutor that does may pause the app again.
            tell_app(MSG_PAUSE, 0);
            let _ = DestroyWindow(hwnd);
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
