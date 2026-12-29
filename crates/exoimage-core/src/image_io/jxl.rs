// JPEG XL (round 3, task 33): only reading, with the pure Rust decoder jxl-oxide. The pixels come out as sRGB and
// already turned the way the file says; so the orientation in the EXIF block no longer counts.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::Duration;

use image::{DynamicImage, ImageBuffer};
use jxl_oxide::image::BitDepth;
use jxl_oxide::{AllocTracker, EnumColourEncoding, InitializeResult, JxlImage, RenderingIntent};

use super::anim::{AnimationFrame, AnimationInfo, FrameReader};
use super::{exif_with_orientation_1, LoadError, MAX_PIXELS};

/// Memory the decoder may use, for damaged files (a 400 MP image needs about 5 GB).
const MAX_MEMORY: usize = 6_000_000_000;

/// JPEG XL by its first bytes: the bare picture or the file format with boxes.
pub fn is_jxl(head: &[u8]) -> bool {
    head.starts_with(&[0xff, 0x0a]) || head.starts_with(b"\0\0\0\x0cJXL \r\n\x87\n")
}

fn careful<T>(work: impl FnOnce() -> Result<T, LoadError>) -> Result<T, LoadError> {
    super::load::careful("JPEG XL", work)
}

fn damaged(err: impl std::fmt::Display) -> LoadError {
    LoadError::Decode(err.to_string())
}

/// Width and height as the image is seen, and whether it is an animation. Reads only the start of the file.
pub fn head(path: &Path) -> Result<(u32, u32, bool), LoadError> {
    let mut file = BufReader::new(File::open(path)?);
    careful(|| {
        let mut image =
            JxlImage::builder().alloc_tracker(AllocTracker::with_limit(MAX_MEMORY)).build_uninit();
        let mut data = Vec::new();
        loop {
            if (&mut file).take(16 * 1024).read_to_end(&mut data)? == 0 {
                return Err(damaged("unexpected end of the file"));
            }
            let used = image.feed_bytes(&data).map_err(damaged)?;
            data.drain(..used);
            match image.try_init().map_err(damaged)? {
                InitializeResult::NeedMoreData(more) => image = more,
                InitializeResult::Initialized(image) => {
                    let animated = image.image_header().metadata.animation.is_some();
                    return Ok((image.width(), image.height(), animated));
                }
            }
        }
    })
}

/// The pixels (of an animation: the first picture).
pub fn load(path: &Path) -> Result<DynamicImage, LoadError> {
    let (width, height, _) = head(path)?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(LoadError::TooLarge { width, height });
    }
    let file = BufReader::new(File::open(path)?);
    careful(|| {
        let tracker = AllocTracker::with_limit(MAX_MEMORY);
        let mut image = JxlImage::builder().alloc_tracker(tracker).read(file).map_err(damaged)?;
        as_srgb(&mut image);
        picture(&image, 0)
    })
}

/// The same with a file that is in the memory.
pub fn load_data(data: &[u8]) -> Result<DynamicImage, LoadError> {
    careful(|| {
        let tracker = AllocTracker::with_limit(MAX_MEMORY);
        let mut image = JxlImage::builder().alloc_tracker(tracker).read(data).map_err(damaged)?;
        let (width, height) = (image.width(), image.height());
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Err(LoadError::TooLarge { width, height });
        }
        as_srgb(&mut image);
        picture(&image, 0)
    })
}

/// How often an animation is played and how many frames it has. (Counting them needs the whole file.)
pub fn animation(path: &Path) -> Option<AnimationInfo> {
    let (_, _, animated) = head(path).ok()?;
    if !animated {
        return None;
    }
    let file = BufReader::new(File::open(path).ok()?);
    let info = careful(|| {
        let tracker = AllocTracker::with_limit(MAX_MEMORY);
        let image = JxlImage::builder().alloc_tracker(tracker).read(file).map_err(damaged)?;
        let plays = image.image_header().metadata.animation.as_ref().map_or(0, |a| a.num_loops);
        Ok(AnimationInfo { frames: image.num_loaded_keyframes(), plays: (plays > 0).then_some(plays) })
    });
    info.ok()
}

/// The frames of an animation, one after the other.
pub fn read_frames(path: &Path) -> Result<FrameReader, LoadError> {
    let file = BufReader::new(File::open(path)?);
    let image = careful(|| {
        let tracker = AllocTracker::with_limit(MAX_MEMORY);
        let mut image = JxlImage::builder().alloc_tracker(tracker).read(file).map_err(damaged)?;
        as_srgb(&mut image);
        Ok(image)
    })?;
    let (per_second, over) = image
        .image_header()
        .metadata
        .animation
        .as_ref()
        .map_or((1, 1), |a| (a.tps_numerator, a.tps_denominator));
    Ok(Box::new((0..image.num_loaded_keyframes()).map(move |index| {
        let ticks = image.frame_header(index).map_or(0, |header| header.duration);
        let seconds = f64::from(ticks) * f64::from(over) / f64::from(per_second.max(1));
        let delay = Duration::from_secs_f64(seconds.clamp(0.0, 86_400.0));
        Ok(AnimationFrame { image: careful(|| picture(&image, index))?, delay })
    })))
}

fn as_srgb(image: &mut JxlImage) {
    let colours = if image.image_header().metadata.grayscale() {
        EnumColourEncoding::gray_srgb(RenderingIntent::Relative)
    } else {
        EnumColourEncoding::srgb(RenderingIntent::Relative)
    };
    image.request_color_encoding(colours);
}

fn picture(image: &JxlImage, index: usize) -> Result<DynamicImage, LoadError> {
    let metadata = &image.image_header().metadata;
    let deep = !matches!(metadata.bit_depth, BitDepth::IntegerSample { bits_per_sample: 0..=8 });
    let premultiplied = metadata.ec_info.iter().find_map(|channel| channel.alpha_associated());
    let render = image.render_frame(index).map_err(damaged)?;
    let mut stream = render.stream();
    let (w, h, channels) = (stream.width(), stream.height(), stream.channels());
    let samples = w as usize * h as usize * channels as usize;
    let image = if deep {
        let mut data = vec![0u16; samples];
        stream.write_to_buffer(&mut data);
        match channels {
            1 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageLuma16),
            2 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageLumaA16),
            3 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgb16),
            4 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgba16),
            _ => None,
        }
    } else {
        let mut data = vec![0u8; samples];
        stream.write_to_buffer(&mut data);
        match channels {
            1 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageLuma8),
            2 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageLumaA8),
            3 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgb8),
            4 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgba8),
            _ => None,
        }
    };
    let image = image.ok_or(LoadError::Unsupported)?;
    Ok(if premultiplied == Some(true) { straight_alpha(image) } else { image })
}

/// Colours that were stored multiplied by their opacity.
fn straight_alpha(image: DynamicImage) -> DynamicImage {
    let mut rgba = image.into_rgba16();
    for p in rgba.pixels_mut().filter(|p| !matches!(p.0[3], 0 | u16::MAX)) {
        let alpha = u32::from(p.0[3]);
        for c in &mut p.0[..3] {
            *c = (u32::from(*c) * u32::from(u16::MAX) / alpha).min(u32::from(u16::MAX)) as u16;
        }
    }
    DynamicImage::ImageRgba16(rgba)
}

/// The EXIF block (TIFF structure), with the orientation of the pixels as `load` gives them.
pub fn exif(path: &Path) -> Option<Vec<u8>> {
    let file = BufReader::new(super::opened::open(path).ok()?);
    let exif = careful(|| {
        let tracker = AllocTracker::with_limit(MAX_MEMORY);
        let image = JxlImage::builder().alloc_tracker(tracker).read(file).map_err(damaged)?;
        let mut found = None;
        if let jxl_oxide::AuxBoxData::Data(exif) = image.aux_boxes().first_exif().map_err(damaged)? {
            found = exif.payload().get(exif.tiff_header_offset() as usize..).map(exif_with_orientation_1);
        }
        Ok(found)
    });
    exif.ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::{load_image, more_pictures, read_exif, read_head, read_metadata, FileFormat};
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(format!("{}/tests/fixtures/jxl/{name}.jxl", env!("CARGO_MANIFEST_DIR")))
    }

    #[test]
    fn colours_and_sizes() {
        let rgb = load_image(&fixture("rgb")).unwrap();
        assert_eq!((rgb.format, rgb.orientation), (FileFormat::Jxl, 1));
        let DynamicImage::ImageRgb8(pixels) = &*rgb.image else { panic!("{:?}", rgb.image.color()) };
        assert_eq!(pixels.dimensions(), (40, 24));
        assert_eq!((pixels.get_pixel(3, 3).0, pixels.get_pixel(20, 20).0), ([255, 0, 0], [0, 0, 255]));

        let alpha = load_image(&fixture("alpha")).unwrap().image;
        let DynamicImage::ImageRgba8(pixels) = &*alpha else { panic!("{:?}", alpha.color()) };
        let left = pixels.get_pixel(3, 3).0;
        assert!(left[0] == 255 && (120..140).contains(&left[3]), "{left:?}");
        assert_eq!(pixels.get_pixel(12, 3).0[3], 0);

        let grey = load_image(&fixture("grey")).unwrap().image;
        let DynamicImage::ImageLuma8(pixels) = &*grey else { panic!("{:?}", grey.color()) };
        assert_eq!((pixels.get_pixel(1, 1).0, pixels.get_pixel(12, 1).0), ([0x20], [0xc8]));

        let deep = load_image(&fixture("deep")).unwrap().image;
        let DynamicImage::ImageRgb16(pixels) = &*deep else { panic!("{:?}", deep.color()) };
        let p = pixels.get_pixel(8, 8).0;
        assert!(p[0] > 64_000 && p[1] < 1500 && (31_000..34_500).contains(&p[2]), "{p:?}");
    }

    #[test]
    fn turned_photo_with_exif() {
        let path = fixture("photo");
        let head = read_head(&path).unwrap();
        assert_eq!((head.format, head.width, head.height, head.orientation), (FileFormat::Jxl, 24, 40, 1));
        // Turned to the right: the red corner is at the top right.
        let image = load_image(&path).unwrap().image.to_rgb8();
        assert_eq!(image.dimensions(), (24, 40));
        assert!(image.get_pixel(21, 2).0[0] > 200 && image.get_pixel(2, 2).0[0] < 60);
        let exif = read_exif(&path).unwrap();
        let value = |tag| exif.get_field(tag, exif::In::PRIMARY).unwrap().value.get_uint(0);
        assert_eq!(value(exif::Tag::PhotographicSensitivity), Some(400));
        assert_eq!(value(exif::Tag::Orientation), Some(1));
        assert!(read_metadata(&path).exif.is_some());
        assert!(!more_pictures(&path, head.format));
    }

    #[test]
    fn damaged_files_are_errors() {
        let dir = crate::test_fixtures::temp_dir("jxl-damaged");
        for name in ["rgb", "photo", "alpha", "deep"] {
            let data = std::fs::read(fixture(name)).unwrap();
            let path = dir.join("damaged.jxl");
            for len in [2, 13, data.len() / 3, data.len() * 2 / 3] {
                std::fs::write(&path, &data[..len.min(data.len())]).unwrap();
                let _ = load_image(&path);
                let _ = read_metadata(&path);
            }
            for i in (2..data.len()).step_by(data.len() / 30 + 1) {
                let mut data = data.clone();
                data[i] ^= 0x55;
                std::fs::write(&path, &data).unwrap();
                let _ = load_image(&path);
            }
            std::fs::write(&path, &data[..12.min(data.len())]).unwrap();
            assert!(load_image(&path).is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
