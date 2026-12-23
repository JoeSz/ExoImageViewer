// Fine rotation (any angle) and the quick filters of the Image menu (grayscale, sepia, negative).
// The pixel loops run on all processor cores (rows split between threads).

use image::{DynamicImage, RgbaImage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Grayscale,
    Sepia,
    Invert,
}

/// Runs `f(row_index, row_bytes)` for every row of `data` on several threads.
pub(crate) fn par_rows(data: &mut [u8], row_len: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    if row_len == 0 || data.is_empty() {
        return;
    }
    let rows = data.len() / row_len;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
    let per_thread = rows.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk_index, chunk) in data.chunks_mut(per_thread * row_len).enumerate() {
            let f = &f;
            scope.spawn(move || {
                for (i, row) in chunk.chunks_mut(row_len).enumerate() {
                    f(chunk_index * per_thread + i, row);
                }
            });
        }
    });
}

/// Applies `f` to the colour channels of every pixel (alpha untouched). Images with alpha stay RGBA, the others
/// come back as RGB.
pub(crate) fn map_pixels(img: &DynamicImage, f: impl Fn(&mut [u8]) + Sync) -> DynamicImage {
    if img.color().has_alpha() {
        let mut rgba = img.to_rgba8();
        let row = rgba.width() as usize * 4;
        par_rows(&mut rgba, row, |_, r| r.as_chunks_mut::<4>().0.iter_mut().for_each(|p| f(&mut p[..3])));
        DynamicImage::ImageRgba8(rgba)
    } else {
        let mut rgb = img.to_rgb8();
        let row = rgb.width() as usize * 3;
        par_rows(&mut rgb, row, |_, r| r.as_chunks_mut::<3>().0.iter_mut().for_each(|p| f(p)));
        DynamicImage::ImageRgb8(rgb)
    }
}

/// Integer weighted sum of a pixel, rounded: (w0*r + w1*g + w2*b) / 1000.
fn weighted(p: &[u8], w: [u32; 3]) -> u8 {
    let sum = w[0] * u32::from(p[0]) + w[1] * u32::from(p[1]) + w[2] * u32::from(p[2]);
    ((sum + 500) / 1000).min(255) as u8
}

pub fn apply_filter(img: &DynamicImage, filter: Filter) -> DynamicImage {
    match filter {
        // Rec. 601 luma, like most viewers.
        Filter::Grayscale => map_pixels(img, |p| {
            let l = weighted(p, [299, 587, 114]);
            p.copy_from_slice(&[l, l, l]);
        }),
        // The common sepia matrix (also used by CSS and many editors):
        //   R' = 0.393 R + 0.769 G + 0.189 B
        //   G' = 0.349 R + 0.686 G + 0.168 B
        //   B' = 0.272 R + 0.534 G + 0.131 B   (each limited to 255)
        Filter::Sepia => map_pixels(img, |p| {
            let out =
                [weighted(p, [393, 769, 189]), weighted(p, [349, 686, 168]), weighted(p, [272, 534, 131])];
            p.copy_from_slice(&out);
        }),
        Filter::Invert => map_pixels(img, |p| p.iter_mut().for_each(|c| *c = 255 - *c)),
    }
}

/// Size of the box around a `w` x `h` image turned by `degrees` (at least 1 x 1).
pub fn rotated_size(w: u32, h: u32, degrees: f32) -> (u32, u32) {
    let rad = f64::from(degrees).to_radians();
    let (sin, cos) = (rad.sin().abs(), rad.cos().abs());
    let (w, h) = (f64::from(w), f64::from(h));
    // A tiny tolerance, so 90.0 degrees does not give one pixel more because of rounding in sin / cos.
    let bw = (w * cos + h * sin - 1e-6).ceil().max(1.0) as u32;
    let bh = (w * sin + h * cos - 1e-6).ceil().max(1.0) as u32;
    (bw, bh)
}

/// The largest picture with the proportions of the image that has no corner of the background in it after the turn.
/// (Turned further than 45 degrees: the proportions of the image lying on its side. The same sum is in
/// ui/edit_dialogs.slint for the preview.)
pub fn inner_size(w: u32, h: u32, degrees: f32) -> (u32, u32) {
    let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    if sin < 1e-5 || cos < 1e-5 {
        return if sin < cos { (w, h) } else { (h, w) };
    }
    let (w, h) = (f64::from(w), f64::from(h));
    let (tw, th) = if cos >= sin { (w, h) } else { (h, w) };
    let part = (w / (tw * cos + th * sin)).min(h / (tw * sin + th * cos));
    // One pixel less: the pixels along the edge are mixed with the background.
    let side = |v: f64| ((v * part).floor() - 1.0).max(1.0) as u32;
    (side(tw), side(th))
}

/// The image turned clockwise by `degrees` (any value; 0, 90, 180, 270 and 360 are exact). The new image is the
/// box around the turned one; the corners get `background`, or stay transparent with `None`. Bilinear sampling
/// on premultiplied colours, so the edges have no dark fringe.
pub fn rotate_angle(img: &DynamicImage, degrees: f32, background: Option<[u8; 4]>) -> DynamicImage {
    let deg = degrees.rem_euclid(360.0);
    let near = |target: f32| (deg - target).abs() < 1e-3;
    if near(0.0) || near(360.0) {
        return img.clone();
    }
    if near(90.0) {
        return img.rotate90();
    }
    if near(180.0) {
        return img.rotate180();
    }
    if near(270.0) {
        return img.rotate270();
    }
    let src = img.to_rgba8();
    let (sw, sh) = (src.width(), src.height());
    let (dw, dh) = rotated_size(sw, sh, deg);
    let fill = background.unwrap_or([0, 0, 0, 0]);
    let fill_alpha = f32::from(fill[3]) / 255.0;
    // Premultiplied fill colour, 0..255 per channel.
    let fill_pm = [
        f32::from(fill[0]) * fill_alpha,
        f32::from(fill[1]) * fill_alpha,
        f32::from(fill[2]) * fill_alpha,
        f32::from(fill[3]),
    ];
    let rad = f64::from(deg).to_radians();
    let (sin, cos) = (rad.sin() as f32, rad.cos() as f32);
    let (scx, scy) = (sw as f32 / 2.0, sh as f32 / 2.0);
    let (dcx, dcy) = (dw as f32 / 2.0, dh as f32 / 2.0);
    let raw = src.as_raw();
    let pixel = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= i64::from(sw) || y >= i64::from(sh) {
            return fill_pm;
        }
        let i = (y as usize * sw as usize + x as usize) * 4;
        let a = f32::from(raw[i + 3]) / 255.0;
        [f32::from(raw[i]) * a, f32::from(raw[i + 1]) * a, f32::from(raw[i + 2]) * a, f32::from(raw[i + 3])]
    };

    let mut out = RgbaImage::new(dw, dh);
    let row_len = dw as usize * 4;
    par_rows(&mut out, row_len, |y, row| {
        let dy = y as f32 + 0.5 - dcy;
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let dx = x as f32 + 0.5 - dcx;
            // Inverse of the clockwise turn (y points down), back to pixel index space.
            let fx = dx * cos + dy * sin + scx - 0.5;
            let fy = -dx * sin + dy * cos + scy - 0.5;
            let (x0, y0) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - x0, fy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let (p00, p10, p01, p11) =
                (pixel(x0, y0), pixel(x0 + 1, y0), pixel(x0, y0 + 1), pixel(x0 + 1, y0 + 1));
            let mut c = [0f32; 4];
            for k in 0..4 {
                let top = p00[k] + (p10[k] - p00[k]) * tx;
                let bottom = p01[k] + (p11[k] - p01[k]) * tx;
                c[k] = top + (bottom - top) * ty;
            }
            let a = c[3];
            if a <= 0.0 {
                px.copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let unpm = 255.0 / a;
            px[0] = (c[0] * unpm).round().clamp(0.0, 255.0) as u8;
            px[1] = (c[1] * unpm).round().clamp(0.0, 255.0) as u8;
            px[2] = (c[2] * unpm).round().clamp(0.0, 255.0) as u8;
            px[3] = a.round().clamp(0.0, 255.0) as u8;
        }
    });
    let keep_alpha = img.color().has_alpha() || fill[3] < 255;
    if keep_alpha {
        DynamicImage::ImageRgba8(out)
    } else {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(out).to_rgb8())
    }
}

/// The image laid over a solid `background` (for formats without alpha, e.g. JPEG). Images without alpha come
/// back unchanged (as RGB).
pub fn flatten_alpha(img: &DynamicImage, background: [u8; 3]) -> DynamicImage {
    if !img.color().has_alpha() {
        return DynamicImage::ImageRgb8(img.to_rgb8());
    }
    let rgba = img.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    let src = rgba.as_raw();
    let row_len = rgba.width() as usize * 3;
    par_rows(&mut rgb, row_len, |y, row| {
        let start = y * rgba.width() as usize * 4;
        for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let s = &src[start + x * 4..start + x * 4 + 4];
            let a = u32::from(s[3]);
            for k in 0..3 {
                px[k] = ((u32::from(s[k]) * a + u32::from(background[k]) * (255 - a) + 127) / 255) as u8;
            }
        }
    });
    DynamicImage::ImageRgb8(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 7 % 256) as u8, (y * 11 % 256) as u8, ((x + y) % 256) as u8])
        }))
    }

    #[test]
    fn rotate_45_bounding_box() {
        let turned = rotate_angle(&gradient(100, 50), 45.0, Some([255, 255, 255, 255]));
        assert!((105..=107).contains(&turned.width()), "{}", turned.width());
        assert!((105..=107).contains(&turned.height()), "{}", turned.height());
        assert!(!turned.color().has_alpha(), "opaque fill on an RGB image stays RGB");
    }

    #[test]
    fn rotate_0_and_360_are_identity() {
        let img = gradient(37, 21);
        for deg in [0.0, 360.0, -360.0] {
            assert_eq!(rotate_angle(&img, deg, None).to_rgba8(), img.to_rgba8(), "{deg}");
        }
        assert_eq!(rotate_angle(&img, 90.0, None).to_rgba8(), img.rotate90().to_rgba8());
        assert_eq!(rotate_angle(&img, -90.0, None).to_rgba8(), img.rotate270().to_rgba8());
    }

    #[test]
    fn rotate_transparent_corners() {
        let turned = rotate_angle(&gradient(80, 60), 30.0, None).to_rgba8();
        assert_eq!(turned.get_pixel(0, 0)[3], 0);
        let (w, h) = turned.dimensions();
        assert_eq!(turned.get_pixel(w / 2, h / 2)[3], 255, "the middle is image");
    }

    #[test]
    fn rotate_small_angle_keeps_middle_pixel() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(41, 41, image::Rgb([10, 200, 30])));
        let turned = rotate_angle(&img, 3.7, Some([0, 0, 0, 255])).to_rgb8();
        let (w, h) = turned.dimensions();
        assert_eq!(turned.get_pixel(w / 2, h / 2).0, [10, 200, 30]);
    }

    #[test]
    fn flatten_uses_background() {
        let mut rgba = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 0, 0, 255]));
        rgba.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        rgba.put_pixel(1, 0, image::Rgba([255, 255, 255, 128]));
        let flat = flatten_alpha(&DynamicImage::ImageRgba8(rgba), [30, 90, 200]).to_rgb8();
        assert_eq!(flat.get_pixel(0, 0).0, [30, 90, 200]);
        assert_eq!(flat.get_pixel(1, 0).0, [143, 173, 228]);
        assert_eq!(flat.get_pixel(3, 3).0, [200, 0, 0]);
    }

    #[test]
    fn grayscale_rgb_equal() {
        let gray = apply_filter(&gradient(30, 30), Filter::Grayscale).to_rgb8();
        assert!(gray.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
    }

    #[test]
    fn invert_twice_is_identity() {
        let img = gradient(30, 20);
        let twice = apply_filter(&apply_filter(&img, Filter::Invert), Filter::Invert);
        assert_eq!(twice.to_rgb8(), img.to_rgb8());
    }

    #[test]
    fn sepia_known_pixel() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1, 1, image::Rgb([100, 150, 200])));
        // 0.393*100 + 0.769*150 + 0.189*200 = 192.45; 171.4; 133.5 (rounded up)
        assert_eq!(apply_filter(&img, Filter::Sepia).to_rgb8().get_pixel(0, 0).0, [192, 171, 134]);
    }

    #[test]
    fn filters_keep_alpha() {
        let rgba = image::RgbaImage::from_pixel(3, 3, image::Rgba([100, 150, 200, 77]));
        let out = apply_filter(&DynamicImage::ImageRgba8(rgba), Filter::Invert).to_rgba8();
        assert_eq!(out.get_pixel(1, 1).0, [155, 105, 55, 77]);
    }
}
