//! Finds clickable elements through UI Automation, in one bulk cached query per window.

use crate::model::{dedup, Element, Rect, BUTTON, LINK};
use crate::strategy::{History, Method};
use std::collections::HashMap;
use std::time::Instant;
use windows::core::{Interface, Result, BOOL, BSTR, HRESULT};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::UI::Accessibility::*;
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
            let history = HashMap::new();
            Ok(Self { uia, condition, cache, visible, walk_cache, history, scrollable, typable, link, link_cache })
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
        let mut found = dedup(found);
        found.truncate(MAX_ELEMENTS);
        Ok(found)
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
                let enabled = cached_bool(&child, UIA_IsEnabledPropertyId);
                let element = read(&child, window).filter(|e| {
                    enabled && (e.invokable || CLICKABLE.iter().any(|t| t.0 == e.kind))
                });
                let is_tree = child.CachedControlType()? == UIA_TreeControlTypeId;
                out.extend(element);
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

/// Converts a cached element, or None if it has no usable area inside the window.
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
