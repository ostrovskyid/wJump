//! Finds the extensions next to the settings, checks that the user allowed them, and runs them. Nothing here is waited
//! for by the UI thread: it gets `MSG_EXTENSION`, and lines join the open list as tabs do.

use crate::clipboard;
use crate::extension::{self, bar_line, clean, Allowed, Extension, Line, Tone, MAX_LINES};
use crate::model::{MenuItem, Run};
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::Owned;
use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

/// There is an `Event`, or the dock has something new.
pub const MSG_EXTENSION: u32 = WM_APP + 14;

pub enum Event {
    /// For the user to read.
    Say(String),
    /// The selected text is there, so the extension can start.
    Selected(usize, String),
}

const NOT_ALLOWED: &str = "is new or was changed. Allow it in the settings under Extensions";
/// How long the first line of one that shows nothing is waited for.
const SAY_MS: u64 = 15_000;
/// Lines are shown together that come within this time.
const STEP: Duration = Duration::from_millis(40);
/// What a program for the dock may take.
const BAR_MS: Duration = Duration::from_secs(10);
/// After so many failures in a row it is paused.
const TRIES: u32 = 3;
const LOCKED: Duration = Duration::from_secs(15);
/// A single line can't fill the memory.
const LINE_BYTES: u64 = 16 * 1024;
/// What a folder may hold, as all of it is read before each run.
const MAX_FILES: usize = 200;
const MAX_BYTES: u64 = 10_000_000;

struct State {
    folder: PathBuf,
    allowed: PathBuf,
    costs: PathBuf,
    ui_thread: u32,
    all: Vec<Arc<Extension>>,
    /// Those with a line for the dock, by their number in `all`.
    bars: Vec<(usize, Bar)>,
    /// What the open list shows.
    lines: Vec<Line>,
    /// Goes up with every new set, so threads of the last one end.
    set: u32,
    events: VecDeque<Event>,
}

#[derive(Clone, Default)]
struct Bar {
    text: String,
    tone: Tone,
    paused: bool,
    runs: u64,
    ms: u64,
    cpu_ms: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    folder: PathBuf::new(),
    allowed: PathBuf::new(),
    costs: PathBuf::new(),
    ui_thread: 0,
    all: vec![],
    bars: vec![],
    lines: vec![],
    set: 0,
    events: VecDeque::new(),
});
/// The scan whose list is open. The program for any other one is stopped.
static LIST: AtomicU32 = AtomicU32::new(0);
/// Whether the program for the open list goes on.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Whether the user can see the dock.
static SEEN: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();

/// Has the threads for the dock look at what changed.
fn wake() {
    // Not while one is between looking and waiting, or it would miss this.
    let _seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    WAKE.notify_all();
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn folder(config: &Path) -> PathBuf {
    config.with_file_name("extensions")
}

fn allowed_file(config: &Path) -> PathBuf {
    config.with_extension("allowed")
}

fn costs_file(config: &Path) -> PathBuf {
    config.with_extension("costs")
}

fn read_allowed(path: &Path) -> Allowed {
    Allowed::parse(&std::fs::read_to_string(path).unwrap_or_default())
}

/// Reads the extensions again, in the background. `for_dock` if their lines are wanted there.
pub fn load(config: &Path, for_dock: bool, ui_thread: u32) {
    let (folder, allowed) = (folder(config), allowed_file(config));
    let set = {
        let mut s = state();
        s.set += 1;
        (s.folder, s.allowed, s.costs, s.ui_thread) = (folder.clone(), allowed.clone(), costs_file(config), ui_thread);
        s.all.clear();
        s.bars.clear();
        s.set
    };
    wake();
    std::thread::spawn(move || {
        let allowed = read_allowed(&allowed);
        let found = ids(&folder).into_iter().filter(|id| allowed.knows(id));
        // One that changed says so when it is started.
        let all: Vec<_> = found.filter_map(|id| read(&folder, &id).ok()).map(Arc::new).collect();
        let mut s = state();
        if s.set != set {
            return;
        }
        s.all = all;
        if for_dock {
            let bars: Vec<_> = s.all.iter().enumerate().filter(|(_, e)| e.bar.is_some()).map(|(i, e)| (i, e.clone())).collect();
            s.bars = bars.iter().map(|(i, _)| (*i, Bar::default())).collect();
            for (i, e) in bars {
                std::thread::spawn(move || keep_bar(set, i, &e));
            }
        }
    });
}

fn ids(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut ids: Vec<_> = entries.filter(|e| e.path().join(extension::FILE).is_file()).filter_map(|e| e.file_name().into_string().ok()).collect();
    ids.sort_by_key(|id| id.to_lowercase());
    ids
}

fn read(folder: &Path, id: &str) -> Result<Extension, String> {
    let bytes = std::fs::read(folder.join(id).join(extension::FILE)).map_err(|e| e.to_string())?;
    Extension::parse(id, &String::from_utf8_lossy(&bytes))
}

pub fn get(index: usize) -> Option<Arc<Extension>> {
    state().all.get(index).cloned()
}

pub fn find(id: &str) -> Option<usize> {
    state().all.iter().position(|e| e.id.eq_ignore_ascii_case(id))
}

/// For the launcher and the palette.
pub fn items() -> Vec<MenuItem> {
    let s = state();
    let useful = s.all.iter().enumerate().filter(|(_, e)| e.command.is_some());
    useful.map(|(i, e)| MenuItem { path: e.name.clone(), run: Run::Extension(i) }).collect()
}

pub fn line(index: usize) -> Option<Line> {
    state().lines.get(index).cloned()
}

pub fn all_lines() -> String {
    state().lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\r\n")
}

pub fn is_busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn next_event() -> Option<Event> {
    state().events.pop_front()
}

fn tell(event: Option<Event>) {
    let mut s = state();
    s.events.extend(event);
    let _ = unsafe { PostThreadMessageW(s.ui_thread, MSG_EXTENSION, WPARAM(0), LPARAM(0)) };
}

fn say(name: &str, what: &str) {
    tell(Some(Event::Say(format!("{name}: {what}"))));
}

/// Copies the selected text for an extension, before any list is shown.
pub fn take_selection(index: usize) {
    clipboard::in_background(move || match clipboard::copied_selection() {
        Ok(Some(text)) if !text.trim().is_empty() => tell(Some(Event::Selected(index, text))),
        _ => clipboard::Problem::NotSelected.tell(),
    });
}

/// Starts one that shows no list. It may go on for as long as it wants. `why` is "start", or "run" for a chosen line.
pub fn start(e: Arc<Extension>, why: &'static str, input: String) {
    std::thread::spawn(move || {
        let Some(command) = &e.command else { return };
        let mut program = match Program::start(&e, command, why, input, false) {
            Ok(p) => p,
            Err(why) => return say(&e.name, &why),
        };
        let until = Instant::now() + Duration::from_millis(SAY_MS);
        let mut first = None;
        while first.is_none() && Instant::now() < until {
            match program.lines.recv_timeout(STEP) {
                Ok(line) => first = Some(clean(&line, 200)).filter(|l| !l.is_empty()),
                Err(RecvTimeoutError::Disconnected) => break,
                // What it started can keep the output open after it is done.
                Err(RecvTimeoutError::Timeout) => {
                    if matches!(program.child.try_wait(), Ok(Some(_))) && program.lines.try_recv().is_err() {
                        break;
                    }
                }
            }
        }
        match first {
            Some(text) => tell(Some(Event::Say(text))),
            None => {
                // It closed its output, so it is about to end, or goes on in silence.
                let failed = (0..20).find_map(|_| {
                    std::thread::sleep(STEP / 4);
                    program.child.try_wait().ok().flatten()
                });
                if failed.is_some_and(|f| !f.success()) {
                    say(&e.name, &program.problem());
                }
            }
        }
        // Whatever else it prints goes nowhere, but it must not get stuck on it.
        program.lines.iter().for_each(drop);
        let _ = program.child.wait();
    });
}

/// Starts one that prints a list, whose lines are sent as items of `scan`. It ends with `close_list`.
pub fn start_list(e: Arc<Extension>, scan: u32, input: String, found: Sender<(u32, Vec<MenuItem>)>, message: u32) {
    let ui_thread = {
        let mut s = state();
        s.lines = vec![];
        s.ui_thread
    };
    LIST.store(scan, Relaxed);
    BUSY.store(true, Relaxed);
    std::thread::spawn(move || {
        let result = fill_list(&e, scan, input, |items| {
            let _ = found.send((scan, items));
            let _ = unsafe { PostThreadMessageW(ui_thread, message, WPARAM(0), LPARAM(0)) };
        });
        if let Err(why) = result {
            if LIST.load(Relaxed) == scan {
                say(&e.name, &why);
            }
        }
    });
}

fn fill_list(e: &Extension, scan: u32, input: String, send: impl Fn(Vec<MenuItem>)) -> Result<(), String> {
    let is_open = || LIST.load(Relaxed) == scan;
    let result = (|| {
        let mut program = Program::start(e, e.command.as_ref().ok_or("it has no command")?, "start", input, true)?;
        let (mut count, mut ended) = (0, false);
        while !ended && count < MAX_LINES && is_open() {
            let mut lines = vec![];
            let until = Instant::now() + STEP;
            while count + lines.len() < MAX_LINES {
                match program.lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(line) => lines.extend(Line::parse(&line, e.shows)),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        ended = true;
                        break;
                    }
                }
            }
            if lines.is_empty() {
                continue;
            }
            let mut s = state();
            if !is_open() {
                break;
            }
            let items = lines.iter().enumerate().map(|(i, l)| MenuItem { path: l.text.clone(), run: Run::Line(count + i) }).collect();
            count += lines.len();
            s.lines.extend(lines);
            drop(s);
            send(items);
        }
        let failed = ended && count == 0 && program.child.wait().is_ok_and(|s| !s.success());
        if failed { Err(program.problem()) } else { Ok(()) }
    })();
    if is_open() {
        BUSY.store(false, Relaxed);
        send(vec![]); // shows that it is done
    }
    result
}

/// The list is gone, and so is the program that fills it.
pub fn close_list() {
    if LIST.swap(0, Relaxed) != 0 {
        state().lines = vec![];
    }
}

/// A program that runs, and what it prints.
struct Program {
    child: Child,
    lines: Receiver<String>,
    errors: Receiver<String>,
    /// Ends the program and all it started when it goes. None if it may go on.
    job: Option<Owned<HANDLE>>,
}

impl Program {
    fn start(e: &Extension, command: &[String], why: &str, input: String, ends: bool) -> Result<Self, String> {
        let (folder, allowed) = {
            let s = state();
            (s.folder.join(&e.id), s.allowed.clone())
        };
        // Right before each start, as the files can change at any time.
        if !read_allowed(&allowed).has(&e.id, &checksum(&folder)?) {
            return Err(NOT_ALLOWED.into());
        }
        let (program, arguments) = command.split_first().ok_or("there is no program")?;
        let own = folder.join(program);
        let mut child = Command::new(if own.is_file() { own.as_os_str() } else { program.as_ref() })
            .args(arguments)
            .current_dir(&folder)
            .env("WJUMP", why)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map_err(|e| if e.kind() == io::ErrorKind::NotFound { format!("{program} is not on this computer") } else { e.to_string() })?;
        let job = if ends { job_for(&child).ok() } else { None };
        if let Some(mut stdin) = child.stdin.take() {
            // It may never read it.
            std::thread::spawn(move || stdin.write_all(input.as_bytes()));
        }
        let (lines, errors) = (lines_of(child.stdout.take()), lines_of(child.stderr.take()));
        Ok(Self { child, lines, errors, job })
    }

    /// Why it failed, in its own words if there are any.
    fn problem(&self) -> String {
        let mut said = std::iter::from_fn(|| self.errors.recv_timeout(STEP).ok()).map(|l| clean(&l, 200));
        said.find(|l| !l.is_empty()).unwrap_or("it failed and didn't say why".into())
    }

    /// The time that it and all it started kept the processor busy.
    fn cpu_ms(&self) -> u64 {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = size_of_val(&info) as u32;
        let Some(job) = &self.job else { return 0 };
        let read = unsafe { QueryInformationJobObject(Some(**job), JobObjectBasicAccountingInformation, (&raw mut info).cast(), size, None) };
        read.map_or(0, |_| (info.TotalUserTime + info.TotalKernelTime) as u64 / 10_000)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // Without a job it at least doesn't go on itself.
        if self.job.is_some() {
            let _ = self.child.kill();
        }
    }
}

fn job_for(child: &Child) -> windows::core::Result<Owned<HANDLE>> {
    unsafe {
        let job = Owned::new(CreateJobObjectW(None, None)?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(*job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32)?;
        AssignProcessToJobObject(*job, HANDLE(child.as_raw_handle()))?;
        Ok(job)
    }
}

/// Reads on a thread of its own, which ends when nobody listens or the program is done.
fn lines_of(from: Option<impl Read + Send + 'static>) -> Receiver<String> {
    let (send, lines) = std::sync::mpsc::channel();
    if let Some(from) = from {
        std::thread::spawn(move || {
            let mut from = BufReader::new(from);
            loop {
                let mut line = vec![];
                match from.by_ref().take(LINE_BYTES).read_until(b'\n', &mut line) {
                    Ok(n) if n > 0 => {}
                    _ => return,
                }
                while line.last().is_some_and(|b| matches!(b, b'\n' | b'\r')) {
                    line.pop();
                }
                if send.send(decode(line)).is_err() {
                    return;
                }
            }
        });
    }
    lines
}

/// Most programs write UTF-8, older ones what the console has.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| {
        let bytes = e.into_bytes();
        let mut wide = vec![0u16; bytes.len()];
        let n = unsafe { MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), &bytes, Some(&mut wide)) };
        String::from_utf16_lossy(&wide[..n.max(0) as usize])
    })
}

/// Of all files in the folder, with their names.
fn checksum(folder: &Path) -> Result<String, String> {
    let (mut files, mut folders) = (vec![], vec![folder.to_path_buf()]);
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(next).map_err(|e| e.to_string())?.flatten() {
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            match kind {
                _ if kind.is_symlink() => return Err("its folder has a link in it, so changes could not be noticed".into()),
                _ if kind.is_dir() => folders.push(entry.path()),
                _ => files.push(entry.path()),
            }
            if files.len() + folders.len() > MAX_FILES {
                return Err(format!("its folder has more than {MAX_FILES} files"));
            }
        }
    }
    files.sort();
    let (mut all, mut size) = (vec![], 0);
    for file in files {
        size += file.metadata().map_or(0, |m| m.len());
        if size > MAX_BYTES {
            return Err(format!("its folder has more than {} MB", MAX_BYTES / 1_000_000));
        }
        let (name, bytes) = (file.strip_prefix(folder).unwrap_or(&file).to_string_lossy().into_owned(), std::fs::read(&file).map_err(|e| e.to_string())?);
        for part in [name.as_bytes(), &bytes] {
            all.extend((part.len() as u64).to_le_bytes());
            all.extend(part);
        }
    }
    let mut sum = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &all, &mut sum) }.ok().map_err(|e| e.to_string())?;
    Ok(sum.iter().map(|b| format!("{b:02x}")).collect())
}

// The dock

/// Number, text and color of those with something to say.
pub fn on_dock() -> Vec<(usize, String)> {
    let s = state();
    let name = |i: usize| s.all.get(i).map_or("", |e| &e.name);
    let text = |(i, b): &(usize, Bar)| (*i, if b.paused { format!("{} is paused", clean(name(*i), 20)) } else { b.text.clone() });
    s.bars.iter().map(text).filter(|t| !t.1.is_empty()).collect()
}

pub fn tone(index: usize) -> Tone {
    state().bars.iter().find(|b| b.0 == index).map_or(Tone::Usual, |(_, b)| if b.paused { Tone::Warning } else { b.tone })
}

/// Has a paused one tried again. False if it isn't paused.
pub fn go_on(index: usize) -> bool {
    let paused = state().bars.iter_mut().find(|b| b.0 == index).is_some_and(|(_, b)| std::mem::take(&mut b.paused));
    if paused {
        wake();
        tell(None);
    }
    paused
}

/// Nothing runs for the dock while nobody sees it.
pub fn dock_is_seen(seen: bool) {
    let mut now = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if std::mem::replace(&mut *now, seen) != seen && seen {
        WAKE.notify_all();
    }
}

fn is_locked() -> bool {
    let (mut data, mut size) = (windows::core::PWSTR::null(), 0);
    unsafe {
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut data, &mut size).is_err() {
            return false;
        }
        let info = data.0.cast::<WTSINFOEXW>();
        let locked = size as usize >= size_of::<WTSINFOEXW>() && (*info).Level == 1 && (*info).Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32;
        WTSFreeMemory(data.0.cast());
        locked
    }
}

/// Keeps the line of one extension up to date for as long as this set of extensions is used.
fn keep_bar(set: u32, index: usize, e: &Extension) {
    let mut fails = 0;
    let mut next = Instant::now();
    loop {
        // Holding `SEEN`, so nobody can wake us between looking and waiting.
        let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let (current, paused) = {
                let s = state();
                (s.set, s.bars.iter().any(|b| b.0 == index && b.1.paused))
            };
            if current != set {
                return;
            }
            if !paused && fails >= TRIES {
                (fails, next) = (0, Instant::now());
            }
            let left = next.saturating_duration_since(Instant::now());
            seen = if paused || !*seen {
                WAKE.wait(seen).unwrap_or_else(PoisonError::into_inner)
            } else if !left.is_zero() {
                WAKE.wait_timeout(seen, left).unwrap_or_else(PoisonError::into_inner).0
            } else if is_locked() {
                WAKE.wait_timeout(seen, LOCKED).unwrap_or_else(PoisonError::into_inner).0
            } else {
                break;
            };
        }
        drop(seen);
        let started = Instant::now();
        let result = run_bar(e);
        let ms = started.elapsed().as_millis() as u64;
        next = started + Duration::from_secs(e.every as u64);
        let mut s = state();
        if s.set != set {
            return;
        }
        let Some((_, bar)) = s.bars.iter_mut().find(|b| b.0 == index) else { return };
        let before = (bar.text.clone(), bar.tone, bar.paused);
        bar.runs += 1;
        bar.ms += ms;
        match result {
            Ok((line, cpu_ms)) => {
                fails = 0;
                bar.cpu_ms += cpu_ms;
                (bar.text, bar.tone) = bar_line(&line);
            }
            Err(_) => {
                fails += 1;
                bar.paused = fails >= TRIES;
            }
        }
        let changed = before != (bar.text.clone(), bar.tone, bar.paused);
        // Often at first, then rarely.
        let costs = bar.runs.is_power_of_two().then(|| (s.costs.clone(), costs(&s)));
        drop(s);
        if let Some((file, text)) = costs {
            let _ = std::fs::write(file, text);
        }
        if changed {
            tell(None);
        }
    }
}

/// Its first line, which can be empty, and how long it kept the processor busy.
fn run_bar(e: &Extension) -> Result<(String, u64), String> {
    let mut program = Program::start(e, e.bar.as_ref().ok_or("it has no bar")?, "bar", String::new(), true)?;
    let until = Instant::now() + BAR_MS;
    let first = program.lines.recv_timeout(BAR_MS);
    if first == Err(RecvTimeoutError::Timeout) {
        return Err("it takes too long".into());
    }
    while Instant::now() < until {
        if let Ok(Some(status)) = program.child.try_wait() {
            return if status.success() { Ok((first.unwrap_or_default(), program.cpu_ms())) } else { Err(program.problem()) };
        }
        std::thread::sleep(STEP / 4);
    }
    Err("it takes too long".into())
}

fn costs(s: &State) -> String {
    let one = |(i, b): &(usize, Bar)| s.all.get(*i).map(|e| format!("{} {} {} {}\n", b.runs, b.ms / b.runs.max(1), b.cpu_ms / b.runs.max(1), e.id));
    s.bars.iter().filter_map(one).collect()
}

// The settings

/// For the settings window, each on a line: folder, name, state, checksum, what it runs, what it cost, whether it can be started.
pub fn overview(config: &Path) -> String {
    let (folder, allowed) = (folder(config), read_allowed(&allowed_file(config)));
    let costs = std::fs::read_to_string(costs_file(config)).unwrap_or_default();
    let line = |id: String| {
        let sum = checksum(&folder.join(&id));
        let (name, state, runs, can_start) = match (read(&folder, &id), sum.clone()) {
            (Err(why), _) | (_, Err(why)) => (id.clone(), format!("broken: {why}"), String::new(), false),
            (Ok(e), Ok(sum)) => {
                let state = if allowed.has(&id, &sum) { "on" } else if allowed.knows(&id) { "changed" } else { "new" };
                let bar = e.bar.iter().map(|b| format!("{} (every {} s, on the dock)", b.join(" "), e.every));
                let runs: Vec<_> = e.command.iter().map(|c| c.join(" ")).chain(bar).collect();
                (e.name, state.into(), runs.join("  and  "), e.command.is_some())
            }
        };
        let cost = costs.lines().find_map(|l| {
            let mut parts = l.splitn(4, ' ');
            let [runs, ms, cpu] = [parts.next()?, parts.next()?, parts.next()?];
            (parts.next()? == id).then(|| format!("On the dock a run takes {ms} ms, {cpu} ms of it for the processor ({runs} runs counted)"))
        });
        let fields = [id, name, state, sum.unwrap_or_default(), runs, cost.unwrap_or_default(), can_start.to_string()];
        fields.map(|f| f.replace(char::is_control, " ")).join("\t")
    };
    ids(&folder).into_iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Allows an extension as it was when the user saw it, or no longer.
pub fn allow(config: &Path, id: &str, sum: Option<&str>) -> io::Result<()> {
    let path = allowed_file(config);
    let mut allowed = read_allowed(&path);
    allowed.set(id, sum);
    std::fs::write(path, allowed.to_string())
}

/// Come with wJump, to be copied and changed: folder, what it is, files.
type Example = (&'static str, &'static str, &'static [(&'static str, &'static str)]);
macro_rules! files {
    ($id:literal: $($file:literal),*) => { &[$(($file, include_str!(concat!("../extensions/", $id, "/", $file)))),*] };
}
pub const EXAMPLES: &[Example] = &[
    ("processes", "Close a process", files!("processes": "extension.ini", "processes.ps1")),
    ("awake", "Keep the PC awake", files!("awake": "extension.ini", "awake.ps1", "bar.cmd")),
    ("github", "GitHub notifications", files!("github": "extension.ini", "github.ps1", "bar.ps1")),
    ("claude", "Sessions of Claude Code", files!("claude": "extension.ini", "claude.ps1")),
];

/// Copies an example into the folder. Never over something that is there.
pub fn add_example(config: &Path, id: &str) -> io::Result<()> {
    let Some((_, _, files)) = EXAMPLES.iter().find(|e| e.0 == id) else { return Ok(()) };
    let folder = folder(config);
    std::fs::create_dir_all(&folder)?;
    std::fs::create_dir(folder.join(id))?;
    files.iter().try_for_each(|(name, text)| std::fs::write(folder.join(id).join(name), text.replace("\r\n", "\n").replace('\n', "\r\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_changes_the_checksum() {
        let folder = std::env::temp_dir().join(format!("wjump-checksum-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        let first = checksum(&folder).unwrap();
        assert_eq!((first.len(), checksum(&folder).unwrap()), (64, first.clone()));
        std::fs::write(folder.join("sub/b.txt"), "").unwrap();
        let second = checksum(&folder).unwrap();
        assert_ne!(second, first);
        std::fs::write(folder.join("a.txt"), "two").unwrap();
        assert_ne!(checksum(&folder).unwrap(), second);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// All in one, as there is only one set of extensions.
    #[test]
    fn programs_run_and_are_stopped() {
        let folder = std::env::temp_dir().join(format!("wjump-extensions-{}", std::process::id()));
        let config = folder.join("config.ini");
        let add = |id: &str, ini: &str, script: &str| {
            let own = folder.join("extensions").join(id);
            std::fs::create_dir_all(&own).unwrap();
            std::fs::write(own.join(extension::FILE), ini).unwrap();
            std::fs::write(own.join("go.cmd"), script).unwrap();
        };
        add("changes", "command = go.cmd\nshows = list", "@echo first");
        add("echo", "command = findstr \"^\"\nshows = list\ninput = typed", "");
        add("fails", "command = go.cmd\nshows = list", "@echo it is broken>&2\r\n@exit 3");
        add("hangs", "command = go.cmd\nshows = list", "@echo one\r\n@ping -n 60 127.0.0.1 >nul\r\n@echo two");
        add("long", "command = go.cmd\nshows = list", "@for /L %%i in (1,1,10500) do @echo line %%i");
        add("missing", "command = no-such-program.exe\nshows = list", "");
        add("new", "command = go.cmd\nshows = list", "@echo never");
        for line in overview(&config).lines() {
            let fields: Vec<_> = line.split('\t').collect();
            assert_eq!(fields[2], "new");
            if fields[0] != "new" {
                allow(&config, fields[0], Some(fields[3])).unwrap();
            }
        }
        load(&config, false, 0);
        let until = Instant::now() + Duration::from_secs(5);
        while state().all.is_empty() && Instant::now() < until {
            std::thread::sleep(STEP);
        }
        assert_eq!(find("new"), None, "it was not allowed");
        // The lines of one, and why it failed.
        let run = |id: &str, input: &str| {
            LIST.store(1, Relaxed);
            let lines = Mutex::new(vec![]);
            let result = fill_list(&get(find(id).unwrap()).unwrap(), 1, input.into(), |items| lines.lock().unwrap().extend(items.into_iter().map(|i| i.path)));
            (lines.into_inner().unwrap(), result)
        };
        assert_eq!(run("echo", "\"a\" & b | c"), (vec!["\"a\" & b | c".into()], Ok(())), "it is never part of a command");
        assert_eq!(run("fails", ""), (vec![], Err("it is broken".into())));
        assert_eq!(run("missing", "").1, Err("no-such-program.exe is not on this computer".into()));
        let (lines, _) = run("long", "");
        assert_eq!((lines.len(), lines[MAX_LINES - 1].as_str()), (MAX_LINES, "line 10000"));
        assert_eq!(run("changes", "").0, ["first"]);
        add("changes", "command = go.cmd\nshows = list", "@echo second");
        assert_eq!(run("changes", ""), (vec![], Err(NOT_ALLOWED.into())));
        // The list closes while the program and one that it started go on.
        let started = Instant::now();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(600));
            close_list();
        });
        assert_eq!(run("hangs", "").0, ["one"]);
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(300));
        std::fs::remove_dir_all(&folder).expect("nothing uses the folder any more");
    }

    #[test]
    fn the_examples_can_be_read() {
        for (id, name, files) in EXAMPLES {
            let e = Extension::parse(id, files[0].1).unwrap();
            assert_eq!((files[0].0, e.name.as_str()), (extension::FILE, *name));
        }
    }
}
