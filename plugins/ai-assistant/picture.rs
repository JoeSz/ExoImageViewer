// The picture as the model gets it: smaller if wanted, on white, as a JPEG file without anything else in it (no place, no
// camera).

use image::codecs::jpeg::JpegEncoder;
use image::imageops::{resize, FilterType};
use image::RgbImage;

/// `side`: the longer side at most; 0: as it is. Returns the file, and how many pixels it has.
pub fn file_of(
    bytes: &[u8],
    width: u32,
    height: u32,
    channels: usize,
    side: u32,
) -> Result<(Vec<u8>, usize), String> {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for pixel in bytes.chunks_exact(channels) {
        let alpha = if channels == 4 { u32::from(pixel[3]) } else { 255 };
        pixels
            .extend((0..3).map(|c| ((u32::from(pixel[c]) * alpha + 255 * (255 - alpha) + 127) / 255) as u8));
    }
    let mut picture = RgbImage::from_raw(width, height, pixels).ok_or("the size of the picture")?;
    let longer = width.max(height);
    if side > 0 && longer > side {
        let small = |length: u32| (u64::from(length) * u64::from(side) / u64::from(longer)).max(1) as u32;
        let (new_width, new_height) = (small(width), small(height));
        // Very large ones first roughly: that is much faster, and not seen.
        if longer / side >= 3 {
            picture = image::imageops::thumbnail(&picture, new_width * 2, new_height * 2);
        }
        picture = resize(&picture, new_width, new_height, FilterType::Triangle);
    }
    let mut file = Vec::new();
    let quality = if side == 0 { 95 } else { 88 };
    JpegEncoder::new_with_quality(&mut file, quality)
        .encode_image(&picture)
        .map_err(|err| err.to_string())?;
    Ok((file, picture.width() as usize * picture.height() as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_smaller_and_put_on_white() {
        let see_through: Vec<u8> = (0..400 * 100).flat_map(|_| [255, 0, 0, 0]).collect();
        let (file, pixels) = file_of(&see_through, 400, 100, 4, 200).unwrap();
        assert_eq!(pixels, 200 * 50);
        let picture = image::load_from_memory(&file).unwrap().to_rgb8();
        assert_eq!(picture.dimensions(), (200, 50));
        assert!(picture.get_pixel(100, 25).0.iter().all(|value| *value > 250), "white, not red");
        assert_eq!(file_of(&see_through, 400, 100, 4, 0).unwrap().1, 40_000);
        assert_eq!(file_of(&see_through, 400, 100, 4, 2048).unwrap().1, 40_000, "never larger");
        assert!(!file.windows(4).any(|part| part == b"Exif"));
    }
}
