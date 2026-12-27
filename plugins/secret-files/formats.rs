//! What a file is, by its content and never by its name.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    WebpLossless,
    WebpLossy,
    WebpAnimated,
    Jpeg,
    Bmp,
    Tiff,
    Gif,
    Mp3,
    Mp4,
}

impl Format {
    /// Of the file that is written.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            _ => "webp",
        }
    }

    /// Pictures whose pixels can carry something in a file of this kind, as they are or as a PNG file.
    pub fn becomes(self) -> Option<Format> {
        match self {
            Format::Bmp | Format::Tiff | Format::Gif => Some(Format::Png),
            _ => None,
        }
    }
}

pub fn of(path: &Path) -> Option<Format> {
    let mut file = File::open(path).ok()?;
    let mut head = Vec::new();
    file.by_ref().take(8192).read_to_end(&mut head).ok()?;
    let at = |from: usize, what: &[u8]| head.get(from..from + what.len()) == Some(what);
    Some(if at(0, b"\x89PNG\r\n\x1a\n") {
        Format::Png
    } else if at(0, b"\xFF\xD8\xFF") {
        Format::Jpeg
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        return webp(&mut file);
    } else if at(0, b"BM") {
        Format::Bmp
    } else if at(0, b"II*\0") || at(0, b"MM\0*") {
        Format::Tiff
    } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
        Format::Gif
    } else if at(4, b"ftyp") {
        let picture = [b"heic", b"heix", b"hevc", b"hevx", b"mif1", b"msf1", b"avif", b"avis"];
        if picture.iter().any(|brand| at(8, *brand)) {
            return None;
        }
        Format::Mp4
    } else if at(0, b"ID3") || two_frames(&head) {
        Format::Mp3
    } else {
        return None;
    })
}

fn webp(file: &mut File) -> Option<Format> {
    let mut at = 12;
    loop {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0; 9];
        file.read_exact(&mut head).ok()?;
        match &head[..4] {
            b"VP8X" if head[8] & 2 != 0 => return Some(Format::WebpAnimated),
            b"VP8L" => return Some(Format::WebpLossless),
            b"VP8 " => return Some(Format::WebpLossy),
            _ => {}
        }
        let size = u64::from(u32::from_le_bytes(head[4..8].try_into().ok()?));
        at += 8 + size + (size & 1);
    }
}

/// An MP3 file without a tag: two heads of frames, one after the other. (Two bytes at the start of a text can look like one.)
fn two_frames(data: &[u8]) -> bool {
    frame_length(data).and_then(|length| data.get(length..)).and_then(frame_length).is_some()
}

fn frame_length(data: &[u8]) -> Option<usize> {
    let head = data.first_chunk::<4>()?;
    if head[0] != 0xFF || head[1] & 0xE0 != 0xE0 {
        return None;
    }
    let (version, layer) = (head[1] >> 3 & 3, 4 - usize::from(head[1] >> 1 & 3));
    let (rate, frequency, padding) =
        (usize::from(head[2] >> 4), usize::from(head[2] >> 2 & 3), usize::from(head[2] >> 1 & 1));
    if version == 1 || layer == 4 || rate == 0 || rate == 15 || frequency == 3 {
        return None;
    }
    let first = version == 3;
    let rates: [usize; 14] = match (first, layer) {
        (true, 1) => [32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
        (true, 2) => [32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        (true, _) => [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
        (false, 1) => [32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
        (false, _) => [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    };
    let per_second = [44100, 48000, 32000][frequency]
        / if first {
            1
        } else if version == 2 {
            2
        } else {
            4
        };
    let bits = rates[rate - 1] * 1000;
    Some(if layer == 1 {
        (12 * bits / per_second + padding) * 4
    } else {
        (if first || layer == 2 { 144 } else { 72 }) * bits / per_second + padding
    })
}
