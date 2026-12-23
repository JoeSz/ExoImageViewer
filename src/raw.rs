// Camera RAW files (round 3, task 36). Shown at once is the JPEG the camera put into the file; on request the raw
// data are developed (library: rawler). They are kept as linear 16-bit camera colours, so white balance, exposure and
// shadows are set before anything is cut down to 8 bits. The RAW file itself is never written.

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use image::{DynamicImage, ImageBuffer, ImageFormat, Rgb, RgbImage};
use rawler::decoders::{RawDecodeParams, RawMetadata};
use rawler::formats::tiff::writer::{DirectoryWriter, TiffWriter};
use rawler::imgop::chromatic_adaption::adapt_bradford;
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use rawler::imgop::xyz::Illuminant;
use rawler::rawsource::RawSource;
use rawler::tags::ExifTag;
use rawler::RawImage;

use crate::image_io::{LoadError, MAX_PIXELS};

pub const RAW_EXTENSIONS: &[&str] = &["cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "dng"];

/// An embedded picture smaller than this (longer side) is only a thumbnail: the file is developed at once.
const THUMBNAIL: u32 = 800;

type Matrix = [[f32; 3]; 3];
type Pixels = ImageBuffer<Rgb<u16>, Vec<u16>>;

/// By the name, as most of these files look like a TIFF file inside; `head` is the start of the file.
pub fn is_raw(head: &[u8], path: &Path) -> bool {
    let other = head.starts_with(&[0xff, 0xd8, 0xff]) || head.starts_with(b"\x89PNG");
    let named = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| RAW_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()));
    named && !other && !head.is_empty()
}

/// What the camera made of the photo, or the developed raw data where that is missing; and the EXIF orientation.
pub fn load(path: &Path) -> Result<(DynamicImage, u8), LoadError> {
    let source = RawSource::new(path)?;
    let orientation = orientation(&source);
    let mut picture = match embedded(source.buf()) {
        Some(picture) if picture.width().max(picture.height()) >= THUMBNAIL => picture,
        small => match Negative::from_source(&source) {
            Ok(negative) => return Ok((negative.develop(&Settings::default()).into(), orientation)),
            // A thumbnail is better than nothing.
            Err(err) => small.ok_or(err)?,
        },
    };
    picture.apply_orientation(turn(orientation));
    Ok((picture, orientation))
}

/// The size of what `load` gives, upright, and the EXIF orientation.
pub fn head(path: &Path) -> Result<(u32, u32, u8), LoadError> {
    let source = RawSource::new(path)?;
    let largest =
        jpegs(source.buf()).into_iter().next().filter(|jpeg| jpeg.width.max(jpeg.height) >= THUMBNAIL);
    let Some(Jpeg { width, height, .. }) = largest else {
        let (image, orientation) = load(path)?;
        return Ok((image.width(), image.height(), orientation));
    };
    let orientation = orientation(&source);
    Ok(if orientation >= 5 { (height, width, orientation) } else { (width, height, orientation) })
}

/// The camera's data as an EXIF block (TIFF structure).
pub fn exif(path: &Path) -> Option<Vec<u8>> {
    let source = RawSource::new(path).ok()?;
    let data = metadata(&source)?;
    let write = || {
        let mut out = Cursor::new(Vec::new());
        let mut tiff = TiffWriter::new(&mut out).ok()?;
        let (mut root, mut inner) = (DirectoryWriter::new(), DirectoryWriter::new());
        data.write_exif_tags(&mut tiff, &mut root, &mut inner).ok()?;
        root.add_tag(ExifTag::Make, data.make.as_str());
        root.add_tag(ExifTag::Model, data.model.as_str());
        if !inner.is_empty() {
            let place = inner.build(&mut tiff).ok()?;
            root.add_tag(ExifTag::ExifOffset, place);
        }
        tiff.build(root).ok()?;
        Some(out.into_inner())
    };
    catch_unwind(AssertUnwindSafe(write)).ok().flatten()
}

fn metadata(source: &RawSource) -> Option<RawMetadata> {
    guarded(|| rawler::get_decoder(source)?.raw_metadata(source, &RawDecodeParams::default())).ok()
}

fn orientation(source: &RawSource) -> u8 {
    let value = metadata(source).and_then(|data| data.exif.orientation).unwrap_or(1);
    u8::try_from(value).ok().filter(|value| (1..=8).contains(value)).unwrap_or(1)
}

fn turn(orientation: u8) -> image::metadata::Orientation {
    image::metadata::Orientation::from_exif(orientation).unwrap_or(image::metadata::Orientation::NoTransforms)
}

/// The library gives up on some files with a panic; that must only end the reading of this file.
fn guarded<T>(work: impl FnOnce() -> rawler::Result<T>) -> Result<T, LoadError> {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(result) => result.map_err(|err| LoadError::Decode(err.to_string())),
        Err(_) => Err(LoadError::Decode("RAW".into())),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The JPEG pictures inside

struct Jpeg {
    start: usize,
    width: u32,
    height: u32,
}

/// All JPEG pictures in the file, the largest first. (Looking for them works for every maker; the library does not
/// know them in all formats, and sometimes only a small one.)
fn jpegs(data: &[u8]) -> Vec<Jpeg> {
    let mut found: Vec<Jpeg> = data
        .windows(3)
        .enumerate()
        .filter(|(_, bytes)| *bytes == [0xff, 0xd8, 0xff])
        .filter_map(|(start, _)| {
            let (width, height) = jpeg_size(&data[start..])?;
            Some(Jpeg { start, width, height })
        })
        .collect();
    found.sort_by_key(|jpeg| std::cmp::Reverse(u64::from(jpeg.width) * u64::from(jpeg.height)));
    found
}

fn embedded(data: &[u8]) -> Option<DynamicImage> {
    let decode =
        |jpeg: &Jpeg| image::load_from_memory_with_format(&data[jpeg.start..], ImageFormat::Jpeg).ok();
    jpegs(data).iter().take(4).find_map(decode)
}

/// Size of a usual JPEG picture that begins here. (Raw data themselves are often a lossless JPEG, that is none.)
fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        let head = data.get(at..at + 4)?;
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        if head[0] != 0xff || length < 2 {
            return None;
        }
        match head[1] {
            0xc0..=0xc2 => {
                let frame = data.get(at + 4..at + 10)?;
                let side = |i: usize| u32::from(u16::from_be_bytes([frame[i], frame[i + 1]]));
                let (height, width) = (side(1), side(3));
                let usual = frame[0] == 8 && matches!(frame[5], 1 | 3) && width > 0 && height > 0;
                return usual.then_some((width, height));
            }
            // Tables, application data, comments.
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => at += 2 + length,
            _ => return None,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Developing

/// What the user sets; all zero: as the camera meant it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Settings {
    /// Stops, -3 to 3.
    pub exposure: f32,
    /// -1 (cold, blue) to 1 (warm, yellow).
    pub warmth: f32,
    /// -1 (green) to 1 (magenta).
    pub tint: f32,
    /// 0 to 1: how much the dark parts are brightened.
    pub shadows: f32,
}

/// The raw data after the colours of the sensor were filled in: linear, in the colours of the camera, upright.
#[derive(Clone)]
pub struct Negative {
    pixels: Pixels,
    /// White balance of the camera (green = 1).
    white: [f32; 3],
    /// Camera colours to sRGB (both linear).
    colours: Matrix,
    /// Brightens the photo to what the camera's own picture has.
    base: f32,
}

impl Negative {
    pub fn open(path: &Path) -> Result<Negative, LoadError> {
        Negative::from_source(&RawSource::new(path)?)
    }

    fn from_source(source: &RawSource) -> Result<Negative, LoadError> {
        let raw =
            guarded(|| rawler::get_decoder(source)?.raw_image(source, &RawDecodeParams::default(), false))?;
        let (width, height) = (raw.width as u32, raw.height as u32);
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Err(LoadError::TooLarge { width, height });
        }
        let (pixels, white, colours) = guarded(|| filled_in(raw))?;
        let mut pixels = DynamicImage::ImageRgb16(pixels);
        pixels.apply_orientation(turn(orientation(source)));
        let mut negative = Negative { pixels: pixels.into_rgb16(), white, colours, base: 1.0 };
        negative.base = negative.brightness_like(embedded(source.buf()).as_ref());
        Ok(negative)
    }

    pub fn size(&self) -> (u32, u32) {
        self.pixels.dimensions()
    }

    /// A small copy for trying out the settings.
    pub fn small(&self, longest: u32) -> Negative {
        let (width, height) = self.size();
        let scale = (f64::from(longest) / f64::from(width.max(height))).min(1.0);
        let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
        let pixels = image::imageops::thumbnail(&self.pixels, side(width), side(height));
        Negative { pixels, ..*self }
    }

    /// The factor that gives the photo the same middle brightness as the camera's picture.
    fn brightness_like(&self, camera: Option<&DynamicImage>) -> f32 {
        let middle = |picture: &RgbImage| {
            let mut values: Vec<f32> = picture.pixels().map(|p| luminance(p.0.map(to_linear))).collect();
            let middle = values.len() / 2;
            *values.select_nth_unstable_by(middle, f32::total_cmp).1
        };
        let Some(camera) = camera else { return 1.0 };
        let wanted = middle(&camera.thumbnail(400, 400).to_rgb8());
        let small = self.small(400);
        // The curve is not a straight line, so in a few steps.
        let mut base = 1.0f32;
        for _ in 0..4 {
            let is = middle(&Negative { base, ..small.clone() }.develop(&Settings::default()));
            base = (base * (wanted + 0.002) / (is + 0.002)).clamp(0.5, 6.0);
        }
        base
    }

    pub fn develop(&self, settings: &Settings) -> RgbImage {
        let user = [
            2f32.powf(settings.warmth * 0.7 + settings.tint * 0.25),
            2f32.powf(-settings.tint * 0.25),
            2f32.powf(-settings.warmth * 0.7 + settings.tint * 0.25),
        ];
        let white: [f32; 3] = std::array::from_fn(|i| self.white[i] * user[i]);
        // Where the sensor was full in one colour, the others are cut at the same height: white stays white.
        let full = white.iter().copied().fold(f32::INFINITY, f32::min);
        let gain = self.base * 2f32.powf(settings.exposure);
        let brightest = full * gain;
        let curve = curve();
        let (width, height) = self.size();
        let mut out = RgbImage::new(width, height);
        let row = width as usize * 3;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
        let part = (height as usize).div_ceil(threads).max(1) * row;
        std::thread::scope(|scope| {
            for (from, to) in self.pixels.as_raw().chunks(part).zip(out.as_mut().chunks_mut(part)) {
                let (white, curve) = (&white, &curve);
                scope.spawn(move || {
                    for (from, to) in from.as_chunks::<3>().0.iter().zip(to.as_chunks_mut::<3>().0) {
                        let camera: [f32; 3] =
                            std::array::from_fn(|i| (f32::from(from[i]) / 65535.0 * white[i]).min(full));
                        let mut light: [f32; 3] = std::array::from_fn(|i| {
                            let row = &self.colours[i];
                            (row[0] * camera[0] + row[1] * camera[1] + row[2] * camera[2]).max(0.0) * gain
                        });
                        if settings.shadows > 0.0 {
                            let lift = lifted(luminance(light), settings.shadows);
                            light = light.map(|v| v * lift);
                        }
                        *to = light.map(|v| curve[(shoulder(v, brightest) * CURVE as f32) as usize]);
                    }
                });
            }
        });
        out
    }
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn to_linear(value: u8) -> f32 {
    let v = f32::from(value) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// How much brighter a dark place becomes: most in the deep shadows (two stops), nothing in the light.
fn lifted(light: f32, shadows: f32) -> f32 {
    let seen = light.clamp(0.0, 1.0).powf(1.0 / 2.2);
    1.0 + 3.0 * shadows * (1.0 - seen).powi(3)
}

/// Everything up to `brightest` finds a place below 1: the light parts are pressed together softly instead of cut.
fn shoulder(value: f32, brightest: f32) -> f32 {
    const FROM: f32 = 0.7;
    if brightest <= 1.0 || value <= FROM {
        return value.min(1.0);
    }
    let part = (value.min(brightest) - FROM) / (1.0 - FROM);
    let most = (brightest - FROM) / (1.0 - FROM);
    // Begins as steep as the straight line and reaches 1 exactly at `brightest`.
    FROM + (1.0 - FROM) * part * (1.0 + part / (most * most)) / (1.0 + part)
}

const CURVE: usize = 65535;

/// Linear light to the values of the picture: sRGB with a little more contrast, as cameras do it.
fn curve() -> Vec<u8> {
    (0..=CURVE)
        .map(|i| {
            let v = i as f32 / CURVE as f32;
            let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            let bent = v * v * (3.0 - 2.0 * v);
            ((v + (bent - v) * 0.35) * 255.0).round() as u8
        })
        .collect()
}

/// Fills in the missing colours of every pixel; gives the white balance and the matrix to sRGB with them.
fn filled_in(raw: RawImage) -> rawler::Result<(Pixels, [f32; 3], Matrix)> {
    use ProcessingStep::{
        Calibrate, CropActiveArea, CropDefault, Demosaic, FujiRotate, Rescale, WhiteBalance,
    };
    const PLAIN: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let steps = [Rescale, Demosaic, FujiRotate, CropActiveArea, CropDefault];
    let mut white = white_balance(&raw);
    let mut colours = to_srgb(&raw).unwrap_or(PLAIN);
    let mut result = RawDevelop::new_with(&steps).develop_intermediate(&raw)?;
    if matches!(result, Intermediate::FourColor(_)) {
        // Rare sensors with a fourth colour: the library does the whole way to sRGB.
        let steps = [Rescale, Demosaic, FujiRotate, CropActiveArea, WhiteBalance, Calibrate, CropDefault];
        result = RawDevelop::new_with(&steps).develop_intermediate(&raw)?;
        (white, colours) = ([1.0; 3], PLAIN);
    }
    drop(raw);
    let value = |v: f32| (v.clamp(0.0, 1.0) * 65535.0) as u16;
    let (size, data): (_, Vec<u16>) = match result {
        Intermediate::Monochrome(grey) => {
            (white, colours) = ([1.0; 3], PLAIN);
            (grey.dim(), grey.data.iter().flat_map(|v| [value(*v); 3]).collect())
        }
        Intermediate::ThreeColor(rgb) => (rgb.dim(), rgb.data.iter().flatten().map(|v| value(*v)).collect()),
        Intermediate::FourColor(_) => return Err("colours".into()),
    };
    let pixels = Pixels::from_raw(size.w as u32, size.h as u32, data).ok_or("size")?;
    Ok((pixels, white, colours))
}

fn white_balance(raw: &RawImage) -> [f32; 3] {
    let usable = |w: &[f32; 4]| w[..3].iter().all(|v| v.is_finite() && *v > 0.0);
    let found = [raw.wb_coeffs, raw.neutralwb()].into_iter().find(usable).unwrap_or([1.0; 4]);
    std::array::from_fn(|i| found[i] / found[1])
}

/// From the matrix of the camera (XYZ to its colours), so that white stays white.
fn to_srgb(raw: &RawImage) -> Option<Matrix> {
    use Illuminant::{A, B, C, D50, D55, D65, D75};
    const SRGB_TO_XYZ: Matrix = [
        [0.412_453, 0.357_580, 0.180_423],
        [0.212_671, 0.715_160, 0.072_169],
        [0.019_334, 0.119_193, 0.950_227],
    ];
    let known = raw.color_matrix_find_first([D65, D55, D75, D50, C, B, A]);
    let (light, flat) = match known {
        Some(found) => found,
        None => raw.color_matrix.iter().next().map(|(light, flat)| (*light, flat.clone()))?,
    };
    if flat.len() != 9 {
        return None;
    }
    let mut camera: Matrix = std::array::from_fn(|i| std::array::from_fn(|j| flat[i * 3 + j]));
    if matches!(light, D55 | D75 | D50 | C | B | A) {
        camera = adapt_bradford(&light, &D65, &camera);
    }
    let mut from_srgb: Matrix = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| camera[i][k] * SRGB_TO_XYZ[k][j]).sum())
    });
    for row in &mut from_srgb {
        let sum: f32 = row.iter().sum();
        if sum.abs() < 1e-6 {
            return None;
        }
        row.iter_mut().for_each(|v| *v /= sum);
    }
    inverse(&from_srgb)
}

fn inverse(m: &Matrix) -> Option<Matrix> {
    let minor = |r: usize, c: usize| {
        let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let whole: f32 = (0..3).map(|c| m[0][c] * minor(0, c)).sum();
    (whole.abs() > 1e-6).then(|| std::array::from_fn(|r| std::array::from_fn(|c| minor(c, r) / whole)))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Camera colours of the sample: XYZ to camera is the usual matrix XYZ to sRGB, so the camera sees sRGB.
    const MATRIX: Matrix = [[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]];
    /// The sample's sensor sees half of the red and two thirds of the blue.
    const SEEN: [f64; 3] = [0.5, 1.0, 1.0 / 1.5];

    /// A DNG file as a camera writes it: a sensor with red, green and blue pixels (RGGB, 16 bit); `scene` gives
    /// linear light. `jpeg` is the picture made by the camera.
    pub fn sample(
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

    fn grey_and_red(x: u32, _: u32) -> [f64; 3] {
        if x < 60 {
            [0.2; 3]
        } else {
            [0.4, 0.05, 0.05]
        }
    }

    fn near(a: [u8; 3], b: [u8; 3], distance: u8) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= distance)
    }

    #[test]
    fn colours_come_out_right() {
        let dir = crate::test_fixtures::temp_dir("raw-colours");
        let path = dir.join("a.dng");
        std::fs::write(&path, sample(120, 80, 1, None, grey_and_red)).unwrap();
        let negative = Negative::open(&path).unwrap();
        assert_eq!(negative.size(), (120, 80));
        let plain = negative.develop(&Settings::default());
        let expected = |light: f64| curve()[(light * CURVE as f64) as usize];
        let (grey, red) = (plain.get_pixel(20, 40).0, plain.get_pixel(100, 40).0);
        assert!(near(grey, [expected(0.2); 3], 2), "{grey:?}");
        assert!(near(red, [expected(0.4), expected(0.05), expected(0.05)], 3), "{red:?}");

        let set = |change: fn(&mut Settings)| {
            let mut settings = Settings::default();
            change(&mut settings);
            negative.develop(&settings).get_pixel(20, 40).0
        };
        assert!(near(set(|s| s.exposure = 1.0), [expected(0.4); 3], 3));
        assert!(near(set(|s| s.exposure = -1.0), [expected(0.1); 3], 3));
        let warm = set(|s| s.warmth = 0.5);
        assert!(warm[0] > grey[0] + 8 && warm[2] + 8 < grey[2], "{warm:?}");
        let magenta = set(|s| s.tint = 1.0);
        assert!(magenta[1] + 8 < grey[1] && magenta[0] > grey[0], "{magenta:?}");
        assert!(set(|s| s.shadows = 1.0)[0] > grey[0] + 10);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn light_parts_stay_white_and_in_order() {
        let dir = crate::test_fixtures::temp_dir("raw-light");
        let path = dir.join("a.dng");
        let ramp = |x: u32, _: u32| [f64::from(x) / 120.0 * 1.09; 3];
        std::fs::write(&path, sample(120, 40, 1, None, ramp)).unwrap();
        let negative = Negative::open(&path).unwrap();
        let picture = negative.develop(&Settings { exposure: 2.0, warmth: 0.0, ..Settings::default() });
        let row: Vec<[u8; 3]> = (4..116).map(|x| picture.get_pixel(x, 20).0).collect();
        assert!(row.iter().all(|p| near(*p, [p[1]; 3], 3)), "no colour in it: {row:?}");
        assert!(row.windows(2).all(|p| p[1][1].saturating_add(2) >= p[0][1]), "{row:?}");
        assert!(row[60][1] < 255 && row[111][1] >= 253, "{row:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_picture_of_the_camera_is_shown() {
        let dir = crate::test_fixtures::temp_dir("raw-camera");
        // Blue and bright, so that it is not mixed up with the raw data; and a thumbnail before it.
        let jpeg = |w: u32, h: u32, colour: [u8; 3]| {
            let mut out = Cursor::new(Vec::new());
            RgbImage::from_pixel(w, h, Rgb(colour)).write_to(&mut out, ImageFormat::Jpeg).unwrap();
            out.into_inner()
        };
        let both = [jpeg(160, 100, [0, 255, 0]), jpeg(900, 600, [60, 60, 220])].concat();
        let path = dir.join("a.DNG");
        std::fs::write(&path, sample(120, 80, 6, Some(&both), |_, _| [0.05; 3])).unwrap();
        let loaded = crate::image_io::load_image(&path).unwrap();
        assert_eq!((loaded.image.width(), loaded.image.height(), loaded.orientation), (600, 900, 6));
        assert!(near(loaded.image.to_rgb8().get_pixel(300, 300).0, [60, 60, 220], 6));
        let head = crate::image_io::read_head(&path).unwrap();
        assert_eq!((head.width, head.height, head.orientation), (600, 900, 6));
        // Developed: upright too, and as bright as the picture of the camera.
        let negative = Negative::open(&path).unwrap();
        assert_eq!(negative.size(), (80, 120));
        assert!(negative.base > 1.2, "{}", negative.base);
        assert_eq!(negative.small(60).size(), (40, 60));

        // Without a useful picture inside, the file is developed.
        std::fs::write(&path, sample(120, 80, 8, Some(&jpeg(160, 100, [0, 255, 0])), grey_and_red)).unwrap();
        let loaded = crate::image_io::load_image(&path).unwrap();
        assert_eq!((loaded.image.width(), loaded.image.height()), (80, 120));
        let exif = crate::image_io::read_exif(&path).unwrap();
        let model = exif.get_field(exif::Tag::Model, exif::In::PRIMARY).unwrap();
        assert!(model.display_value().to_string().contains("Sample"));

        // Not a RAW file at all: an error, no crash.
        std::fs::write(&path, b"II*\0 nothing of use").unwrap();
        assert!(crate::image_io::load_image(&path).is_err());
        assert!(Negative::open(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn raw_data_are_no_picture() {
        // Lossless JPEG (as raw data are packed): not taken for the camera's picture.
        let lossless = [0xff, 0xd8, 0xff, 0xc3, 0, 17, 14, 0x10, 0, 0x10, 0, 2, 0, 0, 0, 0];
        assert_eq!(jpeg_size(&lossless), None);
        assert!(is_raw(b"II*\0", Path::new("a.CR2")) && !is_raw(b"II*\0", Path::new("a.tif")));
        assert!(!is_raw(&[0xff, 0xd8, 0xff], Path::new("a.nef")));
    }

    /// `PHOTO=a.jpg DNG=a.dng cargo test -- --ignored raw_file_from_a_photo`: a RAW file to try the program with. The
    /// "camera" made its picture a little darker and in black and white, so that it is seen which one is shown.
    #[test]
    #[ignore]
    fn raw_file_from_a_photo() {
        let photo = image::open(std::env::var("PHOTO").expect("PHOTO=a.jpg")).unwrap();
        let photo = photo.thumbnail(3000, 3000).to_rgb8();
        let (w, h) = (photo.width() & !1, photo.height() & !1);
        let mut jpeg = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(photo.clone())
            .grayscale()
            .to_rgb8()
            .write_to(&mut jpeg, ImageFormat::Jpeg)
            .unwrap();
        let light = |v: u8| (f64::from(v) / 255.0).powf(2.2) * 0.8;
        let data = sample(w, h, 1, Some(&jpeg.into_inner()), |x, y| photo.get_pixel(x, y).0.map(light));
        std::fs::write(std::env::var("DNG").expect("DNG=a.dng"), data).unwrap();
    }

    /// `RAW=/folder cargo test -- --ignored --nocapture raw_files_of_a_folder`: how the own files are read.
    #[test]
    #[ignore]
    fn raw_files_of_a_folder() {
        let folder = std::env::var("RAW").expect("RAW=/folder");
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if !is_raw(b"?", &path) {
                continue;
            }
            let start = std::time::Instant::now();
            let shown = load(&path).map(|(image, turned)| (image.width(), image.height(), turned));
            let first = start.elapsed();
            let developed = Negative::open(&path).map(|n| (n.size(), n.base, n.white));
            println!(
                "{}: {shown:?} {first:.0?}; {developed:?} {:.0?}",
                path.display(),
                start.elapsed() - first
            );
        }
    }
}
