// Small helpers for the pixels of an image, for saving and for the edits of the viewer.

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::DynamicImage;

/// Runs `f(row_index, row_bytes)` for every row of `data` on several threads.
pub fn par_rows(data: &mut [u8], row_len: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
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

/// High quality resize (Lanczos3). Images with alpha keep it; others come back as RGB.
pub fn resize_lanczos(img: &DynamicImage, w: u32, h: u32) -> DynamicImage {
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
