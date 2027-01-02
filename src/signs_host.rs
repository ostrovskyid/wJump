//! Reads network, volume and battery for the dock, only while it has a place for them. Windows tells about changes on
//! a thread of its own. Only how strong Wi-Fi is has to be asked for now and then. Names of networks are never read.

use crate::controls_host::{device, power};
use crate::now_host::Event;
use crate::signs::{Network, Signs, Volume};
use std::ffi::c_void;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR};
use windows::Networking::Connectivity::{NetworkConnectivityLevel as Level, NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Vtbl};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{GetCurrentThreadId, WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

/// Posted to the UI thread: one of them changed.
pub const MSG_SIGNS: u32 = WM_APP + 76;
/// How often Wi-Fi is asked how strong it is.
const STRENGTH_MS: u32 = 30_000;

/// What the dock has a place for.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Wanted {
    pub network: bool,
    pub volume: bool,
    pub battery: bool,
}

/// Watches until it is dropped.
pub struct Watch {
    wanted: Wanted,
    /// Without the battery, which only takes a moment to read.
    signs: Arc<Mutex<Signs>>,
    stop: Option<Event>,
}

fn lock(signs: &Mutex<Signs>) -> MutexGuard<'_, Signs> {
    signs.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Watch {
    pub fn new(wanted: Wanted) -> Self {
        let signs = Arc::new(Mutex::new(Signs::default()));
        let events = (wanted.network || wanted.volume).then(|| Some((Event::new().ok()?, Event::new().ok()?, Event::new().ok()?))).flatten();
        if let Some((stop, changed, other_device)) = events {
            let (signs, ui_thread) = (signs.clone(), unsafe { GetCurrentThreadId() });
            std::thread::spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                watch(wanted, &signs, stop, changed, other_device, ui_thread);
                CoUninitialize();
            });
        }
        Self { wanted, signs, stop: events.map(|e| e.0) }
    }

    pub fn is_for(&self, wanted: Wanted) -> bool {
        self.wanted == wanted
    }

    pub fn now(&self) -> Signs {
        Signs { battery: self.wanted.battery.then(power).flatten(), ..*lock(&self.signs) }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.iter().for_each(|s| s.set());
    }
}

fn watch(wanted: Wanted, signs: &Mutex<Signs>, stop: Event, changed: Event, other_device: Event, ui_thread: u32) {
    let network = wanted.network.then(|| {
        NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            changed.set();
            Ok(())
        }))
    });
    let mut speakers = wanted.volume.then(|| Speakers::new(changed, other_device));
    let wait = [stop.handle(), other_device.handle(), changed.handle()];
    loop {
        let now = Signs { network: wanted.network.then(connection), volume: speakers.as_ref().and_then(Speakers::volume), battery: None };
        if std::mem::replace(&mut *lock(signs), now) != now {
            let _ = unsafe { PostThreadMessageW(ui_thread, MSG_SIGNS, WPARAM(0), LPARAM(0)) };
        }
        let most = if matches!(now.network, Some(Network::Wifi(_))) { STRENGTH_MS } else { INFINITE };
        let woken = unsafe { WaitForMultipleObjects(&wait, false, most) };
        if woken == WAIT_OBJECT_0 || woken == WAIT_FAILED {
            break;
        }
        // A level that is dragged changes many times a second.
        std::thread::sleep(Duration::from_millis(30));
        if woken.0 == WAIT_OBJECT_0.0 + 1 {
            speakers.iter_mut().for_each(Speakers::choose);
        }
    }
    if let Some(Ok(token)) = network {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(token);
    }
}

/// What leads to the internet, or would.
fn connection() -> Network {
    // Without a network there is no profile, which comes as an error.
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else { return Network::Nothing };
    match profile.GetNetworkConnectivityLevel() {
        Ok(Level::InternetAccess | Level::ConstrainedInternetAccess) => {}
        Ok(Level::None) => return Network::Nothing,
        _ => return Network::NoInternet,
    }
    if profile.IsWlanConnectionProfile().unwrap_or(false) {
        return Network::Wifi(profile.GetSignalBars().and_then(|b| b.Value()).unwrap_or(5));
    }
    if profile.IsWwanConnectionProfile().unwrap_or(false) { Network::Mobile } else { Network::Cable }
}

/// The speakers that are in use, also after the user chose others.
struct Speakers {
    devices: Option<(IMMDeviceEnumerator, IMMNotificationClient)>,
    now: Option<IAudioEndpointVolume>,
    callback: IAudioEndpointVolumeCallback,
}

impl Speakers {
    fn new(changed: Event, other_device: Event) -> Self {
        let client = Listener::for_devices(other_device);
        let devices = unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
        let devices = devices.filter(|d| unsafe { d.RegisterEndpointNotificationCallback(&client) }.is_ok()).map(|d| (d, client));
        let mut new = Self { devices, now: None, callback: Listener::for_volume(changed) };
        new.choose();
        new
    }

    fn choose(&mut self) {
        self.leave();
        self.now = device(eRender).and_then(|d| unsafe { d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok());
        if let Some(v) = &self.now {
            let _ = unsafe { v.RegisterControlChangeNotify(&self.callback) };
        }
    }

    fn leave(&mut self) {
        if let Some(v) = self.now.take() {
            let _ = unsafe { v.UnregisterControlChangeNotify(&self.callback) };
        }
    }

    fn volume(&self) -> Option<Volume> {
        let v = self.now.as_ref()?;
        let (level, muted) = unsafe { (v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool()) };
        Some(Volume { percent: (level * 100.0).round() as u8, muted })
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        self.leave();
        if let Some((devices, client)) = self.devices.take() {
            let _ = unsafe { devices.UnregisterEndpointNotificationCallback(&client) };
        }
    }
}

/// What Windows calls when something changed: it only sets an event. Written out, as the macro for it would need another
/// dependency. Never freed, as a late call may still come: some bytes each time the user gives the dock such a part.
#[repr(C)]
struct Listener {
    calls: *const c_void,
    event: Event,
}

impl Listener {
    fn of(calls: *const c_void, event: Event) -> *mut c_void {
        Box::into_raw(Box::new(Self { calls, event })).cast()
    }

    fn for_volume(event: Event) -> IAudioEndpointVolumeCallback {
        static CALLS: IAudioEndpointVolumeCallback_Vtbl =
            IAudioEndpointVolumeCallback_Vtbl { base__: unknown::<IAudioEndpointVolumeCallback>(), OnNotify: level_changed };
        unsafe { IAudioEndpointVolumeCallback::from_raw(Self::of((&raw const CALLS).cast(), event)) }
    }

    fn for_devices(event: Event) -> IMMNotificationClient {
        static CALLS: IMMNotificationClient_Vtbl = IMMNotificationClient_Vtbl {
            base__: unknown::<IMMNotificationClient>(),
            OnDeviceStateChanged: nothing_else,
            OnDeviceAdded: nothing,
            OnDeviceRemoved: nothing,
            OnDefaultDeviceChanged: default_changed,
            OnPropertyValueChanged: nothing_else,
        };
        unsafe { IMMNotificationClient::from_raw(Self::of((&raw const CALLS).cast(), event)) }
    }
}

const fn unknown<T: Interface>() -> IUnknown_Vtbl {
    unsafe extern "system" fn query<T: Interface>(this: *mut c_void, id: *const GUID, out: *mut *mut c_void) -> HRESULT {
        let known = *id == T::IID || *id == IUnknown::IID;
        *out = if known { this } else { std::ptr::null_mut() };
        if known { S_OK } else { E_NOINTERFACE }
    }
    unsafe extern "system" fn count(_: *mut c_void) -> u32 {
        1
    }
    IUnknown_Vtbl { QueryInterface: query::<T>, AddRef: count, Release: count }
}

unsafe extern "system" fn nothing(_: *mut c_void, _: PCWSTR) -> HRESULT {
    S_OK
}

unsafe extern "system" fn nothing_else<T>(_: *mut c_void, _: PCWSTR, _: T) -> HRESULT {
    S_OK
}

unsafe extern "system" fn level_changed(this: *mut c_void, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> HRESULT {
    (*this.cast::<Listener>()).event.set();
    S_OK
}

unsafe extern "system" fn default_changed(this: *mut c_void, flow: EDataFlow, _: ERole, _: PCWSTR) -> HRESULT {
    if flow == eRender {
        (*this.cast::<Listener>()).event.set();
    }
    S_OK
}
