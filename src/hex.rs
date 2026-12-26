// The bytes of a file, without its window (round 4, task 48): reading a few of them, finding the parts of an image
// file (header, EXIF, colour profile, picture data ...) and searching. Only what is asked for is read, so a file of
// several gigabytes needs no more memory than a small one. Nothing is ever written.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Bytes in one line of the view.
pub const PER_ROW: u64 = 16;
/// More parts than these are not listed.
const MOST_PARTS: usize = 2000;
/// Read at once while searching.
const PIECE: usize = 1 << 20;

/// What a part of a file is for; the number is its colour in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Structure = 0,
    Exif = 1,
    Notes = 2,
    Profile = 3,
    Preview = 4,
    Picture = 5,
    /// Behind the end of the picture: a video, more pictures, anything.
    Behind = 6,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// As the file format calls it ("APP1", "IDAT").
    pub name: String,
    pub kind: Kind,
    pub start: u64,
    pub len: u64,
    /// So many of the same kind, one after the other, are one part here.
    pub count: u32,
}

pub struct HexFile {
    file: File,
    pub len: u64,
}

impl HexFile {
    pub fn open(path: &Path) -> io::Result<HexFile> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(HexFile { file, len })
    }

    /// The bytes from `start` on, fewer at the end of the file.
    pub fn read(&mut self, start: u64, count: usize) -> io::Result<Vec<u8>> {
        let mut data = Vec::with_capacity(count);
        self.file.seek(SeekFrom::Start(start))?;
        (&mut self.file).take(count as u64).read_to_end(&mut data)?;
        Ok(data)
    }
}

/// "FF D8 FF" (with room for every byte, so that the columns stay in place).
pub fn hex_text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
}

/// Letters as they are, a point for everything else.
pub fn plain_text(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| if (0x20..0x7F).contains(&byte) { char::from(byte) } else { '.' }).collect()
}

/// A typed address: "1A0" or "0x1a0".
pub fn parse_address(typed: &str) -> Option<u64> {
    let typed = typed.trim();
    let digits = typed.strip_prefix("0x").or_else(|| typed.strip_prefix("0X")).unwrap_or(typed);
    u64::from_str_radix(digits, 16).ok()
}

/// Typed bytes: "FF D8", "ffd8", "FF, D8".
pub fn parse_bytes(typed: &str) -> Option<Vec<u8>> {
    let digits: Vec<u32> = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .map(|c| c.to_digit(16))
        .collect::<Option<_>>()?;
    let (pairs, rest) = digits.as_chunks::<2>();
    (rest.is_empty() && !pairs.is_empty()).then(|| pairs.iter().map(|[a, b]| (a * 16 + b) as u8).collect())
}

/// Where `wanted` is found next from `from` on; behind the end of the file it goes on at the start. `any_case`: big
/// and small letters (a to z) are the same. `stop` is asked now and then.
pub fn find(
    file: &mut HexFile,
    from: u64,
    wanted: &[u8],
    any_case: bool,
    stop: &dyn Fn() -> bool,
) -> io::Result<Option<u64>> {
    if wanted.is_empty() || wanted.len() as u64 > file.len {
        return Ok(None);
    }
    let from = from.min(file.len);
    // The second round ends where a match could have begun before `from`.
    let rounds = [(from, file.len), (0, (from + wanted.len() as u64 - 1).min(file.len))];
    for (mut at, end) in rounds {
        while at + wanted.len() as u64 <= end {
            if stop() {
                return Ok(None);
            }
            let count = (PIECE + wanted.len() - 1).min((end - at) as usize);
            let data = file.read(at, count)?;
            if let Some(found) = position(&data, wanted, any_case) {
                return Ok(Some(at + found as u64));
            }
            if data.len() < count {
                break;
            }
            at += PIECE as u64;
        }
    }
    Ok(None)
}

fn position(data: &[u8], wanted: &[u8], any_case: bool) -> Option<usize> {
    let first = wanted[0];
    let (small, big) =
        if any_case { (first.to_ascii_lowercase(), first.to_ascii_uppercase()) } else { (first, first) };
    let last = data.len().checked_sub(wanted.len())?;
    (0..=last).find(|&i| {
        (data[i] == small || data[i] == big) && {
            let here = &data[i..i + wanted.len()];
            if any_case {
                here.eq_ignore_ascii_case(wanted)
            } else {
                here == wanted
            }
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------
// The parts of a file

struct Parts {
    list: Vec<Part>,
    /// Of the file: a damaged one may tell of more than there is.
    end: u64,
}

impl Parts {
    fn add(&mut self, name: &str, kind: Kind, start: u64, len: u64) {
        let len = len.min(self.end.saturating_sub(start));
        if len == 0 {
            return;
        }
        if let Some(last) = self.list.last_mut() {
            if last.name == name && last.kind == kind && last.start + last.len == start {
                last.len += len;
                last.count += 1;
                return;
            }
        }
        if self.list.len() < MOST_PARTS {
            self.list.push(Part { name: name.to_string(), kind, start, len, count: 1 });
        }
    }
}

/// The parts of a JPEG, PNG, WebP, BMP or HEIC / AVIF / MP4 like file; empty for others. What was found before a
/// damaged place is still told.
pub fn parts(path: &Path) -> io::Result<Vec<Part>> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut file = BufReader::with_capacity(1 << 16, file);
    let mut head = Vec::new();
    (&mut file).take(32).read_to_end(&mut head)?;
    file.rewind()?;
    let mut parts = Parts { list: Vec::new(), end: len };
    let _ = match head.as_slice() {
        [0xFF, 0xD8, 0xFF, ..] => jpeg(&mut file, len, &mut parts),
        [0x89, b'P', b'N', b'G', ..] => png(&mut file, len, &mut parts),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => webp(&mut file, len, &mut parts),
        [b'B', b'M', ..] => bmp(&head, len, &mut parts),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [0, 0, 0, 12, b'J', b'X', b'L', b' ', ..] => {
            boxes(&mut file, 0, len, 0, &mut parts)
        }
        _ => None,
    };
    Ok(parts.list)
}

fn bytes<const N: usize>(file: &mut impl Read) -> Option<[u8; N]> {
    let mut data = [0; N];
    file.read_exact(&mut data).ok()?;
    Some(data)
}

fn jpeg(file: &mut BufReader<File>, len: u64, parts: &mut Parts) -> Option<()> {
    parts.add("SOI", Kind::Structure, 0, 2);
    let mut at = 2;
    file.seek(SeekFrom::Start(at)).ok()?;
    loop {
        let [mark, code] = bytes(file)?;
        if mark != 0xFF {
            return None;
        }
        match code {
            // Filling before a marker.
            0xFF => {
                file.seek_relative(-1).ok()?;
                at += 1;
                continue;
            }
            0xD9 => {
                parts.add("EOI", Kind::Structure, at, 2);
                parts.add("+", Kind::Behind, at + 2, len.saturating_sub(at + 2));
                return Some(());
            }
            0x01 | 0xD0..=0xD7 => {
                at += 2;
                continue;
            }
            _ => {}
        }
        let size = u64::from(u16::from_be_bytes(bytes(file)?));
        let whole = (2 + size).min(len - at);
        let mut start = Vec::new();
        file.by_ref().take(size.checked_sub(2)?.min(40)).read_to_end(&mut start).ok()?;
        let name = match code {
            0xE0..=0xEF => format!("APP{}", code - 0xE0),
            0xDB => "DQT".into(),
            0xC4 => "DHT".into(),
            0xDA => "SOS".into(),
            0xDD => "DRI".into(),
            0xFE => "COM".into(),
            0xC0..=0xCF => format!("SOF{}", code - 0xC0),
            _ => format!("{code:02X}"),
        };
        let kind = match code {
            0xE1 if start.starts_with(b"Exif\0") => Kind::Exif,
            0xE1 if start.starts_with(b"http://ns.adobe.com/") => Kind::Notes,
            0xE2 if start.starts_with(b"ICC_PROFILE\0") => Kind::Profile,
            0xED | 0xFE => Kind::Notes,
            _ => Kind::Structure,
        };
        if kind == Kind::Exif {
            exif_with_preview(file, &name, at, whole, parts)?;
        } else {
            parts.add(&name, kind, at, whole);
        }
        at += whole;
        file.seek(SeekFrom::Start(at)).ok()?;
        if code == 0xDA {
            let size = until_marker(file)?;
            parts.add("SOS", Kind::Picture, at, size);
            at += size;
            file.seek(SeekFrom::Start(at)).ok()?;
        }
    }
}

/// The small picture for overviews is a JPEG of its own at the end of the EXIF part.
fn exif_with_preview(
    file: &mut BufReader<File>,
    name: &str,
    at: u64,
    len: u64,
    parts: &mut Parts,
) -> Option<()> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut data = Vec::new();
    file.take(len).read_to_end(&mut data).ok()?;
    let exif = match position(&data, &[0xFF, 0xD8, 0xFF], false) {
        Some(preview) => preview as u64,
        None => len,
    };
    parts.add(name, Kind::Exif, at, exif);
    parts.add(name, Kind::Preview, at + exif, len - exif);
    Some(())
}

/// Bytes of picture data up to the next marker (or the end of the file).
fn until_marker(file: &mut BufReader<File>) -> Option<u64> {
    let (mut count, mut after_ff) = (0u64, false);
    loop {
        let data = io::BufRead::fill_buf(file).ok()?;
        if data.is_empty() {
            return Some(count);
        }
        for (i, &byte) in data.iter().enumerate() {
            // FF 00 is a byte of the picture, FF D0 to D7 are marks inside of it.
            if after_ff && !matches!(byte, 0 | 0xD0..=0xD7 | 0xFF) {
                return Some(count + i as u64 - 1);
            }
            after_ff = byte == 0xFF;
        }
        let read = data.len();
        count += read as u64;
        io::BufRead::consume(file, read);
    }
}

fn png(file: &mut BufReader<File>, len: u64, parts: &mut Parts) -> Option<()> {
    parts.add("PNG", Kind::Structure, 0, 8);
    let mut at = 8;
    while at < len {
        file.seek(SeekFrom::Start(at)).ok()?;
        let size = u64::from(u32::from_be_bytes(bytes(file)?));
        let name: [u8; 4] = bytes(file)?;
        let kind = match &name {
            b"IDAT" | b"fdAT" => Kind::Picture,
            b"eXIf" => Kind::Exif,
            b"iTXt" | b"tEXt" | b"zTXt" => Kind::Notes,
            b"iCCP" => Kind::Profile,
            _ => Kind::Structure,
        };
        parts.add(&plain_text(&name), kind, at, (size + 12).min(len - at));
        at += size + 12;
        if &name == b"IEND" {
            parts.add("+", Kind::Behind, at, len.saturating_sub(at));
            break;
        }
    }
    Some(())
}

fn webp(file: &mut BufReader<File>, len: u64, parts: &mut Parts) -> Option<()> {
    let [_, _, _, _, a, b, c, d] = bytes(file)?;
    let end = (u64::from(u32::from_le_bytes([a, b, c, d])) + 8).min(len);
    parts.add("RIFF", Kind::Structure, 0, 12);
    let mut at = 12;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at)).ok()?;
        let name: [u8; 4] = bytes(file)?;
        let size = u64::from(u32::from_le_bytes(bytes(file)?));
        let kind = match &name {
            b"VP8 " | b"VP8L" | b"ALPH" | b"ANMF" => Kind::Picture,
            b"EXIF" => Kind::Exif,
            b"XMP " => Kind::Notes,
            b"ICCP" => Kind::Profile,
            _ => Kind::Structure,
        };
        let whole = 8 + size + size % 2;
        parts.add(plain_text(&name).trim_end(), kind, at, whole.min(end - at));
        at += whole;
    }
    parts.add("+", Kind::Behind, end, len - end);
    Some(())
}

fn bmp(head: &[u8], len: u64, parts: &mut Parts) -> Option<()> {
    let data = u64::from(u32::from_le_bytes(head.get(10..14)?.try_into().ok()?)).min(len);
    parts.add("BMP", Kind::Structure, 0, data);
    parts.add("BMP", Kind::Picture, data, len - data);
    Some(())
}

/// HEIC, AVIF, JPEG XL, CR3 and films are made of boxes, some with further boxes inside.
fn boxes(file: &mut BufReader<File>, start: u64, end: u64, depth: u8, parts: &mut Parts) -> Option<()> {
    let mut at = start;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at)).ok()?;
        let short = u32::from_be_bytes(bytes(file)?);
        let name: [u8; 4] = bytes(file)?;
        let (size, head) = match short {
            0 => (end - at, 8),
            1 => (u64::from_be_bytes(bytes(file)?), 16),
            _ => (u64::from(short), 8),
        };
        if size < head {
            return None;
        }
        let size = size.min(end - at);
        let inside = match &name {
            b"meta" => Some(head + 4),
            b"moov" | b"iprp" | b"ipco" => Some(head),
            _ => None,
        };
        let kind = match &name {
            b"mdat" | b"jxlc" | b"jxlp" => Kind::Picture,
            b"Exif" => Kind::Exif,
            b"xml " => Kind::Notes,
            b"colr" => Kind::Profile,
            _ => Kind::Structure,
        };
        let text = plain_text(&name);
        match inside.filter(|inside| depth < 3 && *inside < size) {
            Some(inside) => {
                parts.add(text.trim_end(), kind, at, inside);
                boxes(file, at + inside, at + size, depth + 1, parts);
            }
            None => parts.add(text.trim_end(), kind, at, size),
        }
        at += size;
    }
    Some(())
}

/// The part an address belongs to.
pub fn part_at(parts: &[Part], address: u64) -> Option<usize> {
    let next = parts.partition_point(|part| part.start <= address);
    let index = next.checked_sub(1)?;
    (address < parts[index].start + parts[index].len).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, write_image, write_jpeg_with_orientation};
    use std::fs;

    /// The parts lie one behind the other from the first to the last byte.
    fn whole(parts: &[Part], len: u64) {
        let mut at = 0;
        for part in parts {
            assert_eq!(part.start, at, "{part:?}");
            at += part.len;
        }
        assert_eq!(at, len);
    }

    fn found(path: &Path) -> Vec<(String, Kind)> {
        let list = parts(path).unwrap();
        whole(&list, fs::metadata(path).unwrap().len());
        list.into_iter().map(|part| (part.name, part.kind)).collect()
    }

    fn has(list: &[(String, Kind)], name: &str, kind: Kind) -> bool {
        list.iter().any(|(n, k)| n == name && *k == kind)
    }

    #[test]
    fn parts_of_a_jpeg() {
        let dir = temp_dir("hex-jpeg");
        let path = dir.join("a.jpg");
        write_jpeg_with_orientation(&path, 64, 48, 6);
        let list = found(&path);
        assert_eq!(list[0], ("SOI".into(), Kind::Structure));
        assert!(has(&list, "APP1", Kind::Exif) && has(&list, "SOS", Kind::Picture), "{list:?}");
        assert_eq!(list.last().unwrap().0, "EOI");

        // A film behind the picture, and a small picture in the EXIF part.
        let mut data = fs::read(&path).unwrap();
        data.extend_from_slice(b"\0\0\0\x08ftyp");
        let exif = [b"\xFF\xE1\0\x10Exif\0\0".as_slice(), &[1, 2, 3, 0xFF, 0xD8, 0xFF, 0xD9, 0]].concat();
        data.splice(2..2, exif);
        fs::write(&path, &data).unwrap();
        let list = found(&path);
        assert_eq!(list[1..3], [("APP1".into(), Kind::Exif), ("APP1".into(), Kind::Preview)]);
        assert_eq!(*list.last().unwrap(), ("+".into(), Kind::Behind));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parts_of_other_files() {
        let dir = temp_dir("hex-other");
        for (name, part) in [("a.png", "IDAT"), ("a.webp", "VP8L"), ("a.bmp", "BMP")] {
            let path = dir.join(name);
            write_image(&path, 40, 30);
            let list = found(&path);
            let picture = list.iter().any(|(n, k)| *k == Kind::Picture && (n == part || n == "VP8"));
            assert!(picture, "{name} {list:?}");
        }
        let heic =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/exoimage-core/tests/fixtures/heic/photo.heic");
        let list = found(&heic);
        assert!(has(&list, "ftyp", Kind::Structure) && has(&list, "mdat", Kind::Picture), "{list:?}");
        fs::write(dir.join("a.txt"), "hello").unwrap();
        assert!(parts(&dir.join("a.txt")).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_files_end_the_list() {
        let dir = temp_dir("hex-damaged");
        let path = dir.join("a");
        for name in ["a.png", "a.jpg", "a.webp", "a.bmp"] {
            write_image(&dir.join(name), 40, 30);
            let data = fs::read(dir.join(name)).unwrap();
            for cut in 0..data.len().min(200) {
                fs::write(&path, &data[..cut]).unwrap();
                let list = parts(&path).unwrap();
                assert!(list.iter().all(|part| part.start + part.len <= cut as u64), "{name} {cut} {list:?}");
            }
        }
        // Boxes that say they are huge, empty, or shorter than their own head.
        for size in [0u32, 1, 4, u32::MAX] {
            fs::write(&path, [&size.to_be_bytes()[..], b"ftypheic", &[0xFF; 20]].concat()).unwrap();
            let list = parts(&path).unwrap();
            assert!(list.iter().all(|part| part.start + part.len <= 32), "{size} {list:?}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn search_goes_round_and_over_the_pieces() {
        let dir = temp_dir("hex-search");
        let path = dir.join("big");
        let mut data = vec![0u8; PIECE * 2 + 100];
        // Lies across the border of two pieces.
        data[PIECE - 2..PIECE + 3].copy_from_slice(b"Canon");
        data[10..15].copy_from_slice(b"Nikon");
        fs::write(&path, &data).unwrap();
        let mut file = HexFile::open(&path).unwrap();
        let border = PIECE as u64 - 2;
        let mut search = |from, text: &[u8], any| find(&mut file, from, text, any, &|| false).unwrap();
        assert_eq!(search(0, b"Canon", false), Some(border));
        assert_eq!(search(0, b"canon", false), None);
        assert_eq!(search(0, b"cAnon", true), Some(border));
        assert_eq!(search(border, b"Canon", false), Some(border));
        // Behind it: from the start again.
        assert_eq!(search(border + 1, b"Canon", false), Some(border));
        assert_eq!(search(PIECE as u64 * 2, b"Nikon", false), Some(10));
        assert_eq!(search(0, b"", false), None);
        assert_eq!(find(&mut file, 0, b"Canon", false, &|| true).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn typed_and_shown() {
        assert_eq!(parse_address(" 0x1a0 "), Some(0x1A0));
        assert_eq!(parse_address("1A0"), Some(0x1A0));
        assert_eq!(parse_address("xyz"), None);
        assert_eq!(parse_bytes("FF d8, ff"), Some(vec![0xFF, 0xD8, 0xFF]));
        assert_eq!(parse_bytes("FFD"), None);
        assert_eq!(parse_bytes("GG"), None);
        assert_eq!(parse_bytes(" "), None);
        assert_eq!(hex_text(&[0, 0xAB]), "00 AB");
        assert_eq!(plain_text(b"A\0\xFFz"), "A..z");
        let part = |start, len| Part { name: "A".into(), kind: Kind::Exif, start, len, count: 1 };
        let list = [part(0, 4), part(6, 2)];
        assert_eq!([0, 3, 4, 6, 8].map(|at| part_at(&list, at)), [Some(0), Some(0), None, Some(1), None]);
    }
}
