//! The pixels of a part of the screen.

use crate::model::Rect;
use windows::core::{Error, Result};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;

pub struct Picture {
    area: Rect,
    /// 4 bytes each, top row first.
    pub pixels: Vec<u8>,
}

impl Picture {
    /// Hints that were just hidden may still be on the screen, so it waits until they are really gone.
    pub fn without_hints(area: Rect) -> Result<Self> {
        unsafe {
            let _ = DwmFlush();
            let _ = DwmFlush();
        }
        Self::take(area)
    }

    pub fn take(area: Rect) -> Result<Self> {
        let (w, h) = (area.width(), area.height());
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, bitmap.into());
            let copied = BitBlt(dc, 0, 0, w, h, Some(screen), area.left, area.top, SRCCOPY);
            SelectObject(dc, old);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let rows = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            copied?;
            if rows == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(Self { area, pixels })
    }

    /// True if there is nothing but one colour, so no text or picture.
    pub fn is_plain(&self, r: &Rect) -> bool {
        /// Backgrounds can have a slight gradient.
        const TOLERANCE: u8 = 10;
        if r.intersect(&self.area) != Some(*r) {
            return false;
        }
        let row = |y: i32| {
            let start = ((y - self.area.top) * self.area.width() + r.left - self.area.left) as usize * 4;
            self.pixels[start..start + r.width() as usize * 4].as_chunks::<4>().0.iter()
        };
        let Some(first) = row(r.top).next() else { return false };
        (r.top..r.bottom).flat_map(row).all(|p| (0..3).all(|i| p[i].abs_diff(first[i]) <= TOLERANCE))
    }
}

/// The color of one place of the screen, as 0xRRGGBB. What was on top of it must be hidden already.
pub fn color_at(x: i32, y: i32) -> u32 {
    unsafe {
        // Until the screen was drawn without us.
        let _ = DwmFlush();
        let _ = DwmFlush();
        let dc = GetDC(None);
        let found = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        (found & 0xFF) << 16 | (found & 0xFF00) | (found >> 16 & 0xFF)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_with_something_on_it_is_not_plain() {
        let mut picture = Picture { area: Rect::new(100, 50, 110, 60), pixels: vec![200; 400] };
        let dot = (5 * 10 + 7) * 4;
        picture.pixels[dot] = 0; // at (107, 55)
        assert!(picture.is_plain(&Rect::new(100, 50, 107, 60)));
        assert!(!picture.is_plain(&Rect::new(100, 50, 108, 60)));
        assert!(!picture.is_plain(&Rect::new(95, 50, 100, 60)), "not in the picture");
        picture.pixels[dot] = 195;
        assert!(picture.is_plain(&Rect::new(100, 50, 110, 60)));
    }
}
