//! Finds text on the screen with the OCR built into Windows. Works offline.

use crate::model::{Element, Rect};
use windows::core::{Error, Result};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;

/// Phrases, or every word on its own.
pub fn read(area: Rect, single_words: bool) -> Result<Vec<Element>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let limit = OcrEngine::MaxImageDimension()? as i32;
    let area = Rect::new(
        area.left,
        area.top,
        area.right.min(area.left + limit),
        area.bottom.min(area.top + limit),
    );
    let writer = DataWriter::new()?;
    writer.WriteBytes(&capture(area)?)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        area.width(),
        area.height(),
    )?;

    let mut found = Vec::new();
    for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            let (x, y) = (area.left + r.X as i32, area.top + r.Y as i32);
            words.push((Rect::new(x, y, x + r.Width as i32, y + r.Height as i32), word.Text()?.to_string()));
        }
        if single_words {
            words.into_iter().for_each(|w| found.extend(group(vec![w])));
        } else {
            found.extend(group(words));
        }
    }
    Ok(found)
}

/// Joins the words of a line into phrases. A wide gap starts a new one, as between buttons or tabs.
fn group(words: Vec<(Rect, String)>) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::new();
    for (rect, text) in words {
        match out.last_mut() {
            Some(e) if rect.left - e.rect.right <= rect.height().max(e.rect.height()) => {
                e.rect = e.rect.union(&rect);
                e.name = format!("{} {text}", e.name);
            }
            _ => out.push(Element { rect, name: text, kind: 0, invokable: false, opens_menu: false }),
        }
    }
    out
}

/// The pixels of a screen area, 4 bytes each, top row first.
fn capture(area: Rect) -> Result<Vec<u8>> {
    let (w, h) = (area.width(), area.height());
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        // The hints were just hidden; wait until they are really gone from the screen.
        let _ = DwmFlush();
        let _ = DwmFlush();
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
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_join_unless_the_gap_is_wide() {
        let word = |l, r, t: &str| (Rect::new(l, 0, r, 20), t.to_string());
        let out = group(vec![word(0, 40, "Save"), word(48, 70, "as"), word(200, 250, "Open")]);
        let names: Vec<_> = out.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Save as", "Open"]);
        assert_eq!(out[0].rect, Rect::new(0, 0, 70, 20));
    }
}
