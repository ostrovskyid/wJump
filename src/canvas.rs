//! Smooth shapes: round corners, borders and shadows, drawn into pixels in memory. No Windows code.
//! Windows' own round shapes have jagged edges.

use crate::model::Rect;

/// Pixels are 0xAARRGGBB, with the colours already multiplied by the opacity (as Windows wants them).
pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
}

/// A small picture, in the same kind of pixels.
#[derive(Debug, PartialEq)]
pub struct Image {
    pixels: Vec<u32>,
    width: i32,
}

impl Image {
    /// Icons come in three kinds: as we need them, with colours not yet multiplied, and without any opacity.
    pub fn new(mut pixels: Vec<u32>, width: i32) -> Self {
        assert!(width > 0 && pixels.len().is_multiple_of(width as usize));
        let brightest = |p: u32| [16, 8, 0].map(|s| p >> s & 0xFF).into_iter().max().unwrap_or(0);
        if pixels.iter().all(|p| p >> 24 == 0) {
            pixels.iter_mut().for_each(|p| *p |= 0xFF00_0000);
        } else if pixels.iter().any(|&p| brightest(p) > p >> 24) {
            pixels.iter_mut().for_each(|p| *p = premultiplied(*p, *p >> 24));
        }
        Self { pixels, width }
    }

    fn height(&self) -> i32 {
        self.pixels.len() as i32 / self.width
    }
}

/// How far a pixel is from the edge of a round box. Negative inside.
fn distance(r: &Rect, corners: f32, x: i32, y: i32) -> f32 {
    let (half_w, half_h) = (r.width() as f32 / 2.0, r.height() as f32 / 2.0);
    let dx = (x as f32 + 0.5 - r.left as f32 - half_w).abs() - half_w + corners;
    let dy = (y as f32 + 0.5 - r.top as f32 - half_h).abs() - half_h + corners;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - corners
}

/// Corners can't be larger than half of the box.
fn fitting(r: &Rect, corners: i32) -> i32 {
    corners.min(r.width() / 2).min(r.height() / 2).max(0)
}

fn inset(r: &Rect, by: i32) -> Rect {
    Rect::new(r.left + by, r.top + by, r.right - by, r.bottom - by)
}

fn is_empty(r: &Rect) -> bool {
    r.width() <= 0 || r.height() <= 0
}

/// `alpha` is 0 to 255.
fn premultiplied(rgb: u32, alpha: u32) -> u32 {
    let part = |shift: u32| ((((rgb >> shift) & 0xFF) * alpha + 127) / 255) << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32) -> Self {
        assert_eq!(pixels.len(), width as usize * height as usize);
        Self { pixels, width, height }
    }

    /// The part of a row between two columns, as far as it is on the canvas.
    fn row(&mut self, y: i32, left: i32, right: i32) -> &mut [u32] {
        let (left, right) = (left.clamp(0, self.width), right.clamp(0, self.width));
        if !(0..self.height).contains(&y) || left >= right {
            return &mut [];
        }
        let start = y as usize * self.width as usize;
        &mut self.pixels[start + left as usize..start + right as usize]
    }

    /// Puts a colour over what is there. `cover` is 0 to 1.
    fn mix(&mut self, x: i32, y: i32, rgb: u32, cover: f32) {
        let alpha = (cover.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        if alpha == 0 {
            return;
        }
        if let [pixel] = self.row(y, x, x + 1) {
            let part = |shift: u32| ((((*pixel >> shift) & 0xFF) * (255 - alpha) + 127) / 255) << shift;
            *pixel = premultiplied(rgb, alpha) + (part(24) | part(16) | part(8) | part(0));
        }
    }

    /// The pixels of the four corners, where edges are round.
    fn corner_pixels(r: &Rect, corners: i32) -> impl Iterator<Item = (i32, i32)> {
        let (r, c) = (*r, corners);
        let ys = (r.top..r.top + c).chain(r.bottom - c..r.bottom);
        ys.flat_map(move |y| (r.left..r.left + c).chain(r.right - c..r.right).map(move |x| (x, y)))
    }

    /// A filled box with round corners.
    pub fn fill(&mut self, r: &Rect, corners: i32, rgb: u32) {
        if is_empty(r) {
            return;
        }
        let corners = fitting(r, corners);
        for y in r.top..r.bottom {
            let side = if y < r.top + corners || y >= r.bottom - corners { corners } else { 0 };
            self.row(y, r.left + side, r.right - side).fill(0xFF00_0000 | rgb);
        }
        for (x, y) in Self::corner_pixels(r, corners) {
            self.mix(x, y, rgb, 0.5 - distance(r, corners as f32, x, y));
        }
    }

    /// A filled box with a border inside its edge.
    pub fn card(&mut self, r: &Rect, corners: i32, back: u32, border: u32, width: i32) {
        if width <= 0 {
            return self.fill(r, corners, back);
        }
        self.fill(r, corners, border);
        self.fill(&inset(r, width), fitting(r, corners) - width, back);
    }

    /// Only a border; what is inside stays as it is.
    pub fn outline(&mut self, r: &Rect, corners: i32, rgb: u32, width: i32) {
        let inner = inset(r, width);
        if is_empty(&inner) {
            return self.fill(r, corners, rgb);
        }
        let corners = fitting(r, corners).min(inner.width() / 2).min(inner.height() / 2);
        for y in r.top..r.bottom {
            if y < inner.top || y >= inner.bottom {
                self.row(y, r.left + corners, r.right - corners).fill(0xFF00_0000 | rgb);
            }
            if (r.top + corners..r.bottom - corners).contains(&y) {
                self.row(y, r.left, inner.left).fill(0xFF00_0000 | rgb);
                self.row(y, inner.right, r.right).fill(0xFF00_0000 | rgb);
            }
        }
        let inner_corners = (corners - width).max(0) as f32;
        for (x, y) in Self::corner_pixels(r, corners) {
            let outside = (0.5 - distance(r, corners as f32, x, y)).clamp(0.0, 1.0);
            let inside = (0.5 - distance(&inner, inner_corners, x, y)).clamp(0.0, 1.0);
            self.mix(x, y, rgb, outside - inside);
        }
    }

    /// A thin ring, of which `percent` have the colour, clockwise from the top. The rest is `track`.
    pub fn ring(&mut self, r: &Rect, width: i32, percent: u8, rgb: u32, track: u32) {
        let (radius, half) = (r.width().min(r.height()) as f32 / 2.0, width as f32 / 2.0);
        let (cx, cy) = (r.left as f32 + r.width() as f32 / 2.0, r.top as f32 + r.height() as f32 / 2.0);
        let end = percent.min(100) as f32 / 100.0;
        for y in r.top..r.bottom {
            for x in r.left..r.right {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let cover = half + 0.5 - (dx.hypot(dy) - radius + half).abs();
                let turn = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
                self.mix(x, y, if turn < end { rgb } else { track }, cover);
            }
        }
    }

    /// A soft shadow around a box, a little lower than the box. It reaches `shadow_reach(blur)` pixels out.
    pub fn shadow(&mut self, r: &Rect, corners: i32, blur: i32) {
        const DARKEST: f32 = 0.5;
        let corners = fitting(r, corners);
        let cast = Rect::new(r.left, r.top + blur / 3, r.right, r.bottom + blur / 3);
        for y in cast.top - blur..cast.bottom + blur {
            for x in cast.left - blur..cast.right + blur {
                // Most of it is covered by the box itself.
                if (r.top + corners..r.bottom - corners).contains(&y) && (r.left..r.right).contains(&x) {
                    continue;
                }
                // Half as dark at the edge of the box, so no line can be seen below it.
                let out = distance(&cast, (corners + blur / 2) as f32, x, y) / blur as f32;
                let near = (0.5 - out / 2.0).clamp(0.0, 1.0);
                self.mix(x, y, 0, DARKEST * near * near * (3.0 - 2.0 * near));
            }
        }
    }

    /// Puts a picture in the middle of a box. `opacity` is in percent.
    pub fn image(&mut self, r: &Rect, image: &Image, opacity: u32) {
        let (left, top) = (r.left + (r.width() - image.width) / 2, r.top + (r.height() - image.height()) / 2);
        for (y, line) in (top..).zip(image.pixels.chunks(image.width as usize)) {
            for (x, &new) in (left..).zip(line) {
                if let [pixel] = self.row(y, x, x + 1) {
                    let new = faded(new, opacity * 255 / 100);
                    *pixel = new + faded(*pixel, 255 - (new >> 24));
                }
            }
        }
    }

    /// What is in a box now, to compare with after drawing text on it.
    pub fn copy(&mut self, r: &Rect) -> Vec<u32> {
        (r.top..r.bottom).flat_map(|y| self.row(y, r.left, r.right).to_vec()).collect()
    }

    /// Finishes a box after Windows has drawn text on it, which leaves see-through pixels behind.
    /// `before` is a copy without the text. The box becomes see-through by `opacity` percent, the text does not.
    pub fn finish(&mut self, r: &Rect, before: &[u32], opacity: u32) {
        /// From this difference on, a pixel is all text. Less is the soft edge of a letter.
        const TEXT: u32 = 96;
        let mut before = before.iter();
        for y in r.top..r.bottom {
            for (pixel, &old) in self.row(y, r.left, r.right).iter_mut().zip(before.by_ref()) {
                let (now, alpha) = (*pixel & 0xFF_FFFF, old >> 24);
                if now == old & 0xFF_FFFF {
                    *pixel = if opacity == 100 { old } else { faded(old, opacity * 255 / 100) };
                } else if alpha == 255 {
                    let part = |c: u32, shift: u32| (c >> shift) & 0xFF;
                    let change = [16, 8, 0].map(|s| part(now, s).abs_diff(part(old, s))).into_iter().max().unwrap_or(0);
                    let share = change.min(TEXT) * (100 - opacity) / TEXT + opacity;
                    *pixel = premultiplied(now, share * 255 / 100);
                } else {
                    *pixel = old; // the soft edge of a corner is no place for text
                }
            }
        }
    }
}

/// A pixel with less of everything. `by` is 0 to 255.
fn faded(pixel: u32, by: u32) -> u32 {
    [24, 16, 8, 0].iter().map(|s| ((((pixel >> s) & 0xFF) * by + 127) / 255) << s).sum()
}

pub fn shadow_reach(blur: i32) -> i32 {
    blur + blur / 3
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: i32 = 40;

    fn drawn(draw: impl Fn(&mut Canvas)) -> impl Fn(i32, i32) -> u32 {
        let mut pixels = vec![0; (SIZE * SIZE) as usize];
        draw(&mut Canvas::new(&mut pixels, SIZE, SIZE));
        move |x, y| pixels[(y * SIZE + x) as usize]
    }

    #[test]
    fn square_corners_fill_every_pixel_and_no_other() {
        let r = Rect::new(5, 6, 15, 16);
        let at = drawn(|c| c.card(&r, 0, 0x112233, 0x445566, 1));
        assert_eq!((at(5, 6), at(14, 15), at(6, 7)), (0xFF445566, 0xFF445566, 0xFF112233));
        assert_eq!((at(4, 6), at(15, 15), at(5, 16)), (0, 0, 0));
    }

    #[test]
    fn a_ring_fills_clockwise_from_the_top() {
        let r = Rect::new(10, 10, 30, 30);
        let ring = |percent| drawn(move |c| c.ring(&r, 4, percent, 0xFFFFFF, 0x102030));
        let sides = |at: &dyn Fn(i32, i32) -> u32| [(21, 12), (27, 20), (20, 27), (12, 20)].map(|(x, y)| at(x, y) == 0xFFFFFFFF);
        assert_eq!(sides(&ring(0)), [false; 4]);
        assert_eq!(sides(&ring(40)), [true, true, false, false]);
        assert_eq!(sides(&ring(100)), [true; 4]);
        assert_eq!((ring(50)(20, 20), ring(50)(10, 10)), (0, 0), "nothing in the middle or in the corners");
    }

    #[test]
    fn round_corners_are_smooth_and_the_same_on_all_sides() {
        let r = Rect::new(5, 5, 35, 25);
        let at = drawn(|c| c.card(&r, 8, 0x102030, 0xFFFFFF, 1));
        assert_eq!((at(5, 5), at(20, 15)), (0, 0xFF102030));
        let alphas: Vec<_> = (5..13).map(|x| at(x, 5) >> 24).collect();
        assert!(alphas.is_sorted() && alphas.iter().any(|a| (1..255).contains(a)), "{alphas:?}");
        for (x, y) in Canvas::corner_pixels(&r, 8) {
            assert_eq!(at(x, y), at(39 - x, y));
            assert_eq!(at(x, y), at(x, 29 - y));
            // More colour than opacity would be drawn too bright.
            assert!([16, 8, 0].iter().all(|s| at(x, y) >> s & 0xFF <= at(x, y) >> 24));
        }
    }

    #[test]
    fn an_outline_leaves_the_inside_alone() {
        for corners in [0, 6] {
            let at = drawn(|c| c.outline(&Rect::new(2, 2, 38, 30), corners, 0xFF0000, 2));
            assert_eq!((at(20, 2), at(20, 3), at(20, 4)), (0xFFFF0000, 0xFFFF0000, 0), "{corners}");
            assert_eq!((at(2, 15), at(37, 15), at(35, 15), at(20, 29)), (0xFFFF0000, 0xFFFF0000, 0, 0xFFFF0000));
            assert_eq!(at(2, 2) == 0, corners > 0);
        }
        let tiny = drawn(|c| c.outline(&Rect::new(2, 2, 4, 4), 5, 0xFF0000, 3));
        assert_ne!(tiny(2, 2), 0);
    }

    #[test]
    fn a_shadow_fades_and_stays_in_its_reach() {
        let r = Rect::new(12, 12, 26, 26);
        let at = drawn(|c| c.shadow(&r, 3, 6));
        assert!(at(20, 26) > at(20, 29) && at(20, 29) > 0);
        let reach = shadow_reach(6);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let far = x < 12 - reach || x >= 26 + reach || y < 12 - reach || y >= 26 + reach;
                assert!(!far || at(x, y) == 0, "{x} {y}");
            }
        }
    }

    #[test]
    fn only_what_is_behind_the_text_becomes_see_through() {
        let r = Rect::new(5, 5, 35, 25);
        for (opacity, alpha) in [(100, 255), (60, 153)] {
            let at = drawn(|c| {
                c.fill(&r, 8, 0x102030);
                let before = c.copy(&r);
                c.row(15, 20, 21)[0] = 0x00FFFFFF; // as Windows draws text
                c.row(15, 21, 22)[0] = 0x00284060;
                c.finish(&r, &before, opacity);
            });
            assert_eq!((at(20, 15), at(10, 15) >> 24, at(5, 5), at(4, 15)), (0xFFFFFFFF, alpha, 0, 0));
            assert!((alpha..=255).contains(&(at(21, 15) >> 24)));
        }
    }

    #[test]
    fn a_picture_lies_over_what_is_there() {
        // See-through, solid and half see-through white.
        let image = Image::new(vec![0, 0xFFFF0000, 0x80808080, 0], 2);
        let at = drawn(|c| {
            c.fill(&Rect::new(0, 0, 20, 20), 0, 0x000040);
            c.image(&Rect::new(4, 4, 8, 8), &image, 100);
            c.image(&Rect::new(24, 24, 26, 26), &image, 50);
            c.image(&Rect::new(-1, 39, 1, 41), &image, 100);
        });
        assert_eq!((at(5, 5), at(6, 5), at(5, 6), at(6, 6)), (0xFF000040, 0xFFFF0000, 0xFF8080A0, 0xFF000040));
        assert_eq!((at(25, 24), at(24, 24)), (0x7F7F0000, 0));
        assert_eq!(at(0, 39), 0xFFFF0000, "only what is on the canvas");
    }

    #[test]
    fn all_kinds_of_icons_become_the_same_pixels() {
        assert_eq!(Image::new(vec![0x80FFFFFF, 0], 1).pixels, [0x80808080, 0]);
        assert_eq!(Image::new(vec![0x80808080, 0], 1).pixels, [0x80808080, 0]);
        assert_eq!(Image::new(vec![0x00123456, 0], 1).pixels, [0xFF123456, 0xFF000000]);
    }

    #[test]
    fn shapes_past_the_edge_or_without_a_size_do_no_harm() {
        for r in [Rect::new(-10, -10, 10, 10), Rect::new(30, 30, 60, 60), Rect::new(5, 5, 5, 5), Rect::new(9, 9, 3, 3)] {
            let _ = drawn(|c| {
                c.shadow(&r, 9, 6);
                c.card(&r, 9, 1, 2, 3);
                c.outline(&r, 9, 1, 3);
                let before = c.copy(&r);
                c.finish(&r, &before, 50);
            });
        }
    }
}
