//! Panels made of tiles, sliders and lines: what each looks like, and where it goes. No Windows code.

use crate::canvas::Image;
use crate::model::Rect;
use crate::pointer::Under;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// A name with its state below, and a picture in a circle.
    Tile,
    Slider,
    /// A picture above a short name.
    Small,
    /// A picture beside a short name.
    Button,
    /// The date, and the time in large letters.
    Head,
    /// What plays, with its cover and how far it is.
    Music,
    #[default]
    Line,
    /// A day of the calendar.
    Day,
}

#[derive(Clone, Debug, Default)]
pub struct Tile {
    /// On the screen. The overlay finds it.
    pub place: Rect,
    pub shape: Shape,
    /// What a click on it means. On a slider, the place counts too.
    pub pick: Option<Under>,
    pub picture: Option<char>,
    pub image: Option<Arc<Image>>,
    pub key: Option<char>,
    pub name: String,
    /// Music has two, with a tab between them.
    pub note: String,
    /// In percent. False if it has no effect now.
    pub level: Option<(u8, bool)>,
    pub on: bool,
    pub selected: bool,
    pub dim: bool,
}

/// Sizes in pixels. Tiles are as high as `tall`, sliders and buttons as `slim`, lines as `row`.
pub struct Grid {
    pub width: i32,
    pub gap: i32,
    pub tall: i32,
    pub slim: i32,
    pub row: i32,
}

/// Where each goes, from the top left corner, and how high all of it is. All in a row are equally wide and fill it.
pub fn places(rows: &[Vec<Shape>], g: &Grid) -> (Vec<Rect>, i32) {
    let (mut out, mut top) = (vec![], 0);
    let mut before = None;
    for row in rows {
        let Some(&shape) = row.first() else { continue };
        // Days and lines belong together.
        top += match before {
            None => 0,
            Some(b) if b == shape && shape == Shape::Day => 0,
            Some(b) if b == shape && shape == Shape::Line => g.gap / 3,
            _ => g.gap,
        };
        let height = match shape {
            Shape::Tile | Shape::Small | Shape::Head | Shape::Music => g.tall,
            Shape::Slider | Shape::Button => g.slim,
            Shape::Line | Shape::Day => g.row,
        };
        let (count, between) = (row.len() as i32, if shape == Shape::Day { 0 } else { g.gap });
        let left = |i: i32| i * (g.width + between) / count;
        out.extend((0..count).map(|i| Rect::new(left(i), top, left(i + 1) - between, top + height)));
        top += height;
        before = Some(shape);
    }
    (out, top)
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Grid = Grid { width: 100, gap: 6, tall: 20, slim: 10, row: 8 };

    #[test]
    fn rows_are_filled() {
        let (all, height) = places(&[vec![Shape::Tile; 2], vec![Shape::Tile], vec![Shape::Slider], vec![Shape::Small; 4]], &G);
        assert_eq!(all[..3], [Rect::new(0, 0, 47, 20), Rect::new(53, 0, 100, 20), Rect::new(0, 26, 100, 46)]);
        assert_eq!((all[3], all[7].right, height), (Rect::new(0, 52, 100, 62), 100, 88));
        assert_eq!(places(&[], &G), (vec![], 0));
    }

    #[test]
    fn lines_and_days_stay_together() {
        let (all, height) = places(&[vec![Shape::Line], vec![Shape::Line], vec![Shape::Day; 7], vec![Shape::Day; 7]], &G);
        assert_eq!((all[1].top, all[2].top, all[9].top, height), (10, 24, 32, 40));
        assert_eq!((all[2].right, all[3].left, all[8].right), (14, 14, 100));
    }
}
