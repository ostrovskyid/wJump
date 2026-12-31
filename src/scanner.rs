//! Finds clickable elements through UI Automation, in one bulk cached query per window.

use crate::{desktop, taskbar};
use crate::model::{dedup, without_containers, Element, Rect, BUTTON, LINK};
use crate::overlay::screen_dpi;
use crate::opened::is_settled;
use crate::strategy::{History, Method};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result, BOOL, BSTR, HRESULT};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::MapWindowPoints;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_ELEMENTS: usize = 1500;
const _: () = assert!(LINK == UIA_HyperlinkControlTypeId.0 && BUTTON == UIA_ButtonControlTypeId.0);
const TIMEOUT_MS: u32 = 1500;

const CLICKABLE: &[UIA_CONTROLTYPE_ID] = &[
    UIA_ButtonControlTypeId,
    UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId,
    UIA_DataItemControlTypeId,
    UIA_EditControlTypeId,
    UIA_HeaderItemControlTypeId,
    UIA_HyperlinkControlTypeId,
    UIA_ListItemControlTypeId,
    UIA_MenuItemControlTypeId,
    UIA_RadioButtonControlTypeId,
    UIA_SliderControlTypeId,
    UIA_SplitButtonControlTypeId,
    UIA_TabItemControlTypeId,
    UIA_TreeItemControlTypeId,
];

pub struct Scanner {
    uia: IUIAutomation,
    condition: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
    visible: IUIAutomationCondition,
    /// Like `cache`, but the elements can be queried further.
    walk_cache: IUIAutomationCacheRequest,
    history: HashMap<isize, History>,
    scrollable: IUIAutomationCondition,
    scroll_bar: IUIAutomationCondition,
    typable: IUIAutomationCondition,
    link: IUIAutomationCondition,
    /// Like `cache`, with the address of a link. Reading it costs time, so other scans leave it out.
    link_cache: IUIAutomationCacheRequest,
}

/// From this many visible children on, each child is bulk-queried instead of walked into.
const MANY_CHILDREN: i32 = 9;
const MAX_WALK_DEPTH: u32 = 40;

impl Scanner {
    /// COM must already be initialised on this thread.
    pub fn new() -> Result<Self> {
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(v2) = uia.cast::<IUIAutomation2>() {
                v2.SetConnectionTimeout(TIMEOUT_MS)?;
                v2.SetTransactionTimeout(TIMEOUT_MS)?;
            }

            let mut any = vec![Some(uia.CreatePropertyCondition(
                UIA_IsInvokePatternAvailablePropertyId,
                &VARIANT::from(true),
            )?)];
            for t in CLICKABLE {
                any.push(Some(
                    uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(t.0))?,
                ));
            }
            let clickable = uia.CreateOrConditionFromNativeArray(&any)?;
            let visible =
                uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
            let enabled =
                uia.CreatePropertyCondition(UIA_IsEnabledPropertyId, &VARIANT::from(true))?;
            // File Explorer exposes every column of every file as an edit field of this class.
            let explorer_cell = uia.CreatePropertyCondition(
                UIA_ClassNamePropertyId,
                &VARIANT::from(BSTR::from("UIProperty")),
            )?;
            let is = |property, value: VARIANT| uia.CreatePropertyCondition(property, &value);
            let read_only = uia.CreateAndCondition(
                &is(UIA_IsValuePatternAvailablePropertyId, true.into())?,
                &is(UIA_ValueIsReadOnlyPropertyId, true.into())?,
            )?;
            // Editors such as Notepad and Word are documents. So are web pages, but those are read-only.
            let field = uia.CreateOrCondition(
                &is(UIA_ControlTypePropertyId, UIA_EditControlTypeId.0.into())?,
                &is(UIA_ControlTypePropertyId, UIA_DocumentControlTypeId.0.into())?,
            )?;
            let typable = uia.CreateAndConditionFromNativeArray(&[
                Some(field),
                Some(visible.clone()),
                Some(enabled.clone()),
                Some(is(UIA_IsKeyboardFocusablePropertyId, true.into())?),
                Some(uia.CreateNotCondition(&read_only)?),
                Some(uia.CreateNotCondition(&explorer_cell)?),
            ])?;
            let condition = uia.CreateAndConditionFromNativeArray(&[
                Some(visible.clone()),
                Some(enabled),
                Some(uia.CreateNotCondition(&explorer_cell)?),
                Some(clickable),
            ])?;

            let new_cache = || -> Result<IUIAutomationCacheRequest> {
                let cache = uia.CreateCacheRequest()?;
                for p in [
                    UIA_BoundingRectanglePropertyId,
                    UIA_NamePropertyId,
                    UIA_ControlTypePropertyId,
                    UIA_IsInvokePatternAvailablePropertyId,
                    UIA_IsEnabledPropertyId,
                    UIA_ExpandCollapseExpandCollapseStatePropertyId,
                ] {
                    cache.AddProperty(p)?;
                }
                Ok(cache)
            };
            let walk_cache = new_cache()?;
            walk_cache.AddProperty(UIA_IsOffscreenPropertyId)?;
            let cache = new_cache()?;
            // Only cached values are read, so skip creating a live reference per element.
            cache.SetAutomationElementMode(AutomationElementMode_None)?;
            let link = uia.CreateAndCondition(
                &visible,
                &is(UIA_ControlTypePropertyId, UIA_HyperlinkControlTypeId.0.into())?,
            )?;
            let link_cache = new_cache()?;
            link_cache.AddProperty(UIA_ValueValuePropertyId)?;
            link_cache.SetAutomationElementMode(AutomationElementMode_None)?;
            let scrollable = uia.CreateAndCondition(
                &visible,
                &uia.CreatePropertyCondition(
                    UIA_ScrollVerticallyScrollablePropertyId,
                    &VARIANT::from(true),
                )?,
            )?;
            let scroll_bar = is(UIA_ControlTypePropertyId, UIA_ScrollBarControlTypeId.0.into())?;
            let history = HashMap::new();
            Ok(Self { uia, condition, cache, visible, walk_cache, history, scrollable, scroll_bar, typable, link, link_cache })
        }
    }

    /// Scans `target` plus its open menus and owned popups.
    pub fn scan(&mut self, target: HWND) -> Result<Vec<Element>> {
        let mut found = Vec::new();
        for hwnd in popups_of(target) {
            // A popup can close mid-scan; that must not fail the whole scan.
            let _ = self.scan_window(hwnd, &mut found);
        }
        let popups = found.len();
        if let Err(e) = self.scan_window(target, &mut found) {
            // The app rebuilt part of its UI while it was being read; a second look usually works.
            if e.code() != HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32) {
                return Err(e);
            }
            found.truncate(popups);
            self.scan_window(target, &mut found)?;
        }
        let mut found = without_containers(dedup(found), is_browser(target));
        found.truncate(MAX_ELEMENTS);
        Ok(found)
    }

    /// What is at a place, and what that is in, for reports about hints. Only what kind of thing it is and how it
    /// behaves: names can be private.
    pub fn describe(&self, (x, y): (i32, i32)) -> Result<String> {
        const MOST: usize = 5;
        let mut parts = vec![];
        unsafe {
            let cache = self.walk_cache.Clone()?;
            cache.AddProperty(UIA_FrameworkIdPropertyId)?;
            cache.AddProperty(UIA_IsKeyboardFocusablePropertyId)?;
            let up = self.uia.ControlViewWalker()?;
            let mut next = self.uia.ElementFromPointBuildCache(POINT { x, y }, &cache);
            while let Ok(e) = next {
                if parts.is_empty() {
                    parts.push(e.GetCachedPropertyValue(UIA_FrameworkIdPropertyId).map(|v| text_of(&v)).unwrap_or_default());
                }
                let r = to_rect(e.CachedBoundingRectangle()?);
                let mut part = format!("{} {}x{}", e.CachedControlType()?.0, r.width(), r.height());
                let is = |property| cached_bool(&e, property);
                let named = e.CachedName().is_ok_and(|n| !n.is_empty());
                let notes = [
                    (named, "named"),
                    (is(UIA_IsInvokePatternAvailablePropertyId), "invokable"),
                    (is(UIA_IsKeyboardFocusablePropertyId), "focusable"),
                    (is(UIA_IsOffscreenPropertyId), "offscreen"),
                    (!is(UIA_IsEnabledPropertyId), "disabled"),
                ];
                notes.iter().filter(|n| n.0).for_each(|n| part += &format!(" {}", n.1));
                parts.push(part);
                if parts.len() > MOST {
                    break;
                }
                next = up.GetParentElementBuildCache(&e, &cache);
            }
        }
        Ok(parts.join(" < "))
    }

    /// The name of what is clicked at a place, if a sequence can find it again.
    pub fn name_at(&self, (x, y): (i32, i32)) -> Result<Option<String>> {
        const MOST: usize = 6;
        unsafe {
            let up = self.uia.ControlViewWalker()?;
            let mut next = self.uia.ElementFromPointBuildCache(POINT { x, y }, &self.walk_cache);
            for _ in 0..MOST {
                // At the top there is nothing further up.
                let Ok(e) = next else { break };
                let clickable = CLICKABLE.contains(&e.CachedControlType()?) || cached_bool(&e, UIA_IsInvokePatternAvailablePropertyId);
                let name = e.CachedName()?.to_string();
                if clickable && !name.trim().is_empty() {
                    return Ok(Some(name));
                }
                next = up.GetParentElementBuildCache(&e, &self.walk_cache);
            }
        }
        Ok(None)
    }

    /// Whether what is typed now goes to a password field.
    pub fn is_in_password(&self) -> bool {
        unsafe { self.uia.GetFocusedElement().and_then(|e| e.CurrentIsPassword()) }.is_ok_and(|b| b.as_bool())
    }

    /// All texts of a window, in the order of reading.
    pub fn texts(&self, hwnd: HWND) -> Result<Vec<String>> {
        self.texts_in(&unsafe { self.uia.ElementFromHandle(hwnd)? })
    }

    fn texts_in(&self, element: &IUIAutomationElement) -> Result<Vec<String>> {
        unsafe {
            let kind = VARIANT::from(UIA_TextControlTypeId.0);
            let text = self.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)?;
            let all = element.FindAllBuildCache(TreeScope_Subtree, &text, &self.cache)?;
            (0..all.Length()?).map(|i| Ok(all.GetElement(i)?.CachedName()?.to_string())).collect()
        }
    }

    /// The icons next to the clock. Opens the list of those that the taskbar hides, if there are any.
    pub fn tray_icons(&mut self) -> Result<Vec<Element>> {
        const WAIT: Duration = Duration::from_millis(800);
        const TASKBAR: Duration = Duration::from_millis(1500);
        unsafe {
            let icon = self.uia.CreateOrCondition(&self.id("SystemTrayIcon")?, &self.id("NotifyItemIcon")?)?;
            let desktop = self.uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from(BSTR::from("SystemTray.ShowDesktopButton")))?;
            let icon = self.uia.CreateAndCondition(&icon, &self.uia.CreateNotCondition(&desktop)?)?;
            let taskbar = desktop::main_taskbar()?;
            // One without the focus is left from before and closing. Clicks on what is in it would miss.
            let left = desktop::hidden_icons().is_some_and(|list| desktop::active() != list);
            let bar = self.uia.ElementFromHandle(taskbar)?;
            // A taskbar that was hidden until now has nothing in it at first.
            let start = Instant::now();
            let first = loop {
                taskbar::come_in(taskbar, start.elapsed());
                match bar.FindFirst(TreeScope_Descendants, &icon) {
                    Ok(first) => break first,
                    Err(_) if start.elapsed() < TASKBAR => std::thread::sleep(Duration::from_millis(20)),
                    Err(_) => return Ok(vec![]),
                }
            };
            let closes = |within: Duration| {
                let since = Instant::now();
                while desktop::hidden_icons().is_some() && since.elapsed() < within {
                    std::thread::sleep(Duration::from_millis(20));
                }
            };
            if left {
                closes(WAIT);
            }
            // The arrow is before all icons. Its name depends on the language of Windows.
            let arrow = first.CurrentAutomationId()? == "SystemTrayIcon";
            let press = || first.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke();
            if arrow && left && desktop::hidden_icons().is_some() {
                press()?; // it is stuck, and this closes it
                closes(WAIT);
            }
            if arrow && desktop::hidden_icons().is_none() {
                press()?;
            }
            Ok(once_settled(WAIT, || {
                let mut found = if arrow { self.scan(desktop::hidden_icons()?).ok()? } else { vec![] };
                let area = window_rect(taskbar).ok()?;
                let all = bar.FindAllBuildCache(TreeScope_Descendants, &icon, &self.cache).ok()?;
                let ones = (arrow as i32..all.Length().ok()?).filter_map(|i| read(&all.GetElement(i).ok()?, &area));
                found.extend(ones);
                Some(found)
            }))
        }
    }

    /// What can be clicked in Windows' list of the last notifications, which is just opening.
    pub fn history(&self) -> Result<Vec<Element>> {
        unsafe {
            // They are the same for every notification and would double the list.
            let rare = self.uia.CreateOrCondition(&self.id("SettingsButton")?, &self.id("SeeMoreLessButton")?)?;
            let useful = self.uia.CreateAndCondition(&self.condition, &self.uia.CreateNotCondition(&rare)?)?;
            Ok(once_settled(PANEL_WAIT, || {
                // Without the calendar below it.
                let (list, area) = self.history_list("NotificationCenterGrid")?;
                let all = list.FindAllBuildCache(TreeScope_Descendants, &useful, &self.cache).ok()?;
                Some((0..all.Length().ok()?).filter_map(|i| read(&all.GetElement(i).ok()?, &area)).collect())
            }))
        }
    }

    /// The texts of each notification in that list, the newest first.
    pub fn history_texts(&self) -> Result<Vec<Vec<String>>> {
        let start = Instant::now();
        unsafe {
            let entry = self.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0))?;
            let mut last = vec![];
            while start.elapsed() < PANEL_WAIT {
                let read = || -> Option<Vec<Vec<String>>> {
                    let all = self.history_list("MainListView")?.0.FindAll(TreeScope_Descendants, &entry).ok()?;
                    (0..all.Length().ok()?).map(|i| self.texts_in(&all.GetElement(i).ok()?).ok()).collect()
                };
                let now = read().unwrap_or_default();
                if !now.is_empty() && now == last {
                    return Ok(now);
                }
                last = now;
                std::thread::sleep(PANEL_PAUSE);
            }
            Ok(last)
        }
    }

    fn id(&self, name: &str) -> Result<IUIAutomationCondition> {
        unsafe { self.uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from(name))) }
    }

    /// A part of the list of the last notifications, and where that window is.
    fn history_list(&self, part: &str) -> Option<(IUIAutomationElement, Rect)> {
        let panel = desktop::history()?;
        let root = unsafe { self.uia.ElementFromHandle(panel) }.ok()?;
        let list = unsafe { root.FindFirst(TreeScope_Descendants, &self.id(part).ok()?) }.ok()?;
        Some((list, window_rect(panel).ok()?))
    }

    /// Areas of a window that can be scrolled up and down.
    pub fn scroll_areas(&self, hwnd: HWND) -> Result<Vec<Element>> {
        let window = window_rect(hwnd)?;
        let mut found = Vec::new();
        unsafe {
            let root = self.uia.ElementFromHandle(hwnd)?;
            let all = root.FindAllBuildCache(TreeScope_Subtree, &self.scrollable, &self.cache)?;
            for i in 0..all.Length()? {
                found.extend(read(&all.GetElement(i)?, &window));
            }
        }
        Ok(dedup(found))
    }

    /// Links that say where they go. That is their name here.
    pub fn links(&self, hwnd: HWND) -> Result<Vec<Element>> {
        let window = window_rect(hwnd)?;
        let mut found = Vec::new();
        unsafe {
            let root = self.uia.ElementFromHandle(hwnd)?;
            let all = root.FindAllBuildCache(TreeScope_Subtree, &self.link, &self.link_cache)?;
            for i in 0..all.Length()? {
                let link = all.GetElement(i)?;
                let address = link.GetCachedPropertyValue(UIA_ValueValuePropertyId).map(|v| text_of(&v)).unwrap_or_default();
                let link = read(&link, &window).filter(|_| !address.trim().is_empty());
                found.extend(link.map(|e| Element { name: address, ..e }));
            }
        }
        let mut found = dedup(found);
        found.truncate(MAX_ELEMENTS);
        Ok(found)
    }

    /// Where text can be typed, in `target` and what it has open.
    pub fn text_fields(&self, target: HWND) -> Result<Vec<Element>> {
        let mut found = Vec::new();
        for hwnd in popups_of(target) {
            let _ = self.fields_of(hwnd, &mut found);
        }
        self.fields_of(target, &mut found)?;
        Ok(dedup(found))
    }

    fn fields_of(&self, hwnd: HWND, out: &mut Vec<Element>) -> Result<()> {
        let window = window_rect(hwnd)?;
        let browser = is_browser(hwnd);
        unsafe {
            let root = self.uia.ElementFromHandle(hwnd)?;
            let all = root.FindAllBuildCache(TreeScope_Subtree, &self.typable, &self.cache)?;
            for i in 0..all.Length()? {
                let field = read(&all.GetElement(i)?, &window);
                // Some browsers don't say that a page is read-only.
                out.extend(field.filter(|e| !browser || e.kind == UIA_EditControlTypeId.0));
            }
        }
        Ok(())
    }

    fn scan_window(&mut self, hwnd: HWND, out: &mut Vec<Element>) -> Result<()> {
        let window = window_rect(hwnd)?;
        let root = unsafe { self.uia.ElementFromHandle(hwnd)? };
        if !is_browser(hwnd) {
            if let Some(found) = folder_tree(hwnd).and_then(|tree| self.scan_explorer(&root, tree, &window)) {
                out.extend(found);
                return Ok(());
            }
            return self.query_all(&root, &window, out);
        }
        let history = self.history.get(&(hwnd.0 as isize)).copied().unwrap_or_default();
        let method = history.choose();
        let start = Instant::now();
        match method {
            Method::Full => self.query_all(&root, &window, out)?,
            Method::SkipHidden => self.walk_visible(&root, &window, 0, out)?,
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        self.history.entry(hwnd.0 as isize).or_default().record(method, ms);
        Ok(())
    }

    /// File Explorer, or a dialog to open or save a file, with its folder tree. UI Automation reads all folders that are unfolded, also those
    /// out of view, about 2 ms each. So the tree is asked for the visible ones, and the rest is read
    /// around it. The order is that of a full scan, on which the letters of items with the same name depend.
    /// None if anything is not as expected.
    fn scan_explorer(&self, root: &IUIAutomationElement, tree: HWND, window: &Rect) -> Option<Vec<Element>> {
        let folders = visible_folders(tree, window)?;
        let mut found = vec![];
        unsafe {
            let up = self.uia.ControlViewWalker().ok()?;
            // From the tree up to the window.
            let mut path = vec![self.uia.ElementFromHandle(tree).ok()?];
            while !self.uia.CompareElements(path.last()?, root).ok()?.as_bool() {
                if path.len() as u32 > MAX_WALK_DEPTH {
                    return None;
                }
                path.push(up.GetParentElement(path.last()?).ok()?);
            }
            path.pop();
            // Its scroll bar comes first.
            let mut in_tree = vec![];
            if let Ok(bar) = path.first()?.FindFirst(TreeScope_Children, &self.scroll_bar) {
                self.query_all(&bar, window, &mut in_tree).ok()?;
            }
            in_tree.extend(folders);
            let folders = in_tree;
            self.scan_around(root, &path, folders, window, &mut found).ok()?;
        }
        Some(found)
    }

    /// Reads everything below `node`, but `folders` instead of the end of the path that starts there.
    /// The next element of the path is the last one in the list.
    fn scan_around(
        &self,
        node: &IUIAutomationElement,
        path: &[IUIAutomationElement],
        folders: Vec<Element>,
        window: &Rect,
        out: &mut Vec<Element>,
    ) -> Result<()> {
        let Some((next, rest)) = path.split_last() else {
            out.extend(folders);
            return Ok(());
        };
        let mut folders = Some(folders);
        unsafe {
            // Also those that say they are out of view: the title bar does, but its buttons are not.
            let all = self.uia.ControlViewCondition()?;
            let children = node.FindAllBuildCache(TreeScope_Children, &all, &self.walk_cache)?;
            for i in 0..children.Length()? {
                let child = children.GetElement(i)?;
                if folders.is_some() && self.uia.CompareElements(&child, next)?.as_bool() {
                    self.scan_around(&child, rest, folders.take().unwrap_or_default(), window, out)?;
                } else {
                    let hidden = cached_bool(&child, UIA_IsOffscreenPropertyId);
                    out.extend(read_clickable(&child, window).filter(|_| !hidden));
                    self.query_all(&child, window, out)?;
                }
            }
        }
        // The path must have been found, or the folders would be missing.
        folders.map_or(Ok(()), |_| Err(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32).into()))
    }

    /// Everything clickable below `root`, in one cross-process call.
    fn query_all(&self, root: &IUIAutomationElement, window: &Rect, out: &mut Vec<Element>) -> Result<()> {
        unsafe {
            let all = root.FindAllBuildCache(TreeScope_Descendants, &self.condition, &self.cache)?;
            for i in 0..all.Length()? {
                out.extend(read(&all.GetElement(i)?, window));
            }
        }
        Ok(())
    }

    /// Same result for browser pages, without entering branches that are scrolled out of view.
    /// Not for tree lists: there a visible item can sit below a parent that is out of view.
    fn walk_visible(
        &self,
        node: &IUIAutomationElement,
        window: &Rect,
        depth: u32,
        out: &mut Vec<Element>,
    ) -> Result<()> {
        unsafe {
            let children = node.FindAllBuildCache(TreeScope_Children, &self.visible, &self.walk_cache)?;
            let count = children.Length()?;
            for i in 0..count {
                let child = children.GetElement(i)?;
                let is_tree = child.CachedControlType()? == UIA_TreeControlTypeId;
                out.extend(read_clickable(&child, window));
                if count >= MANY_CHILDREN || depth >= MAX_WALK_DEPTH || is_tree {
                    self.query_all(&child, window, out)?;
                } else {
                    self.walk_visible(&child, window, depth + 1, out)?;
                }
            }
        }
        Ok(())
    }
}

/// Like `read`, for elements that were not found by `condition`.
fn read_clickable(e: &IUIAutomationElement, window: &Rect) -> Option<Element> {
    let enabled = cached_bool(e, UIA_IsEnabledPropertyId);
    read(e, window).filter(|e| enabled && (e.invokable || CLICKABLE.iter().any(|t| t.0 == e.kind)))
}

/// The folder tree at the side of File Explorer and of its dialogs, if it is showing.
fn folder_tree(window: HWND) -> Option<HWND> {
    if !matches!(class_name(window).as_str(), "CabinetWClass" | "#32770") {
        return None;
    }
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        let found = &mut *(param.0 as *mut Vec<HWND>);
        // Other programs have trees in dialogs too, but not in this.
        let of_explorer = || GetParent(hwnd).is_ok_and(|p| class_name(p) == "NamespaceTreeControl");
        if class_name(hwnd) == "SysTreeView32" && IsWindowVisible(hwnd).as_bool() && of_explorer() {
            found.push(hwnd);
        }
        true.into()
    }
    let mut found: Vec<HWND> = vec![];
    let _ = unsafe { EnumChildWindows(Some(window), Some(visit), LPARAM(&mut found as *mut _ as isize)) };
    // Tabs that are not active have a tree of their own, which is hidden.
    if let [tree] = found[..] { Some(tree) } else { None }
}

/// A window without its scroll bars, on the screen.
fn client_rect(hwnd: HWND) -> Option<Rect> {
    let mut corners = [POINT::default(); 2];
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        corners[1] = POINT { x: r.right, y: r.bottom };
        // Both at once, because it is mirrored in languages that are written from right to left.
        MapWindowPoints(Some(hwnd), None, &mut corners);
    }
    let [a, b] = corners;
    Some(Rect::new(a.x.min(b.x), a.y, a.x.max(b.x), b.y))
}

/// The folders of a tree that are in view, asked from the tree itself.
fn visible_folders(tree: HWND, window: &Rect) -> Option<Vec<Element>> {
    // In a program that Windows scales up, the tree would tell places in other units than ours.
    if unsafe { GetDpiForWindow(tree) != screen_dpi(GetAncestor(tree, GA_ROOT)) } {
        return None;
    }
    let ask = |message, w: usize, l: isize| {
        let mut answer = 0;
        let flags = SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT;
        let sent = unsafe { SendMessageTimeoutW(tree, message, WPARAM(w), LPARAM(l), flags, TIMEOUT_MS, Some(&mut answer)) };
        (sent.0 != 0).then_some(answer)
    };
    let area = client_rect(tree)?.intersect(window)?;
    let mut accessible: Option<IAccessible> = None;
    unsafe { AccessibleObjectFromWindow(tree, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut accessible as *mut _ as _).ok()? };
    let accessible = accessible?;
    let mut found = vec![];
    let mut item = ask(TVM_GETNEXTITEM, TVGN_FIRSTVISIBLE as usize, 0)?;
    // The next "visible" one is only unfolded, and can be below the end.
    while item != 0 && found.len() < MAX_ELEMENTS {
        let id = VARIANT::from(ask(TVM_MAPHTREEITEMTOACCID, item, 0)? as i32);
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        unsafe { accessible.accLocation(&mut x, &mut y, &mut w, &mut h, &id).ok()? };
        if y >= area.bottom {
            break;
        }
        if let Some(rect) = Rect::new(x, y, x + w, y + h).intersect(&area).filter(|r| r.width() >= 4 && r.height() >= 4) {
            let name = unsafe { accessible.get_accName(&id) }.map(|n| n.to_string()).unwrap_or_default();
            found.push(Element { rect, name, kind: UIA_TreeItemControlTypeId.0, invokable: false, opens_menu: false, outside: false });
        }
        item = ask(TVM_GETNEXTITEM, TVGN_NEXTVISIBLE as usize, item as isize)?;
    }
    (!found.is_empty()).then_some(found)
}

/// Converts a cached element, or None if it has no usable area inside the window.
/// How long a panel of Windows may take to open, and the pause before each look.
const PANEL_WAIT: Duration = Duration::from_millis(1500);
const PANEL_PAUSE: Duration = Duration::from_millis(15);

/// Looks at a panel that is opening until it stands still.
fn once_settled(wait: Duration, mut look: impl FnMut() -> Option<Vec<Element>>) -> Vec<Element> {
    let start = Instant::now();
    let mut last = vec![];
    while start.elapsed() < wait {
        let now = look().unwrap_or_default();
        if !now.is_empty() && is_settled(&last, &now) {
            return now;
        }
        last = now;
        std::thread::sleep(PANEL_PAUSE);
    }
    last
}

fn read(e: &IUIAutomationElement, window: &Rect) -> Option<Element> {
    unsafe {
        let rect = to_rect(e.CachedBoundingRectangle().ok()?).intersect(window)?;
        let kind = e.CachedControlType().unwrap_or_default();
        (rect.width() >= 4 && rect.height() >= 4).then(|| Element {
            rect,
            name: e.CachedName().map(|n| n.to_string()).unwrap_or_default(),
            kind: kind.0,
            invokable: cached_bool(e, UIA_IsInvokePatternAvailablePropertyId),
            opens_menu: !UNFOLDS.contains(&kind) && is_collapsed(e),
            outside: false,
        })
    }
}

/// Things that are "collapsed" too, but unfold in place instead of opening a menu.
const UNFOLDS: &[UIA_CONTROLTYPE_ID] =
    &[UIA_TreeItemControlTypeId, UIA_ListItemControlTypeId, UIA_DataItemControlTypeId, UIA_EditControlTypeId];

fn is_collapsed(e: &IUIAutomationElement) -> bool {
    let state = unsafe { e.GetCachedPropertyValue(UIA_ExpandCollapseExpandCollapseStatePropertyId) };
    state.and_then(|v| i32::try_from(&v)).is_ok_and(|s| s == ExpandCollapseState_Collapsed.0)
}

/// Empty if it is not a text.
fn text_of(v: &VARIANT) -> String {
    unsafe {
        let v = &v.Anonymous.Anonymous;
        if v.vt == VT_BSTR { v.Anonymous.bstrVal.to_string() } else { String::new() }
    }
}

fn cached_bool(e: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    unsafe { e.GetCachedPropertyValue(property) }.and_then(|v| bool::try_from(&v)).unwrap_or(false)
}

/// Chromium (also Electron apps) and Firefox windows.
pub fn is_browser(hwnd: HWND) -> bool {
    matches!(class_name(hwnd).as_str(), "Chrome_WidgetWin_1" | "MozillaWindowClass")
}

pub fn class_name(hwnd: HWND) -> String {
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    String::from_utf16_lossy(&class[..n])
}

fn to_rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

pub fn window_rect(hwnd: HWND) -> Result<Rect> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r)? };
    Ok(to_rect(r))
}

/// Visible classic menus, and visible windows owned by `target` (dropdowns, dialogs).
fn popups_of(target: HWND) -> Vec<HWND> {
    struct Search {
        target: HWND,
        found: Vec<HWND>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        let s = &mut *(param.0 as *mut Search);
        if hwnd != s.target && IsWindowVisible(hwnd).as_bool() {
            let is_menu = class_name(hwnd) == "#32768";
            let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|o| o == s.target);
            if is_menu || owned {
                s.found.push(hwnd);
            }
        }
        true.into()
    }
    let mut s = Search { target, found: Vec::new() };
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut s as *mut _ as isize)) };
    s.found
}
