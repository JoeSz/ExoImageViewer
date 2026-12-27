//! Pictures without loss as carriers: the colours of all pixels that can be seen. They are written as PNG or as WebP without
//! loss, with what the file said about the picture (EXIF, colour profile, texts).

use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;

use flate2::write::ZlibEncoder;
use flate2::{Compression, Crc};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader};

use crate::formats::Format;
use crate::slots::{Chance, Values};

/// So much memory a picture may need.
const MOST_BYTES: u64 = 4 << 30;

pub struct Pixels {
    data: Vec<u8>,
    size: (u32, u32),
    /// 1 to 4 bytes per pixel; with 2 and 4 the last one is how opaque it is.
    channels: usize,
    /// The pixels that are not completely transparent, if some are.
    seen: Option<Vec<u32>>,
    about: About,
}

/// What else is in the file.
#[derive(Default)]
struct About {
    exif: Option<Vec<u8>>,
    profile: Option<Vec<u8>>,
    xmp: Option<Vec<u8>>,
    /// Chunks of a PNG file, as they are.
    chunks: Vec<u8>,
}

fn decoder(path: &Path, format: Format) -> Result<impl ImageDecoder, String> {
    let kind = match format {
        Format::Png => ImageFormat::Png,
        Format::Jpeg => ImageFormat::Jpeg,
        Format::Bmp => ImageFormat::Bmp,
        Format::Tiff => ImageFormat::Tiff,
        Format::Gif => ImageFormat::Gif,
        _ => ImageFormat::WebP,
    };
    let file = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let mut reader = ImageReader::with_format(file, kind);
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(MOST_BYTES);
    reader.limits(limits);
    reader.into_decoder().map_err(|e| e.to_string())
}

/// So many values the file has as a carrier; 0: it is none (damaged, moves).
pub fn count(path: &Path, format: Format) -> u64 {
    let Ok(decoder) = decoder(path, format) else { return 0 };
    if moves(path, format) {
        return 0;
    }
    if decoder.color_type().has_alpha() {
        drop(decoder);
        return Pixels::read(path, format).map_or(0, |pixels| pixels.count());
    }
    let (width, height) = decoder.dimensions();
    let channels = if decoder.color_type().has_color() || format == Format::WebpLossless { 3 } else { 1 };
    u64::from(width) * u64::from(height) * channels
}

/// More than one picture: they would be lost.
fn moves(path: &Path, format: Format) -> bool {
    let data = |most: u64| {
        let mut data = Vec::new();
        let read = File::open(path)
            .and_then(|file| std::io::Read::read_to_end(&mut std::io::Read::take(file, most), &mut data));
        read.map(|_| data).unwrap_or_default()
    };
    match format {
        Format::Png => chunks_of_png(&data(1 << 24)).any(|(name, _)| name == b"acTL"),
        Format::Gif => {
            use image::AnimationDecoder;
            let Ok(file) = File::open(path) else { return true };
            image::codecs::gif::GifDecoder::new(BufReader::new(file))
                .map_or(true, |gif| gif.into_frames().take(2).filter(Result::is_ok).count() > 1)
        }
        Format::Tiff => more_pages(&data(u64::MAX)).unwrap_or(true),
        _ => false,
    }
}

/// A TIFF file with a second page.
fn more_pages(data: &[u8]) -> Option<bool> {
    let little = data.starts_with(b"II");
    let number = |at: usize, bytes: usize| -> Option<usize> {
        let bytes = data.get(at..at.checked_add(bytes)?)?;
        let add = |sum: usize, byte: &u8| sum << 8 | usize::from(*byte);
        Some(if little { bytes.iter().rev().fold(0, add) } else { bytes.iter().fold(0, add) })
    };
    let first = number(4, 4)?;
    let fields = number(first, 2)?;
    Some(number(first + 2 + fields * 12, 4)? != 0)
}

impl Pixels {
    pub fn read(path: &Path, format: Format) -> Result<Pixels, String> {
        if moves(path, format) {
            return Err("animated".into());
        }
        let mut decoder = decoder(path, format)?;
        let mut about = About {
            exif: decoder.exif_metadata().ok().flatten(),
            profile: decoder.icc_profile().ok().flatten(),
            xmp: decoder.xmp_metadata().ok().flatten(),
            chunks: Vec::new(),
        };
        let picture = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
        if format == Format::Png {
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            let keep: [&[u8; 4]; 11] = [
                b"iCCP", b"sRGB", b"gAMA", b"cHRM", b"cICP", b"pHYs", b"eXIf", b"tEXt", b"zTXt", b"iTXt",
                b"tIME",
            ];
            for (name, whole) in chunks_of_png(&data).filter(|(name, _)| keep.contains(name)) {
                // (A profile for grey does not fit to a picture that has become colour, and the other way round.)
                if name != b"iCCP"
                    || matches!(picture, DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_))
                {
                    about.chunks.extend_from_slice(whole);
                }
            }
        }
        let size = (picture.width(), picture.height());
        let colour =
            picture.color().has_color() || matches!(format, Format::WebpLossless | Format::WebpLossy);
        let (data, channels) = match (colour, picture.color().has_alpha()) {
            (true, true) => (picture.into_rgba8().into_raw(), 4),
            (true, false) => (picture.into_rgb8().into_raw(), 3),
            (false, true) => (picture.into_luma_alpha8().into_raw(), 2),
            (false, false) => (picture.into_luma8().into_raw(), 1),
        };
        let mut seen = None;
        if channels % 2 == 0 && data.chunks_exact(channels).any(|pixel| pixel[channels - 1] == 0) {
            let opaque =
                data.chunks_exact(channels).enumerate().filter(|(_, pixel)| pixel[channels - 1] != 0);
            seen = Some(opaque.map(|(at, _)| at as u32).collect());
        }
        Ok(Pixels { data, size, channels, seen, about })
    }

    /// Width and height, and one colour after the other, each in rows.
    pub fn colours(&self) -> ((usize, usize), Vec<u8>) {
        let colours = if self.channels > 2 { 3 } else { 1 };
        let one = |colour: usize| self.data.iter().skip(colour).step_by(self.channels).copied();
        ((self.size.0 as usize, self.size.1 as usize), (0..colours).flat_map(one).collect())
    }

    fn at(&self, index: u64) -> usize {
        let colours = if self.channels > 2 { 3 } else { 1 };
        let (pixel, colour) = ((index / colours) as usize, (index % colours) as usize);
        let pixel = self.seen.as_ref().map_or(pixel, |seen| seen[pixel] as usize);
        pixel * self.channels + colour
    }

    pub fn written(&self, format: Format) -> Result<Vec<u8>, String> {
        if format == Format::Png {
            self.png()
        } else {
            self.webp()
        }
    }

    fn png(&self) -> Result<Vec<u8>, String> {
        let mut file = Vec::new();
        let colour = match self.channels {
            1 => ExtendedColorType::L8,
            2 => ExtendedColorType::La8,
            3 => ExtendedColorType::Rgb8,
            _ => ExtendedColorType::Rgba8,
        };
        PngEncoder::new_with_quality(&mut file, CompressionType::Default, FilterType::Adaptive)
            .write_image(&self.data, self.size.0, self.size.1, colour)
            .map_err(|e| e.to_string())?;
        let mut chunks = self.about.chunks.clone();
        if chunks.is_empty() {
            if let (Some(profile), true) = (&self.about.profile, self.channels > 2) {
                let mut zip = ZlibEncoder::new(b"ICC profile\0\0".to_vec(), Compression::default());
                let body = zip.write_all(profile).and_then(|()| zip.finish()).map_err(|e| e.to_string())?;
                chunks.extend(chunk(b"iCCP", &body));
            }
            if let Some(exif) = &self.about.exif {
                chunks.extend(chunk(b"eXIf", exif));
            }
        }
        // Behind the first chunk (the size of the picture).
        file.splice(33..33, chunks);
        Ok(file)
    }

    fn webp(&self) -> Result<Vec<u8>, String> {
        let (width, height) = self.size;
        let encoder = match self.channels {
            4 => webp::Encoder::from_rgba(&self.data, width, height),
            _ => webp::Encoder::from_rgb(&self.data, width, height),
        };
        let mut config = webp::WebPConfig::new().map_err(|()| "WebP".to_string())?;
        (config.lossless, config.exact, config.quality, config.method) = (1, 1, 100.0, 4);
        let file = encoder.encode_advanced(&config).map_err(|e| format!("WebP: {e:?}"))?.to_vec();
        let About { exif, profile, xmp, .. } = &self.about;
        if exif.is_none() && profile.is_none() && xmp.is_none() {
            return Ok(file);
        }
        // What the file said goes around the picture.
        let part = |name: &[u8; 4], body: &[u8]| {
            let mut part = [&name[..], &(body.len() as u32).to_le_bytes(), body].concat();
            part.resize(part.len().next_multiple_of(2), 0);
            part
        };
        let flags = u8::from(profile.is_some()) << 5
            | u8::from(self.channels == 4) << 4
            | u8::from(exif.is_some()) << 3
            | u8::from(xmp.is_some()) << 2;
        let mut head = vec![flags, 0, 0, 0];
        head.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
        head.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
        let mut parts = b"WEBP".to_vec();
        parts.extend(part(b"VP8X", &head));
        if let Some(profile) = profile {
            parts.extend(part(b"ICCP", profile));
        }
        let picture = file.windows(4).position(|name| name == b"VP8L").ok_or("WebP")?;
        parts.extend_from_slice(&file[picture..]);
        for (name, body) in [(b"EXIF", exif), (b"XMP ", xmp)] {
            if let Some(body) = body {
                parts.extend(part(name, body));
            }
        }
        Ok(part(b"RIFF", &parts))
    }
}

impl Values for Pixels {
    fn count(&self) -> u64 {
        let pixels = self.seen.as_ref().map_or(self.data.len() / self.channels, Vec::len);
        pixels as u64 * if self.channels > 2 { 3 } else { 1 }
    }

    fn most_planes(&self) -> u8 {
        4
    }

    fn low_bits(&self, index: u64) -> u8 {
        self.data[self.at(index)]
    }

    fn set_low_bits(&mut self, index: u64, planes: u8, bits: u8, chance: &mut Chance) {
        let at = self.at(index);
        let value = i16::from(self.data[at]);
        let step = 1i16 << planes;
        let near = value & !(step - 1) | i16::from(bits);
        let mut best = near;
        for other in [near - step, near + step] {
            let (new, old) = ((other - value).abs(), (best - value).abs());
            if (0..256).contains(&other) && (new < old || new == old && chance.yes()) {
                best = other;
            }
        }
        self.data[at] = best as u8;
    }
}

fn chunk(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut sum = Crc::new();
    sum.update(name);
    sum.update(body);
    [&(body.len() as u32).to_be_bytes()[..], name, body, &sum.sum().to_be_bytes()].concat()
}

/// Name and the whole of every chunk.
pub fn chunks_of_png(data: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    let mut rest = data.get(8..).unwrap_or_default();
    std::iter::from_fn(move || {
        let length = u32::from_be_bytes(*rest.first_chunk::<4>()?) as usize;
        let name = rest.get(4..8)?.first_chunk::<4>()?;
        let whole = rest.get(..length.checked_add(12)?)?;
        rest = &rest[whole.len()..];
        Some((name, whole))
    })
}
