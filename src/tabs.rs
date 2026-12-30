//! Tabs of all browser windows, for the search. Read on a thread of its own, so the list of windows
//! never waits for a browser.

use crate::desktop;
use crate::model::{MenuItem, Run};
use crate::scanner::is_browser;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{IsHungAppWindow, PostThreadMessageW, WM_APP};

/// Posted to the UI thread when tabs were found.
pub const MSG_TABS: u32 = WM_APP + 12;
const TIMEOUT_MS: u32 = 1000;
const MAX_DEPTH: u32 = 16;

enum Job {
    Find { session: u32, target: isize },
    Select(usize),
}

pub struct Tabs {
    jobs: Sender<Job>,
    /// The number of the scan they belong to, and the tabs of one window.
    pub found: Receiver<(u32, Vec<MenuItem>)>,
    /// For others who find something for the same list.
    pub more: Sender<(u32, Vec<MenuItem>)>,
}

impl Tabs {
    pub fn start(ui_thread: u32) -> Self {
        let (jobs, work) = channel();
        let (done, found) = channel();
        let more = done.clone();
        std::thread::spawn(move || run(work, done, ui_thread));
        Self { jobs, found, more }
    }

    /// Looks for the tabs of all browser windows.
    pub fn find(&self, session: u32, target: HWND) {
        let _ = self.jobs.send(Job::Find { session, target: target.0 as isize });
    }

    /// Shows a tab of the last search in its window.
    pub fn select(&self, index: usize) {
        let _ = self.jobs.send(Job::Select(index));
    }
}

fn run(work: Receiver<Job>, done: Sender<(u32, Vec<MenuItem>)>, ui_thread: u32) {
    let mut reader = None;
    let mut known: Vec<IUIAutomationElement> = vec![];
    let mut next = None;
    while let Some(job) = next.take().or_else(|| work.recv().ok()) {
        // Started when first needed: many people never search for tabs.
        if reader.is_none() {
            reader = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().and_then(|_| Reader::new()).ok();
        }
        let Some(reader) = &reader else { continue };
        match job {
            Job::Find { session, target } => {
                known.clear();
                for hwnd in browser_windows(HWND(target as _)) {
                    // Choosing a tab, or a new search, doesn't wait for the windows that are left.
                    next = work.try_recv().ok();
                    if next.is_some() {
                        break;
                    }
                    // A window that is closing or hanging must not cost the others.
                    let Ok(tabs) = reader.tabs(hwnd) else { continue };
                    let app = desktop::app_name(hwnd);
                    let items = tabs.into_iter().map(|(name, element)| {
                        known.push(element);
                        let run = Run::Tab { window: hwnd.0 as isize, index: known.len() - 1 };
                        MenuItem { path: format!("{name}   (tab in {app})"), run }
                    });
                    if done.send((session, items.collect())).is_err() {
                        return;
                    }
                    let _ = unsafe { PostThreadMessageW(ui_thread, MSG_TABS, WPARAM(0), LPARAM(0)) };
                }
            }
            // It may be closed by now. Then its window is in front, which is as close as we get.
            Job::Select(index) => _ = known.get(index).map(select),
        }
    }
}

fn browser_windows(target: HWND) -> Vec<HWND> {
    let here = desktop::windows(target).into_iter().map(|w| w.hwnd);
    let elsewhere = desktop::windows_elsewhere().into_iter().map(|(w, _)| w.hwnd);
    let all = [target].into_iter().chain(here).chain(elsewhere);
    all.filter(|&h| is_browser(h) && !unsafe { IsHungAppWindow(h) }.as_bool()).collect()
}

fn select(tab: &IUIAutomationElement) -> Result<()> {
    unsafe { tab.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.Select() }
}

pub struct Reader {
    uia: IUIAutomation,
    all: IUIAutomationCondition,
    is_tab: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
}

impl Reader {
    /// COM must already be initialised on this thread.
    pub fn new() -> Result<Self> {
        unsafe {
            let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            uia.SetConnectionTimeout(TIMEOUT_MS)?;
            uia.SetTransactionTimeout(TIMEOUT_MS)?;
            let cache = uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_NamePropertyId)?;
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            let kind = VARIANT::from(UIA_TabItemControlTypeId.0);
            let is_tab = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)?;
            Ok(Self { all: uia.ControlViewCondition()?, is_tab, cache, uia: uia.into() })
        }
    }

    pub fn tabs(&self, hwnd: HWND) -> Result<Vec<(String, IUIAutomationElement)>> {
        let mut found = vec![];
        self.walk(&unsafe { self.uia.ElementFromHandle(hwnd)? }, 0, &mut found)?;
        Ok(found)
    }

    /// Walks only through the frame of the browser. Pages are never entered: they can be huge, and
    /// what they call tabs are not the browser's.
    fn walk(&self, node: &IUIAutomationElement, depth: u32, out: &mut Vec<(String, IUIAutomationElement)>) -> Result<()> {
        unsafe {
            let children = node.FindAllBuildCache(TreeScope_Children, &self.all, &self.cache)?;
            for i in 0..children.Length()? {
                let child = children.GetElement(i)?;
                let kind = child.CachedControlType()?;
                if kind == UIA_TabControlTypeId {
                    let tabs = child.FindAllBuildCache(TreeScope_Descendants, &self.is_tab, &self.cache)?;
                    for i in 0..tabs.Length()? {
                        let tab = tabs.GetElement(i)?;
                        let name = tab.CachedName()?.to_string();
                        if !name.trim().is_empty() {
                            out.push((name, tab));
                        }
                    }
                } else if CONTAINERS.contains(&kind) && depth < MAX_DEPTH {
                    self.walk(&child, depth + 1, out)?;
                }
            }
        }
        Ok(())
    }
}

/// What the tabs of a browser can be in.
const CONTAINERS: &[UIA_CONTROLTYPE_ID] = &[
    UIA_PaneControlTypeId,
    UIA_GroupControlTypeId,
    UIA_ToolBarControlTypeId,
    UIA_CustomControlTypeId,
    UIA_WindowControlTypeId,
];
