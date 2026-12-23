//! Background threads that look for targets, so a hanging app can't block the keyboard.

use crate::model::{dedup, Element, MenuItem};
use crate::scanner::{window_rect, Scanner};
use crate::{desktop, menus, ocr};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

/// Posted to the UI thread when a result is ready.
pub const MSG_SCANNED: u32 = WM_APP + 10;

/// How long the active window's hints may wait for the taskbar and other windows.
const GRACE: Duration = Duration::from_millis(60);
const HELPERS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Find {
    Clickable,
    ScrollAreas,
    Text,
}

#[derive(Clone, Copy)]
pub struct Request {
    pub session: u32,
    pub target: isize,
    pub find: Find,
    pub taskbar: bool,
    pub other_windows: bool,
    pub menus: bool,
    pub ocr_when_empty: bool,
}

pub struct Found {
    pub elements: Vec<Element>,
    pub menu: Vec<MenuItem>,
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
    while let Ok(mut req) = work.recv() {
        // Only the newest request matters.
        while let Ok(newer) = work.try_recv() {
            req = newer;
        }
        let found = match &mut scanner {
            Ok(s) => find(s, req, &helpers, &extras),
            Err(e) => Err(e.clone()),
        };
        if done.send(Reply { session: req.session, find: req.find, found }).is_err() {
            return;
        }
        let _ = unsafe { PostThreadMessageW(ui_thread, MSG_SCANNED, WPARAM(0), LPARAM(0)) };
    }
}

/// Scans extra windows. Each helper has its own scanner, because they belong to one thread.
fn helper(done: Sender<Extra>) -> Sender<(u32, usize, isize)> {
    let (jobs, work) = channel::<(u32, usize, isize)>();
    std::thread::spawn(move || {
        let Ok(mut scanner) = new_scanner() else { return };
        while let Ok((session, order, hwnd)) = work.recv() {
            let elements = scanner.scan(HWND(hwnd as _)).unwrap_or_default();
            if done.send(Extra { session, order, hwnd, elements }).is_err() {
                return;
            }
        }
    });
    jobs
}

fn find(
    scanner: &mut Scanner,
    req: Request,
    helpers: &[Sender<(u32, usize, isize)>],
    extras: &Receiver<Extra>,
) -> Result<Found> {
    let target = HWND(req.target as _);
    match req.find {
        Find::ScrollAreas => return Ok(Found { elements: scanner.scroll_areas(target)?, menu: vec![] }),
        Find::Text => return Ok(Found { elements: ocr::read(window_rect(target)?)?, menu: vec![] }),
        Find::Clickable => {}
    }

    let windows = if req.other_windows { desktop::app_windows() } else { vec![] };
    let mut others = if req.taskbar { desktop::taskbars() } else { vec![] };
    others.retain(|&h| h != target);
    let bars = others.len();
    others.extend(desktop::others(&windows, target));
    for (i, h) in others.iter().enumerate() {
        let _ = helpers[i % helpers.len()].send((req.session, i, h.0 as isize));
    }

    let active = scanner.scan(target);
    let menu = if req.menus { menus::read(target) } else { vec![] };

    let deadline = Instant::now() + GRACE;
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
        active = window_rect(target).and_then(ocr::read).unwrap_or_default();
    }
    // The active window comes first, so it gets the shortest labels.
    let mut elements = active;
    for part in parts {
        let hwnd = HWND(part.hwnd as _);
        let is_app = part.order >= bars;
        elements.extend(
            part.elements
                .into_iter()
                .filter(|e| !is_app || !desktop::is_covered(&windows, hwnd, e.rect.center())),
        );
    }
    Ok(Found { elements: dedup(elements), menu })
}
