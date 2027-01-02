//! Windows' virtual desktops: which there are, going to one, and taking a window along.

use crate::action;
use std::ffi::c_void;
use std::sync::mpsc::channel;
use std::time::Duration;
use windows::core::{w, Error, IUnknown, Interface, Result, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, E_NOINTERFACE, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IServiceProvider, CLSCTX_INPROC_SERVER,
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";
/// The shell answers in a few milliseconds, unless it hangs.
const ANSWER: Duration = Duration::from_millis(1000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Left,
    Right,
    /// Counted from 0.
    Number(usize),
}

pub struct Desktops {
    ids: Vec<GUID>,
    pub current: usize,
}

impl Desktops {
    /// Windows keeps the list in the registry, which is fast to read and never waits for the shell.
    pub fn read() -> Self {
        Self::parse(&value(w!("VirtualDesktopIDs")), &value(w!("CurrentVirtualDesktop")))
    }

    fn parse(ids: &[u8], current: &[u8]) -> Self {
        let ids: Vec<_> = ids.as_chunks::<16>().0.iter().map(guid).collect();
        let current = current.as_chunks::<16>().0.first().map(guid);
        let current = ids.iter().position(|&id| Some(id) == current).unwrap_or(0);
        Self { ids, current }
    }

    pub fn count(&self) -> usize {
        self.ids.len().max(1) // the list stays empty until a second desktop is made
    }

    pub fn find(&self, to: To) -> Option<usize> {
        let wanted = match to {
            To::Left => self.current.checked_sub(1)?,
            To::Right => self.current + 1,
            To::Number(n) => n,
        };
        (wanted < self.count()).then_some(wanted)
    }

    pub fn name(&self, index: usize) -> String {
        let given = self.ids.get(index).map(|id| {
            let path = HSTRING::from(format!(r"{KEY}\Desktops\{{{id:?}}}"));
            let mut text = [0u16; 100];
            let mut size = size_of_val(&text) as u32;
            let out = Some(text.as_mut_ptr().cast::<c_void>());
            let read = unsafe {
                RegGetValueW(HKEY_CURRENT_USER, &path, w!("Name"), RRF_RT_REG_SZ, None, out, Some(&mut size))
            };
            let n = if read.is_ok() { text.iter().position(|&c| c == 0).unwrap_or(0) } else { 0 };
            String::from_utf16_lossy(&text[..n])
        });
        given.filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Desktop {}", index + 1))
    }
}

fn guid(b: &[u8; 16]) -> GUID {
    let mut last = [0; 8];
    last.copy_from_slice(&b[8..16]);
    GUID::from_values(
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        last,
    )
}

fn value(name: PCWSTR) -> Vec<u8> {
    let path = HSTRING::from(KEY);
    let mut bytes = vec![0u8; 16 * 64];
    let mut size = bytes.len() as u32;
    let out = Some(bytes.as_mut_ptr().cast::<c_void>());
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &path, name, RRF_RT_REG_BINARY, None, out, Some(&mut size))
    };
    bytes.truncate(if read.is_ok() { size as usize } else { 0 });
    bytes
}

/// Goes to another desktop. Returns what to tell the user if there is none.
pub fn go(to: To) -> Result<Option<&'static str>> {
    let all = Desktops::read();
    let Some(index) = all.find(to) else { return Ok(Some("There is no such desktop")) };
    if index == all.current {
        return Ok(None);
    }
    action::switch_desktop(index > all.current)?;
    // Windows drops a step that comes while it still does the last one, so each waits for that, on a thread of its own.
    if index.abs_diff(all.current) > 1 {
        std::thread::spawn(move || step_on(all.current, index));
    }
    Ok(None)
}

/// The first step is already on its way from `at`. One that gets lost is sent again, as Windows can drop it while the
/// last one still slides in. Stops if the user goes elsewhere.
fn step_on(mut at: usize, to: usize) {
    const LOOK: Duration = Duration::from_millis(10);
    const ARRIVES: u32 = 40;
    const LOST: u32 = 4;
    let mut lost = 0;
    while lost <= LOST {
        for _ in 0..ARRIVES {
            std::thread::sleep(LOOK);
            if Desktops::read().current != at {
                break;
            }
        }
        let now = Desktops::read().current;
        if now == to || now.abs_diff(to) > at.abs_diff(to) {
            return;
        }
        lost += u32::from(now == at);
        at = now;
        if action::switch_desktop(to > now).is_err() {
            return;
        }
    }
}

/// Moves a window to another desktop. Going there is up to the caller.
pub fn move_window(hwnd: HWND, to: To) -> Result<Option<&'static str>> {
    let Some(index) = Desktops::read().find(to) else { return Ok(Some("There is no such desktop")) };
    let window = hwnd.0 as isize;
    let (done, answer) = channel();
    // On a thread of its own: a hanging shell must not block us, and idle memory stays small.
    std::thread::spawn(move || {
        let result = unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().and_then(|_| {
                let result = move_to(HWND(window as _), index as u32);
                CoUninitialize();
                result
            })
        };
        let _ = done.send(result);
    });
    match answer.recv_timeout(ANSWER) {
        Ok(Ok(())) => Ok(None),
        Ok(Err(e)) if e.code() == E_NOINTERFACE => Ok(Some("This version of Windows doesn't let wJump move windows")),
        Ok(Err(e)) => Err(e),
        Err(_) => Ok(Some("Windows is not responding")),
    }
}

/// Windows has no public way to move the window of another app. This is the one its own Task View
/// uses, on Windows 11 24H2 and later. Whenever Microsoft changes these interfaces they get new ids,
/// so on other versions asking for them fails, before anything is called.
unsafe fn move_to(hwnd: HWND, index: u32) -> Result<()> {
    const SHELL: GUID = GUID::from_u128(0xC2F03A33_21F5_47FA_B4BB_156362A2F239);
    const MANAGER: GUID = GUID::from_u128(0xC5E0CDCA_7B6E_41B2_9FC4_D93975CC467B);
    const MANAGER_ID: GUID = GUID::from_u128(0x53F5CA0B_158F_4124_900C_057158060B27);
    const VIEWS_ID: GUID = GUID::from_u128(0x1841C6D7_4F9D_42C0_AF41_8747538F10E5);
    const DESKTOP_ID: GUID = GUID::from_u128(0x3F07F4BE_B107_441A_AF0F_39D82529072C);
    // Positions of the methods, counted from the three every interface starts with.
    const GET_VIEW_FOR_WINDOW: usize = 6;
    const MOVE_VIEW_TO_DESKTOP: usize = 4;
    const GET_DESKTOPS: usize = 7;
    type Raw = *mut c_void;

    let shell: IServiceProvider = CoCreateInstance(&SHELL, None, CLSCTX_LOCAL_SERVER)?;
    let service = |service: &GUID, id: &GUID| {
        out(|p| (Interface::vtable(&shell).QueryService)(shell.as_raw(), service, id, p))
    };
    let manager = service(&MANAGER, &MANAGER_ID)?;
    let views = service(&VIEWS_ID, &VIEWS_ID)?;

    let get_view: unsafe extern "system" fn(Raw, HWND, *mut Raw) -> HRESULT = method(&views, GET_VIEW_FOR_WINDOW);
    let view = out(|p| get_view(views.as_raw(), hwnd, p))?;
    let get_desktops: unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT = method(&manager, GET_DESKTOPS);
    let desktops: IObjectArray = out(|p| get_desktops(manager.as_raw(), p))?.cast()?;
    let desktop = out(|p| (Interface::vtable(&desktops).GetAt)(desktops.as_raw(), index, &DESKTOP_ID, p))?;
    let move_view: unsafe extern "system" fn(Raw, Raw, Raw) -> HRESULT = method(&manager, MOVE_VIEW_TO_DESKTOP);
    move_view(manager.as_raw(), view.as_raw(), desktop.as_raw()).ok()
}

/// Calls something that hands out an object, and takes care of releasing it.
unsafe fn out(call: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<IUnknown> {
    let mut object = std::ptr::null_mut();
    call(&mut object).ok()?;
    if object.is_null() {
        return Err(Error::from(E_FAIL));
    }
    Ok(IUnknown::from_raw(object))
}

/// `F` must be the type of the method at that position.
unsafe fn method<F: Copy>(object: &IUnknown, position: usize) -> F {
    const { assert!(size_of::<F>() == size_of::<*const c_void>()) };
    let table = *(object.as_raw() as *const *const *const c_void);
    std::mem::transmute_copy(&*table.add(position))
}

/// Tells on which desktop windows are. COM must be initialised on this thread.
pub struct Locator {
    manager: IVirtualDesktopManager,
    pub all: Desktops,
}

impl Locator {
    pub fn new() -> Result<Self> {
        let manager = unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER)? };
        Ok(Self { manager, all: Desktops::read() })
    }

    /// None for windows that are on no desktop, such as suspended apps.
    pub fn desktop_of(&self, hwnd: HWND) -> Option<usize> {
        let id = unsafe { self.manager.GetWindowDesktopId(hwnd) }.ok()?;
        self.all.ids.iter().position(|&d| d == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn the_list_is_read_and_searched() {
        let bytes: Vec<u8> = (0..48).collect();
        let all = Desktops::parse(&bytes, &bytes[16..32]);
        assert_eq!((all.count(), all.current), (3, 1));
        assert_eq!((all.find(To::Left), all.find(To::Right)), (Some(0), Some(2)));
        assert_eq!((all.find(To::Number(2)), all.find(To::Number(3))), (Some(2), None));
        assert_eq!(format!("{:?}", all.ids[0]), "03020100-0504-0706-0809-0A0B0C0D0E0F");
        let single = Desktops::parse(&[], &[]);
        assert_eq!((single.count(), single.find(To::Left), single.find(To::Right)), (1, None, None));
    }

    /// Uses the real shell: `cargo test -- --ignored`. Moves only a window of its own, for a moment.
    #[test]
    #[ignore = "needs a second virtual desktop"]
    fn a_window_really_moves() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            let hwnd =
                CreateWindowExW(WS_EX_APPWINDOW, w!("STATIC"), w!("wJump move test"), style, 50, 50, 300, 200, None, None, None, None)
                    .unwrap();
            let pump = |ms: u64| {
                let start = std::time::Instant::now();
                let mut msg = MSG::default();
                while start.elapsed() < Duration::from_millis(ms) {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            pump(700); // until the shell knows the window
            let place = Locator::new().unwrap();
            let here = place.desktop_of(hwnd).expect("on a desktop");
            let there = (0..place.all.count()).find(|&i| i != here).expect("a second desktop");
            for wanted in [there, here] {
                assert_eq!(move_window(hwnd, To::Number(wanted)).unwrap(), None);
                pump(200);
                assert_eq!(place.desktop_of(hwnd), Some(wanted));
            }
            assert_eq!(Desktops::read().current, place.all.current, "the user stays where they are");
            DestroyWindow(hwnd).unwrap();
        }
    }
}
