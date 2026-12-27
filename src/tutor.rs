//! The tutor: lessons where wJump is used on harmless things, and training for its keys.
//! A window of its own, in a process of its own, like the settings.

use crate::app::{MSG_FORGET, MSG_PAUSE};
use crate::config::{Config, Hotkey};
use crate::select::By;
use crate::training::{cards, way_to, Outcome, Pressed, Progress, Round};
use crate::webview::{self, reply, tell_app, Page};
use crate::{action, desktop, files, help, layer, overlay};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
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

pub fn is_open() -> bool {
    PAGE.is_open()
}

pub fn run(path: PathBuf) -> Result<()> {
    STATE.with_borrow_mut(|s| {
        s.progress = files::load_progress(&path);
        s.path = path;
    });
    if let Err(e) = webview::run(&PAGE) {
        let text = format!("This window needs Microsoft Edge WebView2, which could not start.\n\n{e}");
        unsafe { MessageBoxW(None, &HSTRING::from(text), w!("wJump"), MB_ICONWARNING) };
    }
    Ok(())
}

/// Takes away the layout that was saved for practice.
fn forget_layout() {
    let letter = STATE.with_borrow_mut(|s| s.free.filter(|_| std::mem::take(&mut s.used)));
    letter.into_iter().for_each(|l| tell_app(MSG_FORGET, l as usize));
}

fn event(hwnd: HWND, msg: u32, wp: WPARAM, _: LPARAM) -> bool {
    match msg {
        WM_MOVE | WM_SIZE => {
            if let Some(place) = place(hwnd) {
                reply("placed", &place);
            }
            false
        }
        WM_CLOSE => {
            forget_layout();
            false
        }
        // Alt alone would open the window menu, and the page would no longer get the keys.
        WM_SYSCOMMAND => wp.0 as u32 & 0xFFF0 == SC_KEYMENU,
        _ => false,
    }
}

/// Where the window is, in thousandths of the usable screen: left, top, width, height, and if it is maximized.
fn place(hwnd: HWND) -> Option<String> {
    let screen = desktop::work_area(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }).ok()?;
    let r = desktop::visible_rect(hwnd).ok()?;
    let (w, h) = (screen.width().max(1), screen.height().max(1));
    let zoomed = unsafe { IsZoomed(hwnd) }.as_bool() as i32;
    let place = [(r.left - screen.left) * 1000 / w, (r.top - screen.top) * 1000 / h, r.width() * 1000 / w, r.height() * 1000 / h, zoomed];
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
            replies.push(("lessons", s.progress.lessons().join(" ")));
        }
        // An empty topic means all of them.
        "train" => {
            let mut all = cards(&s.config);
            all.retain(|c| body.is_empty() || c.topic == body);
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
    let hotkeys = [("hotkey", Some(c.hotkey)), ("switch", c.switch_hotkey), ("scroll", c.scroll_hotkey)];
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
