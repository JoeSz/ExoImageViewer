// HEIC / HEIF (iPhone photos, some cameras) and AVIF (round 4, task 47): only reading, with the pure Rust decoder
// heifer. The pixels come out as sRGB (iPhones store Display P3) and already turned the way the file says; so the
// orientation in the EXIF block no longer counts.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use heifer::{Image, Options};
use image::{DynamicImage, ImageBuffer};

use super::load::careful;
use super::{exif_with_orientation_1, FileFormat, LoadError, MAX_PIXELS};

/// HEIC or AVIF by the first bytes: a box "ftyp" with the main brand and the brands the file is compatible with.
pub fn kind(head: &[u8]) -> Option<FileFormat> {
    if head.get(4..8)? != b"ftyp" {
        return None;
    }
    match head.get(8..12)? {
        b"avif" | b"avis" => Some(FileFormat::Avif),
        b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" => Some(FileFormat::Heic),
        // Says nothing about how the picture is stored: that is among the other brands.
        b"mif1" | b"mif2" | b"msf1" | b"miaf" => {
            let len = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
            let others = head.get(16..len.min(head.len())).unwrap_or_default();
            let avif = others.as_chunks::<4>().0.iter().any(|brand| matches!(brand, b"avif" | b"avis"));
            Some(if avif { FileFormat::Avif } else { FileFormat::Heic })
        }
        _ => None,
    }
}

fn failed(err: impl std::fmt::Display) -> LoadError {
    LoadError::Decode(err.to_string())
}

/// Width and height as the image is seen, and whether there is a film or a series in the file, too. Reads only the
/// parts that tell about the picture.
pub fn head(path: &Path) -> Result<(u32, u32, bool), LoadError> {
    let file = BufReader::new(File::open(path)?);
    let info = careful("HEIC", || heifer::read_info_reader(file).map_err(failed))?;
    Ok((info.width, info.height, info.has_sequence))
}

pub fn load(path: &Path) -> Result<DynamicImage, LoadError> {
    load_data(&std::fs::read(path)?)
}

/// The same with a file that is in the memory.
pub fn load_data(data: &[u8]) -> Result<DynamicImage, LoadError> {
    careful("HEIC", || {
        let info = heifer::read_info(data).map_err(failed)?;
        let (width, height) = (info.width, info.height);
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Err(LoadError::TooLarge { width, height });
        }
        let options = Options::new().with_max_pixels(MAX_PIXELS).with_fallback_to_coded_color(true);
        if info.bit_depth > 8 {
            deep_picture(heifer::decode_srgb_with_options(data, &options).map_err(failed)?)
        } else {
            picture(heifer::decode_srgb_rgba8(data, &options).map_err(failed)?)
        }
    })
}

fn picture(image: Image<u8>) -> Result<DynamicImage, LoadError> {
    let (w, h) = (image.width, image.height);
    let image = if image.has_alpha {
        ImageBuffer::from_raw(w, h, image.data).map(DynamicImage::ImageRgba8)
    } else {
        ImageBuffer::from_raw(w, h, image.into_rgb8()).map(DynamicImage::ImageRgb8)
    };
    image.ok_or(LoadError::Unsupported)
}

/// 10 or 12 bits for each colour: spread over 16.
fn deep_picture(image: Image) -> Result<DynamicImage, LoadError> {
    let (w, h, alpha) = (image.width, image.height, image.has_alpha);
    let most = (1u32 << image.bit_depth.clamp(1, 16)) - 1;
    let mut data = image.data;
    for value in &mut data {
        *value = ((u32::from(*value).min(most) * u32::from(u16::MAX) + most / 2) / most) as u16;
    }
    let image = if alpha {
        ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgba16)
    } else {
        // In the same place, so that the picture is not in the memory twice.
        let pixels = data.len() / 4;
        for i in 1..pixels {
            data.copy_within(i * 4..i * 4 + 3, i * 3);
        }
        data.truncate(pixels * 3);
        data.shrink_to_fit();
        ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgb16)
    };
    image.ok_or(LoadError::Unsupported)
}

/// The blocks beside the picture: EXIF, XMP, IPTC.
fn metadata(path: &Path) -> Option<heifer::Metadata> {
    let file = BufReader::new(super::opened::open(path).ok()?);
    careful("HEIC", || heifer::read_metadata_reader(file).map_err(failed)).ok()
}

/// The EXIF block (TIFF structure), with the orientation of the pixels as `load` gives them.
pub fn exif(path: &Path) -> Option<Vec<u8>> {
    metadata(path)?.exif.map(|exif| exif_with_orientation_1(&exif))
}

/// XMP and IPTC.
pub fn notes(path: &Path) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    metadata(path).map_or((None, None), |found| (found.xmp, found.iptc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::{load_image, more_pictures, read_exif, read_head, read_metadata, read_notes};
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(format!("{}/tests/fixtures/heic/{name}", env!("CARGO_MANIFEST_DIR")))
    }

    #[test]
    fn known_by_its_first_bytes() {
        let file = |main: &[u8; 4], other: &[u8; 4]| {
            [&20u32.to_be_bytes()[..], b"ftyp", main, &[0; 4], other, b"avif"].concat()
        };
        assert_eq!(kind(&file(b"heic", b"mif1")), Some(FileFormat::Heic));
        assert_eq!(kind(&file(b"mif1", b"heic")), Some(FileFormat::Heic));
        assert_eq!(kind(&file(b"mif1", b"avif")), Some(FileFormat::Avif));
        assert_eq!(kind(&file(b"avif", b"mif1")), Some(FileFormat::Avif));
        // A film and a Canon RAW file begin the same way.
        assert_eq!(kind(&file(b"isom", b"mp42")), None);
        assert_eq!(kind(&file(b"crx ", b"isom")), None);
        assert_eq!(kind(b"\0\0\0\x18fty"), None);
    }

    #[test]
    fn colours_and_sizes() {
        for (name, format) in [("rgb.heic", FileFormat::Heic), ("rgb.avif", FileFormat::Avif)] {
            let loaded = load_image(&fixture(name)).unwrap();
            assert_eq!((loaded.format, loaded.orientation), (format, 1));
            let DynamicImage::ImageRgb8(pixels) = &*loaded.image else {
                panic!("{:?}", loaded.image.color())
            };
            assert_eq!(pixels.dimensions(), (64, 48));
            let (red, blue) = (pixels.get_pixel(8, 8).0, pixels.get_pixel(50, 40).0);
            assert!(red[0] > 235 && red[1] < 25 && red[2] < 25, "{name} {red:?}");
            assert!(blue[0] < 25 && blue[1] < 25 && blue[2] > 235, "{name} {blue:?}");
        }
        let alpha = load_image(&fixture("alpha.heic")).unwrap().image;
        let DynamicImage::ImageRgba8(pixels) = &*alpha else { panic!("{:?}", alpha.color()) };
        assert!((118..138).contains(&pixels.get_pixel(8, 8).0[3]));
        assert_eq!(pixels.get_pixel(50, 40).0[3], 255);

        let deep = load_image(&fixture("deep.heic")).unwrap().image;
        let DynamicImage::ImageRgb16(pixels) = &*deep else { panic!("{:?}", deep.color()) };
        assert!(pixels.get_pixel(8, 8).0[0] > 60_000);
    }

    #[test]
    fn turned_photo_with_exif_and_title() {
        let path = fixture("photo.heic");
        let head = read_head(&path).unwrap();
        assert_eq!((head.format, head.width, head.height, head.orientation), (FileFormat::Heic, 48, 64, 1));
        // Turned to the right: the red corner is at the top right.
        let image = load_image(&path).unwrap().image.to_rgb8();
        assert_eq!(image.dimensions(), (48, 64));
        assert!(image.get_pixel(40, 8).0[0] > 200 && image.get_pixel(8, 55).0[0] < 60);
        let exif = read_exif(&path).unwrap();
        let value = |tag| exif.get_field(tag, exif::In::PRIMARY).unwrap().value.get_uint(0);
        assert_eq!(value(exif::Tag::PhotographicSensitivity), Some(400));
        assert_eq!(value(exif::Tag::Orientation), Some(1));
        let meta = read_metadata(&path);
        assert!(meta.exif.is_some() && meta.xmp.is_some_and(|xmp| xmp.contains("Lake")));
        assert_eq!(read_notes(&path).title, "Lake");
        assert!(!more_pictures(&path, head.format));
    }

    #[test]
    fn damaged_files_are_errors() {
        let dir = crate::test_fixtures::temp_dir("heic-damaged");
        for name in ["rgb.heic", "photo.heic", "alpha.heic", "deep.heic", "rgb.avif"] {
            let data = std::fs::read(fixture(name)).unwrap();
            let path = dir.join(name);
            for len in [9, 40, data.len() / 3, data.len() * 2 / 3] {
                std::fs::write(&path, &data[..len.min(data.len())]).unwrap();
                assert!(load_image(&path).is_err(), "{name} {len}");
                let _ = (read_head(&path), read_metadata(&path));
            }
            for i in (12..data.len()).step_by(data.len() / 60 + 1) {
                let mut data = data.clone();
                data[i] ^= 0x55;
                std::fs::write(&path, &data).unwrap();
                let _ = (load_image(&path), read_head(&path), read_metadata(&path));
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Real photos of a folder, with times. Not part of the normal run:
    /// `HEIC_FOLDER=... cargo test --release -- --ignored --nocapture photos_of_a_folder`
    #[test]
    #[ignore]
    fn photos_of_a_folder() {
        let Some(folder) = std::env::var_os("HEIC_FOLDER") else { return };
        let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).collect();
        files.sort();
        for path in files.iter().filter(|p| crate::filetypes::kind_of(p).is_some()) {
            let start = std::time::Instant::now();
            let head = read_head(path).map(|h| (h.format.to_string(), h.width, h.height));
            let (head_ms, start) = (start.elapsed().as_millis(), std::time::Instant::now());
            let loaded = load_image(path).map(|l| (l.image.width(), l.image.height(), l.image.color()));
            let load_ms = start.elapsed().as_millis();
            let camera = read_exif(path).and_then(|e| {
                Some(e.get_field(exif::Tag::Model, exif::In::PRIMARY)?.display_value().to_string())
            });
            let name = path.file_name().unwrap().to_string_lossy();
            println!("{name}: {head:?} {head_ms} ms, {loaded:?} {load_ms} ms, {camera:?}");
        }
    }
}
