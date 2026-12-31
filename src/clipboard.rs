//! The selected text of any app. It is copied for that, and the clipboard is put back afterwards.

use crate::copied::{self, CAN_INCLUDE, EXCLUDE, LONGEST};
use crate::{action, desktop, overlay};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use windows::core::{Error, Result, HSTRING};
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
    NotCopied,
}

impl Problem {
    /// In the order of the enum.
    const TEXTS: [&str; 8] = [
        "Select the text first",
        "Select text on one line",
        "No other keyboard layout can type this",
        "This text can't be selected",
        "Nowhere to go back to",
        "Windows could not start that",
        "Apps from the Store have no folder to show",
        "The clipboard is in use, try again",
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
/// The number of the clipboard after we changed it for our own work. That is nothing the user copied.
static OWN: AtomicU32 = AtomicU32::new(0);

/// What the user copied.
pub enum New {
    Text(String),
    Files(Vec<String>),
    Png(Vec<u8>),
    /// As in a .bmp file, without the first header.
    Dib(Vec<u8>),
}

const FILES: u32 = 15;
const DIB: u32 = 8;
const DIB_V5: u32 = 17;
/// Larger pictures are left out, in bytes.
const LARGEST: usize = 100_000_000;

/// What is on the clipboard now, for the history. None if it is ours, or if an app says that it is private. Can wait for the
/// app that copied. `not_in` are apps whose copies are not kept.
pub fn look(not_in: &[String]) -> Option<New> {
    let clipboard = Clipboard::open(COPY_MS).ok()?;
    if BUSY.load(Relaxed) || OWN.load(Relaxed) == unsafe { GetClipboardSequenceNumber() } {
        return None;
    }
    let owner = unsafe { GetClipboardOwner() }.unwrap_or_default();
    if !not_in.is_empty() && not_in.contains(&desktop::app_name(owner)) {
        return None;
    }
    to_keep(&clipboard.formats(), |format| clipboard.bytes(format))
}

/// What of this is kept. `read` can wait for an app, so it is not called for anything private.
pub fn to_keep(formats: &[(u32, String)], read: impl Fn(u32) -> Option<Vec<u8>>) -> Option<New> {
    let named: Vec<_> = formats.iter().map(|(format, name)| {
        let number = || Some(u32::from_ne_bytes(*read(*format)?.first_chunk()?));
        (name.clone(), if name == CAN_INCLUDE { number() } else { None })
    }).collect();
    if copied::is_private(&named) {
        return None;
    }
    let bytes = |format| read(format).filter(|b| (1..=LARGEST).contains(&b.len()));
    let has = |format| formats.iter().any(|f| f.0 == format);
    // A table is there as a picture, too, so the text comes first.
    if has(FILES) {
        bytes(FILES).map(|b| New::Files(files_in(&b)))
    } else if has(CF_UNICODETEXT.0 as u32) {
        bytes(CF_UNICODETEXT.0 as u32).map(|b| text_in(&b)).filter(|t| t.len() <= LONGEST).map(New::Text)
    } else if has(png_format()) {
        bytes(png_format()).map(New::Png)
    } else {
        bytes(DIB).map(New::Dib)
    }
}

/// Puts this on the clipboard. It does not count as copied by the user.
pub fn put(formats: Raw) -> Result<()> {
    Clipboard::open(COPY_MS)?.restore(formats)?;
    OWN.store(unsafe { GetClipboardSequenceNumber() }, Relaxed);
    Ok(())
}

/// For login codes: neither we nor Windows or another program keeps it, if that program is polite.
pub fn copy_private(text: &str) -> Result<()> {
    put(private_formats(text))
}

pub fn private_formats(text: &str) -> Raw {
    vec![text_format(text), named_format(EXCLUDE, 1), named_format(CAN_INCLUDE, 0), named_format("CanUploadToCloudClipboard", 0)]
}

pub fn text_format(text: &str) -> (u32, Vec<u8>) {
    (CF_UNICODETEXT.0 as u32, text.encode_utf16().chain([0]).flat_map(u16::to_ne_bytes).collect())
}

pub fn named_format(name: &str, number: u32) -> (u32, Vec<u8>) {
    (unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }, number.to_ne_bytes().to_vec())
}

/// Browsers and the Snipping Tool have pictures like this, which is much smaller.
pub fn png_format() -> u32 {
    named_format("PNG", 0).0
}

pub fn picture_format(dib: Vec<u8>) -> (u32, Vec<u8>) {
    // The first number is the size of its header.
    (if dib.first() == Some(&124) { DIB_V5 } else { DIB }, dib)
}

/// `DROPFILES`: where the names start, a point, whether that is in the window, and whether they are in UTF-16.
pub fn files_format(files: &[String]) -> (u32, Vec<u8>) {
    let header = [20u32, 0, 0, 0, 1].into_iter().flat_map(u32::to_ne_bytes);
    let names = files.iter().flat_map(|f| f.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_ne_bytes);
    (FILES, header.chain(names).collect())
}

fn files_in(bytes: &[u8]) -> Vec<String> {
    let number = |at: usize| bytes.get(at..at + 4).map_or(0, |b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]));
    if number(16) == 0 {
        return vec![]; // no program of today does that
    }
    let names: Vec<_> = bytes.get(number(0) as usize..).unwrap_or_default().as_chunks().0.iter().map(|&b| u16::from_ne_bytes(b)).collect();
    names.split(|&c| c == 0).take_while(|n| !n.is_empty()).map(String::from_utf16_lossy).collect()
}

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
    drop(clipboard);
    OWN.store(unsafe { GetClipboardSequenceNumber() }, Relaxed);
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
pub type Raw = Saved;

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

    /// All formats, and the names of those that have one. What they contain is not asked for.
    fn formats(&self) -> Vec<(u32, String)> {
        let mut all = vec![];
        let mut format = 0;
        while let next @ 1.. = unsafe { EnumClipboardFormats(format) } {
            format = next;
            all.push((format, name_of(format)));
        }
        all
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
        Some(text_in(&self.bytes(CF_UNICODETEXT.0 as u32)?))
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
    !is_handle && !["DataObject", "Ole Private Data"].contains(&name_of(format).as_str())
}

fn text_in(bytes: &[u8]) -> String {
    let text = bytes.as_chunks().0.iter().map(|&b| u16::from_ne_bytes(b)).take_while(|&c| c != 0);
    String::from_utf16_lossy(&text.collect::<Vec<_>>())
}

/// Empty for those of Windows.
pub fn name_of(format: u32) -> String {
    let mut name = [0u16; 128];
    let n = unsafe { GetClipboardFormatNameW(format, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}
