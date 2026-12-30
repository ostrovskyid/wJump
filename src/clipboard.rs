//! The selected text of any app. It is copied for that, and the clipboard is put back afterwards.

use crate::{action, overlay};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::core::{Error, Result};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};

/// Posted to the overlay's window when something in the background did not work, mostly with the selected text. wparam is a `Problem`.
pub const MSG_PROBLEM: u32 = WM_APP + 33;

#[derive(Clone, Copy)]
pub enum Problem {
    NotSelected,
    ManyLines,
    NoReading,
    CantBeSelected,
    NowhereToGo,
    NotStarted,
    NoFolder,
}

impl Problem {
    /// In the order of the enum.
    const TEXTS: [&str; 7] = [
        "Select the text first",
        "Select text on one line",
        "No other keyboard layout can type this",
        "This text can't be selected",
        "Nowhere to go back to",
        "Windows could not start that",
        "Apps from the Store have no folder to show",
    ];

    pub fn text(number: usize) -> Option<&'static str> {
        Self::TEXTS.get(number).copied()
    }

    /// Has it shown to the user.
    pub fn tell(self) {
        let _ = unsafe {
            FindWindowW(overlay::CLASS, None)
                .and_then(|w| PostMessageW(Some(w), MSG_PROBLEM, WPARAM(self as usize), LPARAM(0)))
        };
    }
}

const COPY_MS: u64 = 1000;
/// Putting the clipboard back is worth waiting for.
const RESTORE_MS: u64 = 10_000;
const STEP_MS: u64 = 20;

/// Something is being copied. A second copy meanwhile would take the selected text for what the user
/// had on the clipboard.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Runs on a thread of its own, unless something like it is already running.
pub fn in_background(work: impl FnOnce() + Send + 'static) {
    if !BUSY.swap(true, Relaxed) {
        std::thread::spawn(|| {
            work();
            BUSY.store(false, Relaxed);
        });
    }
}

/// None if nothing is selected. Leaves the clipboard as it was.
pub fn copied_selection() -> Result<Option<String>> {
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
