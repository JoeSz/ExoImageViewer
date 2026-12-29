// Test images, generated at test time into a temporary folder (no binary files in the repository).
// Every image has a red top-left corner, so a test can see where that corner ended up after a rotation.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use exif::experimental::Writer;
use exif::{Context, Field, In, Rational, Tag, Value};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use img_parts::ImageEXIF;

use crate::image_io::{embed_metadata, Metadata};

/// A small server that knows parts, or not.
pub fn serve(content: Vec<u8>, parts: bool) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/file", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let length = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
            let range = request.lines().find_map(|line| line.strip_prefix("range: bytes=")?.split_once('-'));
            let range = range.filter(|_| parts).map(|(from, to)| {
                // ("100-": from there to the end.)
                (
                    from.parse::<usize>().unwrap(),
                    to.trim().parse::<usize>().map_or(content.len(), |to| to + 1),
                )
            });
            let (status, bytes) = match range {
                Some((from, to)) => ("206 Partial Content", &content[from..to]),
                None => ("200 OK", &content[..]),
            };
            let length = bytes.len();
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(bytes));
        }
    });
    address
}

/// The beginning of the names of all directories of this run.
fn name_of_run() -> String {
    format!("exoimageviewer-test-{}-", std::process::id())
}

/// Takes them away when the tests are over: in some days they would be many gigabytes.
extern "C" fn remove_all() {
    let of_this_run = name_of_run();
    for entry in fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&of_this_run) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// A fresh, empty directory for one test. It is there until the program with the tests ends.
pub fn temp_dir(name: &str) -> PathBuf {
    extern "C" {
        fn atexit(what: extern "C" fn()) -> std::ffi::c_int;
    }
    static AT_THE_END: std::sync::Once = std::sync::Once::new();
    // SAFETY: a function of the C library; `remove_all` needs nothing that is gone by then.
    AT_THE_END.call_once(|| _ = unsafe { atexit(remove_all) });
    let dir = std::env::temp_dir().join(name_of_run() + name);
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

/// A camera's EXIF block: maker, model, date, orientation, position and a maker note.
pub fn camera_exif(orientation: u16, little_endian: bool) -> Vec<u8> {
    let text = |s: &str| Value::Ascii(vec![s.as_bytes().to_vec()]);
    let degrees = |d| Value::Rational([(d, 1), (29, 1), (5244, 100)].map(Rational::from).to_vec());
    let field = |tag, value| Field { tag, ifd_num: In::PRIMARY, value };
    let fields = [
        field(Tag::Make, text("ExoCam")),
        field(Tag::Model, text("Model Seven")),
        field(Tag::Orientation, Value::Short(vec![orientation])),
        field(Tag::DateTimeOriginal, text("2019:08:07 06:05:04")),
        field(Tag::MakerNote, Value::Undefined(b"maker note bytes".to_vec(), 0)),
        field(Tag::GPSLatitudeRef, text("N")),
        field(Tag::GPSLatitude, degrees(47)),
        field(Tag::GPSLongitudeRef, text("E")),
        field(Tag::GPSLongitude, degrees(19)),
        // Windows' author ("Old"), UTF-16
        field(Tag(Context::Tiff, 0x9C9D), Value::Byte(b"O\0l\0d\0\0\0".to_vec())),
    ];
    let mut writer = Writer::new();
    fields.iter().for_each(|f| writer.push_field(f));
    let mut out = std::io::Cursor::new(Vec::new());
    writer.write(&mut out, little_endian).unwrap();
    out.into_inner()
}

/// An image file with that EXIF block and a colour profile.
pub fn camera_file(format: ImageFormat, orientation: u16) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let img = DynamicImage::ImageRgb8(red_corner_image(64, 48));
    img.write_to(&mut out, format).unwrap();
    // embed_metadata would set the orientation to 1, so the EXIF block goes in directly.
    let icc = Metadata { icc: Some(b"a colour profile".to_vec()), ..Default::default() };
    let with_icc = embed_metadata(out.into_inner(), &icc);
    let mut image = img_parts::DynImage::from_bytes(with_icc.into()).unwrap().unwrap();
    image.set_exif(Some(camera_exif(orientation, orientation.is_multiple_of(2)).into()));
    image.encoder().bytes().to_vec()
}

/// Camera colours of the sample: XYZ to camera is the usual matrix XYZ to sRGB, so the camera sees sRGB.
const MATRIX: [[f32; 3]; 3] =
    [[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]];
/// The sample's sensor sees half of the red and two thirds of the blue.
const SEEN: [f64; 3] = [0.5, 1.0, 1.0 / 1.5];

/// A DNG file as a camera writes it: a sensor with red, green and blue pixels (RGGB, 16 bit); `scene` gives
/// linear light. `jpeg` is the picture made by the camera.
pub fn raw_sample(
    width: u32,
    height: u32,
    orientation: u16,
    jpeg: Option<&[u8]>,
    scene: impl Fn(u32, u32) -> [f64; 3],
) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let colour = (x % 2 + y % 2) as usize;
            let value = scene(x, y)[colour] * SEEN[colour] * 60000.0;
            pixels.extend((value.round() as u16).to_le_bytes());
        }
    }
    let text = |s: &str| [s.as_bytes(), &[0]].concat();
    let longs = |v: &[u32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let shorts = |v: &[u16]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let ratios = |v: &[f64]| {
        longs(&v.iter().flat_map(|v| [(v * 10000.0).round() as i32 as u32, 10000]).collect::<Vec<_>>())
    };
    let flat: Vec<f64> = MATRIX.iter().flatten().map(|v| f64::from(*v)).collect();
    let count = pixels.len() as u32;
    // (tag, type, how many, data); types: 1 byte, 2 text, 3 short, 4 long, 5 ratio, 10 ratio with a sign
    let mut tags: Vec<(u16, u16, u32, Vec<u8>)> = vec![
        (254, 4, 1, longs(&[0])),
        (256, 4, 1, longs(&[width])),
        (257, 4, 1, longs(&[height])),
        (258, 3, 1, shorts(&[16])),
        (259, 3, 1, shorts(&[1])),
        (262, 3, 1, shorts(&[32803])),
        (271, 2, 4, text("Exo")),
        (272, 2, 7, text("Sample")),
        (273, 4, 1, longs(&[u32::MAX])),
        (274, 3, 1, shorts(&[orientation])),
        (277, 3, 1, shorts(&[1])),
        (278, 4, 1, longs(&[height])),
        (279, 4, 1, longs(&[count])),
        (284, 3, 1, shorts(&[1])),
        (33421, 3, 2, shorts(&[2, 2])),
        (33422, 1, 4, vec![0, 1, 1, 2]),
        (50706, 1, 4, vec![1, 4, 0, 0]),
        (50708, 2, 11, text("Exo Sample")),
        (50714, 3, 1, shorts(&[0])),
        (50717, 4, 1, longs(&[60000])),
        (50721, 10, 9, ratios(&flat)),
        (50728, 5, 3, ratios(&SEEN)),
        (50778, 3, 1, shorts(&[21])),
    ];
    tags.sort_by_key(|tag| tag.0);
    let mut behind = 8 + 2 + tags.len() as u32 * 12 + 4;
    let (mut table, mut data) = (Vec::new(), Vec::new());
    let long: u32 = tags.iter().map(|t| if t.3.len() > 4 { t.3.len() as u32 } else { 0 }).sum();
    for (tag, kind, number, mut value) in tags {
        if tag == 273 {
            value = longs(&[behind + long - data.len() as u32]);
        }
        table.extend(shorts(&[tag, kind]));
        table.extend(longs(&[number]));
        if value.len() > 4 {
            table.extend(longs(&[behind]));
            behind += value.len() as u32;
            data.extend(value);
        } else {
            value.resize(4, 0);
            table.extend(value);
        }
    }
    let entries = (table.len() / 12) as u16;
    let mut out = b"II*\0\x08\0\0\0".to_vec();
    out.extend(entries.to_le_bytes());
    out.extend(table);
    out.extend([0; 4]);
    out.extend(data);
    out.extend(pixels);
    out.extend(jpeg.unwrap_or_default());
    out
}
