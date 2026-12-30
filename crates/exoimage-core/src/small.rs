// Small pictures of image files: a JPEG is decoded at an eighth of its size, which takes a few milliseconds.

use std::path::Path;

use image::{DynamicImage, RgbaImage};

/// Longer sides the pictures are made in: one of them is at least as large as what is on the screen.
const SIDES: [u32; 4] = [128, 256, 512, 1024];

/// The size to make for `pixels` on the screen.
pub fn side_for(pixels: f64) -> u32 {
    SIDES.into_iter().find(|side| f64::from(*side) >= pixels).unwrap_or(SIDES[SIDES.len() - 1])
}

/// The picture of an image file, its longer side at most `side` pixels, upright.
pub fn small_picture(path: &Path, side: u32) -> Option<RgbaImage> {
    let picture = match small_jpeg(path, side) {
        Some(picture) => picture,
        None => crate::image_io::load_image(path).ok()?.into_image(),
    };
    Some(shrunk(&picture, side))
}

/// Only smaller, never larger: a small icon stays sharp.
fn shrunk(picture: &DynamicImage, side: u32) -> RgbaImage {
    if picture.width().max(picture.height()) <= side {
        picture.to_rgba8()
    } else {
        picture.thumbnail(side, side).into_rgba8()
    }
}

/// JPEG: libjpeg-turbo leaves out what would be thrown away anyway. None: not a JPEG, or one it does not like.
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
fn small_jpeg(path: &Path, side: u32) -> Option<DynamicImage> {
    use std::io::Read;
    use turbojpeg::{Decompressor, Image, PixelFormat, ScalingFactor};

    let mut file = std::fs::File::open(path).ok()?;
    let mut data = vec![0; 3];
    file.read_exact(&mut data).ok()?;
    if data != [0xff, 0xd8, 0xff] {
        return None;
    }
    file.read_to_end(&mut data).ok()?;
    let mut decoder = Decompressor::new().ok()?;
    let header = decoder.read_header(&data).ok()?;
    let longer = header.width.max(header.height);
    // The smallest one that is still large enough.
    let factor = [ScalingFactor::ONE_EIGHTH, ScalingFactor::ONE_QUARTER, ScalingFactor::ONE_HALF]
        .into_iter()
        .find(|factor| factor.scale(longer) >= side as usize)
        .unwrap_or(ScalingFactor::ONE);
    decoder.set_scaling_factor(factor).ok()?;
    let small = header.scaled(factor);
    let pitch = small.width * 3;
    let mut pixels = vec![0; pitch * small.height];
    let image = Image {
        pixels: &mut pixels[..],
        width: small.width,
        pitch,
        height: small.height,
        format: PixelFormat::RGB,
    };
    decoder.decompress(&data, image).ok()?;
    let rgb = image::RgbImage::from_raw(small.width as u32, small.height as u32, pixels)?;
    let mut picture = DynamicImage::ImageRgb8(rgb);
    let own = crate::image_io::jpeg_colours(&data);
    picture = crate::colour::to_srgb(&picture, own.as_ref()).unwrap_or(picture);
    let turned = crate::image_io::read_exif(path)
        .and_then(|exif| exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0))
        .and_then(|value| image::metadata::Orientation::from_exif(value as u8));
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    Some(picture)
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn small_jpeg(_path: &Path, _side: u32) -> Option<DynamicImage> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, write_image, write_jpeg_with_orientation};

    #[test]
    fn sizes() {
        assert_eq!([10.0, 128.0, 128.5, 700.0, 9000.0].map(side_for), [128, 128, 256, 1024, 1024]);
    }

    #[test]
    fn small_and_upright() {
        let dir = temp_dir("thumbs");
        let photo = dir.join("photo.jpg");
        // 6 = turned by 90 degrees; large enough to be decoded at an eighth of its size.
        write_jpeg_with_orientation(&photo, 1600, 1200, 6);
        let small = small_picture(&photo, 128).unwrap();
        assert_eq!(small.dimensions(), (96, 128));
        // The red corner has 16 pixels, here little more than one.
        let red = |x, y| small.get_pixel(x, y).0[0] > small.get_pixel(x, y).0[2];
        assert_eq!(
            [red(95, 0), red(0, 0), red(95, 127)],
            [true, false, false],
            "the red corner is at the top right"
        );
        let icon = dir.join("icon.png");
        write_image(&icon, 20, 10);
        assert_eq!(small_picture(&icon, 128).unwrap().dimensions(), (20, 10));
        std::fs::write(dir.join("broken.jpg"), [0xff, 0xd8, 0xff, 0, 1, 2]).unwrap();
        assert!(small_picture(&dir.join("broken.jpg"), 128).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
