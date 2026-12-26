// Draws the visible part of the image into a pixel buffer of exactly the canvas size.
//
// Slint only shows the finished buffer, so the GPU texture size limit never matters and every pixel is ours:
// - zoom >= 1: nearest neighbour (sharp pixels when zoomed in, pixel-exact at 100%);
// - zoom < 1: bilinear from the smallest pre-shrunk level that is still at least as big as the result, so a 24 MP
//   photo zooms and pans smoothly.

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, RgbaImage};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::sync::{Arc, Mutex, PoisonError};

use super::state::ViewState;

/// The image and its halved copies: level 0 = full size, level k = 1/2^k.
/// The colours are stored premultiplied by alpha (for display only): scaling then mixes transparent and opaque
/// pixels correctly without the resizer converting the whole image on every frame.
pub struct MipChain {
    source: Arc<DynamicImage>,
    /// Level 0. Only made when the image is shown larger than half its size, and thrown away with `forget_full`: it
    /// needs as much memory as everything else together.
    full: Mutex<Option<Arc<RgbaImage>>>,
    smaller: Vec<RgbaImage>,
}

/// The image as premultiplied RGBA.
fn premultiplied(source: &DynamicImage) -> RgbaImage {
    let mut full = rgba_from(source);
    if source.color().has_alpha() && full.pixels().any(|p| p.0[3] < 255) {
        let row = full.width() as usize * 4;
        crate::edit::par_rows(&mut full, row, |_, row| {
            for p in row.as_chunks_mut::<4>().0 {
                let a = p[3] as u32;
                p[..3].iter_mut().for_each(|c| *c = ((*c as u32 * a + 127) / 255) as u8);
            }
        });
    }
    full
}

impl MipChain {
    /// Halves the image until the longer side is at most 1024 pixels. Slow for big images: run it off the UI thread.
    pub fn build(source: Arc<DynamicImage>) -> MipChain {
        let full = premultiplied(&source);
        let mut smaller: Vec<RgbaImage> = Vec::new();
        loop {
            let last = smaller.last().unwrap_or(&full);
            if last.width().max(last.height()) <= 1024 {
                break;
            }
            // Halving with a box filter averages every 2x2 block: the cleanest way to shrink by exactly 2.
            let alg = ResizeAlg::Convolution(FilterType::Box);
            let half = resize(last, last.width().div_ceil(2), last.height().div_ceil(2), alg, None);
            smaller.push(half);
        }
        MipChain { source, full: Mutex::new(None), smaller }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.source.width(), self.source.height())
    }

    /// The image in its full size.
    pub fn full(&self) -> Arc<RgbaImage> {
        let mut full = self.full.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(full.get_or_insert_with(|| Arc::new(premultiplied(&self.source))))
    }

    /// The image is not on the screen any more.
    pub fn forget_full(&self) {
        *self.full.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Memory used by the pixels of the image and the halved copies (not of the full size level: only the image on
    /// the screen has it).
    pub fn bytes(&self) -> u64 {
        let smaller: usize = self.smaller.iter().map(|level| level.as_raw().len()).sum();
        (self.source.as_bytes().len() + smaller) as u64
    }
}

/// The image as RGBA, for the mip levels. RGB photos (the common case) are converted on all CPU cores: for a 24 MP
/// photo this takes a few milliseconds instead of ~40.
pub fn rgba_from(img: &image::DynamicImage) -> RgbaImage {
    let image::DynamicImage::ImageRgb8(rgb) = img else {
        return img.to_rgba8();
    };
    let (w, h) = (rgb.width(), rgb.height());
    let mut out = vec![0u8; w as usize * h as usize * 4];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let rows_per_band = (h as usize).div_ceil(threads).max(1);
    let src = rgb.as_raw();
    std::thread::scope(|scope| {
        for (band, dst) in out.chunks_mut(rows_per_band * w as usize * 4).enumerate() {
            let start = band * rows_per_band * w as usize * 3;
            let src = &src[start..start + dst.len() / 4 * 3];
            scope.spawn(move || {
                let (pixels_out, _) = dst.as_chunks_mut::<4>();
                let (pixels_in, _) = src.as_chunks::<3>();
                for (d, s) in pixels_out.iter_mut().zip(pixels_in) {
                    d[..3].copy_from_slice(s);
                    d[3] = 255;
                }
            });
        }
    });
    RgbaImage::from_raw(w, h, out).expect("buffer matches its size")
}

/// What is seen through transparent areas of the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Under {
    /// The same as around the image.
    Canvas,
    /// Light and grey squares, as image editors show it.
    Checker,
    Color([u8; 3]),
}

/// Side of a square of the checker pattern, in screen pixels.
const SQUARE: i64 = 10;

/// `Under` for the screen pixels of one picture; the pattern is fixed to the image, so it moves with it.
struct Backdrop {
    under: Under,
    canvas: Rgba8Pixel,
    left: i64,
    top: i64,
}

impl Backdrop {
    fn at(&self, x: u32, y: u32) -> Rgba8Pixel {
        let grey = |v| Rgba8Pixel { r: v, g: v, b: v, a: 255 };
        match self.under {
            Under::Canvas => self.canvas,
            Under::Color([r, g, b]) => Rgba8Pixel { r, g, b, a: 255 },
            Under::Checker => {
                let column = (i64::from(x) - self.left).div_euclid(SQUARE);
                let row = (i64::from(y) - self.top).div_euclid(SQUARE);
                grey(if (column + row) % 2 == 0 { 255 } else { 204 })
            }
        }
    }
}

/// Changes the colours of a row of premultiplied RGBA pixels.
pub type Recolor<'a> = &'a (dyn Fn(&mut [u8]) + Sync);

/// Renders the canvas: background where there is no image, the image (with transparency over `under`).
pub fn render_view(
    mips: &MipChain,
    view: &ViewState,
    background: [u8; 4],
    under: Under,
) -> SharedPixelBuffer<Rgba8Pixel> {
    render_view_with(mips, view, background, under, None)
}

/// The same with other colours of the image (not of what is around and under it).
pub fn render_view_with(
    mips: &MipChain,
    view: &ViewState,
    background: [u8; 4],
    under: Under,
    recolor: Option<Recolor>,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let (mut buffer, visible, backdrop) = empty_canvas(view, background, under);
    let Some(visible) = visible else { return buffer };
    if view.zoom >= 1.0 {
        draw_nearest(&mips.full(), view, &mut buffer, visible, &backdrop, recolor);
    } else {
        draw_scaled(mips, view, &mut buffer, visible, &backdrop, recolor);
    }
    buffer
}

/// A picture that was drawn for exactly this view (a drawing at its zoom; premultiplied), instead of the pixels.
pub fn render_picture(
    picture: &RgbaImage,
    view: &ViewState,
    background: [u8; 4],
    under: Under,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let (mut buffer, visible, backdrop) = empty_canvas(view, background, under);
    let Some((x0, y0, x1, y1)) = visible else { return buffer };
    let stride = buffer.width() as usize;
    let out = buffer.make_mut_slice();
    for y in y0..y1.min(picture.height()) {
        for x in x0..x1.min(picture.width()) {
            out[y as usize * stride + x as usize] = blend(picture.get_pixel(x, y).0, || backdrop.at(x, y));
        }
    }
    buffer
}

/// What is seen where the image is fully transparent.
pub fn render_behind(view: &ViewState, background: [u8; 4], under: Under) -> SharedPixelBuffer<Rgba8Pixel> {
    let (mut buffer, visible, backdrop) = empty_canvas(view, background, under);
    let Some((x0, y0, x1, y1)) = visible else { return buffer };
    let stride = buffer.width() as usize;
    let out = buffer.make_mut_slice();
    for y in y0..y1 {
        for x in x0..x1 {
            out[y as usize * stride + x as usize] = backdrop.at(x, y);
        }
    }
    buffer
}

/// The part of the canvas with the image on it: left, top, right, bottom.
type Visible = (u32, u32, u32, u32);

/// The canvas without the image, the part where the image will be (None: nowhere), and what is seen through it.
fn empty_canvas(
    view: &ViewState,
    background: [u8; 4],
    under: Under,
) -> (SharedPixelBuffer<Rgba8Pixel>, Option<Visible>, Backdrop) {
    let out_w = view.view_w.round().max(1.0) as u32;
    let out_h = view.view_h.round().max(1.0) as u32;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(out_w, out_h);
    let bg = Rgba8Pixel { r: background[0], g: background[1], b: background[2], a: background[3] };
    buffer.make_mut_slice().fill(bg);

    // The screen rectangle the image covers, cut to the canvas, in whole pixels.
    let (x0, y0) = view.image_to_screen(0.0, 0.0);
    let (x1, y1) = view.image_to_screen(view.img_w as f64, view.img_h as f64);
    let dx0 = x0.max(0.0).floor() as u32;
    let dy0 = y0.max(0.0).floor() as u32;
    let dx1 = (x1.min(out_w as f64).ceil() as u32).min(out_w);
    let dy1 = (y1.min(out_h as f64).ceil() as u32).min(out_h);
    let visible = (dx1 > dx0 && dy1 > dy0).then_some((dx0, dy0, dx1, dy1));
    let backdrop = Backdrop { under, canvas: bg, left: x0.floor() as i64, top: y0.floor() as i64 };
    (buffer, visible, backdrop)
}

/// Zoom >= 1: every screen pixel takes the image pixel under its centre.
fn draw_nearest(
    img: &RgbaImage,
    view: &ViewState,
    buffer: &mut SharedPixelBuffer<Rgba8Pixel>,
    (dx0, dy0, dx1, dy1): (u32, u32, u32, u32),
    backdrop: &Backdrop,
    recolor: Option<Recolor>,
) {
    let stride = buffer.width() as usize;
    let max_x = img.width() - 1;
    let max_y = img.height() - 1;
    // Source column for each screen column, computed once per frame.
    let columns: Vec<u32> = (dx0..dx1)
        .map(|dx| ((view.offset_x + (dx as f64 + 0.5) / view.zoom).floor().max(0.0) as u32).min(max_x))
        .collect();
    let row_of =
        |dy: u32| ((view.offset_y + (dy as f64 + 0.5) / view.zoom).floor().max(0.0) as u32).min(max_y);
    // Only the visible part gets the other colours (there are never more of its pixels than on the screen).
    let part = recolor.zip(columns.first().zip(columns.last())).map(|(recolor, (&left, &right))| {
        let (top, bottom) = (row_of(dy0), row_of(dy1 - 1));
        let part = image::imageops::crop_imm(img, left, top, right - left + 1, bottom - top + 1);
        (recolored(part.to_image(), recolor), left, top)
    });
    let (img, left, top) = part.as_ref().map_or((img, 0, 0), |(part, left, top)| (part, *left, *top));
    let out = buffer.make_mut_slice();
    for dy in dy0..dy1 {
        let sy = row_of(dy) - top;
        let row = &mut out[dy as usize * stride..];
        for (i, &sx) in columns.iter().enumerate() {
            row[dx0 as usize + i] = blend(img.get_pixel(sx - left, sy).0, || backdrop.at(dx0 + i as u32, dy));
        }
    }
}

/// Zoom < 1: bilinear from the best mip level, only the visible part.
fn draw_scaled(
    mips: &MipChain,
    view: &ViewState,
    buffer: &mut SharedPixelBuffer<Rgba8Pixel>,
    (dx0, dy0, dx1, dy1): (u32, u32, u32, u32),
    backdrop: &Backdrop,
    recolor: Option<Recolor>,
) {
    // Smallest level whose scale 1/2^k is still >= zoom.
    let mut level = 0;
    while level < mips.smaller.len() && 0.5f64.powi(level as i32 + 1) >= view.zoom {
        level += 1;
    }
    let full = (level == 0).then(|| mips.full());
    let src = full.as_deref().unwrap_or_else(|| &mips.smaller[level - 1]);
    // Image coordinates -> level coordinates (the level may have rounded its size up).
    let sx_scale = src.width() as f64 / view.img_w as f64;
    let sy_scale = src.height() as f64 / view.img_h as f64;

    let (ix0, iy0) = view.screen_to_image(dx0 as f64, dy0 as f64);
    let (ix1, iy1) = view.screen_to_image(dx1 as f64, dy1 as f64);
    let left = (ix0 * sx_scale).clamp(0.0, src.width() as f64);
    let top = (iy0 * sy_scale).clamp(0.0, src.height() as f64);
    let right = (ix1 * sx_scale).clamp(left, src.width() as f64);
    let bottom = (iy1 * sy_scale).clamp(top, src.height() as f64);
    if right - left <= 0.0 || bottom - top <= 0.0 {
        return;
    }

    // The chosen level is at most 2x bigger than the result, so plain bilinear interpolation (4 source pixels per
    // output pixel) looks as good as a full convolution here and is several times faster.
    let part = resize(
        src,
        dx1 - dx0,
        dy1 - dy0,
        ResizeAlg::Interpolation(FilterType::Bilinear),
        Some((left, top, right - left, bottom - top)),
    );
    let part = match recolor {
        Some(recolor) => recolored(part, recolor),
        None => part,
    };
    let stride = buffer.width() as usize;
    let out = buffer.make_mut_slice();
    for (y, src_row) in part.rows().enumerate() {
        let start = (dy0 as usize + y) * stride + dx0 as usize;
        for (x, (dst, px)) in (dx0..).zip(out[start..].iter_mut().zip(src_row)) {
            *dst = blend(px.0, || backdrop.at(x, dy0 + y as u32));
        }
    }
}

fn recolored(mut img: RgbaImage, recolor: Recolor) -> RgbaImage {
    let row = img.width() as usize * 4;
    crate::edit::par_rows(&mut img, row, |_, row| recolor(row));
    img
}

/// The whole image in another size.
pub(super) fn scaled_to(src: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    resize(src, width, height, ResizeAlg::Convolution(FilterType::Bilinear), None)
}

/// Resizes `src` (or the `crop` rectangle of it: left, top, width, height) to width x height with `alg`.
/// Multi-threaded (the `rayon` feature of fast_image_resize).
fn resize(
    src: &RgbaImage,
    width: u32,
    height: u32,
    alg: ResizeAlg,
    crop: Option<(f64, f64, f64, f64)>,
) -> RgbaImage {
    let src_ref = ImageRef::new(src.width(), src.height(), src.as_raw(), PixelType::U8x4)
        .expect("RgbaImage buffer matches its size");
    let mut dst = Image::new(width.max(1), height.max(1), PixelType::U8x4);
    // The levels are premultiplied already (see MipChain), so the resizer must not touch alpha.
    let mut options = ResizeOptions::new().resize_alg(alg).use_alpha(false);
    if let Some((left, top, w, h)) = crop {
        options = options.crop(left, top, w, h);
    }
    Resizer::new().resize(&src_ref, &mut dst, &options).expect("same pixel type on both sides");
    RgbaImage::from_raw(dst.width(), dst.height(), dst.into_vec()).expect("buffer matches its size")
}

/// Premultiplied image pixel over what is behind it (only asked for where the pixel is not opaque).
fn blend(px: [u8; 4], behind: impl Fn() -> Rgba8Pixel) -> Rgba8Pixel {
    match px[3] {
        255 => Rgba8Pixel { r: px[0], g: px[1], b: px[2], a: 255 },
        alpha => {
            let bg = behind();
            let rest = 255 - alpha as u32;
            let mix = |fg: u8, back: u8| (fg as u32 + (back as u32 * rest + 127) / 255).min(255) as u8;
            Rgba8Pixel { r: mix(px[0], bg.r), g: mix(px[1], bg.g), b: mix(px[2], bg.b), a: 255 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(img: RgbaImage) -> MipChain {
        MipChain::build(Arc::new(DynamicImage::ImageRgba8(img)))
    }

    #[test]
    fn other_colours_only_on_the_image() {
        let mips = chain(RgbaImage::from_pixel(100, 100, image::Rgba([10, 20, 30, 255])));
        let swap = |row: &mut [u8]| row.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[0] = 200);
        for (zoom, offset) in [(0.5, -20.0), (1.0, -10.0), (3.0, 40.5)] {
            let view = ViewState {
                zoom,
                offset_x: offset,
                offset_y: offset,
                view_w: 80.0,
                view_h: 80.0,
                img_w: 100,
                img_h: 100,
            };
            let plain = render_view(&mips, &view, [1, 2, 3, 255], Under::Canvas);
            let other = render_view_with(&mips, &view, [1, 2, 3, 255], Under::Canvas, Some(&swap));
            for (a, b) in plain.as_slice().iter().zip(other.as_slice()) {
                let want = if a.r == 1 { *a } else { Rgba8Pixel { r: 200, ..*a } };
                assert_eq!(*b, want, "zoom {zoom}");
            }
        }
    }

    /// Every pixel different, so a shifted or blurred copy is noticed.
    fn pattern(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([(x * 7) as u8, (y * 13) as u8, (x ^ y) as u8, 255])
        })
    }

    #[test]
    fn rgba_from_matches_library() {
        let rgb = image::RgbImage::from_fn(37, 23, |x, y| image::Rgb([x as u8, y as u8, (x * y) as u8]));
        let img = image::DynamicImage::ImageRgb8(rgb);
        assert_eq!(rgba_from(&img), img.to_rgba8());
    }

    #[test]
    fn mip_levels() {
        let opaque = |w, h| RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
        let mips = chain(opaque(5000, 3000));
        let widths: Vec<u32> = mips.smaller.iter().map(|l| l.width()).collect();
        assert_eq!((mips.size(), widths), ((5000, 3000), vec![2500, 1250, 625]));
        assert!(chain(opaque(800, 600)).smaller.is_empty());
        // Shown small, the full size level is not made; it goes away again when told so.
        let mut view = ViewState::new(5000, 3000, 800.0, 600.0);
        let made = |view: &ViewState| {
            render_view(&mips, view, [0, 0, 0, 255], Under::Canvas);
            mips.full.lock().unwrap().is_some()
        };
        assert!(!made(&view));
        view.zoom_at(0.0, 0.0, 0.7);
        assert!(made(&view));
        mips.forget_full();
        view.zoom_at(0.0, 0.0, 0.3);
        assert!(!made(&view));
    }

    #[test]
    fn render_size_matches_view() {
        let mips = chain(pattern(4000, 3000));
        for zoom in [0.1, 0.33, 1.0, 5.0] {
            let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
            view.zoom_at(400.0, 300.0, zoom);
            let buf = render_view(&mips, &view, [0, 0, 0, 255], Under::Canvas);
            assert_eq!((buf.width(), buf.height()), (800, 600), "zoom {zoom}");
        }
    }

    #[test]
    fn render_100_percent_is_pixel_exact() {
        let img = pattern(1000, 700);
        let mips = chain(img.clone());
        let mut view = ViewState::new(1000, 700, 800.0, 600.0);
        view.zoom_at(0.0, 0.0, 1.0);
        view.pan_by(1e6, 1e6); // to the top-left corner
        assert_eq!((view.offset_x, view.offset_y), (0.0, 0.0));
        let buf = render_view(&mips, &view, [0, 0, 0, 255], Under::Canvas);
        let out = buf.as_slice();
        for y in 0..10 {
            for x in 0..10 {
                let p = img.get_pixel(x, y).0;
                let q = out[(y * 800 + x) as usize];
                assert_eq!([q.r, q.g, q.b, q.a], p, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn background_around_small_image() {
        let mips = chain(pattern(100, 50));
        let view = ViewState::new(100, 50, 800.0, 600.0);
        let buf = render_view(&mips, &view, [9, 8, 7, 255], Under::Canvas);
        let corner = buf.as_slice()[0];
        assert_eq!([corner.r, corner.g, corner.b], [9, 8, 7]);
        // The image itself starts at (350, 275).
        let first = buf.as_slice()[275 * 800 + 350];
        assert_eq!([first.r, first.g, first.b], [0, 0, 0]);
    }

    #[test]
    fn scaled_render_has_no_gaps() {
        // A uniform image shrunk to 1/5: every covered pixel keeps the colour, nothing is left as background.
        let img = RgbaImage::from_pixel(4000, 3000, image::Rgba([200, 100, 50, 255]));
        let mips = chain(img);
        let view = ViewState::new(4000, 3000, 800.0, 600.0);
        let buf = render_view(&mips, &view, [0, 0, 0, 255], Under::Canvas);
        assert!(buf.as_slice().iter().all(|p| (p.r, p.g, p.b) == (200, 100, 50)));
    }

    #[test]
    fn transparency_over_squares_and_colours() {
        let clear = chain(RgbaImage::new(60, 60));
        for zoom in [1.0, 0.5] {
            let mut view = ViewState::new(60, 60, 100.0, 100.0);
            view.zoom_at(50.0, 50.0, zoom);
            let (left, top) = view.image_to_screen(0.0, 0.0);
            let at = |under, dx: u32, dy: u32| {
                let buf = render_view(&clear, &view, [1, 2, 3, 255], under);
                let p = buf.as_slice()[(top as u32 + dy) as usize * 100 + (left as u32 + dx) as usize];
                (p.r, p.g, p.b)
            };
            assert_eq!(at(Under::Checker, 2, 2), (255, 255, 255), "zoom {zoom}");
            assert_eq!(at(Under::Checker, 12, 2), (204, 204, 204));
            assert_eq!(at(Under::Checker, 12, 12), (255, 255, 255));
            assert_eq!(at(Under::Color([9, 8, 7]), 2, 2), (9, 8, 7));
            assert_eq!(at(Under::Canvas, 2, 2), (1, 2, 3));
        }
    }

    #[test]
    fn transparency_shows_background() {
        let img = RgbaImage::from_pixel(10, 10, image::Rgba([255, 255, 255, 0]));
        let mips = chain(img);
        let view = ViewState::new(10, 10, 10.0, 10.0);
        let buf = render_view(&mips, &view, [1, 2, 3, 255], Under::Canvas);
        let p = buf.as_slice()[55];
        assert_eq!([p.r, p.g, p.b], [1, 2, 3]);
        // Half transparent white over black: mid grey.
        let half = chain(RgbaImage::from_pixel(10, 10, image::Rgba([255, 255, 255, 128])));
        let p = render_view(&half, &view, [0, 0, 0, 255], Under::Canvas).as_slice()[55];
        assert_eq!([p.r, p.g, p.b], [128, 128, 128]);
    }

    /// Speed of the whole viewing pipeline for a 24 MP photo. Not part of the normal run:
    /// `cargo test --release -- --ignored --nocapture bench_24mp`
    #[test]
    #[ignore]
    fn bench_24mp_pipeline() {
        use crate::image_io::load_image;
        use crate::test_fixtures::temp_dir;
        use crate::view::{render_view, MipChain, ViewState};
        use std::fs;
        use std::time::Instant;

        let dir = temp_dir("bench");
        let path = dir.join("photo.jpg");
        // Photo-like: smooth gradients, some texture and a little sensor noise, so the JPEG ends up around the
        // size of a real 24 MP photo (6-10 MB) instead of compressing like noise or like a flat colour.
        let mut seed = 12345u32;
        let img = image::RgbImage::from_fn(6000, 4000, |x, y| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 28) as f32 - 8.0;
            let (fx, fy) = (x as f32, y as f32);
            let texture = 25.0 * (fx / 37.0).sin() * (fy / 23.0).cos() + 12.0 * (fx / 5.0 + fy / 7.0).sin();
            let base = [fx / 30.0 + 40.0, fy / 22.0 + 30.0, 200.0 - fy / 30.0];
            let c = |b: f32| (b + texture + noise).clamp(0.0, 255.0) as u8;
            image::Rgb([c(base[0]), c(base[1]), c(base[2])])
        });
        image::codecs::jpeg::JpegEncoder::new_with_quality(fs::File::create(&path).unwrap(), 90)
            .encode_image(&img)
            .unwrap();
        println!("file: {} MB", fs::metadata(&path).unwrap().len() / 1_000_000);

        let t = Instant::now();
        let loaded = load_image(&path).unwrap();
        println!("decode:      {:>5} ms", t.elapsed().as_millis());
        let t = Instant::now();
        let mips = MipChain::build(loaded.image);
        println!("mip levels:  {:>5} ms", t.elapsed().as_millis());

        let mut view = ViewState::new(6000, 4000, 1920.0, 1080.0);
        let t = Instant::now();
        render_view(&mips, &view, [0, 0, 0, 255], crate::view::Under::Canvas);
        println!("render fit:  {:>5} ms", t.elapsed().as_millis());
        view.actual_size();
        let t = Instant::now();
        render_view(&mips, &view, [0, 0, 0, 255], crate::view::Under::Canvas);
        println!("render 100%: {:>5} ms", t.elapsed().as_millis());
        view.zoom_at(960.0, 540.0, 0.6);
        let t = Instant::now();
        render_view(&mips, &view, [0, 0, 0, 255], crate::view::Under::Canvas);
        println!("render 60%:  {:>5} ms", t.elapsed().as_millis());
        fs::remove_dir_all(dir).unwrap();
    }
}
