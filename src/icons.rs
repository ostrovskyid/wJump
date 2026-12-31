//! Small icons of apps for our lists. Read on a thread of its own and then kept, so no list waits for one:
//! until an icon is there, its place stays empty. The app itself is never asked, it could hang.

use crate::canvas::Image;
use crate::{apps, desktop, tray_icons};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

/// Posted to the UI thread when icons were found.
pub const MSG_ICONS: u32 = WM_APP + 13;
/// More than anybody has windows open. Then all is forgotten, as closed windows are never taken out.
const MOST: usize = 500;

const SETTINGS: &str = "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";

/// Whose icon it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Of {
    /// With its process, as Windows gives the number of a closed window to a new one.
    Window(isize, u32),
    /// wJump itself.
    Ours,
    /// By its number in `apps`.
    App(usize),
    /// Windows' settings.
    Settings,
    /// Of the app that has an icon with this name next to the clock.
    Tray(&'static str),
}

impl Of {
    /// The names are kept forever, but there are only as many as the user picks.
    pub fn tray(name: &str) -> Self {
        static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let mut names = NAMES.lock().unwrap();
        let known = names.get(name).copied();
        Self::Tray(known.unwrap_or_else(|| {
            let name = Box::leak(name.to_string().into_boxed_str());
            names.insert(name);
            name
        }))
    }

    pub fn window(id: isize) -> Self {
        Self::Window(id, desktop::process_id(HWND(id as _)))
    }
}

/// The size in pixels belongs to it: screens can have different scaling.
type Wanted = (Of, i32);
type Read = (Wanted, Arc<Image>);

pub struct Icons {
    jobs: Sender<Wanted>,
    found: Receiver<Read>,
    /// None while it is being looked for, and if there is none.
    known: RefCell<HashMap<Wanted, Option<Arc<Image>>>>,
}

impl Icons {
    pub fn start(ui_thread: u32) -> Self {
        let (jobs, work) = channel();
        let (done, found) = channel();
        std::thread::spawn(move || run(work, done, ui_thread));
        Self { jobs, found, known: RefCell::default() }
    }

    /// The icon if it is known. Otherwise it is looked for, and `MSG_ICONS` tells when it is there.
    pub fn get(&self, of: Of, size: i32) -> Option<Arc<Image>> {
        let mut known = self.known.borrow_mut();
        if known.len() > MOST {
            known.clear();
        }
        known.entry((of, size)).or_insert_with(|| {
            let _ = self.jobs.send((of, size));
            None
        }).clone()
    }

    /// Takes in what was found. True if there was anything.
    pub fn take_found(&self) -> bool {
        let mut any = false;
        for (wanted, image) in self.found.try_iter() {
            self.known.borrow_mut().insert(wanted, Some(image));
            any = true;
        }
        any
    }
}

fn run(work: Receiver<Wanted>, done: Sender<Read>, ui_thread: u32) {
    // Several windows of an app have the same icon.
    let mut read: HashMap<(HSTRING, i32), Option<Arc<Image>>> = HashMap::new();
    // What the shell needs for it are a few MB, so not before there is something to do.
    let mut ready = false;
    while let Ok((of, size)) = work.recv() {
        ready = ready || unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let image = sources(of).into_iter().find_map(|source| {
            read.entry((source, size)).or_insert_with_key(|(source, size)| image_of(source, *size).ok().map(Arc::new)).clone()
        });
        let Some(image) = image else { continue };
        if done.send(((of, size), image)).is_err() {
            return;
        }
        let _ = unsafe { PostThreadMessageW(ui_thread, MSG_ICONS, WPARAM(0), LPARAM(0)) };
    }
}

/// Where the shell may have the icon, the best first. Apps from the Store and web apps share a program with others,
/// so only their id leads to the right one.
fn sources(of: Of) -> Vec<HSTRING> {
    let program = match of {
        Of::Window(id, _) => {
            let hwnd = HWND(id as _);
            let ids = desktop::app_ids(hwnd).into_iter().map(|id| format!("shell:AppsFolder\\{id}"));
            return ids.chain(desktop::program(hwnd)).map(HSTRING::from).collect();
        }
        Of::App(index) => return apps::get(index).map(|a| HSTRING::from(format!("shell:AppsFolder\\{}", a.id))).into_iter().collect(),
        Of::Tray(name) => return tray_icons::program(name).map(HSTRING::from).into_iter().collect(),
        Of::Settings => return vec![HSTRING::from(SETTINGS)],
        Of::Ours => std::env::current_exe(),
    };
    program.iter().map(|p| HSTRING::from(p.as_path())).collect()
}

fn image_of(source: &HSTRING, size: i32) -> Result<Image> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(source, None)?;
        let bitmap = item.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY)?;
        let image = pixels_of(bitmap);
        let _ = DeleteObject(bitmap.into());
        image.ok_or_else(windows::core::Error::from_thread)
    }
}

unsafe fn pixels_of(bitmap: HBITMAP) -> Option<Image> {
    let mut about = BITMAP::default();
    if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut about as *mut _ as _)) == 0 {
        return None;
    }
    let (width, height) = (about.bmWidth, about.bmHeight.abs());
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height, // the top row first
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    let mut pixels = vec![0u32; width as usize * height as usize];
    let dc = GetDC(None);
    let rows = GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    (rows == height).then(|| Image::new(pixels, width))
}
