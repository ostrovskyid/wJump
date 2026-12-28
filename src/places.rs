//! Goes back to the window or text field the user was in before. On a thread of its own, because asking
//! which field has the focus waits for the app.

use crate::clipboard::Problem;
use crate::desktop;
use crate::history::{History, Place};
use crate::scanner::is_browser;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;

const TIMEOUT_MS: u32 = 1000;

enum Job {
    Arrived(isize),
    Note(isize),
    Back(isize),
    Keep(isize),
    Return,
}

pub struct Places(Sender<Job>);

impl Places {
    pub fn start() -> Self {
        let (jobs, work) = channel();
        std::thread::spawn(move || run(work));
        Self(jobs)
    }

    /// Another window became active.
    pub fn arrived(&self, window: HWND) {
        let _ = self.0.send(Job::Arrived(window.0 as isize));
    }

    /// Remembers the text field that has the focus. To be called before the user goes elsewhere in the
    /// same window.
    pub fn note(&self, window: HWND) {
        let _ = self.0.send(Job::Note(window.0 as isize));
    }

    /// Remembers this window and its text field for `return_to_kept`.
    pub fn keep(&self, window: HWND) {
        let _ = self.0.send(Job::Keep(window.0 as isize));
    }

    pub fn return_to_kept(&self) {
        let _ = self.0.send(Job::Return);
    }

    pub fn back(&self, window: HWND) {
        let _ = self.0.send(Job::Back(window.0 as isize));
    }
}

fn run(work: Receiver<Job>) {
    let mut history = History::default();
    let mut fields = None;
    let mut kept = None;
    while let Ok(job) = work.recv() {
        if let Job::Arrived(window) = job {
            history.arrive(Place { window, field: None });
            continue;
        }
        if let Job::Return = job {
            if let Some(place) = kept.take() {
                go_to_kept(place, fields.as_ref());
            }
            continue;
        }
        if let Job::Keep(_) = job {
            kept = None; // never go back to one from an earlier time
        }
        if fields.is_none() {
            fields = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().and_then(|_| Fields::new()).ok();
        }
        let (Job::Note(window) | Job::Back(window) | Job::Keep(window) | Job::Arrived(window)) = job else { continue };
        let field = fields.as_mut().and_then(|f| f.focused(window));
        // An app that hangs can take seconds to answer. By then the user may be elsewhere.
        if !desktop::is_active(HWND(window as _)) {
            continue;
        }
        let now = Place { window, field };
        if matches!(job, Job::Keep(_)) {
            kept = Some(now);
        }
        history.arrive(now);
        if let Some(f) = &mut fields {
            f.known.retain(|k| history.has_field(k.number));
        }
        if matches!(job, Job::Back(_)) {
            match history.before(now).into_iter().find(|&p| go(p, now, fields.as_ref())) {
                Some(place) => history.arrive(place),
                None => Problem::NowhereToGo.tell(),
            }
        }
    }
}

/// The window, and the text field in it unless the app puts the cursor there itself.
fn go_to_kept(to: Place, fields: Option<&Fields>) {
    let window = HWND(to.window as _);
    if !desktop::is_active(window) && desktop::exists(window) {
        let _ = desktop::focus(window);
    }
    go(to, to, fields);
}

fn go(to: Place, now: Place, fields: Option<&Fields>) -> bool {
    let window = HWND(to.window as _);
    if to.window != now.window {
        return desktop::can_go_to(window) && desktop::focus(window).is_ok();
    }
    // It fails if the field is gone.
    let field = fields.and_then(|f| f.known.iter().find(|k| Some(k.number) == to.field));
    field.is_some_and(|k| unsafe { k.element.SetFocus() }.is_ok())
}

struct Known {
    number: u32,
    window: isize,
    element: IUIAutomationElement,
}

/// The text fields that had the focus.
struct Fields {
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    known: Vec<Known>,
    last: u32,
}

impl Fields {
    fn new() -> Result<Self> {
        unsafe {
            let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            uia.SetConnectionTimeout(TIMEOUT_MS)?;
            uia.SetTransactionTimeout(TIMEOUT_MS)?;
            let cache = uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            Ok(Self { cache, uia: uia.into(), known: vec![], last: 0 })
        }
    }

    /// The number of the text field with the focus, if it is one.
    fn focused(&mut self, window: isize) -> Option<u32> {
        let hwnd = HWND(window as _);
        if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
            return None;
        }
        let element = unsafe { self.uia.GetFocusedElementBuildCache(&self.cache) }.ok()?;
        let kind = unsafe { element.CachedControlType() }.ok()?;
        // In a browser that is the page.
        let is_text = kind == UIA_EditControlTypeId || (kind == UIA_DocumentControlTypeId && !is_browser(hwnd));
        if !is_text {
            return None;
        }
        let same = |k: &&Known| {
            k.window == window && unsafe { self.uia.CompareElements(&k.element, &element) }.is_ok_and(|same| same.as_bool())
        };
        if let Some(known) = self.known.iter().find(same) {
            return Some(known.number);
        }
        self.last += 1;
        self.known.push(Known { number: self.last, window, element });
        Some(self.last)
    }
}
