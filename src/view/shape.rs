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
    /// Corners of closed lines, from 0 to 1 across and down the rectangle: so they grow and move with it. A line inside of another
    /// one is a hole.
    Freehand(Arc<[Vec<(f32, f32)>]>),
}

/// The selection for a line drawn by hand (image pixels), cut to the image. None: it goes around nothing.
pub fn around(way: &[(f64, f64)], img_w: u32, img_h: u32) -> Option<(Selection, Shape)> {
    let inside = |(x, y): &(f64, f64)| (x.clamp(0.0, f64::from(img_w)), y.clamp(0.0, f64::from(img_h)));
    let mut points: Vec<(f64, f64)> = way.iter().map(inside).collect();
    points.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
    around_all(&[points])
}

/// The same for several closed lines inside of the image; one inside of another is a hole.
pub fn around_all(lines: &[Vec<(f64, f64)>]) -> Option<(Selection, Shape)> {
    let lines: Vec<_> = lines.iter().filter(|line| line.len() > 2).collect();
    if lines.is_empty() {
        return None;
    }
    let all = |pick: fn(&(f64, f64)) -> f64| {
        let values = lines.iter().flat_map(|line| line.iter()).map(pick);
        values.fold((f64::MAX, f64::MIN), |(low, high), value| (low.min(value), high.max(value)))
    };
    let ((left, right), (top, bottom)) = (all(|p| p.0), all(|p| p.1));
    let (x, y) = (left.floor(), top.floor());
    let (w, h) = ((right.ceil() - x).max(1.0), (bottom.ceil() - y).max(1.0));
    let corner = |p: &(f64, f64)| (((p.0 - x) / w) as f32, ((p.1 - y) / h) as f32);
    let shape = Shape::Freehand(lines.iter().map(|line| line.iter().map(corner).collect()).collect());
    // A line there and back is no selection. (Looked at in small: the area as a number is also 0 for an eight.)
    let small = shape.mask((0.0, 0.0, 64.0, 64.0), (0, 0, 64, 64));
    let filled = small.iter().filter(|value| **value > 127).count();
    let sel = Selection { x: x as u32, y: y as u32, w: w as u32, h: h as u32 };
    (filled > 0).then_some((sel, shape))
}

/// The selection with another one added to it, or without that one. None: nothing is left. `longest`: so many pixels the longer
/// side of the masks may have in which this is done.
pub fn combined(
    (sel, shape): (Selection, &Shape),
    (other, other_shape): (Selection, &Shape),
    add: bool,
    longest: f64,
) -> Option<(Selection, Shape)> {
    let ends = |sel: Selection| [sel.x, sel.y, sel.x + sel.w, sel.y + sel.h].map(f64::from);
    let ([mut left, mut top, mut right, mut bottom], second) = (ends(sel), ends(other));
    if add {
        (left, top) = (left.min(second[0]), top.min(second[1]));
        (right, bottom) = (right.max(second[2]), bottom.max(second[3]));
    }
    let scale = (longest / (right - left).max(bottom - top)).min(1.0);
    let size = |length: f64| (length * scale).ceil().max(1.0) as usize;
    let (w, h) = (size(right - left), size(bottom - top));
    let mask = |sel: Selection, shape: &Shape| {
        let [x0, y0, x1, y1] = ends(sel);
        let place = |x: f64, y: f64| ((x - left) * scale, (y - top) * scale);
        let ((x0, y0), (x1, y1)) = (place(x0, y0), place(x1, y1));
        shape.mask((x0, y0, x1, y1), (0, 0, w, h))
    };
    let both = mask(sel, shape).into_iter().zip(mask(other, other_shape));
    let values: Vec<f32> = both
        .map(|(one, other)| f32::from(if add { one.max(other) } else { one.min(255 - other) }) / 255.0)
        .collect();
    let back = |(x, y): &(f32, f32)| {
        ((f64::from(*x) / scale + left).min(right), (f64::from(*y) / scale + top).min(bottom))
    };
    let lines = crate::outline::around(&values, w, h, 4.0);
    around_all(&lines.iter().map(|line| line.iter().map(back).collect()).collect::<Vec<_>>())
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
            Shape::Freehand(lines) => {
                let at = |p: &(f32, f32)| {
                    (left + f64::from(p.0) * (right - left), top + f64::from(p.1) * (bottom - top))
                };
                let steps = lines.iter().flat_map(|line| line.iter().zip(line.iter().cycle().skip(1)));
                for (a, b) in steps.map(|(a, b)| (at(a), at(b))) {
                    if (a.1 <= y) != (b.1 <= y) {
                        found.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
                found.sort_by(f64::total_cmp);
            }
        }
    }

    /// Is this place of the image inside of the form?
    pub fn holds(&self, sel: Selection, x: f64, y: f64) -> bool {
        let [left, top, w, h] = [sel.x, sel.y, sel.w, sel.h].map(f64::from);
        let mut found = Vec::new();
        self.crossings((left, top, left + w, top + h), y, &mut found);
        found.as_chunks::<2>().0.iter().any(|span| x >= span[0] && x < span[1])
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
            Shape::Freehand(lines) => {
                for line in lines.iter() {
                    for (at, (x, y)) in line.iter().enumerate() {
                        let _ =
                            write!(path, "{} {:.1} {:.1} ", if at == 0 { 'M' } else { 'L' }, x * w, y * h);
                    }
                    path.push_str("Z ");
                }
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
        // Two things, and a hole in the first one.
        let square = |x: f64, y: f64, s: f64| vec![(x, y), (x + s, y), (x + s, y + s), (x, y + s)];
        let lines =
            [square(20.0, 10.0, 40.0), square(30.0, 20.0, 20.0), square(80.0, 10.0, 20.0), vec![(1.0, 1.0)]];
        let (sel, several) = around_all(&lines).unwrap();
        assert_eq!(sel, Selection { x: 20, y: 10, w: 80, h: 40 });
        let mask = full(&several, 80, 40);
        let at = |x: usize, y: usize| mask[(y - 10) * 80 + x - 20];
        assert_eq!([at(25, 30), at(40, 30), at(70, 15), at(90, 15), at(90, 40)], [255, 0, 0, 255, 0]);
        assert_eq!(several.outline(80.0, 40.0).matches('M').count(), 3);
        assert_eq!(around_all(&[]), None);
    }

    #[test]
    fn adding_and_taking_away() {
        let square = |x, y, side| Selection { x, y, w: side, h: side };
        let area = |found: &Option<(Selection, Shape)>| {
            let (sel, shape) = found.as_ref().unwrap();
            let mask = full(shape, sel.w as usize, sel.h as usize);
            mask.iter().map(|value| f64::from(*value)).sum::<f64>() / 255.0
        };
        let first = (square(100, 100, 100), &Shape::Rectangle);
        let more = combined(first, (square(150, 150, 100), &Shape::Rectangle), true, 2048.0);
        assert_eq!(more.as_ref().unwrap().0, Selection { x: 100, y: 100, w: 150, h: 150 });
        assert!((area(&more) - 17_500.0).abs() < 60.0, "{}", area(&more));
        // A hole, and beside it another thing.
        assert!(Shape::Ellipse.holds(square(100, 100, 100), 150.0, 150.0));
        assert!(!Shape::Ellipse.holds(square(100, 100, 100), 102.0, 102.0));
        let less = combined(first, (square(130, 130, 40), &Shape::Ellipse), false, 2048.0);
        assert!((area(&less) - (10_000.0 - std::f64::consts::PI * 400.0)).abs() < 60.0, "{}", area(&less));
        let (sel, shape) = less.unwrap();
        let apart = combined((sel, &shape), (square(300, 100, 50), &Shape::Rectangle), true, 2048.0);
        assert_eq!(apart.as_ref().unwrap().0, Selection { x: 100, y: 100, w: 250, h: 100 });
        assert!((area(&apart) - (12_500.0 - std::f64::consts::PI * 400.0)).abs() < 80.0);
        // In a smaller mask nearly the same; and nothing is left.
        let rough = combined(first, (square(150, 150, 100), &Shape::Rectangle), true, 50.0);
        assert!((area(&rough) - 17_500.0).abs() < 500.0, "{}", area(&rough));
        assert_eq!(combined(first, (square(90, 90, 200), &Shape::Rectangle), false, 2048.0), None);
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
