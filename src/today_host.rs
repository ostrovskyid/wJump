//! Reads what plays, for the panel of the day, once a second while that is showing. Titles never go to the log.

use crate::canvas::Image;
use crate::today::{Clock, Music};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::core::Result;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};

/// A second later, or the music changed: see `Host::found`.
pub const MSG_TODAY: u32 = WM_APP + 18;
const AGAIN: Duration = Duration::from_secs(1);
/// A player needs a moment after a key.
const AFTER_KEY: Duration = Duration::from_millis(350);

pub fn clock() -> Clock {
    let t = unsafe { GetLocalTime() };
    Clock { day: crate::today::day_of(t.wYear.into(), t.wMonth.into(), t.wDay.into()), minute: t.wHour * 60 + t.wMinute, second: t.wSecond }
}

/// 0 is Monday.
pub fn week_starts() -> i32 {
    let mut text = [0u16; 4];
    let n = unsafe { GetLocaleInfoEx(None, LOCALE_IFIRSTDAYOFWEEK, Some(&mut text)) };
    if n > 1 { (text[0] as i32 - '0' as i32).clamp(0, 6) } else { 0 }
}

/// Reads until it is dropped.
pub struct Host {
    found: Receiver<Option<Music>>,
    look: Sender<()>,
}

impl Host {
    /// `cover` is how large the picture should be, in pixels.
    pub fn new(ui_thread: u32, cover: i32) -> Self {
        let (tell, found) = channel();
        let (look, asked) = channel();
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            watch(&tell, &asked, ui_thread, cover);
            CoUninitialize();
        });
        Self { found, look }
    }

    /// What plays now, if that was read since the last time.
    pub fn found(&self) -> Option<Option<Music>> {
        self.found.try_iter().last()
    }

    /// The music was changed.
    pub fn look_soon(&self) {
        let _ = self.look.send(());
    }
}

fn watch(tell: &Sender<Option<Music>>, asked: &Receiver<()>, ui_thread: u32, size: i32) {
    let sessions = Sessions::RequestAsync().and_then(|a| a.join()).ok();
    let mut cover: Option<(String, Option<Arc<Image>>)> = None;
    loop {
        let music = sessions.as_ref().and_then(|s| s.GetCurrentSession().ok()).and_then(|s| read(&s, &mut cover, size).ok());
        if tell.send(music).is_err() {
            return;
        }
        let _ = unsafe { PostThreadMessageW(ui_thread, MSG_TODAY, WPARAM(0), LPARAM(0)) };
        match asked.recv_timeout(AGAIN) {
            Ok(()) => std::thread::sleep(AFTER_KEY),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn read(session: &Session, cover: &mut Option<(String, Option<Arc<Image>>)>, size: i32) -> Result<Music> {
    let about = session.TryGetMediaPropertiesAsync()?.join()?;
    let plays = session.GetPlaybackInfo()?.PlaybackStatus()? == Playback::Playing;
    let (title, artist) = (about.Title()?.to_string(), about.Artist()?.to_string());
    let name = format!("{title}\n{artist}");
    // Some players hand the picture over later than the title.
    if cover.as_ref().is_none_or(|c| c.0 != name || c.1.is_none()) {
        *cover = Some((name, picture(&about, size).ok().map(Arc::new)));
    }
    Ok(Music { title, artist, plays, at: place(session, plays), cover: cover.as_ref().and_then(|c| c.1.clone()) })
}

/// Players say only now and then how far they are, so what went by since then is added.
fn place(session: &Session, plays: bool) -> Option<(Duration, Duration)> {
    let line = session.GetTimelineProperties().ok()?;
    let ticks = |t: i64| Duration::from_nanos(t.max(0) as u64 * 100);
    let start = line.StartTime().ok()?.Duration;
    let length = ticks(line.EndTime().ok()?.Duration - start);
    if length.is_zero() {
        return None;
    }
    let now = unsafe { GetSystemTimeAsFileTime() };
    let now = (now.dwHighDateTime as i64) << 32 | now.dwLowDateTime as i64;
    let since = if plays { ticks(now - line.LastUpdatedTime().ok()?.UniversalTime) } else { Duration::ZERO };
    Some(((ticks(line.Position().ok()?.Duration - start) + since).min(length), length))
}

/// The cover, cut to a square.
fn picture(about: &Properties, size: i32) -> Result<Image> {
    let decoder = BitmapDecoder::CreateAsync(&about.Thumbnail()?.OpenReadAsync()?.join()?)?.join()?;
    let (w, h) = (decoder.PixelWidth()?.max(1), decoder.PixelHeight()?.max(1));
    let size = size.max(1) as u32;
    let scaled = |v: u32| (v as u64 * size as u64).div_ceil(w.min(h) as u64) as u32;
    let (wide, high) = (scaled(w), scaled(h));
    let how = BitmapTransform::new()?;
    how.SetScaledWidth(wide)?;
    how.SetScaledHeight(high)?;
    how.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let data = decoder
        .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &how, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)?
        .join()?
        .DetachPixelData()?;
    let (left, top) = ((wide - size) / 2, (high - size) / 2);
    let pixel = |x: u32, y: u32| {
        let at = ((y * wide + x) * 4) as usize;
        data.get(at..at + 4).map_or(0xFF00_0000, |p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
    };
    Ok(Image::new((0..size * size).map(|i| pixel(left + i % size, top + i / size)).collect(), size as i32))
}
