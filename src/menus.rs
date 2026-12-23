//! Reads classic Windows menus without opening them. Modern apps draw their own menus and
//! create the entries only when opened, so there is nothing to read for those.

use crate::model::{MenuItem, Run};
use windows::core::PWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_DEPTH: usize = 4;
const MAX_ITEMS: usize = 1000;

pub fn read(hwnd: HWND) -> Vec<MenuItem> {
    let mut found = Vec::new();
    unsafe {
        let menu = GetMenu(hwnd);
        if !menu.is_invalid() {
            walk(menu, "", 0, &mut found);
        }
    }
    found
}

pub fn run(hwnd: HWND, command: u32) -> windows::core::Result<()> {
    unsafe { PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(command as usize), LPARAM(0)) }
}

unsafe fn walk(menu: HMENU, parent: &str, depth: usize, found: &mut Vec<MenuItem>) {
    for i in 0..GetMenuItemCount(Some(menu)).max(0) as u32 {
        if found.len() >= MAX_ITEMS {
            return;
        }
        let mut text = [0u16; 160];
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STRING | MIIM_ID | MIIM_SUBMENU | MIIM_STATE,
            dwTypeData: PWSTR(text.as_mut_ptr()),
            cch: text.len() as u32,
            ..Default::default()
        };
        if GetMenuItemInfoW(menu, i, true, &mut info).is_err() || info.fState.contains(MFS_DISABLED) {
            continue;
        }
        let name = clean(&String::from_utf16_lossy(&text[..(info.cch as usize).min(text.len())]));
        if name.is_empty() {
            continue;
        }
        let path = if parent.is_empty() { name } else { format!("{parent} > {name}") };
        if !info.hSubMenu.is_invalid() {
            if depth < MAX_DEPTH {
                walk(info.hSubMenu, &path, depth + 1, found);
            }
        } else if info.wID != 0 {
            found.push(MenuItem { path, run: Run::Menu(info.wID) });
        }
    }
}

/// "&Save as...\tCtrl+S" -> "Save as..."
fn clean(text: &str) -> String {
    let text = text.split('\t').next().unwrap_or_default();
    text.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&").trim().to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn menu_text_loses_shortcut_and_underline_marks() {
        assert_eq!(super::clean("&Save as...\tCtrl+S"), "Save as...");
        assert_eq!(super::clean("Cut && paste"), "Cut & paste");
    }
}
