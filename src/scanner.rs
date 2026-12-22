//! Finds clickable elements through UI Automation, in one bulk cached query per window.

use crate::model::{dedup, Element, Rect};
use windows::core::{Interface, Result, BOOL, BSTR, HRESULT};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_ELEMENTS: usize = 1500;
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
}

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
            let condition = uia.CreateAndConditionFromNativeArray(&[
                Some(visible),
                Some(enabled),
                Some(uia.CreateNotCondition(&explorer_cell)?),
                Some(clickable),
            ])?;

            let cache = uia.CreateCacheRequest()?;
            for p in [
                UIA_BoundingRectanglePropertyId,
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_IsInvokePatternAvailablePropertyId,
            ] {
                cache.AddProperty(p)?;
            }
            // Only cached values are read, so skip creating a live reference per element.
            cache.SetAutomationElementMode(AutomationElementMode_None)?;
            Ok(Self { uia, condition, cache })
        }
    }

    /// Scans `target` plus its open menus and owned popups.
    pub fn scan(&self, target: HWND) -> Result<Vec<Element>> {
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

    fn scan_window(&self, hwnd: HWND, out: &mut Vec<Element>) -> Result<()> {
        unsafe {
            let window = window_rect(hwnd)?;
            let root = self.uia.ElementFromHandle(hwnd)?;
            let all = root.FindAllBuildCache(TreeScope_Descendants, &self.condition, &self.cache)?;
            for i in 0..all.Length()? {
                let e = all.GetElement(i)?;
                let Ok(r) = e.CachedBoundingRectangle() else { continue };
                let Some(rect) = to_rect(r).intersect(&window) else { continue };
                if rect.width() < 4 || rect.height() < 4 {
                    continue;
                }
                out.push(Element {
                    rect,
                    name: e.CachedName().map(|n| n.to_string()).unwrap_or_default(),
                    kind: e.CachedControlType().map(|t| t.0).unwrap_or_default(),
                    invokable: e
                        .GetCachedPropertyValue(UIA_IsInvokePatternAvailablePropertyId)
                        .and_then(|v| bool::try_from(&v))
                        .unwrap_or(false),
                });
            }
        }
        Ok(())
    }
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
            let mut class = [0u16; 16];
            let n = GetClassNameW(hwnd, &mut class) as usize;
            let is_menu = String::from_utf16_lossy(&class[..n]) == "#32768";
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
