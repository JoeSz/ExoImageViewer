// Blur, pixelate and sharpen (round 3, task 27), on the whole image or only on a selected part; and the selective focus:
// everything but the selected part is blurred.
//
// The same code makes the saved image and the preview: the preview runs on the picture of the canvas, with the
// strength scaled by the zoom. So it is quick for every image size and shows the part the user is looking at.
//
// Blur and pixelation do not hide text safely (it can sometimes be calculated back): the panel says so.

use image::DynamicImage;
use serde::{Deserialize, Serialize};

use super::overlay::same_kind;
use super::par_rows;
use crate::view::{mixed, Selection, Shape};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    Blur,
    Pixelate,
    Sharpen,
    /// The selected part stays sharp, the rest is blurred.
    Focus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub kind: EffectKind,
    /// Blur and focus: radius in image pixels. Pixelate: side of a block in image pixels. Sharpen: percent.
    pub strength: f32,
    /// Focus: how wide the way from sharp to blurred is, percent of half the smaller side of the area.
    pub edge: f32,
    /// None: the whole image; for the focus an ellipse in the middle.
    pub area: Option<Selection>,
    /// Of the area.
    pub shape: Shape,
}

/// The last values of the three sliders.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectSettings {
    pub blur: f32,
    pub pixelate: f32,
    pub sharpen: f32,
    pub focus: f32,
    pub edge: f32,
}

impl Default for EffectSettings {
    fn default() -> Self {
        Self { blur: 10.0, pixelate: 16.0, sharpen: 50.0, focus: 12.0, edge: 50.0 }
    }
}

/// Sharpening looks at the edges this wide (image pixels).
const SHARPEN_RADIUS: f64 = 1.5;

/// The image with the effect (the input stays untouched).
pub fn apply_effect(img: &DynamicImage, effect: &Effect) -> DynamicImage {
    let mut rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let area = effect.area.unwrap_or(Selection { x: 0, y: 0, w: img.width(), h: img.height() });
    let (l, t) = (f64::from(area.x), f64::from(area.y));
    let place = (l, t, l + f64::from(area.w), t + f64::from(area.h));
    if effect.kind == EffectKind::Focus {
        let whole = (0.0, 0.0, w as f64, h as f64);
        let sharp = effect.area.map(|_| (place, &effect.shape));
        focus_on(&mut rgba, w, h, (f64::from(effect.strength), f64::from(effect.edge)), whole, sharp, 1.0);
        return same_kind(img, rgba);
    }
    effect_in(&mut rgba, w, h, effect.kind, f64::from(effect.strength), place, 1.0, &effect.shape);
    same_kind(img, rgba)
}

/// The effect on RGBA pixels of `w` x `h`. `place` (left, top, right, bottom) may reach over the edges; `scale` is the
/// size of an image pixel in this picture (1 for the image itself, the zoom for the canvas).
pub fn effect_on(
    data: &mut [u8],
    w: usize,
    h: usize,
    kind: EffectKind,
    strength: f64,
    place: (f64, f64, f64, f64),
    scale: f64,
) {
    let edge = |v: f64, max: usize| v.round().clamp(0.0, max as f64) as usize;
    let (x0, y0, x1, y1) = (edge(place.0, w), edge(place.1, h), edge(place.2, w), edge(place.3, h));
    if x1 <= x0 || y1 <= y0 || strength <= 0.0 {
        return;
    }
    let part = (x0, y0, x1, y1);
    match kind {
        // (It needs the whole image: focus_on.)
        EffectKind::Focus => {}
        EffectKind::Pixelate => pixelate(data, w, part, strength * scale, (place.0, place.1)),
        EffectKind::Blur => {
            let soft = Soft::blurred(data, w, part, strength * scale);
            soft.lay_on(data, w, (x0, y0), |_, soft| soft);
        }
        // Unsharp mask: what differs from the blurred image is made stronger.
        EffectKind::Sharpen => {
            let amount = strength as f32 / 50.0;
            let soft = Soft::blurred(data, w, part, SHARPEN_RADIUS * scale);
            soft.lay_on(data, w, (x0, y0), |p, soft| {
                let c = |k: usize| (p[k] + (p[k] - soft[k]) * amount).clamp(0.0, p[3]);
                [c(0), c(1), c(2), p[3]]
            });
        }
    }
}

/// The same only inside of a form in the rectangle `place`.
#[allow(clippy::too_many_arguments)]
pub fn effect_in(
    data: &mut [u8],
    w: usize,
    h: usize,
    kind: EffectKind,
    strength: f64,
    place: (f64, f64, f64, f64),
    scale: f64,
    shape: &Shape,
) {
    if shape.is_rectangle() {
        return effect_on(data, w, h, kind, strength, place, scale);
    }
    let edge = |v: f64, max: usize| v.round().clamp(0.0, max as f64) as usize;
    let part = (edge(place.0, w), edge(place.1, h), edge(place.2, w), edge(place.3, h));
    let (x0, y0, x1, y1) = part;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let row = |y: usize| (y * w + x0) * 4..(y * w + x1) * 4;
    let old: Vec<u8> = (y0..y1).flat_map(|y| data[row(y)].iter().copied()).collect();
    effect_on(data, w, h, kind, strength, place, scale);
    let mask = shape.mask(place, part);
    let width = x1 - x0;
    for y in y0..y1 {
        let at = (y - y0) * width;
        let (old, mask) = (&old[at * 4..(at + width) * 4], &mask[at..at + width]);
        let pixels = data[row(y)].as_chunks_mut::<4>().0.iter_mut().zip(old.as_chunks::<4>().0);
        for ((new, old), inside) in pixels.zip(mask) {
            (0..4).for_each(|c| new[c] = mixed(old[c], new[c], *inside));
        }
    }
}

type Place = (f64, f64, f64, f64);

/// Blurs the image that lies at `whole` in these pixels, but not the part `sharp` (None: an ellipse in the middle).
/// `(radius, edge)`: of the blur in image pixels; the way from sharp to blurred in percent of half the smaller side of
/// the part. That way lies outside of the part, so all of it stays sharp.
pub fn focus_on(
    data: &mut [u8],
    w: usize,
    h: usize,
    (radius, edge): (f64, f64),
    whole: Place,
    sharp: Option<(Place, &Shape)>,
    scale: f64,
) {
    let cut = |v: f64, max: usize| v.round().clamp(0.0, max as f64) as usize;
    let part = (cut(whole.0, w), cut(whole.1, h), cut(whole.2, w), cut(whole.3, h));
    let (x0, y0, x1, y1) = part;
    if x1 <= x0 || y1 <= y0 || radius <= 0.0 {
        return;
    }
    let (side_x, side_y) = (whole.2 - whole.0, whole.3 - whole.1);
    let middle =
        (whole.0 + side_x * 0.25, whole.1 + side_y * 0.2, whole.2 - side_x * 0.25, whole.3 - side_y * 0.2);
    let (place, shape) = sharp.unwrap_or((middle, &Shape::Ellipse));
    let mask = shape.mask(place, part);
    // How far the way from sharp to blurred goes, everywhere the same distance from the edge of the form. The blurred
    // form is half full at the edge: twice of that is full there and gets less outside.
    let mut way = (place.2 - place.0).min(place.3 - place.1) / 2.0 * edge / 100.0;
    if matches!(shape, Shape::Freehand(_)) {
        // An outline is close to the thing: a wide edge would leave a sharp ring of the background around it.
        way /= 4.0;
    }
    let (width, height) = (x1 - x0, y1 - y0);
    // (The three averages reach 1.5 times as far as the radius says.)
    let soft = (way >= 1.0).then(|| {
        Soft::made(width, height, way / 1.5, |x, y| [f32::from(mask[y * width + x]), 0.0, 0.0, 0.0])
    });
    let blurred = Soft::blurred(data, w, part, radius * scale);
    let rows = &mut data[y0 * w * 4..y1 * w * 4];
    par_rows(rows, w * 4, |y, row| {
        let to = row[x0 * 4..x1 * 4].as_chunks_mut::<4>().0;
        for (x, pixel) in to.iter_mut().enumerate() {
            let inside = f32::from(mask[y * width + x]) / 255.0;
            let sharp = soft.as_ref().map_or(inside, |soft| inside.max(soft.at(x, y)[0] / 127.5).min(1.0));
            if sharp < 0.999 {
                let (old, new) = (premultiplied(pixel), blurred.at(x, y));
                *pixel = plain([0, 1, 2, 3].map(|c| new[c] + (old[c] - new[c]) * sharp));
            }
        }
    });
}

/// Colours premultiplied by alpha (so transparent pixels do not darken their neighbours), all 0..255.
fn premultiplied(p: &[u8; 4]) -> [f32; 4] {
    let a = f32::from(p[3]) / 255.0;
    [f32::from(p[0]) * a, f32::from(p[1]) * a, f32::from(p[2]) * a, f32::from(p[3])]
}

fn plain(p: [f32; 4]) -> [u8; 4] {
    let back = if p[3] > 0.0 { 255.0 / p[3] } else { 0.0 };
    let c = |k: usize| (p[k] * back).round().clamp(0.0, 255.0) as u8;
    [c(0), c(1), c(2), p[3].round().clamp(0.0, 255.0) as u8]
}

/// Every block gets its average colour. `origin`: where the first block starts (it may lie outside the picture).
fn pixelate(
    data: &mut [u8],
    stride: usize,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    block: f64,
    origin: (f64, f64),
) {
    let block = block.max(1.0);
    // First and last+1 pixel of every block on one axis.
    let cuts = |from: f64, low: usize, high: usize| -> Vec<(usize, usize)> {
        let first = ((low as f64 - from) / block).floor().max(0.0);
        let edge =
            |i: u32| (from + (first + f64::from(i)) * block).round().clamp(low as f64, high as f64) as usize;
        (0..).map(|i| (edge(i), edge(i + 1))).take_while(|(a, _)| *a < high).filter(|(a, b)| b > a).collect()
    };
    let pixels = data.as_chunks_mut::<4>().0;
    let columns = cuts(origin.0, x0, x1);
    for (top, bottom) in cuts(origin.1, y0, y1) {
        for &(left, right) in &columns {
            let mut sum = [0f64; 4];
            for y in top..bottom {
                for p in &pixels[y * stride + left..y * stride + right] {
                    let p = premultiplied(p);
                    (0..4).for_each(|k| sum[k] += f64::from(p[k]));
                }
            }
            let count = ((right - left) * (bottom - top)) as f64;
            let color = plain(sum.map(|v| (v / count) as f32));
            for y in top..bottom {
                pixels[y * stride + left..y * stride + right].fill(color);
            }
        }
    }
}

/// The blurred copy of a part; premultiplied, 16 bits per channel (a photo of 24 megapixels takes 190 MB).
struct Soft {
    w: usize,
    h: usize,
    px: Vec<[u16; 4]>,
}

/// Fills `out` row by row on all processor cores.
fn par_pixels(out: &mut [[u16; 4]], row_len: usize, f: impl Fn(usize, &mut [[u16; 4]]) + Sync) {
    let rows = out.len() / row_len.max(1);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
    let per_thread = rows.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (index, chunk) in out.chunks_mut(per_thread * row_len.max(1)).enumerate() {
            let f = &f;
            scope.spawn(move || {
                for (i, row) in chunk.chunks_mut(row_len).enumerate() {
                    f(index * per_thread + i, row);
                }
            });
        }
    });
}

/// Average over 2r+1 neighbours, at the same speed for every r. A part of a pixel counts too, so the slider has no
/// jumps at small values. Over the edge the last pixel goes on.
fn box_line(row: &[[f32; 4]], out: &mut [[f32; 4]], r: f64) {
    let reach = r.floor() as i64;
    let rest = r.fract() as f32;
    let share = 1.0 / (2.0 * r as f32 + 1.0);
    let last = row.len() as i64 - 1;
    let at = |x: i64| &row[x.clamp(0, last) as usize];
    let mut sum = [0f64; 4];
    for x in -reach..=reach {
        (0..4).for_each(|k| sum[k] += f64::from(at(x)[k]));
    }
    for (x, d) in (0i64..).zip(out.iter_mut()) {
        let (before, after, first) = (at(x - reach - 1), at(x + reach + 1), at(x - reach));
        for k in 0..4 {
            d[k] = (sum[k] as f32 + rest * (before[k] + after[k])) * share;
            sum[k] += f64::from(after[k]) - f64::from(first[k]);
        }
    }
}

impl Soft {
    /// Three averages one after the other in both directions: very close to a Gaussian blur, without its cost at a
    /// big radius.
    fn blurred(
        data: &[u8],
        stride: usize,
        (x0, y0, x1, y1): (usize, usize, usize, usize),
        radius: f64,
    ) -> Soft {
        Soft::made(x1 - x0, y1 - y0, radius, |x, y| {
            let i = ((y0 + y) * stride + x0 + x) * 4;
            premultiplied(&[data[i], data[i + 1], data[i + 2], data[i + 3]])
        })
    }

    fn made(w: usize, h: usize, radius: f64, source: impl Fn(usize, usize) -> [f32; 4] + Sync) -> Soft {
        let across = Soft::rows(w, h, radius, source);
        let down = Soft::rows(h, w, radius, |y, x| across.at(x, y));
        drop(across);
        let mut px = vec![[0u16; 4]; w * h];
        par_pixels(&mut px, w, |y, row| {
            for (x, d) in row.iter_mut().enumerate() {
                *d = down.px[x * h + y];
            }
        });
        Soft { w, h, px }
    }

    fn rows(w: usize, h: usize, radius: f64, source: impl Fn(usize, usize) -> [f32; 4] + Sync) -> Soft {
        // Together the three averages spread as far as the radius looks.
        let r = radius / 2.0;
        let mut px = vec![[0u16; 4]; w * h];
        par_pixels(&mut px, w, |y, out| {
            let mut a: Vec<[f32; 4]> = (0..w).map(|x| source(x, y)).collect();
            let mut b = vec![[0f32; 4]; w];
            for _ in 0..3 {
                box_line(&a, &mut b, r);
                std::mem::swap(&mut a, &mut b);
            }
            for (d, s) in out.iter_mut().zip(&a) {
                *d = s.map(|v| (v * 257.0).round().clamp(0.0, 65535.0) as u16);
            }
        });
        Soft { w, h, px }
    }

    fn at(&self, x: usize, y: usize) -> [f32; 4] {
        self.px[y * self.w + x].map(|v| f32::from(v) / 257.0)
    }

    /// Writes `mix(pixel, blurred pixel)` into the picture, both premultiplied.
    fn lay_on(
        &self,
        data: &mut [u8],
        stride: usize,
        (x0, y0): (usize, usize),
        mix: impl Fn([f32; 4], [f32; 4]) -> [f32; 4] + Sync,
    ) {
        let rows = &mut data[y0 * stride * 4..(y0 + self.h) * stride * 4];
        par_rows(rows, stride * 4, |y, row| {
            let to = row[x0 * 4..(x0 + self.w) * 4].as_chunks_mut::<4>().0;
            for (x, d) in to.iter_mut().enumerate() {
                *d = plain(mix(premultiplied(d), self.at(x, y)));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    /// Left half black, right half white.
    fn halves(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, _| {
            Rgb(if x < w / 2 { [0; 3] } else { [255; 3] })
        }))
    }

    fn effect(kind: EffectKind, strength: f32, area: Option<Selection>) -> Effect {
        Effect { kind, strength, edge: 0.0, area, shape: Shape::Rectangle }
    }

    #[test]
    fn effect_changes_only_the_selected_part() {
        let img = halves(40, 20);
        let sel = Selection { x: 10, y: 5, w: 20, h: 10 };
        for kind in [EffectKind::Blur, EffectKind::Pixelate, EffectKind::Sharpen] {
            let out = apply_effect(&img, &effect(kind, 7.0, Some(sel)));
            assert!(matches!(out, DynamicImage::ImageRgb8(_)), "stays without alpha");
            let (before, after) = (img.to_rgb8(), out.to_rgb8());
            for (x, y, p) in after.enumerate_pixels() {
                let inside = (10..30).contains(&x) && (5..15).contains(&y);
                assert!(inside || p == before.get_pixel(x, y), "{kind:?} at {x},{y}");
            }
            // (Pure black and white cannot get sharper.)
            assert_eq!(after == before, kind == EffectKind::Sharpen, "{kind:?}");
        }
    }

    #[test]
    fn blur_is_even_and_keeps_a_flat_area() {
        let flat = DynamicImage::ImageRgb8(RgbImage::from_pixel(30, 30, Rgb([90, 120, 7])));
        assert_eq!(apply_effect(&flat, &effect(EffectKind::Blur, 9.3, None)).to_rgb8(), flat.to_rgb8());

        let out = apply_effect(&halves(60, 9), &effect(EffectKind::Blur, 10.0, None)).to_rgb8();
        let row: Vec<u8> = (0..60).map(|x| out.get_pixel(x, 4)[0]).collect();
        assert!(row.windows(2).all(|p| p[0] <= p[1]), "rises without bumps: {row:?}");
        assert_eq!((row[0], row[59]), (0, 255));
        assert!(i32::from(row[29]) + i32::from(row[30]) - 255 <= 1, "the same on both sides");
        assert!(row[29] > 80 && row[22] > 0);
    }

    #[test]
    fn blur_does_not_mix_in_hidden_colours() {
        // The transparent half holds red that nobody sees: the visible half must not turn red.
        let img =
            RgbaImage::from_fn(
                20,
                6,
                |x, _| if x < 10 { Rgba([255, 0, 0, 0]) } else { Rgba([0, 0, 255, 255]) },
            );
        let out =
            apply_effect(&DynamicImage::ImageRgba8(img), &effect(EffectKind::Blur, 5.0, None)).to_rgba8();
        assert!(out.pixels().all(|p| p[0] == 0));
        assert!(out.get_pixel(9, 3)[3] > 0 && out.get_pixel(10, 3)[3] < 255);
    }

    #[test]
    fn only_inside_of_an_ellipse() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(80, 80, |x, _| {
            image::Rgb([if x % 2 == 0 { 255 } else { 0 }; 3])
        }));
        let area = Some(Selection { x: 10, y: 10, w: 60, h: 60 });
        let round = Effect { shape: Shape::Ellipse, ..effect(EffectKind::Pixelate, 10.0, area) };
        let done = apply_effect(&img, &round).to_rgb8();
        // The middle is grey, the corner of the rectangle and the outside are as before.
        assert!((120..136).contains(&done.get_pixel(40, 40).0[0]));
        for at in [(12, 12), (13, 12), (2, 2), (3, 2), (68, 67)] {
            assert_eq!(done.get_pixel(at.0, at.1), img.to_rgb8().get_pixel(at.0, at.1), "{at:?}");
        }
    }

    /// Lines of one pixel: grey where it is blurred.
    #[test]
    fn everything_but_the_selected_part_is_blurred() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(200, 160, |x, _| {
            Rgb([if x % 2 == 0 { 255 } else { 0 }; 3])
        }));
        let before = img.to_rgb8();
        let area = Some(Selection { x: 60, y: 40, w: 80, h: 80 });
        let grey = |p: &Rgb<u8>| (118..138).contains(&p[0]);
        for (shape, edge) in [(Shape::Rectangle, 0.0), (Shape::Rectangle, 60.0), (Shape::Ellipse, 60.0)] {
            let focus = Effect { shape: shape.clone(), edge, ..effect(EffectKind::Focus, 12.0, area) };
            let done = apply_effect(&img, &focus).to_rgb8();
            // All of the part is as before, up to its edge.
            for at in [(100, 80), (61, 80), (138, 80), (100, 41), (100, 118)] {
                assert_eq!(
                    done.get_pixel(at.0, at.1),
                    before.get_pixel(at.0, at.1),
                    "{shape:?} {edge} {at:?}"
                );
            }
            for at in [(24, 3), (24, 80), (176, 80), (100, 4), (176, 157)] {
                assert!(grey(done.get_pixel(at.0, at.1)), "{shape:?} {edge} {at:?}");
            }
            // The way between: with a soft edge it is neither the one nor the other.
            let near = done.get_pixel(148, 80);
            assert_eq!(grey(near), edge == 0.0, "{shape:?} {edge} {near:?}");
            assert_ne!(near, before.get_pixel(148, 80));
        }
        // A form with a notch: in the notch it is blurred, however near it is to both of its arms.
        let notch: Vec<(f64, f64)> = vec![
            (30.0, 30.0),
            (170.0, 30.0),
            (170.0, 130.0),
            (130.0, 130.0),
            (130.0, 70.0),
            (70.0, 70.0),
            (70.0, 130.0),
            (30.0, 130.0),
        ];
        let (area, shape) = crate::view::around(&notch, 200, 160).unwrap();
        let focus = Effect { shape, edge: 30.0, ..effect(EffectKind::Focus, 12.0, Some(area)) };
        let done = apply_effect(&img, &focus).to_rgb8();
        assert!(grey(done.get_pixel(100, 110)));
        for at in [(50, 110), (150, 110), (100, 50)] {
            assert_eq!(done.get_pixel(at.0, at.1), before.get_pixel(at.0, at.1), "{at:?}");
        }
        // Without a selection the middle stays sharp.
        let done = apply_effect(&img, &effect(EffectKind::Focus, 12.0, None)).to_rgb8();
        assert_eq!(done.get_pixel(100, 80), before.get_pixel(100, 80));
        assert!(grey(done.get_pixel(24, 80)));
        // On a canvas: what is around the image is not touched, and an image outside of it does no harm.
        let mut canvas = RgbaImage::from_pixel(50, 40, Rgba([9, 8, 7, 255]));
        focus_on(&mut canvas, 50, 40, (5.0, 50.0), (10.0, 10.0, 30.0, 30.0), None, 1.0);
        assert_eq!(*canvas.get_pixel(5, 5), Rgba([9, 8, 7, 255]));
        focus_on(&mut canvas, 50, 40, (5.0, 50.0), (-90.0, -90.0, -10.0, -10.0), None, 1.0);
        focus_on(&mut canvas, 50, 40, (500.0, 100.0), (-500.0, -90.0, 900.0, 910.0), None, 20.0);
    }

    #[test]
    fn pixelate_gives_flat_blocks_from_the_corner_of_the_selection() {
        let img =
            DynamicImage::ImageRgb8(RgbImage::from_fn(32, 32, |x, y| Rgb([(x * 8) as u8, (y * 8) as u8, 0])));
        let sel = Selection { x: 3, y: 5, w: 20, h: 18 };
        let out = apply_effect(&img, &effect(EffectKind::Pixelate, 8.0, Some(sel))).to_rgb8();
        for (x, y) in [(3, 5), (11, 5), (19, 21)] {
            let first = *out.get_pixel(x, y);
            for (dx, dy) in [(1, 0), (0, 1), (3, 1)] {
                assert_eq!(*out.get_pixel(x + dx, y + dy), first);
            }
        }
        assert_ne!(out.get_pixel(10, 5), out.get_pixel(11, 5));
        // Average of 3..=10 in x (times 8).
        assert_eq!(out.get_pixel(3, 5)[0], 52);
    }

    #[test]
    fn sharpen_makes_an_edge_stronger() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(20, 5, |x, _| {
            Rgb(if x < 10 { [100; 3] } else { [150; 3] })
        }));
        let out = apply_effect(&img, &effect(EffectKind::Sharpen, 100.0, None)).to_rgb8();
        assert!(out.get_pixel(9, 2)[0] < 100 && out.get_pixel(10, 2)[0] > 150);
        assert_eq!((out.get_pixel(0, 2)[0], out.get_pixel(19, 2)[0]), (100, 150));
    }

    #[test]
    fn preview_on_the_zoomed_canvas_looks_like_the_result() {
        // The canvas at 200%: blocks twice as big, the part partly outside.
        let img = RgbaImage::from_fn(16, 16, |x, y| Rgba([(x * 15) as u8, (y * 15) as u8, 60, 255]));
        let big = |i: &RgbaImage| RgbaImage::from_fn(32, 32, |x, y| *i.get_pixel(x / 2, y / 2));
        let sel = Selection { x: 4, y: 4, w: 12, h: 12 };
        let done = apply_effect(
            &DynamicImage::ImageRgba8(img.clone()),
            &effect(EffectKind::Pixelate, 4.0, Some(sel)),
        );
        let mut canvas = big(&img);
        effect_on(&mut canvas, 32, 32, EffectKind::Pixelate, 4.0, (8.0, 8.0, 32.0, 32.0), 2.0);
        assert_eq!(canvas, big(&done.to_rgba8()));
        // Wholly outside, or nothing to do: untouched, no panic.
        let before = canvas.clone();
        effect_on(&mut canvas, 32, 32, EffectKind::Blur, 4.0, (-50.0, -50.0, -10.0, -10.0), 2.0);
        effect_on(&mut canvas, 32, 32, EffectKind::Blur, 0.0, (0.0, 0.0, 32.0, 32.0), 2.0);
        assert_eq!(canvas, before);
        effect_on(&mut canvas, 32, 32, EffectKind::Blur, 90.0, (-5.0, 3.0, 4.0, 4.0), 32.0);
    }
}
