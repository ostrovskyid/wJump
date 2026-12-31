//! Measures what `load.rs` shows. The two numbers for the dock take some microseconds; the list with the apps looks at every
//! process, so that is on a thread, and only while the list is showing. Names of apps never go to the log.

use crate::load::{self, App, Line, Process, Times};
use crate::{apps, desktop};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

/// The list was measured again: see `Host::found`.
pub const MSG_LOAD: u32 = WM_APP + 16;
/// The first numbers should be there at once, but less would say nothing.
const FIRST: Duration = Duration::from_millis(250);
const AGAIN: Duration = Duration::from_millis(1500);

fn number(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

pub fn times() -> Times {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
    // That of the kernel has the idle time in it.
    Times { idle: number(idle), all: number(kernel) + number(user) }
}

fn memory() -> MEMORYSTATUSEX {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    m
}

/// For the dock.
#[derive(Default)]
pub struct Meter {
    before: Times,
    /// Processor and memory in percent.
    pub now: Option<(u8, u8)>,
}

impl Meter {
    /// The first look only starts to measure.
    pub fn look(&mut self) {
        let times = times();
        let before = std::mem::replace(&mut self.before, times);
        self.now = (before != Times::default()).then(|| (load::processor(before, times), memory().dwMemoryLoad.min(99) as u8));
    }
}

type Found = (Vec<Line>, Vec<App>);

/// Measures until it is dropped.
pub struct Host {
    found: Receiver<Found>,
    _stop: Sender<()>,
}

impl Host {
    pub fn new(ui_thread: u32) -> Self {
        let (tell, found) = channel();
        let (stop, stopped) = channel();
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            measure(&tell, &stopped, ui_thread);
            CoUninitialize();
        });
        Self { found, _stop: stop }
    }

    /// The last that was measured.
    pub fn found(&self) -> Option<Found> {
        self.found.try_iter().last()
    }
}

fn measure(tell: &Sender<Found>, stopped: &Receiver<()>, ui_thread: u32) {
    let mut names: HashMap<String, String> = HashMap::new();
    let (mut before, mut traffic, mut since) = (times(), network(), Instant::now());
    let mut spent: HashMap<u32, u64> = processes().into_iter().map(|p| (p.id, p.time)).collect();
    let mut wait = FIRST;
    while stopped.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
        wait = AGAIN;
        let (now, all) = (times(), processes());
        let new_spent = all.iter().map(|p| (p.id, p.time)).collect();
        let m = memory();
        let mut apps = load::heaviest(&spent, all, now.all - before.all, m.ullTotalPhys);
        for app in &mut apps {
            app.name = names.entry(app.program.clone()).or_insert_with(|| apps::name_of_program(&app.program)).clone();
        }
        let bytes = network();
        let took = since.elapsed().as_secs_f64();
        let each = |new: u64, old: u64| load::size((new.saturating_sub(old) as f64 / took) as u64);
        let percent = load::processor(before, now);
        let line = |text: String, percent: u8| Line { text, note: format!("{percent}%"), percent: Some(percent) };
        let used = load::size(m.ullTotalPhys - m.ullAvailPhys);
        let mut lines = vec![
            line("Processor".into(), percent),
            line(format!("Memory, {used} of {}", load::size(m.ullTotalPhys)), m.dwMemoryLoad.min(100) as u8),
        ];
        let (mut free, mut size) = (0, 0);
        if unsafe { GetDiskFreeSpaceExW(w!("C:\\"), None, Some(&mut size), Some(&mut free)) }.is_ok() && size > 0 {
            lines.push(line(format!("Disk C, {} GB free", free >> 30), ((size - free) * 100 / size) as u8));
        }
        let note = format!("in {}/s   out {}/s", each(bytes.0, traffic.0), each(bytes.1, traffic.1));
        lines.push(Line { text: "Network".into(), note, percent: None });
        let battery = crate::controls_host::battery();
        if !battery.is_empty() {
            lines.push(Line { text: battery, note: String::new(), percent: None });
        }
        (before, spent, traffic, since) = (now, new_spent, bytes, Instant::now());
        if tell.send((lines, apps)).is_err() {
            return;
        }
        let _ = unsafe { PostThreadMessageW(ui_thread, MSG_LOAD, WPARAM(0), LPARAM(0)) };
    }
}

/// Those that Windows lets us ask about, which leaves out only some of its own.
fn processes() -> Vec<Process> {
    let mut all = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more {
            let id = entry.th32ProcessID;
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let file = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
            if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) {
                let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
                let _ = GetProcessTimes(process, &mut created, &mut ended, &mut kernel, &mut user);
                let program = file.strip_suffix(".exe").unwrap_or(&file).to_string();
                all.push(Process { id, program, time: number(kernel) + number(user), memory: memory_of(process) });
                let _ = CloseHandle(process);
            }
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
    }
    all
}

/// What only this process uses, as the Task Manager shows it. Older versions of Windows only tell what it uses with others.
unsafe fn memory_of(process: HANDLE) -> u64 {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2::default();
    let to = &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS;
    if K32GetProcessMemoryInfo(process, to, size_of_val(&m) as u32).as_bool() {
        return m.PrivateWorkingSetSize as u64;
    }
    let _ = K32GetProcessMemoryInfo(process, to, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
    m.WorkingSetSize as u64
}

/// Bytes in and out since Windows started, of real network cards.
fn network() -> (u64, u64) {
    /// The first bit says that it is hardware, the second that it only filters what goes through another one.
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 2;
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table) != ERROR_SUCCESS || table.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let real = rows.iter().filter(|r| {
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            r.Type != IF_TYPE_SOFTWARE_LOOPBACK && r.OperStatus == IfOperStatusUp && flags & HARDWARE != 0 && flags & FILTER == 0
        });
        let sum = real.fold((0, 0), |s, r| (s.0 + r.InOctets, s.1 + r.OutOctets));
        FreeMibTable(table as *const _);
        sum
    }
}

/// The windows of a program on this desktop.
pub fn windows_of(program: &str) -> Vec<HWND> {
    desktop::window_list().into_iter().filter(|&h| desktop::app_name(h) == program).collect()
}
