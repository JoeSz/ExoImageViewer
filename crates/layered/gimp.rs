// GIMP (.xcf): the file holds only the layers, so the picture is put together here (blend.rs). The structure of the file:
// devel-docs/xcf.txt of GIMP. Not done: effects that GIMP 3 keeps beside a layer, and taking a colour out ("color erase").

use std::io::{Read, Seek};

use image::{DynamicImage, ImageBuffer};

use crate::blend::{between, from_light, lay, Cut, Mode, Pixel, Space, PASS_THROUGH};
use crate::{damaged, fits, Error, Picture};

/// Side of the squares the pixels are stored in.
const TILE: usize = 64;
/// More layers than this are not real.
const MOST_LAYERS: usize = 20_000;
/// A larger file is not read.
const LARGEST: u64 = 8 << 30;

/// Reads numbers one after the other.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    /// Places in the file have 8 bytes (since version 11).
    long: bool,
}

fn broken() -> Error {
    damaged("unexpected end of the file")
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, length: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(length).ok_or_else(broken)?;
        let part = self.data.get(self.at..end).ok_or_else(broken)?;
        self.at = end;
        Ok(part)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        let four = self.bytes(4)?;
        Ok(u32::from_be_bytes([four[0], four[1], four[2], four[3]]))
    }

    /// 0: there is none.
    fn place(&mut self) -> Result<usize, Error> {
        let high = if self.long { u64::from(self.u32()?) << 32 } else { 0 };
        usize::try_from(high | u64::from(self.u32()?)).map_err(|_| broken())
    }

    /// Up to the 0 that ends such a list.
    fn places(&mut self) -> Result<Vec<usize>, Error> {
        let mut places = Vec::new();
        loop {
            match self.place()? {
                0 => return Ok(places),
                _ if places.len() >= MOST_LAYERS => return Err(damaged("too many layers")),
                place => places.push(place),
            }
        }
    }

    fn text(&mut self) -> Result<&'a [u8], Error> {
        let length = self.u32()? as usize;
        self.bytes(length)
    }

    fn to(&self, at: usize) -> Reader<'a> {
        Reader { data: self.data, at, long: self.long }
    }

    /// The number of the next property and its content; None: that was the last one.
    fn property(&mut self) -> Result<Option<(u32, Reader<'a>)>, Error> {
        let (number, length) = (self.u32()?, self.u32()? as usize);
        let data = self.bytes(length)?;
        Ok((number != 0).then_some((number, Reader { data, at: 0, long: self.long })))
    }
}

/// How one value of a colour is stored.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Depth {
    kind: Number,
    /// Amounts of light, not sRGB.
    light: bool,
    /// Files before version 12 have these numbers the other way round.
    little: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Number {
    U8,
    U16,
    U32,
    F16,
    F32,
    F64,
}

impl Depth {
    fn new(version: u32, code: u32) -> Result<Depth, Error> {
        use Number::*;
        let (kind, light) = match (version, code) {
            (0..=3, _) | (4, 0) => (U8, false),
            (4, 1) => (U16, false),
            (4, 2) => (U32, true),
            (4, 3) => (F16, true),
            (4, 4) => (F32, true),
            _ => {
                // (Versions 5 and 6 had no gap before the numbers with a point.)
                let first = if version >= 7 { 5 } else { 4 };
                let kind = match code / 100 {
                    1 => U8,
                    2 => U16,
                    3 => U32,
                    n if n == first => F16,
                    n if n == first + 1 => F32,
                    n if n == first + 2 => F64,
                    _ => return Err(Error::Unsupported),
                };
                (kind, code.is_multiple_of(100))
            }
        };
        Ok(Depth { kind, light, little: version < 12 })
    }

    fn length(self) -> usize {
        match self.kind {
            Number::U8 => 1,
            Number::U16 | Number::F16 => 2,
            Number::U32 | Number::F32 => 4,
            Number::F64 => 8,
        }
    }

    /// From 0 to 1.
    fn value(self, bytes: &[u8]) -> f32 {
        let mut b = [0; 8];
        let length = self.length();
        b[..length].copy_from_slice(&bytes[..length]);
        if self.little {
            b[..length].reverse();
        }
        let short = u16::from_be_bytes([b[0], b[1]]);
        let long = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        match self.kind {
            Number::U8 => f32::from(b[0]) / 255.0,
            Number::U16 => f32::from(short) / 65535.0,
            Number::U32 => (f64::from(long) / f64::from(u32::MAX)) as f32,
            Number::F16 => from_half(short),
            Number::F32 => f32::from_bits(long),
            Number::F64 => f64::from_be_bytes(b) as f32,
        }
    }

    fn colour(self, bytes: &[u8]) -> f32 {
        let value = self.value(bytes);
        let value = if value.is_finite() { value } else { 0.0 };
        if self.light {
            from_light(value.max(0.0))
        } else {
            value
        }
    }
}

fn from_half(bits: u16) -> f32 {
    let (sign, exponent, rest) = (bits >> 15, bits >> 10 & 31, f32::from(bits & 1023));
    let value = match exponent {
        0 => rest * 2f32.powi(-24),
        31 => 0.0,
        _ => (1.0 + rest / 1024.0) * 2f32.powi(i32::from(exponent) - 15),
    };
    if sign == 1 {
        -value
    } else {
        value
    }
}

/// The pixels of a layer or of its mask.
#[derive(Debug)]
struct Plane {
    width: usize,
    height: usize,
    /// Bytes of a pixel.
    size: usize,
    tiles: Vec<usize>,
}

#[derive(Debug)]
struct Layer {
    plane: Plane,
    mask: Option<Plane>,
    x: i64,
    y: i64,
    opacity: f32,
    mode: Mode,
    visible: bool,
    group: bool,
    /// Its place in the groups; empty: in none.
    path: Vec<u32>,
    inside: Vec<Layer>,
}

struct Head {
    width: u32,
    height: u32,
    /// 0 RGB, 1 grey, 2 with a table of colours.
    base: u32,
    depth: Depth,
}

struct Image<'a> {
    file: Reader<'a>,
    head: Head,
    packing: u8,
    palette: Vec<[f32; 3]>,
    profile: Option<Vec<u8>>,
    /// The topmost first.
    layers: Vec<Layer>,
}

fn read_head(reader: &mut Reader) -> Result<Head, Error> {
    let start = reader.bytes(14)?;
    let version = match &start[9..13] {
        b"file" => 0,
        [b'v', digits @ ..] => {
            std::str::from_utf8(digits).ok().and_then(|text| text.parse().ok()).ok_or(Error::Unsupported)?
        }
        _ => return Err(Error::Unsupported),
    };
    reader.long = version >= 11;
    let (width, height, base) = (reader.u32()?, reader.u32()?, reader.u32()?);
    let code = if version >= 4 { reader.u32()? } else { 0 };
    if base > 2 {
        return Err(Error::Unsupported);
    }
    Ok(Head { width, height, base, depth: Depth::new(version, code)? })
}

pub fn size(file: &mut impl Read) -> Result<(u32, u32), Error> {
    let mut data = Vec::new();
    file.take(32).read_to_end(&mut data)?;
    let head = read_head(&mut Reader { data: &data, at: 0, long: false })?;
    Ok((head.width, head.height))
}

/// Where the squares of the pixels lie.
fn plane(file: &Reader, at: usize, width: usize, height: usize) -> Result<Plane, Error> {
    let mut reader = file.to(at);
    let (w, h, size) = (reader.u32()? as usize, reader.u32()? as usize, reader.u32()? as usize);
    if (w, h) != (width, height) || !(1..=32).contains(&size) {
        return Err(damaged("wrong size of a layer"));
    }
    // The first level is the one in full size.
    let level = reader.place()?;
    let mut reader = file.to(level);
    reader.bytes(8)?;
    let count = width.div_ceil(TILE) * height.div_ceil(TILE);
    // (Each place has at least 4 bytes in the file.)
    if count > file.data.len() / 4 {
        return Err(broken());
    }
    let tiles = (0..count).map(|_| reader.place()).collect::<Result<_, _>>()?;
    Ok(Plane { width, height, size, tiles })
}

fn space(value: u32) -> Option<Space> {
    // (Negative: GIMP has chosen it itself.)
    match (value as i32).unsigned_abs() {
        1 => Some(Space::Light),
        2 | 3 => Some(Space::Seen),
        _ => None,
    }
}

fn layer(file: &Reader, at: usize, depth: Depth) -> Result<Layer, Error> {
    let mut reader = file.to(at);
    let (width, height) = (reader.u32()? as usize, reader.u32()? as usize);
    let _kind = reader.u32()?;
    reader.text()?;
    let (mut x, mut y, mut opacity, mut number) = (0, 0, 1.0, 0);
    let (mut visible, mut masked, mut group, mut path) = (true, true, false, Vec::new());
    let (mut blend, mut composite, mut cut) = (None, None, None);
    while let Some((what, mut value)) = reader.property()? {
        match what {
            6 => opacity = value.u32()?.min(255) as f32 / 255.0,
            7 => number = value.u32()?,
            8 => visible = value.u32()? != 0,
            11 => masked = value.u32()? != 0,
            15 => (x, y) = (i64::from(value.u32()? as i32), i64::from(value.u32()? as i32)),
            29 => group = true,
            30 => path = (0..value.data.len() / 4).map(|_| value.u32()).collect::<Result<_, _>>()?,
            33 => opacity = f32::from_bits(value.u32()?).clamp(0.0, 1.0),
            35 => {
                cut = match (value.u32()? as i32).unsigned_abs() {
                    1 => Some(Cut::Union),
                    2 => Some(Cut::Below),
                    3 => Some(Cut::Layer),
                    4 => Some(Cut::Both),
                    _ => None,
                }
            }
            36 => composite = space(value.u32()?),
            37 => blend = space(value.u32()?),
            _ => {}
        }
    }
    let usual = Mode::new(number);
    let mode = Mode {
        number,
        blend: blend.unwrap_or(usual.blend),
        composite: composite.unwrap_or(usual.composite),
        cut: cut.unwrap_or(usual.cut),
    };
    let (pixels, mask) = (reader.place()?, reader.place()?);
    let plane = if group {
        // What the file holds for a group is only a copy of what is put together here.
        Plane { width, height, size: 1, tiles: Vec::new() }
    } else {
        plane(file, pixels, width, height)?
    };
    let mask = if mask > 0 && masked { Some(read_mask(file, mask, &plane, depth)?) } else { None };
    Ok(Layer { plane, mask, x, y, opacity, mode, visible, group, path, inside: Vec::new() })
}

fn read_mask(file: &Reader, at: usize, of: &Plane, depth: Depth) -> Result<Plane, Error> {
    let mut reader = file.to(at);
    let (width, height) = (reader.u32()? as usize, reader.u32()? as usize);
    reader.text()?;
    while reader.property()?.is_some() {}
    let mask = plane(file, reader.place()?, width, height)?;
    if (width, height) != (of.width, of.height) || mask.size != depth.length() {
        return Err(damaged("wrong size of a mask"));
    }
    Ok(mask)
}

/// Into the group where it belongs.
fn put(layers: &mut Vec<Layer>, layer: Layer) {
    let mut place = layers;
    for step in layer.path.iter().take(layer.path.len().saturating_sub(1)) {
        // (If its group is not there, it stays outside.)
        if place.get(*step as usize).is_none_or(|group| !group.group) {
            break;
        }
        place = &mut place[*step as usize].inside;
    }
    place.push(layer);
}

fn read_image(data: &[u8]) -> Result<Image<'_>, Error> {
    let mut reader = Reader { data, at: 0, long: false };
    let head = read_head(&mut reader)?;
    fits(head.width, head.height)?;
    let (mut packing, mut palette, mut profile) = (0, Vec::new(), None);
    while let Some((what, mut value)) = reader.property()? {
        match what {
            1 => {
                let count = value.u32()?.min(256) as usize;
                let colours = value.bytes(count * 3)?.as_chunks::<3>().0;
                palette = colours.iter().map(|c| c.map(|v| f32::from(v) / 255.0)).collect();
            }
            17 => packing = value.bytes(1)?[0],
            21 => {
                while value.at < value.data.len() {
                    let name = value.text()?;
                    value.u32()?;
                    let content = value.text()?;
                    if name == b"icc-profile\0" {
                        profile = Some(content.to_vec());
                    }
                }
            }
            _ => {}
        }
    }
    if packing > 2 {
        return Err(Error::Unsupported);
    }
    let wanted = head.depth.length() * if head.base == 0 { 3 } else { 1 };
    let mut layers = Vec::new();
    for at in reader.places()? {
        let layer = layer(&reader, at, head.depth)?;
        // With or without transparency.
        if !layer.group && layer.plane.size != wanted && layer.plane.size != wanted + head.depth.length() {
            return Err(damaged("wrong kind of a layer"));
        }
        put(&mut layers, layer);
    }
    Ok(Image { file: reader, head, packing, palette, profile, layers })
}

/// One row of squares of a plane, unpacked; the rows of a layer are asked for one after the other.
#[derive(Default)]
struct Strip {
    /// Which one is in `bytes`.
    row: Option<usize>,
    bytes: Vec<u8>,
}

impl Image<'_> {
    /// The bytes of row `y` of a plane.
    fn row<'s>(&self, plane: &Plane, y: usize, strip: &'s mut Strip) -> &'s [u8] {
        let line = plane.width * plane.size;
        if strip.row != Some(y / TILE) {
            strip.row = Some(y / TILE);
            strip.bytes.clear();
            strip.bytes.resize(line * TILE, 0);
            let columns = plane.width.div_ceil(TILE);
            let height = TILE.min(plane.height - y / TILE * TILE);
            let mut tile = Vec::new();
            for column in 0..columns {
                let width = TILE.min(plane.width - column * TILE);
                tile.clear();
                tile.resize(width * height * plane.size, 0);
                // (A damaged square stays empty, the rest of the picture is shown.)
                self.unpack(plane.tiles[y / TILE * columns + column], plane.size, &mut tile);
                for (i, from) in tile.chunks_exact(width * plane.size).enumerate() {
                    let start = i * line + column * TILE * plane.size;
                    strip.bytes[start..start + from.len()].copy_from_slice(from);
                }
            }
        }
        &strip.bytes[y % TILE * line..][..line]
    }

    fn unpack(&self, at: usize, size: usize, to: &mut [u8]) -> Option<()> {
        // (0: a square without content.)
        let from = self.file.data.get(at..).filter(|_| at > 0)?;
        match self.packing {
            0 => to.copy_from_slice(from.get(..to.len())?),
            1 => {
                let mut from = from.iter().copied();
                for channel in 0..size {
                    let mut pixels = to.iter_mut().skip(channel).step_by(size);
                    let mut left = pixels.len();
                    while left > 0 {
                        let count = usize::from(from.next()?);
                        let mut long = || Some(usize::from(from.next()?) << 8 | usize::from(from.next()?));
                        let (length, same) = match count {
                            0..=126 => (count + 1, true),
                            127 => (long()?, true),
                            128 => (long()?, false),
                            _ => (256 - count, false),
                        };
                        if length > left || length == 0 {
                            return None;
                        }
                        left -= length;
                        if same {
                            let value = from.next()?;
                            pixels.by_ref().take(length).for_each(|to| *to = value);
                        } else {
                            for to in pixels.by_ref().take(length) {
                                *to = from.next()?;
                            }
                        }
                    }
                }
            }
            _ => flate2::bufread::ZlibDecoder::new(from).read_exact(to).ok()?,
        }
        Some(())
    }

    /// Row `y` of the picture with these layers over what is in `row`.
    fn paint(&self, layers: &[Layer], strips: &mut Strips, y: i64, row: &mut [Pixel]) {
        for (layer, strips) in layers.iter().zip(&mut strips.0).rev() {
            let inside = y - layer.y;
            if !layer.visible || layer.opacity <= 0.0 {
                continue;
            }
            let height = layer.plane.height as i64;
            if !(0..height).contains(&inside) {
                continue;
            }
            // The part of the row that both have.
            let from = layer.x.clamp(0, row.len() as i64) as usize;
            let to = (layer.x + layer.plane.width as i64).clamp(from as i64, row.len() as i64) as usize;
            let skipped = (from as i64 - layer.x) as usize;
            if from == to {
                continue;
            }
            let depth = self.head.depth;
            let Strips3 { pixels, mask, inside: deeper } = strips;
            let mask = layer.mask.as_ref().map(|plane| self.row(plane, inside as usize, mask));
            let share = |i: usize| {
                let mask = mask.map_or(1.0, |mask| depth.value(&mask[(i + skipped) * depth.length()..]));
                layer.opacity * mask.clamp(0.0, 1.0)
            };
            if layer.group {
                let through = layer.mode.number == PASS_THROUGH;
                let mut own = if through { row.to_vec() } else { vec![[0.0; 4]; row.len()] };
                self.paint(&layer.inside, deeper, y, &mut own);
                for (i, (below, new)) in row[from..to].iter_mut().zip(&own[from..to]).enumerate() {
                    *below = if through {
                        between(*below, *new, share(i), layer.mode.composite)
                    } else {
                        lay(*below, [new[0], new[1], new[2], new[3] * share(i)], layer.mode)
                    };
                }
                continue;
            }
            let size = layer.plane.size;
            let bytes = &self.row(&layer.plane, inside as usize, pixels)[skipped * size..];
            for (i, (below, bytes)) in row[from..to].iter_mut().zip(bytes.chunks_exact(size)).enumerate() {
                let mut pixel = self.pixel(bytes);
                pixel[3] *= share(i);
                *below = lay(*below, pixel, layer.mode);
            }
        }
    }

    fn pixel(&self, bytes: &[u8]) -> Pixel {
        let (depth, one) = (self.head.depth, self.head.depth.length());
        let colours = if self.head.base == 0 { 3 } else { 1 };
        let alpha = bytes.get(colours * one..).filter(|rest| !rest.is_empty());
        let alpha = alpha.map_or(1.0, |rest| depth.value(rest).clamp(0.0, 1.0));
        let [r, g, b] = match self.head.base {
            0 => [0, 1, 2].map(|i| depth.colour(&bytes[i * one..])),
            1 => [depth.colour(bytes); 3],
            _ => self.palette.get(usize::from(bytes[0])).copied().unwrap_or_default(),
        };
        [r, g, b, alpha]
    }
}

/// What is unpacked at the moment, for every layer.
struct Strips(Vec<Strips3>);

struct Strips3 {
    pixels: Strip,
    mask: Strip,
    inside: Strips,
}

fn strips(layers: &[Layer]) -> Strips {
    let one = |layer: &Layer| Strips3 {
        pixels: Strip::default(),
        mask: Strip::default(),
        inside: strips(&layer.inside),
    };
    Strips(layers.iter().map(one).collect())
}

/// All rows, on all cores; `value` turns 0 to 1 into what is stored.
fn painted<T: Copy + Default + Send>(image: &Image, value: impl Fn(f32) -> T + Sync) -> Vec<T> {
    let (width, height) = (image.head.width as usize, image.head.height as usize);
    let mut data = vec![T::default(); width * height * 4];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    // (Whole squares, so that none is unpacked twice where the layers are not moved.)
    let rows = height.div_ceil(threads).next_multiple_of(TILE);
    std::thread::scope(|scope| {
        for (band, part) in data.chunks_mut(rows * width * 4).enumerate() {
            let value = &value;
            scope.spawn(move || {
                let mut strips = strips(&image.layers);
                let mut row = vec![[0.0; 4]; width];
                for (i, line) in part.chunks_exact_mut(width * 4).enumerate() {
                    row.fill([0.0; 4]);
                    image.paint(&image.layers, &mut strips, (band * rows + i) as i64, &mut row);
                    for (to, from) in line.as_chunks_mut::<4>().0.iter_mut().zip(&row) {
                        *to = from.map(|v| value(v.clamp(0.0, 1.0)));
                    }
                }
            });
        }
    });
    data
}

pub fn read(file: &mut (impl Read + Seek)) -> Result<Picture, Error> {
    let mut data = Vec::new();
    file.take(LARGEST).read_to_end(&mut data)?;
    let image = read_image(&data)?;
    let (width, height) = (image.head.width, image.head.height);
    let wrong = || damaged("size");
    let done = if image.head.depth.kind == Number::U8 {
        let data = painted(&image, |v| (v * 255.0).round() as u8);
        ImageBuffer::from_raw(width, height, data).map(DynamicImage::ImageRgba8).ok_or_else(wrong)?
    } else {
        let data = painted(&image, |v| (v * 65535.0).round() as u16);
        ImageBuffer::from_raw(width, height, data).map(DynamicImage::ImageRgba16).ok_or_else(wrong)?
    };
    // Without transparency there is no fourth value.
    let done = match done {
        DynamicImage::ImageRgba8(all) if all.pixels().all(|p| p.0[3] == 255) => {
            DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(all).into_rgb8())
        }
        DynamicImage::ImageRgba16(all) if all.pixels().all(|p| p.0[3] == 65535) => {
            DynamicImage::ImageRgb16(DynamicImage::ImageRgba16(all).into_rgb16())
        }
        other => other,
    };
    // Amounts of light have become sRGB here, and a profile for grey does not fit to three colours.
    let fits = |icc: &Vec<u8>| !image.head.depth.light && icc.get(16..20) == Some(b"RGB ");
    let profile = image.profile.clone().filter(fits);
    Ok(Picture { image: done, profile })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A layer for `file`: its pixels are all the same.
    struct Sample {
        size: (u32, u32),
        pixel: Vec<u8>,
        properties: Vec<(u32, Vec<u8>)>,
        mask: Option<Vec<u8>>,
    }

    fn sample(size: (u32, u32), pixel: &[u8], properties: &[(u32, &[u8])]) -> Sample {
        let properties = properties.iter().map(|(number, data)| (*number, data.to_vec())).collect();
        Sample { size, pixel: pixel.to_vec(), properties, mask: None }
    }

    fn number(to: &mut Vec<u8>, value: usize) {
        to.extend((value as u32).to_be_bytes());
    }

    fn list(to: &mut Vec<u8>, properties: &[(u32, Vec<u8>)]) {
        for (what, data) in properties {
            number(to, *what as usize);
            number(to, data.len());
            to.extend(data);
        }
        to.extend([0; 8]);
    }

    fn packed(pixel: &[u8], count: usize, packing: u8) -> Vec<u8> {
        match packing {
            0 => pixel.repeat(count),
            // Once the short way, once the long one.
            1 => pixel
                .iter()
                .enumerate()
                .flat_map(|(i, v)| match i % 2 {
                    _ if count > 127 => vec![127, (count >> 8) as u8, count as u8, *v],
                    0 => vec![count as u8 - 1, *v],
                    _ => [&[(256 - count) as u8][..], &vec![*v; count]].concat(),
                })
                .collect(),
            _ => {
                use std::io::Write;
                let mut to = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                to.write_all(&pixel.repeat(count)).unwrap();
                to.finish().unwrap()
            }
        }
    }

    struct File {
        version: u32,
        size: (u32, u32),
        base: u32,
        code: u32,
        packing: u8,
        properties: Vec<(u32, Vec<u8>)>,
    }

    const PLAIN: File =
        File { version: 10, size: (100, 70), base: 0, code: 150, packing: 1, properties: Vec::new() };

    fn file(of: &File, layers: &[Sample]) -> Vec<u8> {
        let long = of.version >= 11;
        let place = |to: &mut Vec<u8>, at: usize| {
            if long {
                number(to, 0);
            }
            number(to, at);
        };
        let mut out = format!("gimp xcf v{:03}\0", of.version).into_bytes();
        [of.size.0, of.size.1, of.base].iter().for_each(|v| number(&mut out, *v as usize));
        if of.version >= 4 {
            number(&mut out, of.code as usize);
        }
        let mut properties = of.properties.clone();
        properties.push((17, vec![of.packing]));
        list(&mut out, &properties);
        let table = out.len();
        let one = if long { 8 } else { 4 };
        out.resize(table + (layers.len() + 2) * one, 0);
        let pixels = |out: &mut Vec<u8>, (w, h): (u32, u32), pixel: &[u8]| {
            let at = out.len();
            [w as usize, h as usize, pixel.len()].into_iter().for_each(|v| number(out, v));
            place(out, at + 12 + 2 * one);
            place(out, 0);
            [w as usize, h as usize].into_iter().for_each(|v| number(out, v));
            let (columns, rows) = (w.div_ceil(64), h.div_ceil(64));
            let list = out.len();
            out.resize(list + (columns * rows + 1) as usize * one, 0);
            for i in 0..columns * rows {
                let (x, y) = (i % columns * 64, i / columns * 64);
                let mut to = Vec::new();
                place(&mut to, out.len());
                let start = list + i as usize * one;
                out[start..start + one].copy_from_slice(&to);
                out.extend(packed(pixel, ((w - x).min(64) * (h - y).min(64)) as usize, of.packing));
            }
            at
        };
        for (i, layer) in layers.iter().enumerate() {
            let colours = pixels(&mut out, layer.size, &layer.pixel);
            let mask = layer.mask.as_ref().map_or(0, |value| {
                let plane = pixels(&mut out, layer.size, value);
                let at = out.len();
                [layer.size.0, layer.size.1, 2].iter().for_each(|v| number(&mut out, *v as usize));
                out.extend(b"m\0");
                list(&mut out, &[]);
                place(&mut out, plane);
                at
            });
            let mut to = Vec::new();
            place(&mut to, out.len());
            out[table + i * one..][..one].copy_from_slice(&to);
            [layer.size.0, layer.size.1, 1, 5].iter().for_each(|v| number(&mut out, *v as usize));
            out.extend(b"name\0");
            list(&mut out, &layer.properties);
            place(&mut out, colours);
            place(&mut out, mask);
        }
        out
    }

    fn open(of: &File, layers: &[Sample]) -> DynamicImage {
        crate::read(&mut Cursor::new(file(of, layers))).unwrap().image
    }

    fn at(image: &DynamicImage, x: u32, y: u32) -> [u8; 4] {
        image::GenericImageView::get_pixel(image, x, y).0
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 200, 0, 255];

    fn moved(x: i32, y: i32) -> Vec<u8> {
        [x.to_be_bytes(), y.to_be_bytes()].concat()
    }

    #[test]
    fn layers_at_their_places() {
        for (version, packing) in [(1, 0), (3, 1), (10, 1), (11, 2), (14, 1)] {
            let of = File { version, packing, ..PLAIN };
            let layers = [
                sample((20, 10), &GREEN, &[(15, &moved(-5, 60))]),
                sample((10, 10), &GREEN, &[(8, &[0; 4])]),
                sample((100, 70), &RED, &[]),
            ];
            let data = file(&of, &layers);
            assert_eq!(crate::size(&mut Cursor::new(&data)).unwrap(), (100, 70));
            let image = open(&of, &layers);
            // (Nothing is transparent.)
            assert_eq!((image.width(), image.height(), image.color()), (100, 70, image::ColorType::Rgb8));
            let seen =
                [(0, 0), (99, 69), (0, 59), (0, 60), (14, 69), (15, 69)].map(|(x, y)| at(&image, x, y));
            assert_eq!(seen, [RED, RED, RED, GREEN, GREEN, RED], "version {version}");
        }
    }

    #[test]
    fn opacity_masks_and_modes() {
        let half = 0.5f32.to_be_bytes();
        let mut masked = sample((100, 70), &GREEN, &[]);
        masked.mask = Some(vec![128]);
        let below = || sample((100, 70), &RED, &[]);
        // Old layers mix the numbers.
        let image = open(&PLAIN, &[masked, below()]);
        assert_eq!(at(&image, 50, 50), [127, 100, 0, 255]);
        // The mode and its space as GIMP 2.10 writes them: normal, chosen by itself, in light.
        let light = (-1i32).to_be_bytes();
        let new: [(u32, &[u8]); 4] = [(7, &[0, 0, 0, 28]), (33, &half), (36, &light), (37, &light)];
        assert_eq!(at(&open(&PLAIN, &[sample((100, 70), &GREEN, &new), below()]), 9, 9), [188, 146, 0, 255]);
        let multiply = sample((100, 70), &[128, 9, 9, 255], &[(7, &[0, 0, 0, 3])]);
        assert_eq!(at(&open(&PLAIN, &[multiply, below()]), 9, 9), [128, 0, 0, 255]);
        // Nothing below: transparent.
        let small = open(&PLAIN, &[sample((10, 10), &[9, 8, 7, 100], &[])]);
        assert_eq!([at(&small, 5, 5), at(&small, 50, 50)], [[9, 8, 7, 100], [0; 4]]);
    }

    #[test]
    fn groups() {
        let path = |steps: &[u32]| steps.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        let half = 0.5f32.to_be_bytes();
        for (mode, want) in [(0, [128, 100, 0, 255]), (PASS_THROUGH, [188, 146, 0, 255])] {
            let mode = mode.to_be_bytes();
            let layers = [
                // (The group has a copy of its content, which is not used.)
                sample((100, 70), &[1, 2, 3, 255], &[(29, &[]), (33, &half), (7, &mode)]),
                sample((100, 70), &GREEN, &[(30, &path(&[0, 0]))]),
                sample((100, 70), &[9, 9, 9, 255], &[(30, &path(&[0, 1]))]),
                sample((100, 70), &RED, &[]),
            ];
            assert_eq!(at(&open(&PLAIN, &layers), 70, 20), want);
        }
        // A hidden group hides what is in it.
        let layers = [
            sample((100, 70), &GREEN, &[(29, &[]), (8, &[0; 4])]),
            sample((100, 70), &GREEN, &[(30, &path(&[0, 0]))]),
            sample((100, 70), &RED, &[]),
        ];
        assert_eq!(at(&open(&PLAIN, &layers), 70, 20), RED);
    }

    #[test]
    fn other_colours_and_depths() {
        let grey = open(&File { base: 1, ..PLAIN }, &[sample((100, 70), &[77], &[])]);
        assert_eq!(at(&grey, 3, 3), [77, 77, 77, 255]);
        let table = [&2u32.to_be_bytes()[..], &[1, 2, 3, 40, 50, 60]].concat();
        let few = File { base: 2, properties: vec![(1, table)], ..PLAIN };
        assert_eq!(at(&open(&few, &[sample((100, 70), &[1, 255], &[])]), 3, 3), [40, 50, 60, 255]);
        // 16 bits, once in the old order of the bytes.
        for (version, pixel) in
            [(10, [0x34, 0x12, 0, 0x80, 0xFF, 0xFF]), (12, [0x12, 0x34, 0x80, 0, 0xFF, 0xFF])]
        {
            let image = open(&File { version, code: 250, ..PLAIN }, &[sample((100, 70), &pixel, &[])]);
            assert_eq!(image.as_rgb16().unwrap().get_pixel(9, 9).0, [0x1234, 0x8000, 0xFFFF]);
        }
        // Amounts of light: a quarter is a bright grey.
        let light = |code, bytes: Vec<u8>| {
            let image =
                open(&File { version: 14, code, ..PLAIN }, &[sample((100, 70), &bytes.repeat(3), &[])]);
            at(&image, 9, 9)[0]
        };
        assert_eq!(light(600, 0.25f32.to_be_bytes().to_vec()), 137);
        assert_eq!(light(500, vec![0x34, 0]), 137);
        assert_eq!(light(700, 0.25f64.to_be_bytes().to_vec()), 137);
        assert_eq!(light(650, 0.25f32.to_be_bytes().to_vec()), 64);
    }

    #[test]
    fn the_profile() {
        let icc = [&[0; 16][..], b"RGB ", &[7; 9]].concat();
        let mut note = Vec::new();
        for (name, data) in [(&b"other\0"[..], &b"x"[..]), (b"icc-profile\0", &icc)] {
            number(&mut note, name.len());
            note.extend(name);
            number(&mut note, 1);
            number(&mut note, data.len());
            note.extend(data);
        }
        let of = File { properties: vec![(21, note)], ..PLAIN };
        let picture = crate::read(&mut Cursor::new(file(&of, &[sample((100, 70), &RED, &[])]))).unwrap();
        assert_eq!(picture.profile, Some(icc));
    }

    #[test]
    fn damaged_files_are_errors() {
        let good = file(&PLAIN, &[sample((100, 70), &RED, &[])]);
        // (The last bytes are the end of the layer, before them come its pixels.)
        for length in (0..good.len()).step_by(3) {
            let _ = crate::read(&mut Cursor::new(&good[..length]));
        }
        assert!(crate::read(&mut Cursor::new(&good[..60])).is_err());
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0xFF;
            let _ = crate::read(&mut Cursor::new(&bad));
        }
    }
}
