//! Fixes selected text that was typed in the wrong keyboard layout. The Windows part; what the text
//! becomes is decided in `layouts.rs`.

use crate::layouts::{self, Layout};
use crate::{action, clipboard, desktop, keyboard, overlay};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Globalization::LocaleNameToLCID;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_MULTI_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP, WM_INPUTLANGCHANGEREQUEST};

/// Posted to the overlay's window when it did not work. wparam is an index into `PROBLEMS`.
pub const MSG_NOT_FIXED: u32 = WM_APP + 33;
pub const PROBLEMS: [&str; 3] =
    ["Select the text first", "Select text on one line", "No other keyboard layout can type this"];
const NOT_SELECTED: usize = 0;
const MANY_LINES: usize = 1;
const NO_READING: usize = 2;

/// Pressed again within this time, the next layout is tried.
const AGAIN: Duration = Duration::from_secs(5);
/// Time for an app to deal with keys that select text.
const SETTLE: Duration = Duration::from_millis(60);

/// The last fix: every reading of the text with its layout, the original one last.
struct Last {
    window: isize,
    readings: Vec<(String, isize)>,
    shown: usize,
    time: Instant,
}

/// In memory only: it has what the user typed.
static LAST: Mutex<Option<Last>> = Mutex::new(None);

pub fn fix_selection() {
    clipboard::in_background(|| {
        if let Ok(Some(problem)) = fix() {
            let _ = unsafe {
                FindWindowW(overlay::CLASS, None)
                    .and_then(|w| PostMessageW(Some(w), MSG_NOT_FIXED, WPARAM(problem), LPARAM(0)))
            };
        }
    });
}

fn fix() -> Result<Option<usize>> {
    let window = desktop::active().0 as isize;
    let last = LAST.lock().unwrap().take().filter(|l| l.window == window && l.time.elapsed() < AGAIN);
    let selected = clipboard::copied_selection()?.filter(|t| !t.trim().is_empty());
    // Some editors copy the whole line when nothing is selected.
    let one_line = selected.as_ref().is_some_and(|t| !t.contains(['\r', '\n']));
    let next = match last {
        Some(mut last) if !one_line => {
            // The fixed text is right before the cursor, unless the user did something else since.
            let shown = &last.readings[last.shown].0;
            action::select_back(shown.chars().count())?;
            std::thread::sleep(SETTLE);
            let there = clipboard::copied_selection()?;
            if there.as_ref() != Some(shown) {
                if there.is_some() {
                    action::press(VK_RIGHT.0, false)?; // let go of the selection
                    action::press(VK_RIGHT.0, true)?;
                }
                return Ok(Some(NOT_SELECTED));
            }
            last.shown = (last.shown + 1) % last.readings.len();
            last
        }
        _ => {
            let Some(text) = selected else { return Ok(Some(NOT_SELECTED)) };
            if !one_line {
                return Ok(Some(MANY_LINES));
            }
            let (ids, layouts): (Vec<isize>, Vec<Layout>) = installed().into_iter().unzip();
            let mut readings: Vec<_> =
                layouts::readings(&text, &layouts).into_iter().map(|(t, i)| (t, ids[i])).collect();
            let original = layouts::typed_in(&text, &layouts).filter(|_| !readings.is_empty());
            let Some(original) = original else { return Ok(Some(NO_READING)) };
            readings.push((text, ids[original]));
            Last { window, readings, shown: 0, time: Instant::now() }
        }
    };
    let (text, layout) = &next.readings[next.shown];
    // Typed over the selection. Pasting would need the clipboard until the app gets around to it.
    action::type_text(text)?;
    // Go on typing in the right layout.
    unsafe { PostMessageW(Some(desktop::active()), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(*layout))? };
    *LAST.lock().unwrap() = Some(Last { time: Instant::now(), ..next });
    Ok(None)
}

/// The keyboard layouts for searches. They are read again only when there are others.
#[derive(Default)]
pub struct Installed {
    ids: Vec<HKL>,
    layouts: Rc<[Layout]>,
}

impl Installed {
    pub fn get(&mut self) -> Rc<[Layout]> {
        let ids = ids();
        if ids != self.ids {
            self.layouts = installed().into_iter().map(|(_, layout)| layout).collect();
            self.ids = ids;
        }
        self.layouts.clone()
    }
}

fn ids() -> Vec<HKL> {
    let mut all = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) }.max(0) as usize;
    all[..n].to_vec()
}

/// The keyboard layouts of this computer and what their keys type.
fn installed() -> Vec<(isize, Layout)> {
    /// Scan codes of the keys that type something.
    const KEYS: [std::ops::RangeInclusive<u32>; 5] = [0x02..=0x0D, 0x10..=0x1B, 0x1E..=0x29, 0x2B..=0x35, 0x56..=0x56];
    let typed = |layout: HKL| {
        let key = |scan| {
            let vk = VIRTUAL_KEY(unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, Some(layout)) } as u16);
            [false, true].map(|shift| {
                keyboard::typed_text(vk, shift, false, false, layout).filter(|c| !c.is_control())
            })
        };
        KEYS.into_iter().flatten().map(key).collect()
    };
    let order = languages();
    let mut all: Vec<_> = ids().iter().map(|&layout| (layout.0 as isize, typed(layout))).collect();
    all.sort_by_key(|(id, _)| order.iter().position(|l| *l == id_of_language(id)).unwrap_or(usize::MAX));
    all
}

/// Without the country, which differs between a layout and its language now and then.
fn id_of_language(layout: &isize) -> u32 {
    *layout as u32 & 0x3FF
}

/// Languages in the order the user has them in the Windows settings. The list of layouts has none.
fn languages() -> Vec<u32> {
    let mut names = [0u16; 512]; // one after the other, each ending with a zero
    let mut size = size_of_val(&names) as u32;
    let to = Some(names.as_mut_ptr().cast());
    let key = w!(r"Control Panel\International\User Profile");
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, w!("Languages"), RRF_RT_REG_MULTI_SZ, None, to, Some(&mut size))
    };
    if read.is_err() {
        return vec![];
    }
    let names = names.split(|&c| c == 0).take_while(|n| !n.is_empty());
    names.map(|n| unsafe { LocaleNameToLCID(&HSTRING::from_wide(n), 0) } & 0x3FF).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the layouts installed here, so it depends on the computer how much this covers.
    #[test]
    fn installed_layouts_can_be_read() {
        let start = Instant::now();
        let (ids, all): (Vec<isize>, Vec<Layout>) = installed().into_iter().unzip();
        println!("read in {:?}", start.elapsed());
        assert!(!all.is_empty());
        println!("layouts: {ids:x?}, readings: {:?}", layouts::readings("ghbdsn", &all));
        for (id, layout) in ids.iter().zip(&all) {
            let letter = match id & 0xFFFF {
                0x409 => 'q',
                0x422 | 0x419 => 'й',
                _ => continue,
            };
            assert!(layout.iter().any(|k| k[0] == Some(letter)), "{id:x}");
        }
    }
}
