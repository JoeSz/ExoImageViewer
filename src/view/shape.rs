// The form of the selection inside its rectangle: the rectangle itself, an ellipse, or a line drawn by hand. The rectangle
// stays what everything else works with (handles, number fields, zooming to it); only where pixels are changed or taken out
// the form counts, as a mask with soft edges.

use std::fmt::Write;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::selection::Selection;

/// What the mouse draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShapeKind {
    #[default]
    Rectangle,
    Ellipse,
    Freehand,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 3] = [ShapeKind::Rectangle, ShapeKind::Ellipse, ShapeKind::Freehand];

    pub fn number(self) -> i32 {
        Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0) as i32
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Shape {
    #[default]
    Rectangle,
    Ellipse,
    /// Corners of a closed line, from 0 to 1 across and down the rectangle: so it grows and moves with it.
    Freehand(Arc<[(f32, f32)]>),
}

/// The selection for a line drawn by hand (image pixels), cut to the image. None: it goes around nothing.
pub fn around(way: &[(f64, f64)], img_w: u32, img_h: u32) -> Option<(Selection, Shape)> {
    let inside = |(x, y): &(f64, f64)| (x.clamp(0.0, f64::from(img_w)), y.clamp(0.0, f64::from(img_h)));
    let mut points: Vec<(f64, f64)> = way.iter().map(inside).collect();
    points.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
    if points.len() < 3 {
        return None;
    }
    let all = |pick: fn(&(f64, f64)) -> f64| {
        let values = points.iter().map(pick);
        values.fold((f64::MAX, f64::MIN), |(low, high), value| (low.min(value), high.max(value)))
    };
    let ((left, right), (top, bottom)) = (all(|p| p.0), all(|p| p.1));
    let (x, y) = (left.floor(), top.floor());
    let (w, h) = ((right.ceil() - x).max(1.0), (bottom.ceil() - y).max(1.0));
    let corners = points.iter().map(|p| (((p.0 - x) / w) as f32, ((p.1 - y) / h) as f32)).collect();
    let shape = Shape::Freehand(corners);
    // A line there and back is no selection. (Looked at in small: the area as a number is also 0 for an eight.)
    let small = shape.mask((0.0, 0.0, 64.0, 64.0), (0, 0, 64, 64));
    let filled = small.iter().filter(|value| **value > 127).count();
    let sel = Selection { x: x as u32, y: y as u32, w: w as u32, h: h as u32 };
    (filled > 0).then_some((sel, shape))
}

/// Rows in a row of pixels: so many steps the soft edges have downwards. (Across they are exact.)
const STEPS: usize = 4;

impl Shape {
    pub fn is_rectangle(&self) -> bool {
        *self == Shape::Rectangle
    }

    /// Where a row crosses the edge, in order; between the first and the second, the third and the fourth ... is inside.
    fn crossings(&self, place: (f64, f64, f64, f64), y: f64, found: &mut Vec<f64>) {
        let (left, top, right, bottom) = place;
        found.clear();
        match self {
            Shape::Rectangle => {
                if y >= top && y < bottom {
                    found.extend([left, right]);
                }
            }
            Shape::Ellipse => {
                let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
                let part = (y - cy) / ((bottom - top) / 2.0);
                if part.abs() < 1.0 {
                    let half = (right - left) / 2.0 * (1.0 - part * part).sqrt();
                    found.extend([cx - half, cx + half]);
                }
            }
            Shape::Freehand(corners) => {
                let at = |p: &(f32, f32)| {
                    (left + f64::from(p.0) * (right - left), top + f64::from(p.1) * (bottom - top))
                };
                let next = corners.iter().cycle().skip(1);
                for (a, b) in corners.iter().zip(next).map(|(a, b)| (at(a), at(b))) {
                    if (a.1 <= y) != (b.1 <= y) {
                        found.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
                found.sort_by(f64::total_cmp);
            }
        }
    }

    /// How much of each pixel lies inside (0 to 255), row by row, for the pixels `part` (left, top, right, bottom). `place`: where
    /// the rectangle of the selection is in the same pixels.
    pub fn mask(&self, place: (f64, f64, f64, f64), part: (usize, usize, usize, usize)) -> Vec<u8> {
        let (x0, y0, x1, y1) = part;
        let width = x1.saturating_sub(x0);
        let mut mask = vec![0u8; width * y1.saturating_sub(y0)];
        if width == 0 {
            return mask;
        }
        let (mut found, mut sum) = (Vec::new(), vec![0f32; width]);
        for (row, line) in mask.chunks_exact_mut(width).enumerate() {
            sum.fill(0.0);
            for step in 0..STEPS {
                let y = (y0 + row) as f64 + (step as f64 + 0.5) / STEPS as f64;
                self.crossings(place, y, &mut found);
                for span in found.as_chunks::<2>().0 {
                    let from = (span[0] - x0 as f64).clamp(0.0, width as f64);
                    let to = (span[1] - x0 as f64).clamp(0.0, width as f64);
                    if to <= from {
                        continue;
                    }
                    let (first, last) = (from as usize, (to.ceil() as usize).min(width) - 1);
                    if first == last {
                        sum[first] += (to - from) as f32;
                    } else {
                        sum[first] += (first as f64 + 1.0 - from) as f32;
                        sum[first + 1..last].iter_mut().for_each(|value| *value += 1.0);
                        sum[last] += (to - last as f64) as f32;
                    }
                }
            }
            for (to, sum) in line.iter_mut().zip(&sum) {
                *to = (sum / STEPS as f32 * 255.0).round().min(255.0) as u8;
            }
        }
        mask
    }

    /// The edge as commands of a path of this size.
    pub fn outline(&self, w: f32, h: f32) -> String {
        let mut path = String::new();
        match self {
            Shape::Rectangle => {}
            Shape::Ellipse => {
                let (x, y) = (w / 2.0, h / 2.0);
                let _ = write!(
                    path,
                    "M 0 {y:.1} A {x:.1} {y:.1} 0 1 1 {w:.1} {y:.1} A {x:.1} {y:.1} 0 1 1 0 {y:.1} Z"
                );
            }
            Shape::Freehand(corners) => {
                for (at, (x, y)) in corners.iter().enumerate() {
                    let _ = write!(path, "{} {:.1} {:.1} ", if at == 0 { 'M' } else { 'L' }, x * w, y * h);
                }
                path.push('Z');
            }
        }
        path
    }
}

/// A part of the image; what lies outside of the form becomes see-through.
pub fn cut_out(img: &image::DynamicImage, sel: Selection, shape: &Shape) -> image::RgbaImage {
    let mut part = img.crop_imm(sel.x, sel.y, sel.w, sel.h).to_rgba8();
    if !shape.is_rectangle() {
        let (w, h) = part.dimensions();
        let mask = shape.mask((0.0, 0.0, f64::from(w), f64::from(h)), (0, 0, w as usize, h as usize));
        for (pixel, inside) in part.pixels_mut().zip(mask) {
            pixel.0[3] = mixed(0, pixel.0[3], inside);
            if inside == 0 {
                // (What is not seen must not stay in the file.)
                pixel.0 = [0; 4];
            }
        }
    }
    part
}

/// `new` where the mask is full, `old` where it is empty.
pub fn mixed(old: u8, new: u8, mask: u8) -> u8 {
    let mask = u32::from(mask);
    ((u32::from(new) * mask + u32::from(old) * (255 - mask) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgba, RgbaImage};

    fn full(shape: &Shape, w: usize, h: usize) -> Vec<u8> {
        shape.mask((0.0, 0.0, w as f64, h as f64), (0, 0, w, h))
    }

    #[test]
    fn the_mask_of_an_ellipse() {
        let mask = full(&Shape::Ellipse, 200, 100);
        let at = |x: usize, y: usize| mask[y * 200 + x];
        assert_eq!((at(100, 50), at(0, 0), at(199, 99), at(3, 50)), (255, 0, 0, 255));
        let area = mask.iter().map(|value| f64::from(*value)).sum::<f64>() / 255.0;
        assert!((area - std::f64::consts::PI * 100.0 * 50.0).abs() < 20.0, "{area}");
        assert!(mask.iter().any(|value| (1..255).contains(value)), "soft edges");
        assert!(full(&Shape::Rectangle, 7, 5).iter().all(|value| *value == 255));
        // Only a part of it, as the canvas shows it.
        let part = Shape::Ellipse.mask((-50.0, -20.0, 150.0, 80.0), (0, 0, 60, 40));
        assert_eq!(part[10 * 60 + 5], at(55, 30));
    }

    #[test]
    fn a_line_drawn_by_hand() {
        // A triangle, partly outside of the image.
        let (sel, shape) =
            around(&[(10.0, 10.0), (110.0, 10.0), (10.0, 60.0), (-5.0, 30.0)], 100, 100).unwrap();
        assert_eq!(sel, Selection { x: 0, y: 10, w: 100, h: 50 });
        let mask = full(&shape, 100, 50);
        assert_eq!((mask[5 * 100 + 30], mask[45 * 100 + 90]), (255, 0));
        // It grows with its rectangle.
        assert_eq!(full(&shape, 200, 100)[10 * 200 + 60], 255);
        assert_eq!(around(&[(1.0, 1.0), (50.0, 1.0)], 100, 100), None);
        assert_eq!(around(&[(1.0, 1.0), (50.0, 1.0), (1.0, 1.0)], 100, 100), None, "there and back");
        assert_eq!(around(&[], 100, 100), None);
        // An eight has no hole where the lines cross, but two halves.
        let (_, eight) =
            around(&[(0.0, 0.0), (100.0, 100.0), (100.0, 0.0), (0.0, 100.0), (0.0, 40.0)], 100, 100).unwrap();
        let mask = full(&eight, 100, 100);
        assert_eq!((mask[50 * 100 + 90], mask[10 * 100 + 50]), (255, 0));
        assert!(eight.outline(10.0, 10.0).starts_with("M 0.0 0.0 L 10.0 10.0"));
    }

    #[test]
    fn cut_out_is_see_through_outside() {
        let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(60, 60, Rgba([200, 100, 50, 255])));
        let cut = cut_out(&img, Selection { x: 10, y: 10, w: 40, h: 40 }, &Shape::Ellipse);
        assert_eq!(cut.dimensions(), (40, 40));
        assert_eq!((cut.get_pixel(20, 20).0, cut.get_pixel(0, 0).0), ([200, 100, 50, 255], [0; 4]));
        let whole = cut_out(&img, Selection { x: 10, y: 10, w: 40, h: 40 }, &Shape::Rectangle);
        assert!(whole.pixels().all(|pixel| pixel.0[3] == 255));
    }
}
