// Saving an image: encode in memory, put the metadata back, write to a temporary file in the same folder and
// rename it over the target. A failure never leaves a half-written target or a temporary file behind.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, DynamicImage, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};

use super::metadata::{embed_metadata, Metadata};

/// PNG compression level when saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PngLevel {
    Fast,
    #[default]
    Default,
    Best,
}

#[derive(Debug, Clone, Copy)]
pub struct SaveOptions {
    pub format: ImageFormat,
    pub jpeg_quality: u8,
    pub png_compression: PngLevel,
    /// WebP without loss (bigger) or lossy with `webp_quality` (0..100).
    pub webp_lossless: bool,
    pub webp_quality: f32,
    /// What transparent areas become in formats without alpha (JPEG).
    pub background: [u8; 3],
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("this file format cannot be saved")]
    Unsupported,
    #[error("the image cannot be encoded: {0}")]
    Encode(String),
    #[error("the file cannot be written: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Notes(#[from] super::MetaError),
}

/// The format for a file name (by extension).
pub fn format_for_path(path: &Path) -> Option<ImageFormat> {
    let ext = crate::filetypes::usual_ending(path)?;
    match ext.as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" | "jif" | "pjpeg" | "pjp" => Some(ImageFormat::Jpeg),
        "png" => Some(ImageFormat::Png),
        "webp" => Some(ImageFormat::WebP),
        "bmp" | "dib" => Some(ImageFormat::Bmp),
        "tif" | "tiff" => Some(ImageFormat::Tiff),
        "ico" => Some(ImageFormat::Ico),
        _ => None,
    }
}

/// Encodes `img` in the chosen format (WebP through libwebp, lossy or lossless).
pub fn encode(img: &DynamicImage, opts: &SaveOptions) -> Result<Vec<u8>, SaveError> {
    encode_with_progress(img, opts, &AtomicU8::new(0))
}

/// Like `encode`, and reports the progress in percent (0..=100) into `progress`. Only PNG (the slow one at the
/// best compression) reports steps; the other formats jump to 100 when done.
pub fn encode_with_progress(
    img: &DynamicImage,
    opts: &SaveOptions,
    progress: &AtomicU8,
) -> Result<Vec<u8>, SaveError> {
    let mut out = Vec::new();
    let err = |e: image::ImageError| SaveError::Encode(e.to_string());
    match opts.format {
        ImageFormat::Jpeg => {
            // JPEG has no alpha: transparent areas get the background colour (not black).
            let rgb = crate::pixels::flatten_alpha(img, opts.background).to_rgb8();
            JpegEncoder::new_with_quality(&mut out, opts.jpeg_quality.clamp(1, 100))
                .encode_image(&rgb)
                .map_err(err)?;
        }
        ImageFormat::Png => {
            png_encode(&to_8bit(img), opts.png_compression, &mut out, progress)
                .map_err(|e| SaveError::Encode(e.to_string()))?;
        }
        ImageFormat::WebP => {
            // RGB images without alpha are encoded as RGB (smaller); libwebp does lossy and lossless.
            let memory = if img.color().has_alpha() {
                let rgba = img.to_rgba8();
                let encoder = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height());
                webp_encode(&encoder, opts)
            } else {
                let rgb = img.to_rgb8();
                let encoder = webp::Encoder::from_rgb(rgb.as_raw(), rgb.width(), rgb.height());
                webp_encode(&encoder, opts)
            };
            out = memory.map_err(SaveError::Encode)?;
        }
        ImageFormat::Bmp | ImageFormat::Tiff => {
            to_8bit(img).write_to(&mut Cursor::new(&mut out), opts.format).map_err(err)?;
        }
        ImageFormat::Ico => {
            let encoded: Result<Vec<IcoFrame>, _> = icon_sizes(img)
                .iter()
                .map(|icon| IcoFrame::as_png(icon, icon.width(), icon.height(), ColorType::Rgba8.into()))
                .collect();
            IcoEncoder::new(&mut out).encode_images(&encoded.map_err(err)?).map_err(err)?;
        }
        _ => return Err(SaveError::Unsupported),
    }
    progress.store(100, Ordering::Relaxed);
    Ok(out)
}

/// The usual sizes of an icon file, square and in the middle (the rest transparent), none larger than the image.
fn icon_sizes(img: &DynamicImage) -> Vec<RgbaImage> {
    let longer = img.width().max(img.height());
    let mut sizes: Vec<u32> =
        [16, 24, 32, 48, 64, 128, 256].into_iter().filter(|side| *side <= longer).collect();
    if sizes.last() != Some(&longer) && longer < 256 {
        sizes.push(longer);
    }
    sizes
        .into_iter()
        .map(|side| {
            let part = |v: u32| {
                ((u64::from(v) * u64::from(side) + u64::from(longer) / 2) / u64::from(longer)).max(1)
            };
            let small =
                crate::pixels::resize_lanczos(img, part(img.width()) as u32, part(img.height()) as u32)
                    .to_rgba8();
            let mut icon = RgbaImage::new(side, side);
            let (x, y) = ((side - small.width()) / 2, (side - small.height()) / 2);
            image::imageops::replace(&mut icon, &small, x.into(), y.into());
            icon
        })
        .collect()
}

/// PNG through the png crate's stream writer, about one percent of the rows at a time, so the progress can be
/// shown. Same settings as the image crate uses (adaptive filter).
fn png_encode(
    img: &DynamicImage,
    level: PngLevel,
    out: &mut Vec<u8>,
    progress: &AtomicU8,
) -> Result<(), String> {
    let (color, channels) = match img.color() {
        ColorType::L8 => (png::ColorType::Grayscale, 1),
        ColorType::La8 => (png::ColorType::GrayscaleAlpha, 2),
        ColorType::Rgb8 => (png::ColorType::Rgb, 3),
        _ => (png::ColorType::Rgba, 4),
    };
    let mut encoder = png::Encoder::new(out, img.width(), img.height());
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(match level {
        PngLevel::Fast => png::Compression::Fast,
        PngLevel::Default => png::Compression::Balanced,
        PngLevel::Best => png::Compression::High,
    });
    encoder.set_filter(png::Filter::Adaptive);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    {
        let mut stream = writer.stream_writer().map_err(|e| e.to_string())?;
        let bytes = img.as_bytes();
        let height = img.height() as usize;
        let row = img.width() as usize * channels;
        let rows_per_step = (height / 100).max(1);
        for (step, chunk) in bytes.chunks(row * rows_per_step).enumerate() {
            stream.write_all(chunk).map_err(|e| e.to_string())?;
            let done = ((step + 1) * rows_per_step).min(height);
            progress.store((done * 99 / height.max(1)) as u8, Ordering::Relaxed);
        }
        stream.finish().map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())
}

fn webp_encode(encoder: &webp::Encoder, opts: &SaveOptions) -> Result<Vec<u8>, String> {
    let result = if opts.webp_lossless {
        encoder.encode_simple(true, 100.0)
    } else {
        encoder.encode_simple(false, opts.webp_quality.clamp(0.0, 100.0))
    };
    result.map(|memory| memory.to_vec()).map_err(|e| format!("WebP: {e:?}"))
}

/// 8 bits per channel (16-bit or float images are reduced; the viewer works in 8 bit anyway).
fn to_8bit(img: &DynamicImage) -> DynamicImage {
    match img {
        DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageLumaA8(_)
        | DynamicImage::ImageRgb8(_)
        | DynamicImage::ImageRgba8(_) => img.clone(),
        _ if img.color().has_alpha() => DynamicImage::ImageRgba8(img.to_rgba8()),
        _ => DynamicImage::ImageRgb8(img.to_rgb8()),
    }
}

/// Encodes, adds the metadata, writes safely.
pub fn save_image(
    img: &DynamicImage,
    meta: &Metadata,
    path: &Path,
    opts: &SaveOptions,
) -> Result<(), SaveError> {
    save_image_with_progress(img, meta, path, opts, &AtomicU8::new(0))
}

/// `save_image` with progress in percent (see `encode_with_progress`).
pub fn save_image_with_progress(
    img: &DynamicImage,
    meta: &Metadata,
    path: &Path,
    opts: &SaveOptions,
    progress: &AtomicU8,
) -> Result<(), SaveError> {
    write_atomic(path, &encode_with_metadata(img, meta, opts, progress)?)
}

/// The whole file. The colour profile goes with the pixels; where the file cannot hold it, the colours are turned into sRGB.
pub fn encode_with_metadata(
    img: &DynamicImage,
    meta: &Metadata,
    opts: &SaveOptions,
    progress: &AtomicU8,
) -> Result<Vec<u8>, SaveError> {
    let grey = meta.icc.as_ref().is_some_and(|icc| icc.get(16..20) == Some(b"GRAY"));
    let holds = match opts.format {
        // (Only PNG is written in grey.)
        ImageFormat::Png => grey != img.color().has_color(),
        ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Tiff => !grey,
        _ => false,
    };
    let icc = meta.icc.as_ref().filter(|_| !holds).and_then(|icc| crate::colour::own(icc.clone(), !grey));
    let turned = crate::colour::to_srgb(img, icc.as_ref());
    Ok(embed_metadata(encode_with_progress(turned.as_ref().unwrap_or(img), opts, progress)?, meta))
}

/// Writes `data` to `.<name>.exo-tmp` next to `path`, then renames it to `path` (the old file is replaced in one
/// step). The temporary file is removed again if anything fails.
/// A link is followed: the file it leads to is replaced. Permissions and the desktop's notes on the old file (tags,
/// rating and comment of Dolphin) go to the new one.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), SaveError> {
    // (A file that is only in the memory stays there.)
    if super::opened::write(path, data) {
        return Ok(());
    }
    write_atomic_from(path, data)
}

/// The same with everything that `source` gives; it is closed before the old file is replaced (it may be read from it).
pub fn write_atomic_from(path: &Path, mut source: impl Read) -> Result<(), SaveError> {
    let real = if path.is_symlink() { path.canonicalize()? } else { path.to_path_buf() };
    let path = real.as_path();
    let tmp = temp_path(path);
    let copied = fs::File::create(&tmp).and_then(|mut file| std::io::copy(&mut source, &mut file));
    drop(source);
    let result = copied.and_then(|_| {
        keep_file_notes(path, &tmp);
        fs::rename(&tmp, path)
    });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

/// Not essential: where it does not work (other drives, other systems) the file is saved all the same.
fn keep_file_notes(old: &Path, new: &Path) {
    #[cfg(target_os = "linux")]
    if let Ok(names) = xattr::list(old) {
        for name in names.filter(|n| n.to_string_lossy().starts_with("user.")) {
            if let Ok(Some(value)) = xattr::get(old, &name) {
                let _ = xattr::set(new, &name, &value);
            }
        }
    }
    #[cfg(unix)]
    if let Ok(meta) = fs::metadata(old) {
        let _ = fs::set_permissions(new, meta.permissions());
    }
    #[cfg(not(unix))]
    let _ = (old, new);
}

/// Copies a file byte by byte, as safely as `write_atomic`; the copy keeps the modification time.
pub fn copy_atomic(source: &Path, path: &Path) -> Result<(), SaveError> {
    let tmp = temp_path(path);
    let copy = || -> std::io::Result<()> {
        fs::copy(source, &tmp)?;
        // Not essential (a read-only file refuses it): the copy is complete either way.
        if let Ok(modified) = fs::metadata(source).and_then(|m| m.modified()) {
            let _ = fs::File::options().write(true).open(&tmp).and_then(|f| f.set_modified(modified));
        }
        fs::rename(&tmp, path)
    };
    let result = copy();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

pub(super) fn temp_path(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.exo-tmp"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::load_image;
    use crate::image_io::metadata::{exif_orientation, read_metadata};
    use crate::test_fixtures::{red_corner_image, temp_dir, write_jpeg_with_orientation};

    fn opts(format: ImageFormat) -> SaveOptions {
        SaveOptions {
            format,
            jpeg_quality: 90,
            png_compression: PngLevel::Default,
            webp_lossless: true,
            webp_quality: 90.0,
            background: [255, 255, 255],
        }
    }

    #[test]
    fn colours_stay_or_become_srgb() {
        let dir = temp_dir("save-colours");
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(32, 32, image::Rgb([144, 255, 60])));
        let icc = crate::colour::adobe_rgb().map(|icc| icc.to_vec());
        let meta = Metadata { icc: icc.clone(), ..Default::default() };
        for (name, format) in
            [("a.png", ImageFormat::Png), ("a.tif", ImageFormat::Tiff), ("a.bmp", ImageFormat::Bmp)]
        {
            let path = dir.join(name);
            save_image(&img, &meta, &path, &opts(format)).unwrap();
            let loaded = load_image(&path).unwrap();
            let kept = read_metadata(&path).icc;
            assert_eq!(kept, icc.clone().filter(|_| format != ImageFormat::Bmp), "{name}");
            assert_eq!(loaded.colours.is_some(), format != ImageFormat::Bmp, "{name}");
            let first = loaded.into_image().to_rgb8().get_pixel(0, 0).0;
            assert!(first[0] <= 3 && first[1] >= 252 && first[2] <= 3, "{name} {first:?}");
        }
    }

    #[test]
    fn save_webp_lossy_is_smaller() {
        // Photo-like: smooth gradient plus a little noise (lossless WebP packs regular patterns too well).
        let mut seed = 7u32;
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(200, 150, |x, y| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 28) as u8;
            image::Rgb([(x / 2) as u8 + noise, (y / 2) as u8 + noise, 120 + noise])
        }));
        let lossless = encode(&img, &opts(ImageFormat::WebP)).unwrap();
        let lossy_opts = SaveOptions { webp_lossless: false, webp_quality: 75.0, ..opts(ImageFormat::WebP) };
        let lossy = encode(&img, &lossy_opts).unwrap();
        assert!(lossy.len() < lossless.len(), "{} < {}", lossy.len(), lossless.len());
        let back = image::load_from_memory(&lossy).unwrap();
        assert_eq!((back.width(), back.height()), (200, 150));
    }

    #[test]
    fn png_progress_reaches_100_and_keeps_pixels() {
        let rgba = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(41, 307, |x, y| {
            image::Rgba([x as u8, y as u8, (x * y) as u8, 200])
        }));
        let gray =
            DynamicImage::ImageLuma8(image::GrayImage::from_fn(5, 3, |x, y| image::Luma([(x + y) as u8])));
        for img in [rgba, gray] {
            let progress = AtomicU8::new(0);
            let data = encode_with_progress(&img, &opts(ImageFormat::Png), &progress).unwrap();
            assert_eq!(progress.load(Ordering::Relaxed), 100);
            let back = image::load_from_memory_with_format(&data, ImageFormat::Png).unwrap();
            assert_eq!(back.as_bytes(), img.as_bytes());
            assert_eq!(back.color(), img.color());
        }
    }

    #[test]
    fn save_png_and_webp_roundtrip_pixels() {
        let dir = temp_dir("save-rt");
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(37, 23, |x, y| {
            image::Rgb([x as u8, y as u8, 99])
        }));
        for (name, format) in [("a.png", ImageFormat::Png), ("a.webp", ImageFormat::WebP)] {
            let path = dir.join(name);
            save_image(&img, &Metadata::default(), &path, &opts(format)).unwrap();
            let back = load_image(&path).unwrap().image;
            assert_eq!(back.to_rgb8(), img.to_rgb8(), "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_keeps_exif_and_resets_orientation() {
        let dir = temp_dir("save-exif");
        let src = dir.join("o6.jpg");
        write_jpeg_with_orientation(&src, 64, 48, 6);
        let loaded = load_image(&src).unwrap(); // upright now: 48 x 64, red top-right
        let out = dir.join("saved.jpg");
        save_image(&loaded.image, &read_metadata(&src), &out, &opts(ImageFormat::Jpeg)).unwrap();
        let meta = read_metadata(&out);
        assert_eq!(meta.exif.as_deref().and_then(exif_orientation), Some(1));
        let back = load_image(&out).unwrap();
        assert_eq!((back.image.width(), back.image.height()), (48, 64));
        let p = back.image.to_rgb8().get_pixel(44, 4).0;
        assert!(p[0] > 200 && p[2] < 80, "the red corner stays top-right: {p:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_uses_configured_quality() {
        let img = DynamicImage::ImageRgb8(red_corner_image(300, 200));
        let noisy = DynamicImage::ImageRgb8(image::RgbImage::from_fn(300, 200, |x, y| {
            image::Rgb([(x * 7 + y * 3) as u8, (x * y) as u8, (y * 5) as u8])
        }));
        for img in [img, noisy] {
            let low = encode(&img, &SaveOptions { jpeg_quality: 70, ..opts(ImageFormat::Jpeg) }).unwrap();
            let high = encode(&img, &SaveOptions { jpeg_quality: 95, ..opts(ImageFormat::Jpeg) }).unwrap();
            assert!(low.len() < high.len(), "{} < {}", low.len(), high.len());
        }
    }

    #[test]
    fn save_failure_leaves_no_temp_file() {
        let dir = temp_dir("save-fail");
        let target = dir.join("missing-folder").join("a.png");
        let img = DynamicImage::ImageRgb8(red_corner_image(20, 20));
        assert!(save_image(&img, &Metadata::default(), &target, &opts(ImageFormat::Png)).is_err());
        assert!(!dir.join("missing-folder").exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing left behind");
        // A successful save leaves only the target.
        let ok = dir.join("b.png");
        save_image(&img, &Metadata::default(), &ok, &opts(ImageFormat::Png)).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(format_for_path(&ok), Some(ImageFormat::Png));
        assert_eq!(format_for_path(Path::new("x.JPEG")), Some(ImageFormat::Jpeg));
        assert_eq!(format_for_path(Path::new("x.gif")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn saving_over_a_file_keeps_its_notes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::test_fixtures::temp_dir("save-notes");
        let file = dir.join("a.txt");
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        // Not every file system of a build machine knows them.
        let tagged = xattr::set(&file, "user.xdg.tags", b"holiday").is_ok();
        write_atomic(&file, b"new").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        if tagged {
            assert_eq!(xattr::get(&file, "user.xdg.tags").unwrap().as_deref(), Some(&b"holiday"[..]));
        }
    }
}
