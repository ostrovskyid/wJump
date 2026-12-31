//! Keeps what was copied, on a thread of its own: Windows tells the overlay's window about each copy, and nothing is polled.
//! On the disk all of it is encrypted for this user of Windows. Nothing of it ever goes to the log.

use crate::clipboard::{self, New, Raw};
use crate::copied::{Entry, History, Limits, What};
use crate::{action, desktop};
use crate::config::Hotkey;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::core::{w, Result, GUID};
use windows::Graphics::Imaging::{BitmapDecoder, BitmapEncoder};
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{LocalFree, HLOCAL, HWND};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};

/// Many apps put one format after the other on the clipboard.
const SETTLE: Duration = Duration::from_millis(50);
/// So long after a change it is written to the disk.
const SAVE: Duration = Duration::from_secs(3);
/// How long quitting waits for that.
const LAST_SAVE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
enum Ask {
    /// Something was copied.
    Look,
    /// The list was changed here.
    Save,
}

type Shared = Arc<Mutex<History>>;

pub struct Host {
    all: Shared,
    ask: Option<Sender<Ask>>,
    ended: Receiver<()>,
    window: HWND,
    file: PathBuf,
    pub limits: Limits,
    pub not_in: Vec<String>,
}

fn lock(all: &Shared) -> MutexGuard<'_, History> {
    all.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Host {
    /// `window` gets `WM_CLIPBOARDUPDATE`, for `look`.
    pub fn new(window: HWND, config: &Path, limits: Limits, not_in: Vec<String>) -> Result<Self> {
        let (ask, asked) = channel();
        let (end, ended) = channel();
        let all = Shared::default();
        let host = Self { all: all.clone(), ask: Some(ask), ended, window, file: file(config), limits, not_in: not_in.clone() };
        unsafe { AddClipboardFormatListener(window) }?;
        let path = host.file.clone();
        std::thread::spawn(move || {
            let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            run(&all, &asked, &path, limits, &not_in);
            if ready {
                unsafe { CoUninitialize() };
            }
            let _ = end.send(());
        });
        Ok(host)
    }

    fn ask(&self, what: Ask) {
        self.ask.iter().for_each(|a| _ = a.send(what));
    }

    pub fn look(&self) {
        self.ask(Ask::Look);
    }

    /// The newest first, without what is too old by now.
    pub fn entries(&self) -> Vec<Entry> {
        let mut all = lock(&self.all);
        if all.tidy(self.limits, now()) {
            self.ask(Ask::Save);
        }
        all.entries().to_vec()
    }

    pub fn age(&self, id: u32) -> String {
        lock(&self.all).get(id).map(|e| e.age(now())).unwrap_or_default()
    }

    /// Ends it and takes away everything that was kept.
    pub fn end_and_forget(self, config: &Path) {
        // First of all in memory, or its thread could still write it.
        lock(&self.all).clear();
        drop(self);
        forget(config);
    }

    pub fn remove(&self, id: u32) {
        lock(&self.all).remove(id);
        self.ask(Ask::Save);
    }

    /// Puts it on the clipboard, and into `window` if that is still the active one.
    pub fn put(&self, id: u32, window: Option<HWND>) {
        let what = {
            let mut all = lock(&self.all);
            let Some(what) = all.get(id).map(|e| e.what.clone()) else { return };
            all.add(what.clone(), now());
            what
        };
        self.ask(Ask::Save);
        let pictures = pictures(&self.file);
        put(move || formats(&what, &pictures), window);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { RemoveClipboardFormatListener(self.window) };
        self.ask = None;
        // It can be waiting for an app that hangs.
        let _ = self.ended.recv_timeout(LAST_SAVE);
    }
}

pub fn put_text(text: String, window: Option<HWND>) {
    put(move || Ok(vec![clipboard::text_format(&text)]), window);
}

fn put(formats: impl FnOnce() -> Result<Raw> + Send + 'static, window: Option<HWND>) {
    let window = window.map(|w| w.0 as isize);
    std::thread::spawn(move || {
        let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let done = formats().and_then(clipboard::put);
        if ready {
            unsafe { CoUninitialize() };
        }
        match (done, window) {
            (Err(_), _) => clipboard::Problem::NotCopied.tell(),
            // The keys must not reach another window than the one the user meant.
            (Ok(()), Some(window)) if desktop::active().0 as isize == window => {
                let _ = action::combination(Hotkey { ctrl: true, alt: false, shift: false, win: false, vk: b'V' as u16 });
            }
            (Ok(()), _) => {}
        }
    });
}

/// Next to the settings, so another settings file has its own.
fn file(config: &Path) -> PathBuf {
    config.with_extension("clipboard")
}

fn pictures(file: &Path) -> PathBuf {
    file.with_extension("clipboard-pictures")
}

/// Takes away everything that was kept. Only when no `Host` is there.
pub fn forget(config: &Path) {
    let file = file(config);
    let _ = std::fs::remove_file(&file);
    remove_pictures(&pictures(&file), &History::default());
    let _ = std::fs::remove_dir(pictures(&file)); // only if nothing else is in it
}

/// Those that no entry has any more.
fn remove_pictures(folder: &Path, all: &History) {
    for f in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        // Only what can be ours.
        if name.len() == 16 && name.chars().all(|c| c.is_ascii_hexdigit()) && !all.has_picture(&name) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

fn run(all: &Shared, asked: &Receiver<Ask>, file: &Path, limits: Limits, not_in: &[String]) {
    let known = std::fs::read(file).ok().and_then(|b| crypt(&b, false).ok());
    {
        let mut all = lock(all);
        *all = History::parse(&String::from_utf8_lossy(&known.unwrap_or_default()));
        all.tidy(limits, now());
    }
    let mut changed = false;
    loop {
        let next = if changed { asked.recv_timeout(SAVE) } else { asked.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match next {
            Ok(Ask::Save) => changed = true,
            Ok(Ask::Look) => {
                // The app that the user copied in is still the active one now.
                let active = if not_in.is_empty() { String::new() } else { desktop::app_name(desktop::active()) };
                std::thread::sleep(SETTLE);
                if !not_in.contains(&active) {
                    changed |= take(all, clipboard::look(not_in), &pictures(file), limits);
                }
            }
            Err(e) => {
                if changed {
                    save(all, file);
                }
                changed = false;
                if e == RecvTimeoutError::Disconnected {
                    return;
                }
            }
        }
    }
}

/// True if there is something new.
fn take(all: &Shared, new: Option<New>, pictures: &Path, limits: Limits) -> bool {
    let what = match new {
        None => return false,
        Some(New::Text(text)) => What::Text(text),
        Some(New::Files(files)) => What::Files(files),
        Some(New::Png(png)) => match size_of_png(&png).and_then(|(width, height)| keep_picture(&png, width, height, pictures).ok()) {
            Some(what) => what,
            None => return false,
        },
        Some(New::Dib(dib)) => {
            let png = with_header(&dib).ok_or_else(windows::core::Error::empty).and_then(|b| converted(&b, BitmapEncoder::PngEncoderId()?));
            match png.and_then(|(png, width, height)| keep_picture(&png, width, height, pictures)) {
                Ok(what) => what,
                Err(_) => return false,
            }
        }
    };
    let mut all = lock(all);
    let added = all.add(what, now());
    all.tidy(limits, now());
    added
}

fn save(all: &Shared, file: &Path) {
    let text = lock(all).to_string();
    let written = crypt(text.as_bytes(), true).map_err(std::io::Error::from).and_then(|b| write(file, &b));
    if written.is_ok() {
        remove_pictures(&pictures(file), &lock(all));
    }
}

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    let temporary = path.with_added_extension("tmp");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(temporary, path)
}

/// With the key that Windows has for this user.
fn crypt(bytes: &[u8], hide: bool) -> Result<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as _ };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if hide {
            CryptProtectData(&from, w!("wJump"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)?;
        } else {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)?;
        }
        let out = if to.cbData == 0 { vec![] } else { std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec() };
        LocalFree(Some(HLOCAL(to.pbData as _)));
        Ok(out)
    }
}

fn keep_picture(png: &[u8], width: u32, height: u32, folder: &Path) -> Result<What> {
    let mut hash = DefaultHasher::new();
    png.hash(&mut hash);
    let file = format!("{:016x}", hash.finish());
    let path = folder.join(&file);
    if !path.exists() {
        write(&path, &crypt(png, true)?)?;
    }
    Ok(What::Picture { width, height, file })
}

fn size_of_png(png: &[u8]) -> Option<(u32, u32)> {
    let number = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    png.starts_with(b"\x89PNG").then_some(())?;
    Some((number(16)?, number(20)?))
}

/// The clipboard has pictures as in a .bmp file, only without the 14 bytes in front. Those say where the pixels begin.
fn with_header(dib: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let (size, bits, compression, used) = (number(0)?, number(12)? >> 16, number(16)?, number(32)?);
    let masks = if size == 40 && compression == 3 { 12 } else { 0 };
    let colors = if used == 0 && bits <= 8 { 1 << bits } else { used };
    let start = colors.checked_mul(4)?.checked_add(size)?.checked_add(14 + masks)?;
    let mut out = Vec::with_capacity(dib.len() + 14);
    out.extend(b"BM");
    out.extend((dib.len() as u32 + 14).to_le_bytes());
    out.extend([0; 4]);
    out.extend(start.to_le_bytes());
    out.extend(dib);
    Some(out)
}

/// A picture as another kind of file, and its size.
fn converted(bytes: &[u8], to: GUID) -> Result<(Vec<u8>, u32, u32)> {
    let from = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&from)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    from.Seek(0)?;
    let picture = BitmapDecoder::CreateAsync(&from)?.join()?.GetSoftwareBitmapAsync()?.join()?;
    let out = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateAsync(to, &out)?.join()?;
    encoder.SetSoftwareBitmap(&picture)?;
    encoder.FlushAsync()?.join()?;
    let mut all = vec![0; out.Size()? as usize];
    let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
    reader.LoadAsync(all.len() as u32)?.join()?;
    reader.ReadBytes(&mut all)?;
    Ok((all, picture.PixelWidth()? as u32, picture.PixelHeight()? as u32))
}

/// As apps expect it on the clipboard.
fn formats(what: &What, pictures: &Path) -> Result<Raw> {
    Ok(match what {
        What::Text(text) => vec![clipboard::text_format(text)],
        What::Files(files) => vec![clipboard::files_format(files)],
        What::Picture { file, .. } => {
            let png = crypt(&std::fs::read(pictures.join(file))?, false)?;
            let mut bmp = converted(&png, BitmapEncoder::BmpEncoderId()?)?.0;
            let dib = bmp.split_off(14.min(bmp.len()));
            vec![clipboard::picture_format(dib), (clipboard::png_format(), png)]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copied::{CAN_INCLUDE, EXCLUDE};

    /// Gives it the formats that apps put on the clipboard. The one of the user is not touched.
    #[test]
    fn a_text_marked_as_private_is_never_kept() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let text = |t: &str| clipboard::text_format(t);
        let limits = Limits { most: 50, days: 7 };
        let folder = std::env::temp_dir().join(format!("wjump-copied-{}", std::process::id()));
        let all = Shared::default();
        let copy = |formats: Raw| {
            let names: Vec<_> = formats.iter().map(|f| (f.0, clipboard::name_of(f.0))).collect();
            let new = clipboard::to_keep(&names, |format| Some(formats.iter().find(|f| f.0 == format)?.1.clone()));
            take(&all, new, &folder, limits);
        };
        let kept = || lock(&all).entries().iter().map(Entry::title).collect::<Vec<_>>();

        copy(vec![text("usual")]);
        copy(vec![text("secret 1"), clipboard::named_format(EXCLUDE, 1)]);
        copy(vec![text("secret 2"), clipboard::named_format(CAN_INCLUDE, 0)]);
        copy(vec![text("secret 3"), clipboard::named_format("Clipboard Viewer Ignore", 1)]);
        assert_eq!(kept(), ["usual"]);
        copy(vec![text("allowed"), clipboard::named_format(CAN_INCLUDE, 1)]);
        copy(clipboard::private_formats("482913"));
        assert_eq!(kept(), ["allowed", "usual"], "no login code");

        copy(vec![clipboard::files_format(&["C:\\a b\\c.txt".into(), "D:\\\u{444}.txt".into()])]);
        assert_eq!(lock(&all).entries()[0].what, What::Files(vec!["C:\\a b\\c.txt".into(), "D:\\\u{444}.txt".into()]));

        // A picture of 2 x 1 pixels, 24 bits: red and blue.
        let mut dib: Vec<u8> = [40u32, 2, 1, 1 | 24 << 16, 0, 8, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        dib.extend([0, 0, 255, 255, 0, 0, 0, 0]);
        copy(vec![clipboard::picture_format(dib)]);
        let picture = lock(&all).entries()[0].what.clone();
        assert!(matches!(picture, What::Picture { width: 2, height: 1, .. }), "{picture:?}");
        let back = formats(&picture, &folder).unwrap();
        assert_eq!((back[0].0, size_of_png(&back[1].1)), (8, Some((2, 1))));
        let hidden = std::fs::read_dir(&folder).unwrap().flatten().map(|f| std::fs::read(f.path()).unwrap()).next().unwrap();
        assert!(!hidden.windows(3).any(|w| w == b"PNG"), "it is encrypted");

        lock(&all).clear();
        remove_pictures(&folder, &lock(&all));
        std::fs::remove_dir(&folder).expect("no picture is left");
    }

    #[test]
    fn only_this_user_can_read_the_file() {
        let secret = "a text that was copied".as_bytes();
        let hidden = crypt(secret, true).unwrap();
        assert!(!hidden.windows(6).any(|w| w == b"copied"));
        assert_eq!(crypt(&hidden, false).unwrap(), secret);
        assert!(crypt(secret, false).is_err());
    }
}
