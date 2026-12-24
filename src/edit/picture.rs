// A picture laid on the image as an element of the drawing (pasted or from a file).

use std::sync::{Arc, OnceLock};

use image::RgbaImage;
use tiny_skia::{
    FillRule, FilterQuality, IntSize, Paint, PathBuilder, Pattern, Pixmap, PixmapMut, PixmapPaint, PixmapRef,
    Rect, SpreadMode, Transform,
};

/// Shared: copying the element (undo, moving) does not copy the pixels.
#[derive(Clone)]
pub struct Picture(Arc<Pixels>);

struct Pixels {
    /// The whole picture and its halved copies (drawn small, the whole one would flicker).
    levels: Vec<Pixmap>,
    see_through: bool,
    /// Its outline in black, small: for the shadow of a picture with transparent parts.
    outline: OnceLock<Pixmap>,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Picture) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (w, h) = self.size();
        write!(f, "Picture({w}x{h})")
    }
}

impl Picture {
    /// None: a picture without pixels.
    pub fn new(image: RgbaImage) -> Option<Picture> {
        let size = IntSize::from_wh(image.width(), image.height())?;
        let mut pixels = image.into_raw();
        let mut see_through = false;
        for p in pixels.as_chunks_mut::<4>().0 {
            if p[3] < 255 {
                see_through = true;
                let alpha = u16::from(p[3]);
                p[..3].iter_mut().for_each(|c| *c = ((u16::from(*c) * alpha + 127) / 255) as u8);
            }
        }
        let mut levels = vec![Pixmap::from_vec(pixels, size)?];
        while let Some(half) = levels.last().and_then(halved) {
            levels.push(half);
        }
        Some(Picture(Arc::new(Pixels { levels, see_through, outline: OnceLock::new() })))
    }

    pub fn size(&self) -> (u32, u32) {
        (self.0.levels[0].width(), self.0.levels[0].height())
    }

    pub fn is_see_through(&self) -> bool {
        self.0.see_through
    }

    /// This pixel is not transparent.
    pub fn covers(&self, x: u32, y: u32) -> bool {
        self.0.levels[0].pixel(x, y).is_some_and(|pixel| pixel.alpha() > 0)
    }

    /// The same shape in one colour.
    pub fn tinted(&self, color: [u8; 3]) -> Option<Picture> {
        let whole = &self.0.levels[0];
        let mut pixels = RgbaImage::new(whole.width(), whole.height());
        for (to, from) in pixels.as_mut().as_chunks_mut::<4>().0.iter_mut().zip(whole.pixels()) {
            *to = [color[0], color[1], color[2], from.alpha()];
        }
        Picture::new(pixels)
    }

    /// Draws it into the rectangle (left, top, width, height) of the canvas, then turned. `pixels`: enlarged, its pixels are seen,
    /// like those of the image.
    pub fn draw(
        &self,
        canvas: &mut PixmapMut,
        (l, t, w, h): (f32, f32, f32, f32),
        turning: Transform,
        opacity: f32,
        pixels: bool,
    ) {
        // The smallest copy that still has enough pixels.
        let enough = |level: &&Pixmap| level.width() as f32 >= w && level.height() as f32 >= h;
        let level = self.0.levels.iter().rev().find(enough).unwrap_or(&self.0.levels[0]);
        let (sx, sy) = (w / level.width() as f32, h / level.height() as f32);
        let place = Transform::from_row(sx, 0.0, 0.0, sy, l, t).post_concat(turning);
        if !turning.is_identity() {
            return draw_turned(canvas, level.as_ref(), place, opacity);
        }
        // In its own size: pixel for pixel, nothing is blurred.
        if (w - level.width() as f32).abs() < 0.01 && (h - level.height() as f32).abs() < 0.01 {
            let paint = PixmapPaint { opacity, ..PixmapPaint::default() };
            canvas.draw_pixmap(
                l.round() as i32,
                t.round() as i32,
                level.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
        } else {
            let quality = if pixels && sx >= 1.0 { FilterQuality::Nearest } else { FilterQuality::Bilinear };
            draw_scaled(canvas, level.as_ref(), place, opacity, quality);
        }
    }

    /// The soft shadow of a picture with transparent parts; `soft`: how far it reaches.
    pub fn draw_shadow(
        &self,
        canvas: &mut PixmapMut,
        (l, t, w, h): (f32, f32, f32, f32),
        turning: Transform,
        soft: f32,
    ) {
        let outline = self.0.outline.get_or_init(|| {
            let small = self.0.levels.iter().find(|level| level.width().max(level.height()) <= 512);
            let mut outline = small.or(self.0.levels.last()).unwrap_or(&self.0.levels[0]).clone();
            outline.data_mut().as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[..3].fill(0));
            outline
        });
        let (sx, sy) = (w / outline.width() as f32, h / outline.height() as f32);
        let place = Transform::from_row(sx, 0.0, 0.0, sy, l, t).post_concat(turning);
        for step in 0..12 {
            let (sin, cos) = (step as f32 * std::f32::consts::TAU / 12.0).sin_cos();
            let far = soft * if step % 2 == 0 { 0.9 } else { 0.45 };
            // (Always down to the right, however the picture is turned.)
            let place = place.post_translate(soft * 0.4 + cos * far, soft * 0.6 + sin * far);
            draw_scaled(canvas, outline.as_ref(), place, 0.05, FilterQuality::Bilinear);
        }
    }
}

/// Turned: with smooth edges.
fn draw_turned(canvas: &mut PixmapMut, picture: PixmapRef, place: Transform, opacity: f32) {
    let Some(whole) = Rect::from_xywh(0.0, 0.0, picture.width() as f32, picture.height() as f32) else {
        return;
    };
    let (still, quality) = (Transform::identity(), FilterQuality::Bilinear);
    let shader = Pattern::new(picture, SpreadMode::Pad, quality, opacity, still);
    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
    canvas.fill_path(&PathBuilder::from_rect(whole), &paint, FillRule::Winding, place, None);
}

fn draw_scaled(
    canvas: &mut PixmapMut,
    picture: PixmapRef,
    place: Transform,
    opacity: f32,
    quality: FilterQuality,
) {
    let paint = PixmapPaint { opacity, quality, ..PixmapPaint::default() };
    canvas.draw_pixmap(0, 0, picture, &paint, place, None);
}

/// Half as wide and high; None when there is nothing to gain any more.
fn halved(from: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (from.width() as usize, from.height() as usize);
    if w.min(h) < 2 || w.max(h) <= 64 {
        return None;
    }
    let mut to = Pixmap::new((w / 2) as u32, (h / 2) as u32)?;
    let (new_w, pixels) = (w / 2, from.data());
    for (y, row) in to.data_mut().chunks_exact_mut(new_w * 4).enumerate() {
        let (above, below) = (&pixels[2 * y * w * 4..], &pixels[(2 * y + 1) * w * 4..]);
        for (x, out) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for (k, c) in out.iter_mut().enumerate() {
                let sum = |row: &[u8]| u16::from(row[x * 8 + k]) + u16::from(row[x * 8 + 4 + k]);
                *c = ((sum(above) + sum(below) + 2) / 4) as u8;
            }
        }
    }
    Some(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn halving_keeps_the_colour() {
        let picture = Picture::new(RgbaImage::from_pixel(301, 200, Rgba([200, 100, 50, 128]))).unwrap();
        assert!(picture.is_see_through());
        assert_eq!(picture.size(), (301, 200));
        let last = picture.0.levels.last().unwrap();
        assert!(last.width() <= 64);
        let p = last.pixel(3, 3).unwrap();
        assert!(p.alpha() == 128 && p.red().abs_diff(100) <= 1, "{p:?}");
        assert!(Picture::new(RgbaImage::new(0, 5)).is_none());
    }

    #[test]
    fn own_size_is_pixel_for_pixel() {
        let source = RgbaImage::from_fn(9, 7, |x, y| Rgba([x as u8 * 20, y as u8 * 30, 7, 255]));
        let picture = Picture::new(source.clone()).unwrap();
        let mut canvas = Pixmap::new(20, 20).unwrap();
        picture.draw(&mut canvas.as_mut(), (4.3, 5.0, 9.0, 7.0), Transform::identity(), 1.0, false);
        for (x, y, p) in source.enumerate_pixels() {
            let q = canvas.pixel(x + 4, y + 5).unwrap();
            assert_eq!([q.red(), q.green(), q.blue(), q.alpha()], p.0);
        }
        assert_eq!(canvas.pixel(3, 5).unwrap().alpha(), 0);
    }
}
