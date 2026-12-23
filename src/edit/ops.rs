// The edit operations: rotate, flip, crop, resize. Each one makes a new image from the old one; the history
// (history.rs) keeps the list, so every step can be undone.

use std::sync::Arc;

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::DynamicImage;

use super::document::{apply_straighten, Straighten};
use super::drawing::{apply_drawing, Item};
use super::effect::{apply_effect, Effect};
use super::enhance::{auto_enhance, Enhance};
use super::filters::{apply_filter, inner_size, rotate_angle, Filter};
use super::overlay::{draw_text, draw_watermark, TextOverlay, Watermark};
use super::redeye::{apply_red_eye, Pupil};
use super::tone::{apply_tone, Tone};
use crate::view::Selection;

#[derive(Debug, Clone, PartialEq)]
pub enum EditOp {
    Crop(Selection),
    /// Clockwise.
    Rotate90,
    Rotate180,
    /// Clockwise, = 90 degrees to the left.
    Rotate270,
    FlipH,
    FlipV,
    Resize {
        w: u32,
        h: u32,
    },
    /// Clockwise by any angle; the corners get `background` (None = transparent), or are cut off with `crop`.
    RotateAngle {
        degrees: f32,
        background: Option<[u8; 4]>,
        crop: bool,
    },
    /// A photographed paper as a regular rectangle.
    Straighten(Straighten),
    Filter(Filter),
    /// Levels, curves and colour correction.
    Tone(Box<Tone>),
    /// "Improve image".
    Enhance(Enhance),
    /// Blur, pixelate, sharpen.
    Effect(Effect),
    /// A red pupil made dark.
    RedEye(Pupil),
    /// Another picture in its place: the developed RAW file.
    Replace(Arc<DynamicImage>),
    /// Arrows, lines, numbers ... (the whole drawing is one step).
    Draw(Vec<Item>),
    Text(TextOverlay),
    Watermark(Watermark),
}

/// The result of one operation (the input stays untouched).
pub fn apply(img: &DynamicImage, op: &EditOp) -> DynamicImage {
    match op {
        EditOp::Rotate90 => img.rotate90(),
        EditOp::Rotate180 => img.rotate180(),
        EditOp::Rotate270 => img.rotate270(),
        EditOp::FlipH => img.fliph(),
        EditOp::FlipV => img.flipv(),
        EditOp::Crop(sel) => {
            // Cut to the image, in case the selection was made on a larger image (it never is, but cheap to be sure).
            let x = sel.x.min(img.width().saturating_sub(1));
            let y = sel.y.min(img.height().saturating_sub(1));
            let w = sel.w.clamp(1, img.width() - x);
            let h = sel.h.clamp(1, img.height() - y);
            img.crop_imm(x, y, w, h)
        }
        EditOp::Resize { w, h } => resize_lanczos(img, (*w).max(1), (*h).max(1)),
        EditOp::RotateAngle { degrees, background, crop } => {
            let turned = rotate_angle(img, *degrees, *background);
            if !*crop {
                return turned;
            }
            let (w, h) = inner_size(img.width(), img.height(), *degrees);
            let (w, h) = (w.min(turned.width()), h.min(turned.height()));
            turned.crop_imm((turned.width() - w) / 2, (turned.height() - h) / 2, w, h)
        }
        EditOp::Straighten(s) => apply_straighten(img, s),
        EditOp::Filter(filter) => apply_filter(img, *filter),
        EditOp::Tone(tone) => apply_tone(img, tone),
        EditOp::Enhance(enhance) => auto_enhance(img, enhance),
        EditOp::Effect(effect) => apply_effect(img, effect),
        EditOp::RedEye(pupil) => apply_red_eye(img, pupil),
        EditOp::Replace(picture) => DynamicImage::clone(picture),
        EditOp::Draw(items) => apply_drawing(img, items),
        // Checked before the step was added (the app shows the error then); a later failure (e.g. the watermark
        // file was deleted meanwhile) leaves the image as it was instead of failing the replay.
        EditOp::Text(text) => draw_text(img, text).unwrap_or_else(|_| img.clone()),
        EditOp::Watermark(mark) => draw_watermark(img, mark).unwrap_or_else(|_| img.clone()),
    }
}

/// True for the operations a JPEG can get without re-encoding (libjpeg-turbo transform, task 8).
pub fn is_jpeg_lossless_op(op: &EditOp) -> bool {
    matches!(
        op,
        EditOp::Crop(_)
            | EditOp::Rotate90
            | EditOp::Rotate180
            | EditOp::Rotate270
            | EditOp::FlipH
            | EditOp::FlipV
    )
}

/// New size with the same aspect ratio for a new width (at least 1 pixel).
pub fn height_for_width(w: u32, h: u32, new_w: u32) -> u32 {
    ((f64::from(h) * f64::from(new_w) / f64::from(w.max(1))).round() as u32).max(1)
}

/// High quality resize (Lanczos3). Images with alpha keep it; others come back as RGB.
pub(crate) fn resize_lanczos(img: &DynamicImage, w: u32, h: u32) -> DynamicImage {
    let has_alpha = img.color().has_alpha();
    let rgba = img.to_rgba8();
    let src = ImageRef::new(rgba.width(), rgba.height(), rgba.as_raw(), PixelType::U8x4)
        .expect("RgbaImage buffer matches its size");
    let mut dst = Image::new(w, h, PixelType::U8x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    Resizer::new().resize(&src, &mut dst, &options).expect("same pixel type on both sides");
    let out = image::RgbaImage::from_raw(w, h, dst.into_vec()).expect("buffer matches its size");
    if has_alpha {
        DynamicImage::ImageRgba8(out)
    } else {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(out).to_rgb8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::load_image;
    use crate::test_fixtures::{red_corner_image, temp_dir, write_jpeg_with_orientation};
    use crate::view::ViewState;

    fn is_red(img: &DynamicImage, x: u32, y: u32) -> bool {
        let p = img.to_rgb8().get_pixel(x, y).0;
        p[0] > 200 && p[1] < 80 && p[2] < 80
    }

    #[test]
    fn cut_off_edges_leave_no_background() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 200, image::Rgb([10, 200, 30])));
        for degrees in [-44.0, -3.5, 0.4, 7.0, 30.0, 60.0, 100.0, 180.0] {
            let op = EditOp::RotateAngle { degrees, background: Some([255, 0, 0, 255]), crop: true };
            let cut = apply(&img, &op).to_rgb8();
            assert!(cut.pixels().all(|p| p.0[0] < 14), "{degrees}");
            assert!(cut.width() > 100 && cut.height() > 60, "{degrees}: {:?}", cut.dimensions());
        }
    }

    #[test]
    fn rotate90_dimensions_and_corner() {
        let img = DynamicImage::ImageRgb8(red_corner_image(64, 48));
        let rotated = apply(&img, &EditOp::Rotate90);
        assert_eq!((rotated.width(), rotated.height()), (48, 64));
        assert!(is_red(&rotated, 44, 4));
        let left = apply(&img, &EditOp::Rotate270);
        assert!(is_red(&left, 4, 60));
        let flipped = apply(&img, &EditOp::FlipH);
        assert!(is_red(&flipped, 60, 4));
    }

    #[test]
    fn crop_exact_pixels() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([x as u8, y as u8, 7])
        }));
        let cropped = apply(&img, &EditOp::Crop(Selection { x: 10, y: 5, w: 20, h: 10 }));
        assert_eq!((cropped.width(), cropped.height()), (20, 10));
        assert_eq!(cropped.to_rgb8().get_pixel(0, 0).0, [10, 5, 7]);
    }

    #[test]
    fn crop_on_orientation_6_image() {
        // What the user sees (already turned by EXIF 6) is what gets cropped: the red corner is top-right there.
        let dir = temp_dir("crop6");
        let path = dir.join("o6.jpg");
        write_jpeg_with_orientation(&path, 64, 48, 6);
        let loaded = load_image(&path).unwrap();
        let view = ViewState::new(48, 64, 48.0, 64.0); // 1:1 on screen
        let sel = Selection::from_drag(&view, (38.0, 0.0), (48.0, 10.0)).unwrap();
        let cropped = apply(&loaded.image, &EditOp::Crop(sel));
        assert_eq!((cropped.width(), cropped.height()), (10, 10));
        assert!(is_red(&cropped, 5, 5));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resize_keeps_aspect_when_asked() {
        assert_eq!(height_for_width(4000, 3000, 1000), 750);
        let img = DynamicImage::ImageRgb8(red_corner_image(400, 300));
        let small = apply(&img, &EditOp::Resize { w: 100, h: height_for_width(400, 300, 100) });
        assert_eq!((small.width(), small.height()), (100, 75));
        assert!(!small.color().has_alpha());
        assert!(is_red(&small, 1, 1));
        assert!(
            is_jpeg_lossless_op(&EditOp::Rotate90) && !is_jpeg_lossless_op(&EditOp::Resize { w: 1, h: 1 })
        );
        assert!(!is_jpeg_lossless_op(&EditOp::RotateAngle { degrees: 90.0, background: None, crop: false }));
        assert!(!is_jpeg_lossless_op(&EditOp::Filter(Filter::Invert)));
        assert!(!is_jpeg_lossless_op(&EditOp::Tone(Box::default())));
    }
}
