//! The tutor: lessons where wJump is used on harmless things, and training for its keys.
//! A window of its own, in a process of its own, like the settings.

use crate::app::{MSG_FORGET, MSG_NOTIFY, MSG_PAUSE};
use crate::config::{Config, Hotkey};
use crate::dock::{Part, Shown};
use crate::select::By;
use crate::training::{cards, way_to, Outcome, Pressed, Progress, Round};
use crate::webview::{self, reply, tell_app, Page};
use crate::virtual_desktop::Desktops;
use crate::{action, desktop, files, help, layer, overlay};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

static PAGE: Page = Page {
    class: w!("wJumpTutor"),
    title: w!("wJump: practise the keys"),
    size: (900, 720),
    html: include_str!("tutor.html"),
    handle,
    event,
};

#[derive(Default)]
struct State {
    path: PathBuf,
    config: Config,
    progress: Progress,
    round: Option<Round>,
    /// A letter without a window layout, for the lesson about them.
    free: Option<char>,
    /// That lesson may have saved one there.
    used: bool,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

pub fn is_open(config: &Path) -> bool {
    PAGE.find(config).is_some()
}

pub fn run(path: PathBuf) -> Result<()> {
    STATE.with_borrow_mut(|s| {
        s.progress = files::load_progress(&path);
        s.path = path.clone();
    });
    if let Err(e) = webview::run(&PAGE, &path) {
        let text = format!("This window needs Microsoft Edge WebView2, which could not start.\n\n{e}");
        unsafe { MessageBoxW(None, &HSTRING::from(text), w!("wJump"), MB_ICONWARNING) };
    }
    Ok(())
}

/// A second window, for lessons that need two. 0 = it is not open.
static PRACTICE: AtomicIsize = AtomicIsize::new(0);

/// Shows it behind the tutor, which keeps the focus.
fn open_practice(tutor: HWND) -> Result<()> {
    close_practice(tutor);
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(practice),
            hInstance: instance,
            lpszClassName: w!("wJumpPractice"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            ..Default::default()
        };
        RegisterClassW(&class); // fails if it is there already
        let screen = desktop::work_area(MonitorFromWindow(tutor, MONITOR_DEFAULTTONEAREST))?;
        let (w, h) = (screen.width() / 3, screen.height() / 3);
        let (x, y) = (screen.right - w - 20, screen.bottom - h - 20);
        let (name, style) = (w!("wJump practice"), WS_OVERLAPPEDWINDOW);
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, name, style, x, y, w, h, None, None, Some(instance), None)?;
        PRACTICE.store(hwnd.0 as isize, Relaxed);
        SetWindowPos(hwnd, Some(tutor), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
        // Nothing tells a window that it was moved to another desktop.
        SetTimer(Some(hwnd), 1, 200, None);
    }
    Ok(())
}

/// Also undoes what the lesson about it did to the tutor.
fn close_practice(tutor: HWND) {
    let hwnd = HWND(PRACTICE.swap(0, Relaxed) as _);
    unsafe {
        if desktop::is_kept_on_top(tutor) {
            let _ = SetWindowPos(tutor, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        if !hwnd.is_invalid() {
            if GetForegroundWindow() == hwnd {
                let _ = SetForegroundWindow(tutor);
            }
            let _ = DestroyWindow(hwnd);
        }
    }
}

unsafe extern "system" fn practice(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            PRACTICE.store(0, Relaxed);
            let _ = DestroyWindow(hwnd);
            reply("practice", "closed");
        }
        WM_LBUTTONUP => reply("practice", "dropped"),
        WM_TIMER if desktop::is_cloaked(hwnd) => reply("practice", "away"),
        WM_SIZE => {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
        WM_PAINT => {
            let (mut ps, mut area) = (PAINTSTRUCT::default(), RECT::default());
            let dc = BeginPaint(hwnd, &mut ps);
            let _ = GetClientRect(hwnd, &mut area);
            let old = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
            let mut text: Vec<u16> = "This window is only for practice".encode_utf16().collect();
            DrawTextW(dc, &mut text, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(dc, old);
            let _ = EndPaint(hwnd, &ps);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

/// Takes away the layout that was saved for practice.
fn forget_layout() {
    let letter = STATE.with_borrow_mut(|s| s.free.filter(|_| std::mem::take(&mut s.used)));
    letter.into_iter().for_each(|l| tell_app(MSG_FORGET, l as usize));
}

fn event(hwnd: HWND, msg: u32, wp: WPARAM, _: LPARAM) -> bool {
    match msg {
        // The last one also tells that the window is kept on top.
        WM_MOVE | WM_SIZE | WM_WINDOWPOSCHANGED => {
            if let Some(place) = place(hwnd) {
                reply("placed", &place);
            }
            false
        }
        WM_CLOSE => {
            forget_layout();
            close_practice(hwnd);
            false
        }
        // Alt alone would open the window menu, and the page would no longer get the keys.
        WM_SYSCOMMAND => wp.0 as u32 & 0xFFF0 == SC_KEYMENU,
        _ => false,
    }
}

/// Where the window is, in thousandths of the usable screen: left, top, width, height,
/// if it is maximized, and if it is kept on top.
fn place(hwnd: HWND) -> Option<String> {
    let screen = desktop::work_area(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }).ok()?;
    let r = desktop::visible_rect(hwnd).ok()?;
    let (w, h) = (screen.width().max(1), screen.height().max(1));
    let zoomed = unsafe { IsZoomed(hwnd) }.as_bool() as i32;
    let on_top = desktop::is_kept_on_top(hwnd) as i32;
    let place = [(r.left - screen.left) * 1000 / w, (r.top - screen.top) * 1000 / h, r.width() * 1000 / w, r.height() * 1000 / h, zoomed, on_top];
    Some(place.map(|n| n.to_string()).join("\t"))
}

fn now() -> std::time::Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn today() -> u32 {
    (now().as_secs() / 86_400) as u32
}

/// One line of fields for the page.
fn fields<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    all.into_iter().map(|f| f.replace(['\t', '\n'], " ")).collect::<Vec<_>>().join("\t")
}

fn handle(hwnd: HWND, kind: &str, body: &str) {
    // Replies are collected first: a reply can run code that needs the state.
    let mut replies: Vec<(&str, String)> = vec![];
    if kind == "layout" && body == "0" {
        forget_layout();
    }
    match (kind, body) {
        ("practice", "1") => {
            if let Err(e) = open_practice(hwnd) {
                reply("bad", &format!("The window to practise with could not be opened: {e}"));
            }
        }
        ("practice", _) => close_practice(hwnd),
        ("flash", _) => {
            let hwnd = HWND(PRACTICE.load(Relaxed) as _);
            let how = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_TRAY, uCount: 3, dwTimeout: 0 };
            let _ = unsafe { FlashWindowEx(&how) };
        }
        // The page had the mouse until the button went up.
        ("dropped", _) => {
            let mut at = POINT::default();
            let under = unsafe { GetCursorPos(&mut at).map(|_| WindowFromPoint(at)) };
            if under.is_ok_and(|w| !w.is_invalid() && w.0 as isize == PRACTICE.load(Relaxed)) {
                reply("practice", "dropped");
            }
        }
        ("notify", _) => tell_app(MSG_NOTIFY, 0),
        _ => {}
    }
    STATE.with_borrow_mut(|s| match kind {
        "home" => {
            // They may have changed since.
            s.config = files::load(&s.path).0;
            s.round = None;
            let taken = files::load_scenes(&s.path).letters();
            s.free = "TPXZ".chars().chain('A'..='Z').find(|l| !taken.contains(l));
            replies.push(("setup", setup(&s.config, s.free)));
            replies.extend(place(hwnd).map(|p| ("placed", p)));
            let topics = s.progress.topics(&cards(&s.config), today());
            let line = |t: &crate::training::Topic| {
                format!("{}\t{}\t{}\t{}\t{}", t.name, t.all, t.learned, t.known, t.due)
            };
            replies.push(("topics", topics.iter().map(line).collect::<Vec<_>>().join("\n")));
            replies.push(("tips", tips(s)));
            replies.push(("lessons", s.progress.lessons().join(" ")));
        }
        // A topic, or one card. Empty means all of them.
        "train" => {
            let mut all = cards(&s.config);
            all.retain(|c| body.is_empty() || c.topic == body || c.id == body);
            s.round = Round::new(all, &s.progress, today(), now().subsec_nanos());
            tell_app(MSG_PAUSE, s.round.is_some() as usize);
            replies.push(ask(s));
        }
        // The window lost the focus, or has it again.
        "away" => tell_app(MSG_PAUSE, 0),
        "back" => {
            if let Some(round) = &mut s.round {
                tell_app(MSG_PAUSE, 1);
                round.again();
                replies.push(ask(s));
            }
        }
        "key" => {
            let (Some((pressed, ms)), Some(round)) = (parse_key(body), &mut s.round) else { return };
            match round.press(&pressed, ms, today(), &mut s.progress) {
                Some(Outcome::Step) => replies.push(("step", String::new())),
                Some(Outcome::Wrong) => {
                    replies.push(("wrong", name(&pressed)));
                    replies.push(ask(s));
                }
                Some(Outcome::Done { fast }) => {
                    replies.push(("right", format!("{ms}\t{}", fast as u8)));
                    save(s, &mut replies);
                    replies.push(ask(s));
                }
                None => {}
            }
        }
        // Also when it is left early.
        "stop" => {
            s.round = None;
            tell_app(MSG_PAUSE, 0);
            save(s, &mut replies);
        }
        "layout" => s.used = body == "1",
        // CapsLock was used in training, which must not leave it on.
        "caps" => {
            let _ = action::toggle_capslock();
        }
        "lesson" => {
            s.progress.finish_lesson(body);
            save(s, &mut replies);
        }
        _ => {}
    });
    replies.iter().for_each(|(kind, body)| reply(kind, body));
}

/// First how many more commands it takes until there are tips. Then one per line: what to train, what it does,
/// what it is good for, and its keys.
fn tips(s: &State) -> String {
    let usage = files::load_usage(&s.path);
    let line = |(info, why): (&crate::commands::Info, &str)| {
        let hotkey = match info.setting {
            "key_hints" => Some(("hotkey", s.config.hotkey)),
            "key_switch" => s.config.switch_hotkey.map(|k| ("switch_hotkey", k)),
            "key_launch" => s.config.launch_hotkey.map(|k| ("launch_hotkey", k)),
            "key_scroll" => s.config.scroll_hotkey.map(|k| ("scroll_hotkey", k)),
            _ => None,
        };
        if let Some((train, key)) = hotkey {
            return Some(fields([train, info.label, why, &help::shown(key)]));
        }
        if info.setting == "key_taskbar" && !s.config.hide_taskbar {
            return None;
        }
        // Only the dock knows what these are about.
        if matches!(info.setting, "key_waiting" | "key_now") && s.config.dock == crate::dock::Shown::Never {
            return None;
        }
        let keys = way_to(&s.config, info.setting)?;
        // These open a list, which is a topic.
        let train = match info.setting {
            "key_windows" => "Windows",
            "key_desktops" => "Desktops",
            "key_sound" => "Music and volume",
            one => one,
        };
        let keys = keys.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        Some(fields([train, info.label.trim_end_matches("..."), why, &keys]))
    };
    let first = if s.config.leader.is_some_and(|k| !k.win) { usage.until_tips().to_string() } else { String::new() };
    std::iter::once(first).chain(usage.tips(today()).into_iter().filter_map(line)).collect::<Vec<_>>().join("\n")
}

fn save(s: &State, replies: &mut Vec<(&str, String)>) {
    if let Err(e) = files::save_progress(&s.path, &s.progress) {
        replies.push(("bad", format!("Your progress could not be saved: {e}")));
    }
}

/// The question that is next, or how the round went.
fn ask(s: &mut State) -> (&'static str, String) {
    let Some(round) = &s.round else { return ("end", String::new()) };
    if let Some((card, shown)) = round.current() {
        let (turns, left) = (round.turns.to_string(), round.left().to_string());
        let about = [turns.as_str(), &left, if shown { "1" } else { "0" }, card.topic, &card.ask];
        return ("ask", fields(about.into_iter().chain(card.steps.iter().map(|s| s.text.as_str()))));
    }
    let line = |(card, missed, ms): (&crate::training::Card, u32, Option<u32>)| {
        let ms = ms.map_or(String::new(), |ms| ms.to_string());
        fields([card.ask.as_str(), &card.answer(), &missed.to_string(), &ms])
    };
    let summary = round.summary().into_iter().map(line).collect::<Vec<_>>().join("\n");
    s.round = None;
    tell_app(MSG_PAUSE, 0);
    ("end", summary)
}

/// Virtual key code, modifiers, place on the keyboard and milliseconds.
fn parse_key(body: &str) -> Option<(Pressed, u32)> {
    let mut parts = body.split('\t');
    let vk = parts.next()?.parse().ok()?;
    let held = parts.next()?;
    let place = parts.next()?.to_string();
    let ms = parts.next()?.parse().ok()?;
    let on = |c| held.contains(c);
    Some((Pressed { vk, ctrl: on('c'), alt: on('a'), shift: on('s'), win: on('w'), caps: on('l'), place }, ms))
}

/// "Ctrl+Shift+H"
fn name(p: &Pressed) -> String {
    if p.caps {
        return format!("CapsLock+{}", p.place.to_uppercase());
    }
    let key = help::shown(Hotkey { ctrl: p.ctrl, alt: p.alt, shift: p.shift, win: p.win, vk: p.vk });
    if key.ends_with('?') { "that key".into() } else { key }
}

/// What the lessons need to know: a name and its value per line. Keys that are off are left out.
fn setup(c: &Config, free: Option<char>) -> String {
    let mut all: Vec<(String, String)> = vec![];
    // With Alt the list closes once that is up, so the lessons use the leader key then.
    let hotkeys = [("hotkey", Some(c.hotkey)), ("switch", c.switch_hotkey.filter(|k| !k.alt)), ("scroll", c.scroll_hotkey), ("launch", c.launch_hotkey)];
    all.extend(hotkeys.into_iter().filter_map(|(n, k)| Some((n.into(), help::shown(k?)))));
    for (info, _) in c.keys.iter() {
        let keys = way_to(c, info.setting);
        all.extend(keys.map(|k| (info.setting.into(), k.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "))));
    }
    if c.layer {
        for (key, does) in c.layer_keys.iter() {
            let layer::Action::Keys(_) = does else { continue };
            let name = format!("layer:{does}");
            if !all.iter().any(|a| a.0 == name) {
                all.push((name, format!("CapsLock+{}", if key.len() == 1 { key.to_uppercase() } else { key })));
            }
        }
    }
    all.extend(free.map(|l| ("free".into(), l.to_string())));
    let desktops = Desktops::read();
    let other = (0..desktops.count().min(9)).find(|&n| n != desktops.current);
    all.extend(other.map(|n| ("other_desktop".into(), (n + 1).to_string())));
    all.extend((desktop::screens().len() > 1).then(|| ("other_screen".into(), "1".into())));
    all.extend((c.launch_win && c.launch_hotkey.is_none()).then(|| ("launch".into(), "Win".into())));
    let on_dock = c.dock != Shown::Never && [&c.dock_left, &c.dock_middle, &c.dock_right].iter().any(|p| p.contains(&Part::Windows));
    all.extend(c.leader.filter(|_| on_dock).map(|k| ("dock".into(), help::shown(k))));
    let has_status = c.dock != Shown::Never && [&c.dock_left, &c.dock_middle, &c.dock_right].iter().any(|p| p.contains(&Part::Status));
    all.extend(c.clipboard_history.then(|| ("clipboard".into(), "1".into())));
    all.extend(has_status.then(|| ("status".into(), "1".into())));
    all.extend(c.alt_tab.then(|| ("alt_tab".into(), "Alt+Tab".into())));
    all.push(("names".into(), (c.type_names as u8).to_string()));
    let by = match c.select_by {
        By::Line => "line",
        By::Letters => "letters",
        By::Word => "word",
    };
    all.push(("select".into(), by.into()));
    let runs = unsafe { FindWindowW(overlay::CLASS, None) }.is_ok();
    all.push(("running".into(), (runs as u8).to_string()));
    all.iter().map(|(n, v)| fields([n.as_str(), v])).collect::<Vec<_>>().join("\n")
}
