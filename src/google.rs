//! Looks up the selected text. It is copied for that, and the clipboard is put back afterwards.

use crate::{action, overlay};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::core::{w, Error, Result, HSTRING};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_SHOWNORMAL};

const COPY_MS: u64 = 1000;
/// Putting the clipboard back is worth waiting for.
const RESTORE_MS: u64 = 10_000;
const STEP_MS: u64 = 20;
/// Longer than any sensible search, and short enough for every browser.
const LONGEST: usize = 500;

/// A second lookup meanwhile would take the selected text for what the user had on the clipboard.
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn search_selection() {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let text = copied_selection();
        BUSY.store(false, Relaxed);
        if let Some(address) = text.ok().flatten().as_deref().and_then(address) {
            unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL) };
        }
    });
}

/// None if nothing is selected. Leaves the clipboard as it was.
fn copied_selection() -> Result<Option<String>> {
    // Without a copy to put back, the clipboard isn't touched.
    let before = Clipboard::open(COPY_MS)?.save();
    let number = unsafe { GetClipboardSequenceNumber() };
    action::copy_selection()?;
    if !wait_until(COPY_MS, || unsafe { GetClipboardSequenceNumber() } != number) {
        return Ok(None);
    }
    // Some apps put one format after the other on it.
    std::thread::sleep(Duration::from_millis(STEP_MS * 2));
    let clipboard = Clipboard::open(RESTORE_MS)?;
    let text = clipboard.text();
    clipboard.restore(before)?;
    Ok(text)
}

fn wait_until(ms: u64, done: impl Fn() -> bool) -> bool {
    (0..ms / STEP_MS).any(|_| {
        std::thread::sleep(Duration::from_millis(STEP_MS));
        done()
    })
}

/// None if there is nothing to look up.
fn address(text: &str) -> Option<String> {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let query: String = words.chars().take(LONGEST).collect();
    let mut out = String::from("https://www.google.com/search?q=");
    for b in query.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    (!query.is_empty()).then_some(out)
}

/// Format and contents.
type Saved = Vec<(u32, Vec<u8>)>;

/// The clipboard, open until dropped.
struct Clipboard;

impl Clipboard {
    /// Tries for a while.
    fn open(ms: u64) -> Result<Self> {
        // Windows wants a window as the owner of what is put there.
        let owner = unsafe { FindWindowW(overlay::CLASS, None) }.unwrap_or_default();
        let open = || unsafe { OpenClipboard((!owner.is_invalid()).then_some(owner)) };
        // Other programs have it open for a moment after every change.
        if open().is_ok() || wait_until(ms, || open().is_ok()) {
            Ok(Self)
        } else {
            Err(Error::from_thread())
        }
    }

    fn save(&self) -> Saved {
        let mut formats = vec![];
        let mut format = 0;
        while let next @ 1.. = unsafe { EnumClipboardFormats(format) } {
            format = next;
            formats.extend(is_plain_memory(format).then(|| Some((format, self.bytes(format)?))).flatten());
        }
        formats
    }

    fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let from = GlobalLock(memory).cast::<u8>();
            if from.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(from, GlobalSize(memory)).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }

    fn text(&self) -> Option<String> {
        let bytes = self.bytes(CF_UNICODETEXT.0 as u32)?;
        let text = bytes.as_chunks().0.iter().map(|&b| u16::from_ne_bytes(b)).take_while(|&c| c != 0);
        Some(String::from_utf16_lossy(&text.collect::<Vec<_>>()))
    }

    fn restore(&self, saved: Saved) -> Result<()> {
        unsafe {
            EmptyClipboard()?;
            for (format, bytes) in saved {
                // One format that fails must not cost the others.
                let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else { continue };
                let to = GlobalLock(memory).cast::<u8>();
                if to.is_null() {
                    let _ = GlobalFree(Some(memory));
                    continue;
                }
                to.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                let _ = GlobalUnlock(memory);
                // From here on the memory belongs to Windows, unless this fails.
                if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
                    let _ = GlobalFree(Some(memory));
                }
            }
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// Pictures come as such a handle and once more as plain memory, which is enough. The two names
/// belong to the program that copied and mean nothing once it is no longer the owner.
fn is_plain_memory(format: u32) -> bool {
    let is_handle = matches!(format, 2 | 3 | 9 | 14 | 0x80..=0x8E | 0x200..=0x3FF);
    let mut name = [0u16; 64];
    let n = unsafe { GetClipboardFormatNameW(format, &mut name) }.max(0) as usize;
    !is_handle && !["DataObject", "Ole Private Data"].contains(&String::from_utf16_lossy(&name[..n]).as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_characters_survive_in_the_address() {
        let q = |text| address(text).map(|a| a.split_once("?q=").unwrap().1.to_string());
        assert_eq!(q(" C++ &\r\n #1 ").unwrap(), "C%2B%2B%20%26%20%231");
        assert_eq!(q("кіт").unwrap(), "%D0%BA%D1%96%D1%82");
        assert_eq!(q(" \r\n"), None);
        assert_eq!(q(&"a".repeat(9000)).unwrap().len(), LONGEST);
    }
}
