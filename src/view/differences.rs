// Where two images differ, for the comparison: every differing pixel is painted red over the finished picture.

use image::{DynamicImage, RgbaImage};
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::render::{rgba_from, scaled_to};
use super::ViewState;
use crate::edit::par_rows;

/// How far the two are from each other at every pixel (the most different channel, 0..255), as large as the smaller one
/// of them.
pub struct Differences {
    /// The whole map and its halved copies. These keep the largest of four values: a single differing pixel is seen on
    /// a small picture of a large photo too.
    levels: Vec<Level>,
    /// How many pixels have which difference.
    counts: [u64; 256],
}

struct Level {
    w: usize,
    h: usize,
    values: Vec<u8>,
}

/// Transparent pixels look the same, whatever colour they have.
fn seen(p: &[u8]) -> [i32; 4] {
    let alpha = i32::from(p[3]);
    [0, 1, 2, 3].map(|k| if k == 3 { alpha } else { (i32::from(p[k]) * alpha + 127) / 255 })
}

impl Differences {
    pub fn between(a: &DynamicImage, b: &DynamicImage) -> Differences {
        let pixels = |img: &DynamicImage| u64::from(img.width()) * u64::from(img.height());
        let (small, large) = if pixels(a) <= pixels(b) { (a, b) } else { (b, a) };
        let (small, mut large): (RgbaImage, RgbaImage) = (rgba_from(small), rgba_from(large));
        let (w, h) = small.dimensions();
        if large.dimensions() != (w, h) {
            large = scaled_to(&large, w, h);
        }
        let (w, h) = (w as usize, h as usize);
        let mut values = vec![0; w * h];
        let (small, large) = (small.as_raw(), large.as_raw());
        par_rows(&mut values, w, |y, row| {
            let part = |of: &[u8]| of[y * w * 4..(y + 1) * w * 4].to_vec();
            let (a, b) = (part(small), part(large));
            for ((value, a), b) in row.iter_mut().zip(a.as_chunks::<4>().0).zip(b.as_chunks::<4>().0) {
                if a != b {
                    let (a, b) = (seen(a), seen(b));
                    *value = (0..4).map(|k| (a[k] - b[k]).abs()).max().unwrap_or(0).min(255) as u8;
                }
            }
        });
        let mut counts = [0; 256];
        values.iter().for_each(|v| counts[usize::from(*v)] += 1);
        let mut levels = vec![Level { w, h, values }];
        while let Some(next) = levels.last().and_then(Level::halved) {
            levels.push(next);
        }
        Differences { levels, counts }
    }

    /// Part of the pixels that differ by more than `tolerance`, 0..1.
    pub fn share(&self, tolerance: u8) -> f64 {
        let all: u64 = self.counts.iter().sum();
        let more: u64 = self.counts[usize::from(tolerance) + 1..].iter().sum();
        more as f64 / all.max(1) as f64
    }

    /// Paints them red in the picture of this view.
    pub fn mark(&self, tolerance: u8, view: &ViewState, picture: &mut SharedPixelBuffer<Rgba8Pixel>) {
        let whole = &self.levels[0];
        let (sx, sy) = (whole.w as f64 / f64::from(view.img_w), whole.h as f64 / f64::from(view.img_h));
        // The level where a screen pixel is at most two values wide.
        let step = sx.max(sy) / view.zoom;
        let k = (step.max(1.0).log2().floor() as usize).min(self.levels.len() - 1);
        let level = &self.levels[k];
        let shrunk = 0.5_f64.powi(k as i32);
        // First and last value under each screen pixel; None beside the image.
        let spans = |count: u32, offset: f64, scale: f64, size: usize| -> Vec<Option<(usize, usize)>> {
            let end = size as f64;
            (0..count)
                .map(|i| {
                    let at = |i: f64| (offset + i / view.zoom) * scale * shrunk;
                    let (from, to, middle) =
                        (at(f64::from(i)), at(f64::from(i) + 1.0), at(f64::from(i) + 0.5));
                    if middle < 0.0 || middle >= end {
                        return None;
                    }
                    // Zoomed in: the pixel under the middle, as the picture shows it.
                    if step <= 1.0 {
                        return Some((middle as usize, middle as usize));
                    }
                    let last = (to.ceil() as usize).clamp(1, size) - 1;
                    Some(((from.max(0.0) as usize).min(last), last))
                })
                .collect()
        };
        let columns = spans(picture.width(), view.offset_x, sx, level.w);
        let rows = spans(picture.height(), view.offset_y, sy, level.h);
        let stride = picture.width() as usize * 4;
        par_rows(picture.make_mut_bytes(), stride, |y, row| {
            let Some((top, bottom)) = rows[y] else { return };
            for (pixel, span) in row.as_chunks_mut::<4>().0.iter_mut().zip(&columns) {
                let Some((left, right)) = *span else { continue };
                let differs = (top..=bottom).any(|y| {
                    level.values[y * level.w + left..=y * level.w + right].iter().any(|v| *v > tolerance)
                });
                if differs {
                    *pixel = [255, 0, 0, 255];
                }
            }
        });
    }
}

impl Level {
    fn halved(&self) -> Option<Level> {
        if self.w.max(self.h) <= 64 {
            return None;
        }
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let mut values = vec![0; w * h];
        par_rows(&mut values, w, |y, row| {
            for from in self.values[2 * y * self.w..].chunks(self.w).take(2) {
                for (value, two) in row.iter_mut().zip(from.chunks(2)) {
                    *value = two.iter().copied().fold(*value, u8::max);
                }
            }
        });
        Some(Level { w, h, values })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn grey(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([100, 100, 100, 255]))
    }

    fn red(map: &Differences, tolerance: u8, view: &ViewState) -> Vec<(u32, u32)> {
        let (w, h) = (view.view_w as u32, view.view_h as u32);
        let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
        map.mark(tolerance, view, &mut picture);
        let pixels = picture.as_slice().iter().enumerate().filter(|(_, p)| p.r == 255);
        pixels.map(|(i, _)| (i as u32 % w, i as u32 / w)).collect()
    }

    #[test]
    fn one_other_pixel_is_found_at_every_zoom() {
        let (a, mut b) = (grey(1000, 600), grey(1000, 600));
        b.put_pixel(733, 401, Rgba([100, 130, 100, 255]));
        let map = Differences::between(&a.into(), &b.into());
        assert!((map.share(29) - 1.0 / 600_000.0).abs() < 1e-12);
        assert_eq!(map.share(30), 0.0);
        // Small, on a canvas that is wider than the image.
        let view = ViewState::new(1000, 600, 300.0, 60.0);
        let found = red(&map, 10, &view);
        let place = view.image_to_screen(733.5, 401.5);
        assert!(!found.is_empty() && found.len() <= 4, "{found:?}");
        assert!(found
            .iter()
            .all(|p| (f64::from(p.0) - place.0).abs() < 2.0 && (f64::from(p.1) - place.1).abs() < 2.0));
        assert!(red(&map, 30, &view).is_empty());
        // Large: exactly the pixel.
        let mut view = ViewState::new(1000, 600, 100.0, 100.0);
        (view.zoom, view.offset_x, view.offset_y) = (4.0, 730.0, 400.0);
        let found = red(&map, 10, &view);
        assert_eq!((found.len(), found[0], found[15]), (16, (12, 4), (15, 7)));
    }

    #[test]
    fn a_smaller_copy_is_the_same() {
        let large = RgbaImage::from_fn(900, 600, |x, _| Rgba([(x / 4) as u8, 80, 80, 255]));
        let small = scaled_to(&large, 450, 300);
        let map = Differences::between(&large.into(), &small.into());
        assert_eq!(map.levels[0].w, 450);
        assert_eq!(map.share(3), 0.0);
        // Nothing to be seen: the same, whatever the colour under it.
        let clear = |c| DynamicImage::from(RgbaImage::from_pixel(5, 5, Rgba([c, c, c, 0])));
        assert_eq!(Differences::between(&clear(0), &clear(200)).share(0), 0.0);
    }
}
