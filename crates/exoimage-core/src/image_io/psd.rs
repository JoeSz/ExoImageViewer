// Photoshop files (.psd, and .psb for the very large ones): only read. Shown is the finished picture that Photoshop
// saves beside the layers ("Maximize compatibility"); the layers themselves are not put together here.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use image::{DynamicImage, GrayAlphaImage, GrayImage, ImageBuffer, RgbImage, RgbaImage};

use super::load::{careful, LoadError, MAX_PIXELS};

/// No single part besides the pixels (a profile, the notes) is longer in a sound file.
const LARGEST: u64 = 64 << 20;

const GRAY: u16 = 1;
const INDEXED: u16 = 2;
const RGB: u16 = 3;
const CMYK: u16 = 4;
const DUOTONE: u16 = 8;
const LAB: u16 = 9;

pub fn is_psd(head: &[u8]) -> bool {
    head.starts_with(b"8BPS\0\x01") || head.starts_with(b"8BPS\0\x02")
}

#[derive(Debug, Clone, Copy)]
struct Head {
    /// A .psb: longer lengths.
    big: bool,
    channels: u16,
    width: u32,
    height: u32,
    depth: u16,
    mode: u16,
}

/// What stands before the picture.
#[derive(Debug, Default)]
struct Parts {
    palette: Vec<u8>,
    exif: Option<Vec<u8>>,
    xmp: Option<Vec<u8>>,
    iptc: Option<Vec<u8>>,
    icc: Option<Vec<u8>>,
    /// The finished picture is missing: it was saved without "Maximize compatibility".
    only_layers: bool,
}

/// EXIF, XMP, IPTC and the colour profile of the file.
#[derive(Debug, Default)]
pub struct Notes {
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<Vec<u8>>,
    pub iptc: Option<Vec<u8>>,
    pub icc: Option<Vec<u8>>,
}

fn damaged(what: &str) -> LoadError {
    LoadError::Decode(what.into())
}

fn bytes<const N: usize>(from: &mut impl Read) -> Result<[u8; N], LoadError> {
    let mut data = [0; N];
    from.read_exact(&mut data).map_err(|err| damaged(&err.to_string()))?;
    Ok(data)
}

fn u16_of(from: &mut impl Read) -> Result<u16, LoadError> {
    bytes(from).map(u16::from_be_bytes)
}

fn u32_of(from: &mut impl Read) -> Result<u32, LoadError> {
    bytes(from).map(u32::from_be_bytes)
}

/// A length: 8 bytes in some places of a .psb.
fn length(from: &mut impl Read, long: bool) -> Result<u64, LoadError> {
    if long {
        bytes(from).map(u64::from_be_bytes)
    } else {
        u32_of(from).map(u64::from)
    }
}

fn part(from: &mut impl Read, len: u64) -> Result<Vec<u8>, LoadError> {
    let mut data = Vec::new();
    let read = from.take(len.min(LARGEST)).read_to_end(&mut data).map_err(LoadError::Io)?;
    if read as u64 == len {
        Ok(data)
    } else {
        Err(damaged("unexpected end of the file"))
    }
}

fn read_first(file: &mut impl Read) -> Result<Head, LoadError> {
    let start: [u8; 12] = bytes(file)?;
    if !is_psd(&start) {
        return Err(LoadError::Unsupported);
    }
    let channels = u16_of(file)?;
    let (height, width) = (u32_of(file)?, u32_of(file)?);
    let (depth, mode) = (u16_of(file)?, u16_of(file)?);
    if width == 0 || height == 0 || channels == 0 || channels > 56 {
        return Err(damaged("wrong size"));
    }
    Ok(Head { big: start[5] == 2, channels, width, height, depth, mode })
}

pub fn head(path: &Path) -> Result<(u32, u32), LoadError> {
    let head = read_first(&mut BufReader::new(File::open(path)?))?;
    Ok((head.width, head.height))
}

/// Everything up to the layers.
fn read_parts(file: &mut (impl Read + Seek)) -> Result<Parts, LoadError> {
    let len = u64::from(u32_of(file)?);
    let mut parts = Parts { palette: part(file, len)?, ..Parts::default() };
    let len = u64::from(u32_of(file)?);
    let end = file.stream_position()?.saturating_add(len);
    // A damaged note is no reason to refuse the picture.
    let _ = read_resources(file, end, &mut parts);
    file.seek(SeekFrom::Start(end))?;
    Ok(parts)
}

fn read_resources(file: &mut (impl Read + Seek), end: u64, parts: &mut Parts) -> Result<(), LoadError> {
    while file.stream_position()? + 12 <= end {
        if &bytes::<4>(file)? != b"8BIM" {
            break;
        }
        let id = u16_of(file)?;
        // Its name: one byte of length and the letters, together an even number.
        let [name] = bytes::<1>(file)?;
        file.seek_relative(i64::from(name | 1))?;
        let len = u64::from(u32_of(file)?);
        let next = file.stream_position()? + len + len % 2;
        if next > end + 1 {
            break;
        }
        match id {
            1028 => parts.iptc = Some(part(file, len)?),
            1039 => parts.icc = Some(part(file, len)?),
            1058 => parts.exif = Some(part(file, len)?),
            1060 => parts.xmp = Some(part(file, len)?),
            1057 if len >= 5 => parts.only_layers = bytes::<5>(file)?[4] == 0,
            _ => {}
        }
        file.seek(SeekFrom::Start(next))?;
    }
    Ok(())
}

/// Skips the layers. True: the first channel after the colours is the transparency of the picture.
fn skip_layers(file: &mut (impl Read + Seek), big: bool) -> Result<bool, LoadError> {
    let len = length(file, big)?;
    let end = file.stream_position()?.saturating_add(len);
    let transparent = len > 0 && is_transparent(file, big, end).unwrap_or(false);
    file.seek(SeekFrom::Start(end))?;
    Ok(transparent)
}

/// A negative number of layers says so.
fn is_transparent(file: &mut (impl Read + Seek), big: bool, end: u64) -> Result<bool, LoadError> {
    let negative = |file: &mut _| bytes::<2>(file).map(|count| i16::from_be_bytes(count) < 0);
    let len = length(file, big)?;
    if len > 0 {
        return negative(file);
    }
    // With 16 and 32 bits the layers stand further back, in a block of their own.
    let mask = i64::from(u32_of(file)?);
    file.seek_relative(mask)?;
    while file.stream_position()? + 12 <= end {
        let [mark, key] = [bytes::<4>(file)?, bytes::<4>(file)?];
        if &mark != b"8BIM" && &mark != b"8B64" {
            break;
        }
        let long = big
            && [
                b"LMsk", b"Lr16", b"Lr32", b"Layr", b"Mt16", b"Mt32", b"Mtrn", b"Alph", b"FMsk", b"lnk2",
                b"FEid",
            ]
            .contains(&&key);
        let len = length(file, long)?;
        match &key {
            b"Lr16" | b"Lr32" | b"Layr" if len >= 2 => return negative(file),
            b"Mt16" | b"Mt32" | b"Mtrn" => return Ok(true),
            _ => {}
        }
        let next = file.stream_position()?.saturating_add(len.next_multiple_of(4));
        file.seek(SeekFrom::Start(next))?;
    }
    Ok(false)
}

pub fn notes(path: &Path) -> Option<Notes> {
    let mut file = BufReader::new(super::opened::open(path).ok()?);
    read_first(&mut file).ok()?;
    let parts = read_parts(&mut file).ok()?;
    Some(Notes { exif: parts.exif, xmp: parts.xmp, iptc: parts.iptc, icc: parts.icc })
}

pub fn load(path: &Path) -> Result<DynamicImage, LoadError> {
    let mut file = BufReader::with_capacity(1 << 18, File::open(path)?);
    careful("damaged Photoshop file", || read(&mut file))
}

/// The same with a file that is in the memory.
pub fn load_data(data: &[u8]) -> Result<DynamicImage, LoadError> {
    careful("damaged Photoshop file", || read(&mut std::io::Cursor::new(data)))
}

fn read(file: &mut (impl Read + Seek)) -> Result<DynamicImage, LoadError> {
    let head = read_first(file)?;
    let (width, height) = (head.width, head.height);
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(LoadError::TooLarge { width, height });
    }
    let colors: usize = match head.mode {
        0 | GRAY | INDEXED | DUOTONE => 1,
        RGB | LAB => 3,
        CMYK => 4,
        _ => return Err(LoadError::Unsupported),
    };
    let known = match head.mode {
        0 => head.depth == 1,
        INDEXED => head.depth == 8,
        _ => matches!(head.depth, 8 | 16 | 32),
    };
    if !known || usize::from(head.channels) < colors {
        return Err(LoadError::Unsupported);
    }
    let parts = read_parts(file)?;
    if parts.only_layers {
        return Err(damaged(
            "this Photoshop file holds only layers, saved without \"Maximize compatibility\"",
        ));
    }
    let transparent = skip_layers(file, head.big)?;
    let alpha = transparent && usize::from(head.channels) > colors && !matches!(head.mode, 0 | INDEXED);
    let planes = Planes::new(file, &head)?;
    match (head.mode, head.depth) {
        // The colours as they are: 16 bits stay 16 bits.
        (RGB, 16) => {
            let data: Vec<u16> =
                planes.read(colors + usize::from(alpha), |b| u16::from_be_bytes([b[0], b[1]]))?;
            if alpha {
                let mut image = ImageBuffer::from_raw(width, height, data).ok_or_else(|| damaged("size"))?;
                image.pixels_mut().for_each(|p: &mut image::Rgba<u16>| without_white(&mut p.0, 65535.0));
                return Ok(DynamicImage::ImageRgba16(image));
            }
            ImageBuffer::from_raw(width, height, data).map(DynamicImage::ImageRgb16)
        }
        _ => {
            let used = colors + usize::from(alpha);
            let mut data: Vec<u8> = match head.depth {
                16 => planes.read(used, |b| b[0])?,
                32 => planes.read(used, |b| from_light(f32::from_be_bytes([b[0], b[1], b[2], b[3]])))?,
                1 => planes.read_bits()?,
                _ => planes.read(used, |b| b[0])?,
            };
            let palette = parts.palette;
            data = match head.mode {
                INDEXED => {
                    if palette.len() < 768 {
                        return Err(damaged("no colour table"));
                    }
                    data.iter()
                        .flat_map(|&i| [0, 256, 512].map(|plane| palette[plane + usize::from(i)]))
                        .collect()
                }
                CMYK => convert(data, used, colors, |c| {
                    // (Stored the other way round: 255 is no ink.)
                    [0, 1, 2].map(|i| (u32::from(c[i]) * u32::from(c[3]) / 255) as u8)
                }),
                LAB => convert(data, used, colors, |c| from_lab([c[0], c[1], c[2]])),
                _ => data,
            };
            match (colors, head.mode, alpha) {
                (1, INDEXED, _) => RgbImage::from_raw(width, height, data).map(DynamicImage::ImageRgb8),
                (1, _, false) => GrayImage::from_raw(width, height, data).map(DynamicImage::ImageLuma8),
                (1, _, true) => {
                    data.as_chunks_mut::<2>().0.iter_mut().for_each(|p| without_white(p, 255.0));
                    GrayAlphaImage::from_raw(width, height, data).map(DynamicImage::ImageLumaA8)
                }
                (_, _, false) => RgbImage::from_raw(width, height, data).map(DynamicImage::ImageRgb8),
                (_, _, true) => {
                    data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| without_white(p, 255.0));
                    RgbaImage::from_raw(width, height, data).map(DynamicImage::ImageRgba8)
                }
            }
        }
    }
    .ok_or_else(|| damaged("size"))
}

/// `used` values per pixel (the first `colors` are its colour) become RGB, and the transparency behind it.
fn convert(data: Vec<u8>, used: usize, colors: usize, rgb: impl Fn(&[u8]) -> [u8; 3]) -> Vec<u8> {
    let mut to = Vec::with_capacity(data.len() / used * (used - colors + 3));
    for pixel in data.chunks_exact(used) {
        to.extend(rgb(pixel));
        to.extend(&pixel[colors..]);
    }
    to
}

/// Photoshop lays half transparent pixels on white; the white is taken out again. The last value is the opacity.
fn without_white<T: Copy + Into<f32> + FromF32, const N: usize>(pixel: &mut [T; N], full: f32) {
    let opacity = pixel[N - 1].into() / full;
    if opacity <= 0.0 || opacity >= 1.0 {
        return;
    }
    for value in &mut pixel[..N - 1] {
        let clean = ((*value).into() - full * (1.0 - opacity)) / opacity;
        *value = T::from_f32(clean.round().clamp(0.0, full));
    }
}

trait FromF32 {
    fn from_f32(value: f32) -> Self;
}

impl FromF32 for u8 {
    fn from_f32(value: f32) -> u8 {
        value as u8
    }
}

impl FromF32 for u16 {
    fn from_f32(value: f32) -> u16 {
        value as u16
    }
}

/// 32 bits per colour are amounts of light.
fn from_light(light: f32) -> u8 {
    let light = light.clamp(0.0, 1.0);
    let value = if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    (value * 255.0).round() as u8
}

fn from_lab([l, a, b]: [u8; 3]) -> [u8; 3] {
    let fy = (f32::from(l) / 2.55 + 16.0) / 116.0;
    let (fx, fz) = (fy + (f32::from(a) - 128.0) / 500.0, fy - (f32::from(b) - 128.0) / 200.0);
    let light = |f: f32| if f > 6.0 / 29.0 { f.powi(3) } else { (f - 4.0 / 29.0) * 0.128_418_55 };
    // White D50, then the matrix to sRGB for it.
    let (x, y, z) = (0.9642 * light(fx), light(fy), 0.8249 * light(fz));
    [
        from_light(3.1339 * x - 1.6169 * y - 0.4906 * z),
        from_light(-0.9788 * x + 1.9161 * y + 0.0335 * z),
        from_light(0.0719 * x - 0.2290 * y + 1.4052 * z),
    ]
}

/// The picture is stored colour by colour, each of them row by row.
struct Planes<'a, R: Read> {
    from: Source<'a, R>,
    /// Lengths of the packed rows of all channels.
    rows: Vec<u32>,
    width: usize,
    height: usize,
    row_len: usize,
    depth: u16,
    /// Every value is the difference to the one before.
    differences: bool,
}

enum Source<'a, R: Read> {
    Plain(&'a mut R),
    Zip(flate2::read::ZlibDecoder<&'a mut R>),
}

impl<R: Read> Read for Source<'_, R> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Source::Plain(from) => from.read(to),
            Source::Zip(from) => from.read(to),
        }
    }
}

impl<'a, R: Read> Planes<'a, R> {
    fn new(file: &'a mut R, head: &Head) -> Result<Planes<'a, R>, LoadError> {
        let (width, height) = (head.width as usize, head.height as usize);
        let packing = u16_of(file)?;
        let mut rows = Vec::new();
        if packing == 1 {
            let count = height * usize::from(head.channels);
            let one = if head.big { 4 } else { 2 };
            let table = part(file, (count * one) as u64)?;
            rows = table
                .chunks_exact(one)
                .map(|n| n.iter().fold(0, |sum, b| sum << 8 | u32::from(*b)))
                .collect();
        }
        if packing > 3 || (packing == 3 && head.depth == 32) {
            return Err(LoadError::Unsupported);
        }
        let from = if packing >= 2 {
            Source::Zip(flate2::read::ZlibDecoder::new(file))
        } else {
            Source::Plain(file)
        };
        let row_len = (width * usize::from(head.depth)).div_ceil(8);
        Ok(Planes { from, rows, width, height, row_len, depth: head.depth, differences: packing == 3 })
    }

    /// Row `number` of all rows into `row`.
    fn next_row(&mut self, number: usize, packed: &mut Vec<u8>, row: &mut [u8]) -> Result<(), LoadError> {
        let Some(&len) = self.rows.get(number) else {
            self.from.read_exact(row).map_err(|err| damaged(&err.to_string()))?;
            if self.differences && self.depth == 16 {
                for i in (2..row.len()).step_by(2) {
                    let last = u16::from_be_bytes([row[i - 2], row[i - 1]]);
                    let value = u16::from_be_bytes([row[i], row[i + 1]]).wrapping_add(last);
                    row[i..i + 2].copy_from_slice(&value.to_be_bytes());
                }
            } else if self.differences {
                (1..row.len()).for_each(|i| row[i] = row[i].wrapping_add(row[i - 1]));
            }
            return Ok(());
        };
        // (Even the worst row is hardly longer packed than plain.)
        if len as usize > row.len() * 2 + 16 {
            return Err(damaged("wrong length of a row"));
        }
        packed.resize(len as usize, 0);
        self.from.read_exact(packed).map_err(|err| damaged(&err.to_string()))?;
        unpack(packed, row);
        Ok(())
    }

    /// The first `used` channels, pixel by pixel.
    fn read<T: Copy + Default>(
        mut self,
        used: usize,
        value: impl Fn(&[u8]) -> T,
    ) -> Result<Vec<T>, LoadError> {
        let size = usize::from(self.depth / 8);
        let mut data = vec![T::default(); self.width * self.height * used];
        let (mut packed, mut row) = (Vec::new(), vec![0; self.row_len]);
        for channel in 0..used {
            for y in 0..self.height {
                self.next_row(channel * self.height + y, &mut packed, &mut row)?;
                let line = &mut data[y * self.width * used..][..self.width * used];
                let pixels = line.iter_mut().skip(channel).step_by(used);
                pixels.zip(row.chunks_exact(size)).for_each(|(to, from)| *to = value(from));
            }
        }
        Ok(data)
    }

    /// Black and white: one bit per pixel, 1 is black.
    fn read_bits(mut self) -> Result<Vec<u8>, LoadError> {
        let mut data = Vec::with_capacity(self.width * self.height);
        let (mut packed, mut row) = (Vec::new(), vec![0; self.row_len]);
        for y in 0..self.height {
            self.next_row(y, &mut packed, &mut row)?;
            data.extend((0..self.width).map(|x| if row[x / 8] >> (7 - x % 8) & 1 == 1 { 0 } else { 255 }));
        }
        Ok(data)
    }
}

/// PackBits: a number below 128 says how many bytes follow (one more), one above how often the next one stands there.
fn unpack(packed: &[u8], row: &mut [u8]) {
    let (mut from, mut to) = (0, 0);
    while from < packed.len() && to < row.len() {
        let count = usize::from(packed[from]);
        from += 1;
        if count < 128 {
            let len = (count + 1).min(packed.len() - from).min(row.len() - to);
            row[to..to + len].copy_from_slice(&packed[from..from + len]);
            (from, to) = (from + len, to + len);
        } else if count > 128 {
            let len = (257 - count).min(row.len() - to);
            let Some(value) = packed.get(from) else { return };
            row[to..to + len].fill(*value);
            (from, to) = (from + 1, to + len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Sample<'a> {
        mode: u16,
        depth: u16,
        channels: u16,
        palette: &'a [u8],
        resources: &'a [u8],
        layers: &'a [u8],
        packing: u16,
        data: &'a [u8],
    }

    const PLAIN: Sample = Sample {
        mode: RGB,
        depth: 8,
        channels: 3,
        palette: &[],
        resources: &[],
        layers: &[],
        packing: 0,
        data: &[],
    };

    /// A picture of 2 x 2 pixels.
    fn file(s: &Sample, big: bool) -> Vec<u8> {
        let mut f = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
        f[5] += u8::from(big);
        f.extend(s.channels.to_be_bytes());
        f.extend([0, 0, 0, 2, 0, 0, 0, 2]);
        f.extend(s.depth.to_be_bytes());
        f.extend(s.mode.to_be_bytes());
        for part in [s.palette, s.resources] {
            f.extend((part.len() as u32).to_be_bytes());
            f.extend(part);
        }
        if big {
            f.extend([0; 4]);
        }
        f.extend((s.layers.len() as u32).to_be_bytes());
        f.extend(s.layers);
        f.extend(s.packing.to_be_bytes());
        f.extend(s.data);
        f
    }

    fn open(s: &Sample) -> Result<DynamicImage, LoadError> {
        read(&mut Cursor::new(file(s, false)))
    }

    const COLORS: [u8; 12] = [255, 0, 0, 10, 0, 255, 0, 20, 0, 0, 255, 30];
    const PIXELS: [u8; 12] = [255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30];

    #[test]
    fn plain_and_packed() {
        assert_eq!(open(&Sample { data: &COLORS, ..PLAIN }).unwrap().as_bytes(), PIXELS);
        // Every row: one byte "2 follow" and the two; the last one twice the same.
        let mut packed: Vec<u8> = [[0, 3]; 6].concat();
        COLORS.chunks(2).for_each(|row| packed.extend([1, row[0], row[1]]));
        assert_eq!(open(&Sample { packing: 1, data: &packed, ..PLAIN }).unwrap().as_bytes(), PIXELS);
        let mut long: Vec<u8> = [[0, 0, 0, 3]; 6].concat();
        long.extend(&packed[12..]);
        let big = read(&mut Cursor::new(file(&Sample { packing: 1, data: &long, ..PLAIN }, true))).unwrap();
        assert_eq!(big.as_bytes(), PIXELS);
        let mut row = [0; 5];
        unpack(&[254, 7, 128, 1, 8, 9], &mut row);
        assert_eq!(row, [7, 7, 7, 8, 9]);
    }

    #[test]
    fn zipped_with_differences() {
        use std::io::Write;
        let mut zip = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        for row in COLORS.chunks(2) {
            zip.write_all(&[row[0], row[1].wrapping_sub(row[0])]).unwrap();
        }
        let data = zip.finish().unwrap();
        assert_eq!(open(&Sample { packing: 3, data: &data, ..PLAIN }).unwrap().as_bytes(), PIXELS);
    }

    #[test]
    fn other_colors() {
        let gray = open(&Sample { mode: GRAY, channels: 1, data: &[1, 2, 3, 4], ..PLAIN }).unwrap();
        assert_eq!((gray.color(), gray.as_bytes()), (image::ColorType::L8, &[1, 2, 3, 4][..]));
        // No ink at all is white, full black ink is black.
        let ink = [255, 255, 0, 9, 255, 255, 255, 9, 255, 255, 255, 9, 255, 0, 255, 255];
        let print = open(&Sample { mode: CMYK, channels: 4, data: &ink, ..PLAIN }).unwrap();
        assert_eq!(print.as_bytes(), [255, 255, 255, 0, 0, 0, 0, 255, 255, 9, 9, 9]);
        let bits = open(&Sample { mode: 0, depth: 1, channels: 1, data: &[0x40, 0x80], ..PLAIN }).unwrap();
        assert_eq!(bits.as_bytes(), [255, 0, 0, 255]);
        let mut palette = vec![0; 768];
        (palette[1], palette[256 + 2], palette[512 + 3]) = (100, 110, 120);
        let table = Sample { mode: INDEXED, channels: 1, palette: &palette, data: &[0, 1, 2, 3], ..PLAIN };
        assert_eq!(open(&table).unwrap().as_bytes(), [0, 0, 0, 100, 0, 0, 0, 110, 0, 0, 0, 120]);
        let deep: Vec<u8> = (0..12u16).flat_map(|v| (v * 1000).to_be_bytes()).collect();
        let deep = open(&Sample { depth: 16, data: &deep, ..PLAIN }).unwrap();
        assert_eq!(deep.as_rgb16().unwrap().get_pixel(1, 0).0, [1000, 5000, 9000]);
        // White, black and a red.
        let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|i| a[i].abs_diff(b[i]) <= 3);
        assert!(near(from_lab([255, 128, 128]), [255; 3]) && near(from_lab([0, 128, 128]), [0; 3]));
        assert!(near(from_lab([138, 209, 198]), [255, 0, 0]), "{:?}", from_lab([138, 209, 198]));
    }

    #[test]
    fn transparency_only_where_it_is_meant() {
        // Half transparent black was saved as grey (on white).
        let data = [[127, 0, 0, 0], [127, 0, 0, 0], [127, 0, 0, 0], [128, 255, 0, 255]].concat();
        let with = |layers: &[u8]| open(&Sample { channels: 4, data: &data, layers, ..PLAIN }).unwrap();
        // One layer, written as -1.
        let image = with(&[0, 0, 0, 2, 0xFF, 0xFF]);
        assert_eq!(image.as_rgba8().unwrap().get_pixel(0, 0).0, [0, 0, 0, 128]);
        // Otherwise the fourth channel is a saved selection.
        assert_eq!(with(&[0, 0, 0, 2, 0, 1]).color(), image::ColorType::Rgb8);
        assert_eq!(with(&[]).color(), image::ColorType::Rgb8);
        // 16 bits: the layers stand in a block of their own.
        let later = [&[0; 8][..], b"8BIMLr16", &[0, 0, 0, 2, 0xFF, 0xFF]].concat();
        assert_eq!(with(&later).color(), image::ColorType::Rgba8);
    }

    #[test]
    fn notes_and_missing_picture() {
        let one = |id: u16, data: &[u8]| {
            let mut r =
                [b"8BIM", &id.to_be_bytes()[..], &[0, 0], &(data.len() as u32).to_be_bytes(), data].concat();
            r.resize(r.len().next_multiple_of(2), 0);
            r
        };
        let resources =
            [one(1005, &[1; 16]), one(1060, b"<xmp"), one(1058, b"II*"), one(1028, b"iptc")].concat();
        let dir = crate::test_fixtures::temp_dir("psd");
        let path = dir.join("notes.psd");
        std::fs::write(&path, file(&Sample { resources: &resources, data: &COLORS, ..PLAIN }, false))
            .unwrap();
        let notes = notes(&path).unwrap();
        assert_eq!(notes.xmp.as_deref(), Some(&b"<xmp"[..]));
        assert_eq!((notes.exif.unwrap(), notes.iptc.unwrap()), (b"II*".to_vec(), b"iptc".to_vec()));
        let loaded = crate::image_io::load_image(&path).unwrap();
        assert_eq!((loaded.format.to_string().as_str(), loaded.image.as_bytes()), ("PSD", &PIXELS[..]));
        let head = crate::image_io::read_head(&path).unwrap();
        assert_eq!((head.width, head.height), (2, 2));
        std::fs::remove_dir_all(dir).unwrap();
        let layers_only = one(1057, &[0, 0, 0, 1, 0, 0]);
        assert!(open(&Sample { resources: &layers_only, data: &COLORS, ..PLAIN }).is_err());
    }

    #[test]
    fn damaged_files_are_errors() {
        let good = file(&Sample { data: &COLORS, ..PLAIN }, false);
        for len in 0..good.len() {
            assert!(read(&mut Cursor::new(&good[..len])).is_err(), "{len}");
        }
        assert!(open(&Sample { packing: 1, data: &[0xFF; 40], ..PLAIN }).is_err());
        assert!(matches!(open(&Sample { mode: 7, data: &COLORS, ..PLAIN }), Err(LoadError::Unsupported)));
    }

    /// The samples of other PSD readers: `PSD_SAMPLES=<folder> cargo test psd -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_files() {
        fn walk(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|e| e == "psd" || e == "psb") {
                    found.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(Path::new(&std::env::var("PSD_SAMPLES").unwrap()), &mut files);
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            match load(&path) {
                Ok(image) => {
                    let first =
                        image::GenericImageView::get_pixel(&image, image.width() / 2, image.height() / 2);
                    println!(
                        "{name}: {} x {} {:?} {:?}",
                        image.width(),
                        image.height(),
                        image.color(),
                        first.0
                    );
                }
                Err(err) => println!("{name}: ERROR {err}"),
            }
        }
    }
}
