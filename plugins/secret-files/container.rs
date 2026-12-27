//! The whole encrypted block in one additional place of the file. It is encrypted, but who looks at how the file is built sees
//! that there is something: WebP a part "EXTR", JPEG behind the end of the picture, MP3 a field "PRIV" of the tag, MP4 a free
//! box at the end.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::examine::{kind_of, Extra};
use crate::formats::Format;
use crate::jpeg;
use crate::keys::{carrier_keys, random, Head, Key, Kind, BEFORE_PIECE, SALT};
use crate::pixels::chunks_of_png;

const OWNER: &[u8] = b"AudioData\0";
/// Parts of a WebP file.
const KNOWN_PARTS: [&[u8]; 9] =
    [b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF", b"ICCP", b"EXIF", b"XMP "];
/// Boxes of an MP4 file, without those that are free.
const KNOWN_BOXES: [&[u8; 4]; 16] = [
    b"ftyp", b"moov", b"mdat", b"wide", b"uuid", b"meta", b"moof", b"mfra", b"styp", b"sidx", b"pdin",
    b"udta", b"prft", b"emsg", b"ssix", b"jumb",
];
const USUAL_FREE: u64 = 64 * 1024;

pub fn block(password: &Key, head: &Head, piece: &[u8]) -> Vec<u8> {
    let salt: [u8; SALT] = random();
    let (key, _) = carrier_keys(password, &salt);
    [&salt[..], &head.sealed(&key), piece].concat()
}

fn read_block(password: &Key, block: &[u8]) -> Option<(Head, Vec<u8>)> {
    let head = block.get(SALT..BEFORE_PIECE)?;
    let (key, _) = carrier_keys(password, &block[..SALT]);
    let head = Head::opened(head, &key).filter(|head| head.kind == Kind::Container)?;
    let piece = block.get(BEFORE_PIECE..BEFORE_PIECE + head.piece as usize)?.to_vec();
    Some((head, piece))
}

/// So many bytes go into the additional place.
pub fn room(format: Format) -> u64 {
    match format {
        Format::Mp3 => (1 << 28) - (1 << 20),
        Format::Jpeg | Format::WebpLossless | Format::WebpLossy | Format::Mp4 => (1 << 32) - (1 << 20),
        _ => 0,
    }
}

/// Can the file take a block?
pub fn possible(path: &Path, format: Format) -> bool {
    if room(format) == 0 {
        return false;
    }
    let look = || -> Option<bool> {
        Some(match format {
            Format::Jpeg => {
                let data = fs::read(path).ok()?;
                jpeg::end(&data)? == data.len()
            }
            Format::Mp4 => {
                let boxes = boxes(path)?;
                let length = fs::metadata(path).ok()?.len();
                let last = boxes.last()?;
                last.end == length && !last.open_end && length < 1 << 32
            }
            Format::Mp3 => {
                let data = fs::read(path).ok()?;
                !data.starts_with(b"ID3") || Tag::read(&data).is_some()
            }
            _ => {
                let data = fs::read(path).ok()?;
                let parts = webp_parts(&data)?;
                let (_, from, size) = parts.last()?;
                from + size + (size & 1) == data.len()
            }
        })
    };
    look().unwrap_or(false)
}

/// Writes `from` with the block to `to` (that can be the same file).
pub fn write(from: &Path, format: Format, block: &[u8], to: &Path) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    if block.len() as u64 > room(format) {
        return Err("too much for this file".into());
    }
    if format == Format::Mp4 {
        if from != to {
            fs::copy(from, to).map_err(text)?;
        }
        let mut file = OpenOptions::new().append(true).open(to).map_err(text)?;
        file.write_all(&(8 + block.len() as u32).to_be_bytes()).map_err(text)?;
        file.write_all(b"free").map_err(text)?;
        return file.write_all(block).map_err(text);
    }
    let mut data = fs::read(from).map_err(text)?;
    match format {
        Format::Jpeg => {
            data.truncate(jpeg::end(&data).ok_or("damaged JPEG file")?);
            data.extend_from_slice(block);
        }
        Format::Mp3 => data = with_field(data, block).ok_or("unusual ID3 tag")?,
        _ => {
            data.extend_from_slice(b"EXTR");
            data.extend((block.len() as u32).to_le_bytes());
            data.extend_from_slice(block);
            data.resize(data.len().next_multiple_of(2), 0);
            let size = u32::try_from(data.len() - 8).map_err(|_| "too much for this file")?;
            data[4..8].copy_from_slice(&size.to_le_bytes());
        }
    }
    fs::write(to, data).map_err(text)
}

/// Every block in the file that this password opens.
pub fn find(path: &Path, format: Format, password: &Key) -> Vec<(Head, Vec<u8>)> {
    let look = || -> Option<Vec<(Head, Vec<u8>)>> {
        if format == Format::Mp4 {
            let mut file = File::open(path).ok()?;
            let mut found = Vec::new();
            for part in boxes(path)?.into_iter().filter(|part| !KNOWN_BOXES.contains(&&part.kind)) {
                let size = part.end - part.start;
                if size < BEFORE_PIECE as u64 || size > room(format) {
                    continue;
                }
                // The head first: a free box can be long and have nothing in it.
                let mut block = vec![0; BEFORE_PIECE];
                file.seek(SeekFrom::Start(part.start)).ok()?;
                file.read_exact(&mut block).ok()?;
                let (key, _) = carrier_keys(password, &block[..SALT]);
                if Head::opened(&block[SALT..], &key).is_some() {
                    (&mut file).take(size - BEFORE_PIECE as u64).read_to_end(&mut block).ok()?;
                    found.extend(read_block(password, &block));
                }
            }
            return Some(found);
        }
        let data = fs::read(path).ok()?;
        let places: Vec<&[u8]> = match format {
            Format::Jpeg => vec![&data[jpeg::end(&data)?..]],
            Format::Mp3 => Tag::read(&data)?.private(),
            Format::WebpLossless | Format::WebpLossy => {
                let parts = webp_parts(&data)?.into_iter().filter(|(name, ..)| !KNOWN_PARTS.contains(name));
                parts.filter_map(|(_, from, size)| data.get(from..from + size)).collect()
            }
            _ => return None,
        };
        Some(places.into_iter().filter_map(|place| read_block(password, place)).collect())
    };
    look().unwrap_or_default()
}

/// Everything in the file that no picture (or film, or song) needs.
pub fn extras(path: &Path, format: Format) -> Vec<Extra> {
    let look = || -> Option<Vec<Extra>> {
        let extra = |place, name: &[u8], data: &[u8]| Extra {
            place,
            name: String::from_utf8_lossy(name).trim_end_matches('\0').chars().take(60).collect(),
            bytes: data.len() as u64,
            kind: kind_of(data),
        };
        let mut found = Vec::new();
        if format == Format::Mp4 {
            let mut file = File::open(path).ok()?;
            for part in boxes(path)? {
                let (free, size) = (matches!(&part.kind, b"free" | b"skip"), part.end - part.start);
                // (A little free room is usual: programs leave it for the tags.)
                if KNOWN_BOXES.contains(&&part.kind) || free && size <= USUAL_FREE {
                    continue;
                }
                let mut start = Vec::new();
                file.seek(SeekFrom::Start(part.start)).ok()?;
                (&mut file).take(size.min(65536)).read_to_end(&mut start).ok()?;
                // (A free box is full of zeros if it is only free.)
                if !free || start.iter().any(|byte| *byte != 0) {
                    let place = if free { "free" } else { "part" };
                    found.push(Extra { bytes: size, ..extra(place, &part.kind, &start) });
                }
            }
            return Some(found);
        }
        let data = fs::read(path).ok()?;
        let mut behind = |end: usize| {
            // (Some zeros at the end are only there to fill it up.)
            let rest = data.get(end..).unwrap_or_default();
            if rest.iter().any(|byte| *byte != 0) {
                found.push(extra("behind", b"", rest));
            }
        };
        match format {
            Format::Jpeg => behind(jpeg::end(&data)?),
            Format::Png => {
                let known: [&[u8; 4]; 29] = [
                    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB",
                    b"cICP", b"mDCV", b"cLLI", b"tEXt", b"zTXt", b"iTXt", b"bKGD", b"hIST", b"pHYs", b"sPLT",
                    b"eXIf", b"tIME", b"acTL", b"fcTL", b"fdAT", b"oFFs", b"iDOT", b"vpAg", b"caBX",
                ];
                let mut end = 8;
                for (name, whole) in chunks_of_png(&data) {
                    end += whole.len();
                    if !known.contains(&name) {
                        found.push(extra("part", name, &whole[8..whole.len() - 4]));
                    }
                    if name == b"IEND" {
                        break;
                    }
                }
                let rest = data.get(end..).unwrap_or_default();
                if rest.iter().any(|byte| *byte != 0) {
                    found.push(extra("behind", b"", rest));
                }
            }
            Format::WebpLossless | Format::WebpLossy | Format::WebpAnimated => {
                behind(8 + u32::from_le_bytes(*data.get(4..)?.first_chunk::<4>()?) as usize);
                for (name, from, size) in webp_parts(&data)? {
                    if !KNOWN_PARTS.contains(&name) {
                        found.push(extra("part", name, data.get(from..from + size).unwrap_or_default()));
                    }
                }
            }
            Format::Gif => behind(end_of_gif(&data)?),
            Format::Bmp => behind(u32::from_le_bytes(*data.get(2..)?.first_chunk::<4>()?) as usize),
            Format::Mp3 => {
                for (name, body) in Tag::read(&data)?.fields {
                    if name == b"PRIV" || name == b"GEOB" {
                        let end = body.iter().position(|byte| *byte == 0).unwrap_or(0);
                        found.push(extra(
                            "field",
                            if name == b"PRIV" { &body[..end] } else { name },
                            &body[end..],
                        ));
                    }
                }
            }
            Format::Tiff | Format::Mp4 => {}
        }
        Some(found)
    };
    look().unwrap_or_default()
}

fn end_of_gif(data: &[u8]) -> Option<usize> {
    let table = |flags: u8| if flags & 0x80 != 0 { 3 << (flags % 8 + 1) } else { 0 };
    let mut at = 13 + table(*data.get(10)?);
    loop {
        at += match data.get(at)? {
            0x3B => return Some(at + 1),
            0x21 => 2,
            0x2C => 11 + table(*data.get(at + 9)?),
            _ => return None,
        };
        // Blocks with their length in front, the last one is empty.
        loop {
            let length = usize::from(*data.get(at)?);
            at += 1 + length;
            if length == 0 {
                break;
            }
        }
    }
}

/// Name, start and size of every part of a WebP file.
fn webp_parts(data: &[u8]) -> Option<Vec<(&[u8], usize, usize)>> {
    let number = |at: usize| Some(u32::from_le_bytes(*data.get(at..)?.first_chunk::<4>()?) as usize);
    let end = data.len().min(8 + number(4)?);
    let (mut parts, mut at) = (Vec::new(), 12);
    while at + 8 <= end {
        let size = number(at + 4)?;
        parts.push((&data[at..at + 4], at + 8, size));
        at += 8 + size + (size & 1);
    }
    Some(parts)
}

struct Mp4Box {
    kind: [u8; 4],
    /// Of the content.
    start: u64,
    end: u64,
    /// "To the end of the file".
    open_end: bool,
}

fn boxes(path: &Path) -> Option<Vec<Mp4Box>> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let (mut boxes, mut at) = (Vec::new(), 0);
    while at + 8 <= length {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0; 8];
        file.read_exact(&mut head).ok()?;
        let mut size = u64::from(u32::from_be_bytes(*head.first_chunk::<4>()?));
        let mut start = at + 8;
        let open_end = size == 0;
        if size == 1 {
            let mut long = [0; 8];
            file.read_exact(&mut long).ok()?;
            size = u64::from_be_bytes(long);
            start += 8;
        } else if open_end {
            size = length - at;
        }
        let end = at.checked_add(size)?;
        if end < start || end > length {
            break;
        }
        boxes.push(Mp4Box { kind: *head.last_chunk::<4>()?, start, end, open_end });
        at = end;
    }
    Some(boxes)
}

/// The tag at the start of an MP3 file (ID3 2.3 and 2.4).
struct Tag<'a> {
    version: u8,
    /// Name and content of the fields.
    fields: Vec<(&'a [u8], &'a [u8])>,
    /// Where the fields end, and where the tag ends.
    last: usize,
    end: usize,
}

fn seven_bits(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (size >> shift & 0x7F) as u8)
}

impl<'a> Tag<'a> {
    /// None: no tag, or one that is built in an unusual way.
    fn read(data: &'a [u8]) -> Option<Tag<'a>> {
        let head = data.first_chunk::<10>().filter(|head| head.starts_with(b"ID3"))?;
        let version = head[3];
        if !(3..=4).contains(&version) || head[5] != 0 {
            return None;
        }
        let small =
            |bytes: &[u8]| bytes.iter().fold(0usize, |size, byte| size << 7 | usize::from(byte & 0x7F));
        let end = 10 + small(&head[6..10]);
        let mut fields = Vec::new();
        let mut at = 10;
        let body = data.get(..end)?;
        while let Some(field) = body.get(at..at + 10).filter(|field| field[0] != 0) {
            let size = &field[4..8];
            let size = if version == 4 {
                small(size)
            } else {
                size.iter().fold(0, |size, byte| size << 8 | usize::from(*byte))
            };
            fields.push((&field[..4], body.get(at + 10..at + 10 + size)?));
            at += 10 + size;
        }
        Some(Tag { version, fields, last: at, end })
    }

    fn private(&self) -> Vec<&'a [u8]> {
        let content = |body: &'a [u8]| {
            let name = body.iter().position(|byte| *byte == 0)?;
            body.get(name + 1..)
        };
        self.fields
            .iter()
            .filter(|(name, _)| *name == b"PRIV")
            .filter_map(|(_, body)| content(body))
            .collect()
    }
}

/// The MP3 file with one more field in its tag.
fn with_field(mut data: Vec<u8>, block: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(b"ID3") {
        data.splice(..0, *b"ID3\x04\0\0\0\0\0\0");
    }
    let tag = Tag::read(&data)?;
    let size = OWNER.len() + block.len();
    let size_bytes = if tag.version == 4 { seven_bits(size) } else { (size as u32).to_be_bytes() };
    let field = [&b"PRIV"[..], &size_bytes, &[0, 0], OWNER, block].concat();
    let (last, length) = (tag.last, tag.end - 10 + field.len());
    if length >= 1 << 28 {
        return None;
    }
    data[6..10].copy_from_slice(&seven_bits(length));
    data.splice(last..last, field);
    Some(data)
}
