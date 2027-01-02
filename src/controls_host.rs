//! Reads and sets what the control panel shows. On threads of its own, as screens and radios take their time.
//! They end with the panel. Names of apps never go to the log.

use crate::controls::{Control, Value, What};
use crate::signs::Battery;
use crate::{apps, desktop, night_light};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::{s, w, IUnknown, IUnknown_Vtbl, Interface, Result, BSTR, GUID, HRESULT, HSTRING, PCWSTR, PWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::WindowsAndMessaging::{
    PostThreadMessageW, SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_APP, WM_SETTINGCHANGE,
};

/// More lines were read: see `Host::found`.
pub const MSG_CONTROLS: u32 = WM_APP + 15;

const THEME: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
/// What the driver of a laptop's screen understands, from ntddvdeo.h.
const QUERY_BRIGHTNESS: u32 = 0x230498;
const SET_BRIGHTNESS: u32 = 0x23049C;
/// For both with the battery and without.
const ALWAYS: u8 = 3;

type Order = (What, Value);

/// There while the panel is showing.
pub struct Host {
    found: Receiver<Vec<Control>>,
    sound: Sender<Order>,
    apps: Sender<Order>,
    devices: Sender<Order>,
}

impl Host {
    pub fn new(ui_thread: u32) -> Self {
        let (tell, found) = channel();
        let (sound, sound_orders) = channel();
        let (apps, app_orders) = channel();
        let (devices, device_orders) = channel();
        let tells = [tell.clone(), tell.clone(), tell].map(|t| Tell(t, ui_thread));
        let [first, second, third] = tells;
        in_background(move || work_on_sound(&first, sound_orders));
        // The names of apps can take a second, and the volume must not wait for them.
        in_background(move || work_on_apps(&second, app_orders));
        in_background(move || work_on_devices(&third, device_orders));
        Self { found, sound, apps, devices }
    }

    /// What was read since the last time.
    pub fn found(&self) -> Vec<Control> {
        self.found.try_iter().flatten().collect()
    }

    pub fn set(&self, what: What, value: Value) {
        if what == What::Output {
            // The apps have a volume for each output.
            let _ = self.sound.send((what, value));
            let _ = self.apps.send((what, value));
            return;
        }
        let to = match what {
            What::Volume | What::Microphone => &self.sound,
            What::App(_) => &self.apps,
            _ => &self.devices,
        };
        let _ = to.send((what, value));
    }
}

fn in_background(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        work();
        CoUninitialize();
    });
}

struct Tell(Sender<Vec<Control>>, u32);

impl Tell {
    fn that(&self, found: Vec<Control>) {
        // If the panel is closed already, nobody wants to know.
        if !found.is_empty() && self.0.send(found).is_ok() {
            let _ = unsafe { PostThreadMessageW(self.1, MSG_CONTROLS, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// Does what is asked until the panel is closed. Of several changes to the same line only the last one counts, so a held key
/// never gets ahead of a slow screen.
fn obey(orders: Receiver<Order>, mut set: impl FnMut(What, Value)) {
    while let Ok(first) = orders.recv() {
        let mut all = vec![first];
        for (what, value) in orders.try_iter() {
            match all.iter_mut().find(|o| o.0 == what) {
                Some(order) => order.1 = value,
                None => all.push((what, value)),
            }
        }
        all.into_iter().for_each(|(what, value)| set(what, value));
    }
}

fn level(at: f32, muted: bool) -> Value {
    Value::Level { at: (at * 100.0).round().clamp(0.0, 100.0) as u8, muted }
}

/// The speakers or the microphone that is in use.
pub fn device(flow: EDataFlow) -> Option<IMMDevice> {
    unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?.GetDefaultAudioEndpoint(flow, eMultimedia).ok() }
}

fn work_on_sound(tell: &Tell, orders: Receiver<Order>) {
    let volume = |flow| unsafe { device(flow)?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok() };
    let read = |v: &Option<IAudioEndpointVolume>| unsafe {
        let v = v.as_ref()?;
        Some(level(v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool()))
    };
    let (mut speaker, microphone) = (volume(eRender), volume(eCapture));
    let outputs = outputs();
    let mut found = vec![];
    found.extend(read(&speaker).map(|v| Control::new(What::Volume, "Volume", v)));
    found.extend(read(&microphone).map(|v| Control::new(What::Microphone, "Microphone", v)));
    found.extend([
        Control::new(What::Play, "Play or pause", Value::Button),
        match outputs.iter().position(|o| o.2) {
            Some(at) if outputs.len() > 1 => Control::choice(What::Output, "Sound output", at, outputs.iter().map(|o| o.1.clone()).collect()),
            _ => Control::new(What::Output, "Sound output", Value::Page("ms-settings:sound")),
        },
        Control::new(What::NightLight, "Night light", night_light().map_or(Value::Page("ms-settings:nightlight"), Value::Switch)),
        Control::new(What::Screenshot, "Screenshot", Value::Page("ms-screenclip:")),
        Control::new(What::Color, "Pick color", Value::Color),
        Control::new(What::Cast, "Cast", Value::Page("ms-settings-connectabledevices:devicediscovery")),
        Control::new(What::Accessibility, "Accessibility", Value::Page("ms-settings:easeofaccess")),
    ]);
    found.extend(is_dark().map(|on| Control::new(What::Dark, "Dark mode", Value::Switch(on))));
    tell.that(found);

    obey(orders, |what, value| unsafe {
        if let (What::Output, Value::Choice(at, _)) = (what, value) {
            if outputs.get(at as usize).is_some_and(|o| use_output(&o.0)) {
                speaker = volume(eRender);
                tell.that(read(&speaker).map(|v| Control::new(What::Volume, "Volume", v)).into_iter().collect());
            }
        }
        let Value::Level { at, muted } = value else { return };
        if let Some(v) = if what == What::Volume { &speaker } else { &microphone } {
            let _ = v.SetMasterVolumeLevelScalar(at as f32 / 100.0, std::ptr::null());
            let _ = v.SetMute(muted, std::ptr::null());
        }
    });
}

fn work_on_apps(tell: &Tell, orders: Receiver<Order>) {
    let read = || {
        let apps = device(eRender).and_then(|s| apps_with_sound(&s).ok()).unwrap_or_default();
        let lines = apps.iter().enumerate().filter_map(|(i, (name, sessions))| unsafe {
            let one = sessions.first()?;
            Some(Control::new(What::App(i), name, level(one.GetMasterVolume().ok()?, one.GetMute().ok()?.as_bool())))
        });
        tell.that(lines.collect());
        apps
    };
    let mut apps = read();
    obey(orders, |what, value| unsafe {
        if what == What::Output {
            // The apps need a moment to follow.
            std::thread::sleep(std::time::Duration::from_millis(500));
            apps = read();
        }
        let (What::App(i), Value::Level { at, muted }) = (what, value) else { return };
        for s in apps.get(i).iter().flat_map(|a| &a.1) {
            let _ = s.SetMasterVolume(at as f32 / 100.0, std::ptr::null());
            let _ = s.SetMute(muted, std::ptr::null());
        }
    });
}

/// Every app that may use the speakers and that the user knows of, with all its volumes: a browser can have several.
fn apps_with_sound(speakers: &IMMDevice) -> Result<Vec<(String, Vec<ISimpleAudioVolume>)>> {
    let mut all: Vec<(String, Vec<ISimpleAudioVolume>)> = vec![];
    // Those that play now, or are not as loud as they could be.
    let mut matter: Vec<String> = vec![String::new()];
    unsafe {
        let sessions = speakers.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
        for i in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            if session.GetState() == Ok(AudioSessionStateExpired) {
                continue;
            }
            let program = if session.IsSystemSoundsSession() == S_OK {
                String::new()
            } else {
                match session.GetProcessId().ok().and_then(desktop::program_name) {
                    Some(name) if !name.is_empty() => name,
                    _ => continue,
                }
            };
            let Ok(volume) = session.cast::<ISimpleAudioVolume>() else { continue };
            let is_changed = volume.GetMute().is_ok_and(|m| m.as_bool()) || volume.GetMasterVolume().is_ok_and(|v| v < 0.995);
            if is_changed || session.GetState() == Ok(AudioSessionStateActive) {
                matter.push(program.clone());
            }
            match all.iter_mut().find(|a| a.0 == program) {
                Some(app) => app.1.push(volume),
                None => all.push((program, vec![volume])),
            }
        }
    }
    // The part of an app that plays often has no window, but the same program as one that has.
    let windows: Vec<_> = desktop::window_list().into_iter().map(desktop::app_name).collect();
    all.retain(|a| matter.contains(&a.0) || windows.contains(&a.0));
    for (name, _) in &mut all {
        *name = if name.is_empty() { "System sounds".into() } else { apps::name_of_program(name) };
    }
    Ok(all)
}

fn work_on_devices(tell: &Tell, orders: Receiver<Order>) {
    // These two take a millisecond.
    let quiet = Quiet::new();
    let mut lines: Vec<_> = power_mode().map(|at| Control::choice(What::Power, "Power mode", at.into(), POWER_NAMES.map(String::from).into())).into_iter().collect();
    lines.extend(quiet.as_ref().and_then(Quiet::is_on).map(|on| Control::new(What::Quiet, "Quiet", Value::Switch(on))));
    tell.that(lines);

    let laptop = Laptop::open();
    let at = laptop.as_ref().and_then(Laptop::brightness);
    tell.that(at.map(|at| Control::new(What::Brightness, "Brightness", Value::Level { at, muted: false })).into_iter().collect());

    let radios = radios().unwrap_or_default();
    let lines = radios.iter().filter_map(|(what, radio)| {
        let name = if *what == What::Wifi { "Wi-Fi" } else { "Bluetooth" };
        Some(Control::new(*what, name, Value::Switch(radio.State().ok()? == RadioState::On)))
    });
    tell.that(lines.collect());

    // The slowest: each screen is asked over its cable.
    let screens = Screens::read();
    let lines = screens.0.iter().enumerate().map(|(i, s)| {
        let name = if i == 0 { "Brightness of the other screen".into() } else { format!("Brightness of screen {}", i + 2) };
        Control::new(What::Screen(i), name, Value::Level { at: s.at, muted: false })
    });
    tell.that(lines.collect());

    obey(orders, |what, value| match (what, value) {
        (What::Brightness, Value::Level { at, .. }) => laptop.iter().for_each(|l| l.set(at)),
        (What::Screen(i), Value::Level { at, .. }) => screens.0.get(i).into_iter().for_each(|s| s.set(at)),
        (What::Dark, Value::Switch(on)) => set_dark(on),
        (What::NightLight, Value::Switch(on)) => set_night_light(on),
        (What::Quiet, Value::Switch(on)) => quiet.iter().for_each(|q| q.set(on)),
        (What::Power, Value::Choice(at, _)) => set_power_mode(at),
        (What::Wifi | What::Bluetooth, Value::Switch(on)) => {
            let state = if on { RadioState::On } else { RadioState::Off };
            for (_, radio) in radios.iter().filter(|r| r.0 == what) {
                let _ = radio.SetStateAsync(state).and_then(|a| a.join());
            }
        }
        _ => {}
    });
}

fn radios() -> Result<Vec<(What, Radio)>> {
    Radio::RequestAccessAsync()?.join()?;
    let all = Radio::GetRadiosAsync()?.join()?;
    let one = |radio: Radio| match radio.Kind() {
        Ok(RadioKind::WiFi) => Some((What::Wifi, radio)),
        Ok(RadioKind::Bluetooth) => Some((What::Bluetooth, radio)),
        _ => None,
    };
    let mut found: Vec<(What, Radio)> = all.into_iter().filter_map(one).collect();
    found.sort_by_key(|r| r.0 == What::Bluetooth);
    found.dedup_by_key(|r| r.0);
    Ok(found)
}

/// The screen that belongs to the computer.
struct Laptop(HANDLE);

impl Laptop {
    fn open() -> Option<Self> {
        let access = GENERIC_READ.0 | GENERIC_WRITE.0;
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        unsafe { CreateFileW(w!(r"\\.\LCD"), access, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok().map(Self)
    }

    fn brightness(&self) -> Option<u8> {
        // Which one counts, the one with the battery, and the one without.
        let (mut answer, mut length) = ([0u8; 3], 0);
        let out = Some(answer.as_mut_ptr() as *mut _);
        unsafe { DeviceIoControl(self.0, QUERY_BRIGHTNESS, None, 0, out, 3, Some(&mut length), None) }.ok()?;
        (length == 3).then(|| if answer[0] == 2 { answer[1] } else { answer[2] }.min(100))
    }

    fn set(&self, at: u8) {
        let new = [ALWAYS, at, at];
        let mut length = 0;
        let _ = unsafe { DeviceIoControl(self.0, SET_BRIGHTNESS, Some(new.as_ptr() as *const _), 3, None, 0, Some(&mut length), None) };
    }
}

impl Drop for Laptop {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A screen with a cable. Its own numbers need not go from 0 to 100.
struct Screen {
    handle: HANDLE,
    least: u32,
    most: u32,
    at: u8,
}

struct Screens(Vec<Screen>);

impl Screens {
    fn read() -> Self {
        let mut all = vec![];
        for monitor in desktop::monitors() {
            unsafe {
                let mut count = 0;
                if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).is_err() || count == 0 {
                    continue;
                }
                let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
                if GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical).is_err() {
                    continue;
                }
                for p in physical {
                    // The type is packed, so take a copy.
                    let handle = p.hPhysicalMonitor;
                    let (mut least, mut now, mut most) = (0, 0, 0);
                    if GetMonitorBrightness(handle, &mut least, &mut now, &mut most) != 0 && most > least {
                        let at = (now.saturating_sub(least) * 100 / (most - least)).min(100) as u8;
                        all.push(Screen { handle, least, most, at });
                    } else {
                        let _ = DestroyPhysicalMonitor(handle);
                    }
                }
            }
        }
        Self(all)
    }
}

impl Screen {
    fn set(&self, at: u8) {
        unsafe { SetMonitorBrightness(self.handle, self.least + (self.most - self.least) * at as u32 / 100) };
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = unsafe { DestroyPhysicalMonitor(self.handle) };
    }
}

fn is_dark() -> Option<bool> {
    let (mut light, mut size) = (1u32, 4u32);
    let out = Some(&mut light as *mut _ as *mut _);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, THEME, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, out, Some(&mut size)) };
    read.is_ok().then_some(light == 0)
}

/// For apps and for Windows itself, which then tells all windows as its own settings do.
fn set_dark(on: bool) {
    let light = !on as u32;
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, THEME, name, REG_DWORD.0, Some(&light as *const _ as *const _), 4) };
    }
    let what = LPARAM(w!("ImmersiveColorSet").as_ptr() as isize);
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), what, SMTO_ABORTIFHUNG, 200, None) };
}

const POWER_NAMES: [&str; 3] = ["Saves energy", "Balanced", "Fast"];
/// What Windows 11 calls best efficiency, balanced and best performance.
const POWER_MODES: [GUID; 3] = [
    GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
    GUID::from_u128(0),
    GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
];

/// Reads or sets it, for the battery or for the cable, as Windows keeps them apart. Windows 10 doesn't have these calls.
fn power_call(sets: bool, id: &mut GUID) -> bool {
    let on_battery = power().is_some_and(|b| !b.plugged_in);
    let name = match (sets, on_battery) {
        (false, false) => s!("PowerGetUserConfiguredACPowerMode"),
        (false, true) => s!("PowerGetUserConfiguredDCPowerMode"),
        (true, false) => s!("PowerSetUserConfiguredACPowerMode"),
        (true, true) => s!("PowerSetUserConfiguredDCPowerMode"),
    };
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return false };
        let Some(call) = GetProcAddress(library, name) else { return false };
        let call: unsafe extern "system" fn(*mut GUID) -> u32 = std::mem::transmute(call);
        call(id) == 0
    }
}

fn power_mode() -> Option<u8> {
    let mut id = GUID::zeroed();
    let at = power_call(false, &mut id).then(|| POWER_MODES.iter().position(|m| *m == id))??;
    Some(at as u8)
}

fn set_power_mode(at: u8) {
    if let Some(mut id) = POWER_MODES.get(at as usize).copied() {
        power_call(true, &mut id);
    }
}

const NIGHT_LIGHT: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate");

fn night_light_data() -> Option<Vec<u8>> {
    let (mut data, mut size) = (vec![0u8; 1024], 1024u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, NIGHT_LIGHT, w!("Data"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)) };
    data.truncate(size as usize);
    read.is_ok().then_some(data)
}

/// None if Windows keeps it in a way we don't know.
fn night_light() -> Option<bool> {
    night_light::is_on(&night_light_data()?)
}

/// Windows watches the value and follows.
fn set_night_light(on: bool) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Some(new) = night_light_data().and_then(|d| night_light::with(&d, on, now)) {
        let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, NIGHT_LIGHT, w!("Data"), REG_BINARY.0, Some(new.as_ptr().cast()), new.len() as u32) };
    }
}

/// The id of each output that can be used now, its name, and whether it is in use.
fn outputs() -> Vec<(HSTRING, String, bool)> {
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    let id = |d: &IMMDevice| unsafe {
        let text = d.GetId().ok()?;
        let id = HSTRING::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.0 as *const _));
        Some(id)
    };
    let all = || unsafe {
        let now = device(eRender).as_ref().and_then(id);
        let all = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let one = |i| {
            let device = all.Item(i).ok()?;
            let name = BSTR::try_from(&device.OpenPropertyStore(STGM_READ).ok()?.GetValue(&NAME).ok()?).ok()?.to_string();
            let id = id(&device)?;
            let is_used = now.as_ref() == Some(&id);
            Some((id, name, is_used))
        };
        Result::Ok((0..all.GetCount()?).filter_map(one).collect())
    };
    all().unwrap_or_default()
}

/// Undocumented like `Quiet`, but the same since Windows 7.
fn use_output(id: &HSTRING) -> bool {
    const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const ID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    #[repr(C)]
    struct Calls {
        base: IUnknown_Vtbl,
        others: [usize; 10],
        set_default: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    }
    unsafe {
        let Ok(object) = CoCreateInstance::<_, IUnknown>(&CLASS, None, CLSCTX_ALL) else { return false };
        let mut out = std::ptr::null_mut();
        if object.query(&ID, &mut out).is_err() || out.is_null() {
            return false;
        }
        let object = IUnknown::from_raw(out);
        let calls = &**object.as_raw().cast::<*const Calls>();
        [eConsole, eMultimedia, eCommunications].into_iter().all(|role| (calls.set_default)(object.as_raw(), PCWSTR(id.as_ptr()), role).is_ok())
    }
}

/// True while notifications are off because of `focus`, so it never ends what the user turned on.
static FOCUS: AtomicBool = AtomicBool::new(false);

/// No notifications while a timer for that runs.
pub fn focus(on: bool) -> Option<std::thread::JoinHandle<()>> {
    if !on && !FOCUS.load(Relaxed) {
        return None;
    }
    Some(std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Some(quiet) = Quiet::new() {
            if on && quiet.is_on() == Some(false) {
                quiet.set(true);
                FOCUS.store(true, Relaxed);
            } else if !on && FOCUS.swap(false, Relaxed) {
                quiet.set(false);
            }
        }
        CoUninitialize();
    }))
}

/// "Do not disturb" of Windows. Undocumented, so it is asked for by its exact id, and there is none if Windows changes it.
struct Quiet(IUnknown);

#[repr(C)]
struct QuietCalls {
    base: IUnknown_Vtbl,
    profile: unsafe extern "system" fn(*mut c_void, *mut PWSTR) -> HRESULT,
    set_profile: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

/// Lets all notifications through.
const LOUD: PCWSTR = w!("Microsoft.QuietHoursProfile.Unrestricted");
/// Only those that the user allowed in Windows' settings.
const QUIET: PCWSTR = w!("Microsoft.QuietHoursProfile.PriorityOnly");

impl Quiet {
    fn new() -> Option<Self> {
        const CLASS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
        const ID: GUID = GUID::from_u128(0x6bff4732_81ec_4ffb_ae67_b6c1bc29631f);
        unsafe {
            let object: IUnknown = CoCreateInstance(&CLASS, None, CLSCTX_ALL).ok()?;
            let mut out = std::ptr::null_mut();
            object.query(&ID, &mut out).ok().ok()?;
            (!out.is_null()).then(|| Self(IUnknown::from_raw(out)))
        }
    }

    fn calls(&self) -> &QuietCalls {
        unsafe { &**self.0.as_raw().cast::<*const QuietCalls>() }
    }

    fn is_on(&self) -> Option<bool> {
        let mut name = PWSTR::null();
        unsafe {
            (self.calls().profile)(self.0.as_raw(), &mut name).ok().ok()?;
            if name.is_null() {
                return None;
            }
            let is_on = name.as_wide() != LOUD.as_wide();
            CoTaskMemFree(Some(name.0 as *const _));
            Some(is_on)
        }
    }

    fn set(&self, on: bool) {
        let _ = unsafe { (self.calls().set_profile)(self.0.as_raw(), if on { QUIET } else { LOUD }) };
    }
}

/// Empty without a battery.
pub fn battery() -> String {
    let Some((b, seconds_left)) = power_status() else { return String::new() };
    let left = match (b.plugged_in, seconds_left) {
        (true, _) => ", plugged in".into(),
        (false, u32::MAX) => String::new(),
        (false, seconds) => format!(", {}:{:02} left", seconds / 3600, seconds / 60 % 60),
    };
    format!("Battery {}%{left}", b.percent)
}

/// None without a battery.
pub fn power() -> Option<Battery> {
    power_status().map(|s| s.0)
}

/// With the seconds that are left.
fn power_status() -> Option<(Battery, u32)> {
    const PLUGGED_IN: u8 = 1;
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    let known = s.BatteryFlag & NO_BATTERY == 0 && s.BatteryLifePercent != UNKNOWN;
    known.then_some((Battery { percent: s.BatteryLifePercent, plugged_in: s.ACLineStatus == PLUGGED_IN }, s.BatteryLifeTime))
}
