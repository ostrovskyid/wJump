//! Background threads that look for targets, so a hanging app can't block the keyboard.

use crate::commands::{Command, COMMANDS};
use crate::model::{clear_middles, dedup, Element, Find, Found, MenuItem, Rect, Run};
use crate::opened::{self, Change};
use crate::scanner::{window_rect, Scanner};
use crate::launcher::{PAGES, POWER};
use crate::{apps, codes, desktop, extension_host, menus, ocr, timer};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

/// Posted to the UI thread when a result is ready.
pub const MSG_SCANNED: u32 = WM_APP + 10;

/// How long the active window's hints may wait for the taskbar and other windows.
const GRACE: Duration = Duration::from_millis(60);
/// The same if the item is likely to be in one of those.
const LONG_GRACE: Duration = Duration::from_millis(400);
const HELPERS: usize = 2;
/// How long to look for a menu after a click, and the pause before each look.
const MENU_WAIT: Duration = Duration::from_millis(900);
const MENU_PAUSE: Duration = Duration::from_millis(30);
/// Items not marked as a menu may be buttons shown on hover, with the menu still to come.
const MAYBE_WAIT: Duration = Duration::from_millis(300);

pub struct Request {
    pub session: u32,
    pub target: isize,
    pub find: Find,
    pub taskbar: bool,
    pub other_windows: bool,
    pub menus: bool,
    pub ocr_when_empty: bool,
    /// Other windows matter as much as the active one, so they get more time.
    pub patient: bool,
    /// Names of the user's own sequences, for the palette.
    pub sequences: Vec<String>,
    /// The same for links.
    pub links: Vec<String>,
    pub snippets: Vec<String>,
    /// For `Find::Opened`.
    pub click: Option<Box<MenuClick>>,
}

/// A click that may open a menu.
pub struct MenuClick {
    pub at: (i32, i32),
    pub before: Vec<Element>,
    /// Accept only items marked as a menu.
    pub strict: bool,
    /// If the menu can belong to any app: the windows that were there before.
    pub windows: Option<Vec<isize>>,
}

pub struct Reply {
    pub session: u32,
    pub find: Find,
    pub found: Result<Found>,
}

struct Extra {
    session: u32,
    order: usize,
    hwnd: isize,
    elements: Vec<Element>,
}

pub fn start(ui_thread: u32) -> (Sender<Request>, Receiver<Reply>) {
    let (requests, work) = channel();
    let (done, replies) = channel();
    std::thread::spawn(move || coordinator(work, done, ui_thread));
    (requests, replies)
}

fn new_scanner() -> Result<Scanner> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    Scanner::new()
}

fn coordinator(work: Receiver<Request>, done: Sender<Reply>, ui_thread: u32) {
    let mut scanner = new_scanner();
    let (extra_done, extras) = channel();
    let helpers: Vec<_> = (0..HELPERS).map(|_| helper(extra_done.clone())).collect();
    let mut next = None;
    while let Some(mut req) = next.take().or_else(|| work.recv().ok()) {
        // Only the newest request matters.
        while let Ok(newer) = work.try_recv() {
            req = newer;
        }
        let found = match (&mut scanner, &req.click) {
            (Ok(s), Some(click)) => match wait_for_menu(s, HWND(req.target as _), click, &work) {
                Ok(elements) => Ok(Found { elements, menu: vec![] }),
                Err(newer) => {
                    next = Some(newer);
                    continue;
                }
            },
            (Ok(s), None) => find(s, &req, &helpers, &extras),
            (Err(e), _) => Err(e.clone()),
        };
        if done.send(Reply { session: req.session, find: req.find, found }).is_err() {
            return;
        }
        let _ = unsafe { PostThreadMessageW(ui_thread, MSG_SCANNED, WPARAM(0), LPARAM(0)) };
    }
}

/// Looks until a menu has opened and stands still. Empty if none did; a newer request ends it.
fn wait_for_menu(
    scanner: &mut Scanner,
    target: HWND,
    click: &MenuClick,
    work: &Receiver<Request>,
) -> std::result::Result<Vec<Element>, Request> {
    let start = Instant::now();
    let mut last = vec![];
    while start.elapsed() < MENU_WAIT {
        match work.recv_timeout(MENU_PAUSE) {
            Ok(newer) => return Err(newer),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // The app may be busy opening the menu; the next look can work.
        let now = match &click.windows {
            None => scanner.scan(target).unwrap_or_default(),
            Some(before) => {
                let new = desktop::new_windows(before).into_iter().filter_map(|w| scanner.scan(w).ok());
                new.flatten().collect()
            }
        };
        let (items, wait) = match opened::change(&click.before, now, click.at) {
            Change::Menu(items) => (items, Duration::ZERO),
            Change::Maybe(items) if !click.strict => (items, MAYBE_WAIT),
            _ => (vec![], Duration::ZERO),
        };
        if !items.is_empty() && start.elapsed() >= wait && opened::is_settled(&last, &items) {
            return Ok(items);
        }
        last = items;
    }
    Ok(last)
}

/// Scans extra windows. Each helper has its own scanner, because they belong to one thread.
fn helper(done: Sender<Extra>) -> Sender<(u32, usize, isize)> {
    let (jobs, work) = channel::<(u32, usize, isize)>();
    std::thread::spawn(move || {
        let Ok(mut scanner) = new_scanner() else { return };
        let mut waiting = VecDeque::new();
        loop {
            if waiting.is_empty() {
                let Ok(job) = work.recv() else { return };
                waiting.push_back(job);
            }
            // Only the newest request matters, and the windows of older ones can be slow.
            waiting.extend(work.try_iter());
            let newest = waiting.back().map(|j| j.0);
            waiting.retain(|j| Some(j.0) == newest);
            let Some((session, order, hwnd)) = waiting.pop_front() else { continue };
            let elements = scanner.scan(HWND(hwnd as _)).unwrap_or_default();
            if done.send(Extra { session, order, hwnd, elements }).is_err() {
                return;
            }
        }
    });
    jobs
}

/// Everything the launcher can find by name: open apps, then all others, windows and the rest.
fn launcher(target: HWND, sequences: &[String], links: &[String], snippets: &[String]) -> Vec<MenuItem> {
    let (here, elsewhere) = (desktop::windows(target), desktop::windows_elsewhere());
    let windows = here.iter().chain(elsewhere.iter().map(|w| &w.0)).map(|w| w.hwnd);
    let windows: Vec<_> = windows.chain([target]).collect();
    let all = apps::now();
    let open = apps::of_windows(&all, &windows);
    let find = |index| all.iter().find(|a| a.0 == index);
    let mut items: Vec<_> =
        open.iter().filter_map(|&(i, window)| Some(apps::item(i, &find(i)?.1, Some(window.0 as isize)))).collect();
    let closed = all.iter().filter(|a| open.iter().all(|o| o.0 != a.0));
    items.extend(closed.map(|(i, app)| apps::item(*i, app, None)));
    items.extend(extension_host::items());
    items.extend(window_items(&here, &elsewhere));
    items.extend(PAGES.iter().enumerate().map(|(i, page)| MenuItem { path: page.0.into(), run: Run::Page(i) }));
    items.extend(POWER.iter().map(|&(name, power)| MenuItem { path: name.into(), run: Run::Power(power) }));
    items.extend(commands(sequences, links, snippets));
    items
}

fn window_items(here: &[desktop::Window], elsewhere: &[(desktop::Window, String)]) -> Vec<MenuItem> {
    let item = |path, w: &desktop::Window| MenuItem { path, run: Run::Window(w.hwnd.0 as isize) };
    let far = elsewhere.iter().map(|(w, place)| item(format!("{}   on {place}", w.name()), w));
    here.iter().map(|w| item(w.name(), w)).chain(far).collect()
}

/// The same with windows and our own commands first, and closed menus.
fn palette(target: HWND, menus: bool, sequences: &[String], links: &[String], snippets: &[String]) -> Vec<MenuItem> {
    let is_first = |i: &MenuItem| matches!(i.run, Run::Window(_) | Run::Command(_) | Run::Sequence(_) | Run::Extension(_));
    let (mut items, more): (Vec<_>, Vec<_>) = launcher(target, sequences, links, snippets).into_iter().partition(is_first);
    if menus {
        items.extend(menus::read(target));
    }
    items.extend(more);
    items
}

fn commands(sequences: &[String], links: &[String], snippets: &[String]) -> Vec<MenuItem> {
    let useful = COMMANDS.iter().filter(|i| !matches!(i.command, Command::Palette | Command::Launcher | Command::Windows | Command::Desktops | Command::Sound));
    let mut items: Vec<_> = useful.map(|i| MenuItem { path: i.label.into(), run: Run::Command(i.command) }).collect();
    items.push(MenuItem { path: "Learn and practise the keys".into(), run: Run::Command(Command::Tutor) });
    items.push(MenuItem { path: "Forget everything copied, clear the clipboard history".into(), run: Run::Command(Command::ForgetCopied) });
    items.push(MenuItem { path: timer::NAME.into(), run: Run::Timer });
    items.push(MenuItem { path: String::new(), run: Run::Sum });
    items.extend(links.iter().enumerate().map(|(i, name)| MenuItem { path: name.clone(), run: Run::Link(i) }));
    items.extend(snippets.iter().enumerate().map(|(i, name)| MenuItem { path: name.clone(), run: Run::Snippet(i) }));
    let own = sequences.iter().enumerate();
    items.extend(own.map(|(i, name)| MenuItem { path: name.clone(), run: Run::Sequence(i) }));
    items
}

/// A text to copy, which has no place.
fn only_text(name: String) -> Element {
    Element { name, rect: Rect::new(0, 0, 0, 0), kind: 0, invokable: false, opens_menu: false, outside: false }
}

fn find(
    scanner: &mut Scanner,
    req: &Request,
    helpers: &[Sender<(u32, usize, isize)>],
    extras: &Receiver<Extra>,
) -> Result<Found> {
    let target = HWND(req.target as _);
    match req.find {
        Find::ScrollAreas => return Ok(Found { elements: scanner.scroll_areas(target)?, menu: vec![] }),
        Find::Links => return Ok(Found { elements: scanner.links(target)?, menu: vec![] }),
        Find::Inputs => return Ok(Found { elements: scanner.text_fields(target)?, menu: vec![] }),
        Find::Text => return Ok(Found { elements: ocr::read(window_rect(target)?, false)?, menu: vec![] }),
        Find::Words => return Ok(Found { elements: ocr::read(window_rect(target)?, true)?, menu: vec![] }),
        Find::Menus => return Ok(Found { elements: vec![], menu: menus::read(target) }),
        Find::Palette => return Ok(Found { elements: vec![], menu: palette(target, req.menus, &req.sequences, &req.links, &req.snippets) }),
        // Its lines come from elsewhere.
        Find::Extension | Find::Copied => return Ok(Found::default()),
        Find::Launcher => return Ok(Found { elements: vec![], menu: launcher(target, &req.sequences, &req.links, &req.snippets) }),
        Find::Notifications => {
            // One that is just going away must not hide the others.
            let shown = desktop::notifications().into_iter().filter_map(|h| scanner.scan(h).ok());
            let mut elements: Vec<_> = shown.flatten().collect();
            clear_middles(&mut elements);
            return Ok(Found { elements, menu: vec![] });
        }
        Find::History => {
            const MOST: usize = 30;
            let mut elements = scanner.history()?;
            elements.truncate(MOST);
            clear_middles(&mut elements);
            return Ok(Found { elements, menu: vec![] });
        }
        Find::Area(area) => {
            let text = Some(ocr::text(area)?).filter(|t| !t.trim().is_empty());
            return Ok(Found { elements: text.map(only_text).into_iter().collect(), menu: vec![] });
        }
        Find::Place(x, y) => return Ok(Found { elements: vec![only_text(scanner.describe((x, y))?)], menu: vec![] }),
        Find::HiddenIcons => return Ok(Found { elements: scanner.tray_icons()?, menu: vec![] }),
        Find::Code => {
            let texts = desktop::notifications().into_iter().filter_map(|h| scanner.texts(h).ok());
            let code = texts.into_iter().find_map(|t| codes::find(&t));
            return Ok(Found { elements: code.map(only_text).into_iter().collect(), menu: vec![] });
        }
        Find::OldCode => {
            let code = scanner.history_texts()?.iter().find_map(|t| codes::find(t));
            return Ok(Found { elements: code.map(only_text).into_iter().collect(), menu: vec![] });
        }
        Find::Clickable | Find::Opened => {}
    }

    let mut others = if req.taskbar { desktop::taskbars() } else { vec![] };
    others.retain(|&h| h != target);
    if req.other_windows {
        others.extend(desktop::app_windows(target));
    }
    for (i, h) in others.iter().enumerate() {
        let _ = helpers[i % helpers.len()].send((req.session, i, h.0 as isize));
    }

    let active = scanner.scan(target);
    let menu = if req.menus { menus::read(target) } else { vec![] };

    let deadline = Instant::now() + if req.patient { LONG_GRACE } else { GRACE };
    let mut parts = Vec::new();
    while parts.len() < others.len() {
        match extras.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(e) if e.session == req.session => parts.push(e),
            Ok(_) => {} // late answer to an earlier request
            Err(_) => break,
        }
    }
    parts.sort_by_key(|p| p.order);

    let mut active = active?;
    if active.is_empty() && menu.is_empty() && req.ocr_when_empty {
        // No text language installed is not worth failing the whole scan for.
        active = window_rect(target).and_then(|r| ocr::read(r, false)).unwrap_or_default();
    }
    // The active window comes first, so it gets the shortest labels.
    let mut elements = active;
    for part in parts {
        let hwnd = HWND(part.hwnd as _);
        let reachable = part.elements.into_iter().filter(|e| desktop::is_on_top(hwnd, e.rect.center()));
        elements.extend(reachable.map(|e| Element { outside: true, ..e }));
    }
    Ok(Found { elements: dedup(elements), menu })
}
