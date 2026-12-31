//! Files and folders for the launcher, from the index that Windows keeps anyway. On a thread that lives as long as the list
//! does. What is typed and what is found is private and never goes to the log.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use windows::core::{w, Interface, Result, GUID, HSTRING, IUnknown};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Search::*;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

pub const MSG_FILES: u32 = WM_APP + 17;
/// Typed first, it lists the newest downloads.
pub const DOWNLOADS: &str = "downloads";
/// Less finds far too much.
const SHORTEST: usize = 3;
/// Whoever types on does not need what was found for less.
const PAUSE: Duration = Duration::from_millis(70);
const MOST: usize = 20;
/// The longest path that is read, in characters.
const LONGEST: usize = 1024;

pub struct Finder {
    ask: Sender<Vec<String>>,
    found: Receiver<(Vec<String>, Vec<PathBuf>)>,
    /// What was asked for last, and the same in other keyboard layouts.
    asked: Vec<String>,
}

impl Finder {
    pub fn new(ui_thread: u32) -> Self {
        let (ask, asked) = channel();
        let (tell, found) = channel();
        std::thread::spawn(move || {
            let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            answer(&asked, &tell, ui_thread);
            if ready {
                unsafe { CoUninitialize() };
            }
        });
        Self { ask, found, asked: vec![] }
    }

    pub fn look_for(&mut self, texts: Vec<String>) {
        if self.asked != texts {
            self.asked.clone_from(&texts);
            let _ = self.ask.send(texts);
        }
    }

    /// The last answer, if it is for what is typed now.
    pub fn found(&self) -> Option<Vec<PathBuf>> {
        self.found.try_iter().last().filter(|(texts, _)| *texts == self.asked).map(|f| f.1)
    }
}

/// The word for the newest downloads is typed.
pub fn wants_downloads(texts: &[String]) -> bool {
    texts.iter().any(|t| t.split_whitespace().next().is_some_and(|w| w.to_lowercase() == DOWNLOADS))
}

fn answer(asked: &Receiver<Vec<String>>, tell: &Sender<(Vec<String>, Vec<PathBuf>)>, ui_thread: u32) {
    let mut index = None;
    while let Ok(mut texts) = asked.recv() {
        while let Ok(newer) = asked.recv_timeout(PAUSE) {
            texts = newer;
        }
        let found = if wants_downloads(&texts) {
            newest_downloads()
        } else if let Some(query) = query(&texts) {
            index = index.or_else(|| unsafe { Index::open() }.ok());
            let result = index.as_ref().map(|i| unsafe { i.find(&query) });
            // Its service can be started again meanwhile.
            result.and_then(|r| r.map_err(|_| index = None).ok()).unwrap_or_default()
        } else {
            vec![]
        };
        if tell.send((texts, found)).is_err() {
            return;
        }
        let _ = unsafe { PostThreadMessageW(ui_thread, MSG_FILES, WPARAM(0), LPARAM(0)) };
    }
}

/// Every word of one of the texts has to be the beginning of a word in the name. Only letters and digits get into the question.
fn query(texts: &[String]) -> Option<String> {
    let long_enough = |text: &&String| text.chars().filter(|c| c.is_alphanumeric()).count() >= SHORTEST;
    let all_words = |text: &String| {
        let words = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| format!("\"{w}*\""));
        format!("({})", words.collect::<Vec<_>>().join(" AND "))
    };
    let names = texts.iter().filter(long_enough).map(all_words).collect::<Vec<_>>().join(" OR ");
    (!names.is_empty()).then(|| {
        format!("SELECT TOP {MOST} System.ItemPathDisplay FROM SystemIndex WHERE SCOPE='file:' AND CONTAINS(System.FileName, '{names}') ORDER BY System.DateModified DESC")
    })
}

fn newest_downloads() -> Vec<PathBuf> {
    let folder = unsafe {
        let Ok(path) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) else { return vec![] };
        let folder = path.to_string();
        CoTaskMemFree(Some(path.0 as _));
        folder.unwrap_or_default()
    };
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).filter(|f| !is_unfinished(&f.1)).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.into_iter().map(|f| f.1).take(MOST).collect()
}

fn is_unfinished(file: &Path) -> bool {
    let end = file.extension().map(|e| e.to_string_lossy().to_lowercase());
    matches!(end.as_deref(), Some("crdownload" | "part" | "tmp" | "ini"))
}

/// "report.pdf   in Documents\\Work"
pub fn shown(file: &Path) -> String {
    let name = file.file_name().map_or_else(|| file.to_string_lossy(), |n| n.to_string_lossy());
    let folders: Vec<_> = file.parent().into_iter().flat_map(|p| p.components()).map(|c| c.as_os_str().to_string_lossy()).collect();
    let near = folders[folders.len().saturating_sub(2)..].join("\\").replace("\\\\", "\\");
    format!("{name}   in {near}")
}

/// A connection to the index.
struct Index(IDBCreateCommand);

/// What one row of an answer looks like in memory.
#[repr(C)]
struct Line {
    status: u32,
    path: [u16; LONGEST],
}

impl Index {
    unsafe fn open() -> Result<Self> {
        let place = w!("provider=Search.CollatorDSO.1;EXTENDED PROPERTIES=\"Application=Windows\"");
        let init: IDataInitialize = CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
        let mut source: Option<IUnknown> = None;
        init.GetDataSource(None, CLSCTX_INPROC_SERVER.0, place, &IDBInitialize::IID, &mut source)?;
        let source: IDBInitialize = source.ok_or(E_FAIL)?.cast()?;
        source.Initialize()?;
        let session = source.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?;
        Ok(Self(session.cast()?))
    }

    unsafe fn find(&self, query: &str) -> Result<Vec<PathBuf>> {
        const SQL: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);
        let command: ICommandText = self.0.CreateCommand(None, &ICommandText::IID)?.cast()?;
        command.SetCommandText(&SQL, &HSTRING::from(query))?;
        let mut rows: Option<IUnknown> = None;
        command.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
        let rows: IRowset = rows.ok_or(E_FAIL)?.cast()?;
        let accessor: IAccessor = rows.cast()?;
        let binding = DBBINDING {
            iOrdinal: 1,
            obValue: std::mem::offset_of!(Line, path),
            obStatus: std::mem::offset_of!(Line, status),
            dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
            dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32,
            eParamIO: DBPARAMIO_NOTPARAM.0 as u32,
            cbMaxLen: LONGEST * 2,
            wType: DBTYPE_WSTR.0 as u16,
            ..Default::default()
        };
        let mut handle = HACCESSOR::default();
        accessor.CreateAccessor(DBACCESSOR_ROWDATA.0 as u32, 1, &binding, size_of::<Line>(), &mut handle, None)?;
        let mut found = vec![];
        let mut line = Box::new(Line { status: 0, path: [0; LONGEST] });
        while found.len() < MOST {
            let (mut count, mut row) = (0, 0usize);
            let mut place = [&mut row as *mut usize];
            if rows.GetNextRows(DB_NULL_HCHAPTER as usize, 0, &mut count, &mut place).is_err() || count == 0 {
                break;
            }
            let read = rows.GetData(row, handle, &mut *line as *mut Line as _);
            let _ = rows.ReleaseRows(1, &row, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut());
            // Zero means that all of it is there.
            if read.is_ok() && line.status == 0 {
                let end = line.path.iter().position(|c| *c == 0).unwrap_or(0);
                found.push(PathBuf::from(String::from_utf16_lossy(&line.path[..end])));
            }
        }
        let _ = accessor.ReleaseAccessor(handle, None);
        Ok(found)
    }
}

/// For `--files TEXT`: what is found, with timing.
pub fn print(text: &str) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let started = std::time::Instant::now();
    let index = match unsafe { Index::open() } {
        Ok(index) => index,
        Err(e) => return println!("no index: {e}"),
    };
    println!("open: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    let Some(query) = query(&[text.to_string()]) else { return println!("too short") };
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let found = unsafe { index.find(&query) };
        println!("{} files, {:.1} ms", found.as_ref().map_or_else(|e| e.to_string(), |f| f.len().to_string()), started.elapsed().as_secs_f64() * 1000.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_typed_can_change_the_question() {
        let query = |text: &str| query(&[text.to_string()]);
        let q = query("year') OR \"x\" re-port").unwrap();
        assert!(q.contains("'(\"year*\" AND \"OR*\" AND \"x*\" AND \"re*\" AND \"port*\")'"), "{q}");
        assert_eq!((query("ab"), query("' -- '")), (None, None));
        assert!(query("\u{437}\u{432}\u{456}\u{442}").is_some());
        let two = super::query(&["abc".into(), "x".into(), "def g".into()]).unwrap();
        assert!(two.contains("'(\"abc*\") OR (\"def*\" AND \"g*\")'"), "{two}");
        assert!(wants_downloads(&["x".into(), "Downloads pdf".into()]) && !wants_downloads(&["downloadsx".into()]));
    }

    #[test]
    fn a_file_is_shown_with_its_nearest_folders() {
        assert_eq!(shown(Path::new("C:\\Users\\me\\Documents\\Work\\a.pdf")), "a.pdf   in Documents\\Work");
        assert_eq!(shown(Path::new("D:\\a.pdf")), "a.pdf   in D:\\");
        assert!(is_unfinished(Path::new("a.zip.CRDOWNLOAD")) && !is_unfinished(Path::new("a.zip")));
    }
}
