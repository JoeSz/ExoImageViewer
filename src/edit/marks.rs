// What the user paints over to take it out of the picture (round 4, task 50): strokes of a round brush. A stroke that comes
// back to its start goes around something: then all of it is meant.

use image::{DynamicImage, RgbImage, RgbaImage};
use tiny_skia::{FillRule, LineCap, LineJoin, Mask, PathBuilder, Transform};

use super::drawing::{freehand_path, stroke};

type Point = (f64, f64);

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Places in the image.
    pub points: Vec<Point>,
    /// Width of the brush in image pixels.
    pub size: f64,
}

impl Mark {
    fn is_ring(&self) -> bool {
        let (Some(first), Some(last)) = (self.points.first(), self.points.last()) else { return false };
        let way: f64 = self.points.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
        way > 5.0 * self.size && distance(*first, *last) < (0.12 * way).max(1.5 * self.size)
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Everything that is marked, as seen in a window of this size: an image pixel is `zoom` large, `origin` is the image place
/// at its top left corner. None: it would be too large.
pub fn mask_of(marks: &[Mark], width: u32, height: u32, zoom: f64, origin: Point) -> Option<Mask> {
    let mut mask = Mask::new(width, height)?;
    for mark in marks {
        let to = |p: &Point| (((p.0 - origin.0) * zoom) as f32, ((p.1 - origin.1) * zoom) as f32);
        let points: Vec<(f32, f32)> = mark.points.iter().map(to).collect();
        let Some(path) = freehand_path(&points) else { continue };
        let line = stroke((mark.size * zoom).max(1.0) as f32, LineCap::Round, LineJoin::Round);
        if let Some(outline) = path.stroke(&line, 1.0) {
            mask.fill_path(&outline, FillRule::Winding, true, Transform::identity());
        }
        if mark.is_ring() {
            let mut inside = PathBuilder::new();
            inside.move_to(points[0].0, points[0].1);
            points[1..].iter().for_each(|p| inside.line_to(p.0, p.1));
            inside.close();
            if let Some(inside) = inside.finish() {
                mask.fill_path(&inside, FillRule::Winding, true, Transform::identity());
            }
        }
    }
    Some(mask)
}

/// The image for the plugin: see-through where something is marked. None: nothing of the image is.
pub fn with_marks(image: &DynamicImage, marks: &[Mark]) -> Option<RgbaImage> {
    let mask = mask_of(marks, image.width(), image.height(), 1.0, (0.0, 0.0))?;
    if mask.data().iter().all(|value| *value < 128) {
        return None;
    }
    let mut marked = image.to_rgba8();
    for (pixel, value) in marked.pixels_mut().zip(mask.data()) {
        pixel[3] = if *value < 128 { 255 } else { 0 };
    }
    Some(marked)
}

/// The answer of the plugin with the transparency that the image had before.
pub fn without_marks(before: &DynamicImage, answer: &DynamicImage) -> DynamicImage {
    if !before.color().has_alpha() {
        return DynamicImage::ImageRgb8(match answer {
            DynamicImage::ImageRgb8(answer) => answer.clone(),
            other => RgbImage::from(other.to_rgb8()),
        });
    }
    let (before, mut answer) = (before.to_rgba8(), answer.to_rgba8());
    answer.pixels_mut().zip(before.pixels()).for_each(|(new, old)| new[3] = old[3]);
    DynamicImage::ImageRgba8(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(mask: &Mask, x: u32, y: u32) -> u8 {
        mask.data()[(y * mask.width() + x) as usize]
    }

    #[test]
    fn a_ring_marks_what_is_inside() {
        let ring = |turn: f64| Mark {
            points: (0..=40)
                .map(|step| turn * f64::from(step) / 40.0)
                .map(|angle| (100.0 + 50.0 * angle.cos(), 80.0 + 50.0 * angle.sin()))
                .collect(),
            size: 10.0,
        };
        let closed = mask_of(&[ring(6.1)], 200, 160, 1.0, (0.0, 0.0)).unwrap();
        assert_eq!((at(&closed, 100, 80), at(&closed, 150, 80), at(&closed, 170, 80)), (255, 255, 0));
        // Half a circle is only a line.
        let open = mask_of(&[ring(3.1)], 200, 160, 1.0, (0.0, 0.0)).unwrap();
        assert_eq!((at(&open, 100, 90), at(&open, 100, 130)), (0, 255));
        // A click is a dot; seen twice as large, and moved.
        let dot = Mark { points: vec![(50.0, 40.0)], size: 20.0 };
        let mask = mask_of(&[dot], 100, 100, 2.0, (30.0, 20.0)).unwrap();
        assert_eq!((at(&mask, 40, 40), at(&mask, 57, 40), at(&mask, 65, 40)), (255, 255, 0));
    }

    #[test]
    fn the_transparency_of_the_image_stays() {
        let image = RgbaImage::from_fn(60, 40, |x, _| image::Rgba([x as u8, 1, 2, 100 + x as u8]));
        let image = DynamicImage::ImageRgba8(image);
        let mark = Mark { points: vec![(30.0, 20.0)], size: 12.0 };
        let marked = with_marks(&image, std::slice::from_ref(&mark)).unwrap();
        assert_eq!((marked.get_pixel(30, 20).0, marked.get_pixel(5, 5).0), ([30, 1, 2, 0], [5, 1, 2, 255]));
        let back = without_marks(&image, &DynamicImage::ImageRgba8(marked));
        assert_eq!(back, image);
        let plain = DynamicImage::ImageRgb8(image.to_rgb8());
        assert_eq!(without_marks(&plain, &image), plain);
        let beside = Mark { points: vec![(300.0, 20.0)], ..mark };
        assert!(with_marks(&image, &[beside]).is_none());
    }
}
