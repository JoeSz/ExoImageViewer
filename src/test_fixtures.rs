// Test images, generated at test time into a temporary folder (no binary files in the repository).
// Every image has a red top-left corner, so a test can see where that corner ended up after a rotation.

use std::fs;
use std::path::{Path, PathBuf};

use image::{DynamicImage, Rgb, RgbImage};

/// A fresh, empty directory for one test.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("exoimageviewer-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// width x height, blue, with a red 16x16 block in the top-left corner.
pub fn red_corner_image(width: u32, height: u32) -> RgbImage {
    let (red, blue) = (Rgb([255, 0, 0]), Rgb([0, 0, 255]));
    RgbImage::from_fn(width, height, |x, y| if x < 16 && y < 16 { red } else { blue })
}

/// Saves the red-corner image; the format comes from the extension (png, webp, ...).
pub fn write_image(path: &Path, width: u32, height: u32) {
    DynamicImage::ImageRgb8(red_corner_image(width, height)).save(path).unwrap();
}

/// A JPEG of the red-corner image with an EXIF orientation tag (1..8).
pub fn write_jpeg_with_orientation(path: &Path, width: u32, height: u32, orientation: u8) {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)
        .encode_image(&red_corner_image(width, height))
        .unwrap();

    // Minimal EXIF block: big-endian TIFF header, IFD0 with the single entry Orientation (tag 0x0112, SHORT).
    let mut app1 = b"Exif\0\0MM\0\x2a\0\0\0\x08".to_vec();
    app1.extend_from_slice(&[0x00, 0x01]); // one entry
    app1.extend_from_slice(&[0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, orientation, 0x00, 0x00]);
    app1.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]); // no next IFD
    let segment_len = (app1.len() + 2) as u16; // the length field counts itself

    // The APP1 segment goes right after the SOI marker (FF D8).
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&segment_len.to_be_bytes());
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpeg[2..]);
    fs::write(path, out).unwrap();
}

/// An empty file (the content does not matter for the folder list).
pub fn touch(path: &Path) {
    fs::write(path, b"").unwrap();
}
