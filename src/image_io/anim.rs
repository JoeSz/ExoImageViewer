// Animations (round 3, task 34a): GIF, APNG, WebP and JPEG XL, one frame after the other. Every frame comes as the
// whole picture (what the file stores as changes is already put together) and turned the way the file says.

use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, DynamicImage, Frames, ImageFormat};

use super::load::to_load_error;
use super::{jxl, read_head, FileFormat, ImageHead, LoadError, MAX_PIXELS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationInfo {
    /// As the file says; a damaged file may have fewer.
    pub frames: usize,
    /// How many times it is played; None: for ever.
    pub plays: Option<u32>,
}

pub struct AnimationFrame {
    pub image: DynamicImage,
    pub delay: Duration,
}

pub type FrameReader = Box<dyn Iterator<Item = Result<AnimationFrame, LoadError>>>;

/// How long a frame is shown. Very short times are often only a careless "0" in the file: the browsers (and so the
/// makers of the files) take 100 ms then.
pub fn time_on_screen(delay: Duration) -> Duration {
    if delay <= Duration::from_millis(10) {
        Duration::from_millis(100)
    } else {
        delay
    }
}

/// None: a single picture (or no format with animations). Reads no pixels.
pub fn animation_info(path: &Path) -> Option<AnimationInfo> {
    let info = match super::special_format(path).ok()? {
        Some(FileFormat::Jxl) => jxl::animation(path)?,
        Some(_) => return None,
        None => {
            let mut reader = BufReader::new(File::open(path).ok()?);
            let mut start = [0u8; 12];
            reader.read_exact(&mut start).ok()?;
            reader.seek(SeekFrom::Start(0)).ok()?;
            match &start {
                [b'G', b'I', b'F', ..] => gif_info(reader)?,
                [0x89, b'P', b'N', b'G', ..] => png_info(reader)?,
                [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => webp_info(reader)?,
                _ => return None,
            }
        }
    };
    (info.frames > 1).then_some(info)
}

fn bytes<const N: usize>(reader: &mut impl Read) -> Option<[u8; N]> {
    let mut data = [0u8; N];
    reader.read_exact(&mut data).ok().map(|()| data)
}

/// The blocks up to the empty one; the first is given back.
fn gif_blocks(reader: &mut (impl BufRead + Seek)) -> Option<Vec<u8>> {
    let mut first = Vec::new();
    loop {
        let [size] = bytes(reader)?;
        if size == 0 {
            return Some(first);
        }
        if first.is_empty() {
            first = vec![0; size.into()];
            reader.read_exact(&mut first).ok()?;
        } else {
            reader.seek_relative(size.into()).ok()?;
        }
    }
}

fn gif_info(mut reader: impl BufRead + Seek) -> Option<AnimationInfo> {
    let colours = |flags: u8| if flags & 0x80 != 0 { 3i64 << ((flags & 7) + 1) } else { 0 };
    let head: [u8; 13] = bytes(&mut reader)?;
    reader.seek_relative(colours(head[10])).ok()?;
    // Without a note about it, an animation is played once.
    let mut info = AnimationInfo { frames: 0, plays: Some(1) };
    // A cut-off file has the frames up to there.
    let mut next = || -> Option<bool> {
        let [kind] = bytes(&mut reader)?;
        match kind {
            0x21 => {
                let [label] = bytes(&mut reader)?;
                if label != 0xff {
                    gif_blocks(&mut reader)?;
                    return Some(true);
                }
                let [size] = bytes(&mut reader)?;
                let mut name = vec![0; size.into()];
                reader.read_exact(&mut name).ok()?;
                let data = gif_blocks(&mut reader)?;
                if name.starts_with(b"NETSCAPE2.0") && data.len() >= 3 && data[0] == 1 {
                    // The number is how many times it is repeated after the first time.
                    let times = u32::from(u16::from_le_bytes([data[1], data[2]]));
                    info.plays = (times > 0).then_some(times + 1);
                }
            }
            0x2c => {
                let place: [u8; 9] = bytes(&mut reader)?;
                reader.seek_relative(colours(place[8]) + 1).ok()?;
                info.frames += 1;
                gif_blocks(&mut reader)?;
            }
            _ => return None,
        }
        Some(true)
    };
    while next().is_some() {}
    Some(info)
}

fn png_info(mut reader: impl BufRead + Seek) -> Option<AnimationInfo> {
    reader.seek_relative(8).ok()?;
    loop {
        let size = u32::from_be_bytes(bytes(&mut reader)?);
        match &bytes::<4>(&mut reader)? {
            b"acTL" => {
                let frames = u32::from_be_bytes(bytes(&mut reader)?) as usize;
                let plays = u32::from_be_bytes(bytes(&mut reader)?);
                return Some(AnimationInfo { frames, plays: (plays > 0).then_some(plays) });
            }
            // It has to come before the pixels.
            b"IDAT" | b"IEND" => return None,
            _ => reader.seek_relative(i64::from(size) + 4).ok()?,
        }
    }
}

fn webp_info(mut reader: impl BufRead + Seek) -> Option<AnimationInfo> {
    reader.seek_relative(12).ok()?;
    let mut info: Option<AnimationInfo> = None;
    while let Some(kind) = bytes::<4>(&mut reader) {
        let Some(size) = bytes(&mut reader).map(u32::from_le_bytes) else { break };
        let mut rest = i64::from(size) + i64::from(size % 2);
        match &kind {
            b"ANIM" if size >= 6 => {
                let data: [u8; 6] = bytes(&mut reader)?;
                rest -= 6;
                let plays = u32::from(u16::from_le_bytes([data[4], data[5]]));
                info = Some(AnimationInfo { frames: 0, plays: (plays > 0).then_some(plays) });
            }
            b"ANMF" => info.as_mut()?.frames += 1,
            _ => {}
        }
        if reader.seek_relative(rest).is_err() {
            break;
        }
    }
    info
}

/// An animated WebP file in the memory; None: it is something else. If every frame is only an opaque part of the
/// picture, some programs (and libwebp itself) do not note that the picture is transparent around it, and the decoder
/// would fill it with black: the note is put in here.
pub(super) fn animated_webp(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let start: [u8; 21] = bytes(&mut file)?;
    if !start.starts_with(b"RIFF") || &start[8..16] != b"WEBPVP8X" || start[20] & 0x02 == 0 {
        return None;
    }
    let mut data = start.to_vec();
    file.read_to_end(&mut data).ok()?;
    data[20] |= 0x10;
    Some(data)
}

/// The frames from the start. Each `next` reads one more frame from the file.
pub fn read_frames(path: &Path) -> Result<FrameReader, LoadError> {
    let ImageHead { format, orientation, width, height } = read_head(path)?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(LoadError::TooLarge { width, height });
    }
    let reader = BufReader::new(File::open(path)?);
    let frames: Frames<'static> = match format {
        FileFormat::Jxl => return jxl::read_frames(path),
        FileFormat::Known(ImageFormat::Gif) => GifDecoder::new(reader).map_err(to_load_error)?.into_frames(),
        FileFormat::Known(ImageFormat::Png) => {
            PngDecoder::new(reader).and_then(PngDecoder::apng).map_err(to_load_error)?.into_frames()
        }
        FileFormat::Known(ImageFormat::WebP) => {
            let data = animated_webp(path).ok_or(LoadError::Unsupported)?;
            WebPDecoder::new(Cursor::new(data)).map_err(to_load_error)?.into_frames()
        }
        _ => return Err(LoadError::Unsupported),
    };
    let turn = image::metadata::Orientation::from_exif(orientation)
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    Ok(Box::new(frames.map(move |frame| {
        let frame = frame.map_err(to_load_error)?;
        let delay = Duration::from(frame.delay());
        let mut image = DynamicImage::ImageRgba8(frame.into_buffer());
        image.apply_orientation(turn);
        Ok(AnimationFrame { image, delay })
    })))
}
