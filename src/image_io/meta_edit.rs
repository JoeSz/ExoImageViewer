// Removing the position or all metadata from an image file, and setting artist / copyright (round 2, task 21), in
// JPEG, PNG, WebP and TIFF files. The pixels are not touched, the colour profile (ICC) always stays.
//
// The position can be in more places than the EXIF block: in the XMP text next to it (DJI drones, Lightroom), in a
// second picture or a video hidden behind the image (motion photos, HDR), in blocks of single makers. All of them
// are looked at. Where a position cannot be cut out cleanly, the whole block goes and `Edited::extras_dropped` says
// so. Names of towns typed in by hand (IPTC / XMP "city") are no position and stay.

use std::io::Read;

use img_parts::jpeg::{markers, Jpeg};
use img_parts::png::{Png, PngChunk};
use img_parts::riff::{RiffChunk, RiffContent};
use img_parts::webp::{WebP, CHUNK_VP8X, CHUNK_XMP};
use img_parts::{Bytes, ImageEXIF};
use serde::{Deserialize, Serialize};

use super::exif_write::{Tiff, TAG_ARTIST, TAG_COPYRIGHT, TAG_EXIF_IFD, TAG_GPS_IFD, TAG_XMP, TAG_XP_AUTHOR};
use super::metadata::exif_orientation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Clean {
    #[default]
    Keep,
    /// Only the position.
    Gps,
    /// Everything but the colour profile (and the orientation, if the image needs it to be shown upright).
    All,
}

/// What to do; first `clean`, then the two texts are set.
#[derive(Debug, Clone, Copy, Default)]
pub struct MetaEdit<'a> {
    pub clean: Clean,
    pub artist: Option<&'a str>,
    pub copyright: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum MetaError {
    #[error("the metadata of this file format cannot be changed")]
    Unsupported,
    #[error("the metadata is damaged and cannot be changed")]
    Damaged,
    #[error("the metadata does not fit into the file")]
    TooLarge,
}

#[derive(Debug)]
pub struct Edited {
    pub data: Vec<u8>,
    /// Something was removed as a whole because a position was in it (XMP text, motion photo video, HDR data ...).
    pub extras_dropped: bool,
}

pub fn edit_metadata(data: &[u8], edit: &MetaEdit) -> Result<Edited, MetaError> {
    let writes = edit.artist.is_some() || edit.copyright.is_some();
    if edit.clean == Clean::Keep && !writes {
        return Ok(Edited { data: data.to_vec(), extras_dropped: false });
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        edit_jpeg(data, edit)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        edit_png(data, edit)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        edit_webp(data, edit)
    } else if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        edit_tiff(data, edit)
    } else {
        // BMP and ICO hold no metadata; a GIF only seldom (XMP), that one cannot be changed here.
        let gif = data.starts_with(b"GIF8");
        let nothing_in_it =
            data.starts_with(b"BM") || data.starts_with(&[0, 0, 1, 0]) || (gif && !gif_has_text(data));
        if nothing_in_it && !writes {
            Ok(Edited { data: data.to_vec(), extras_dropped: false })
        } else {
            Err(MetaError::Unsupported)
        }
    }
}

/// True if a GIF holds a comment or application data (XMP) besides the one that makes it repeat. Also for a damaged one.
fn gif_has_text(data: &[u8]) -> bool {
    let walk = || -> Option<bool> {
        let table = |flags: u8| if flags & 0x80 != 0 { 3usize << ((flags & 7) + 1) } else { 0 };
        let mut at = 13 + table(*data.get(10)?);
        loop {
            match *data.get(at)? {
                0x3B => return Some(false),
                0x2C => at += 11 + table(*data.get(at + 9)?),
                0x21 => {
                    let label = *data.get(at + 1)?;
                    let repeat =
                        data.get(at + 3..at + 14).is_some_and(|n| n == b"NETSCAPE2.0" || n == b"ANIMEXTS1.0");
                    if label == 0xFE || label == 0x01 || (label == 0xFF && !repeat) {
                        return Some(true);
                    }
                    at += 2;
                }
                _ => return None,
            }
            // The data blocks: length, bytes ... until length 0.
            loop {
                let len = usize::from(*data.get(at)?);
                at += 1 + len;
                if len == 0 {
                    break;
                }
            }
        }
    };
    walk().unwrap_or(true)
}

/// What is hidden behind the image of a JPEG file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegExtras {
    None,
    /// Only a video (motion photo).
    Video,
    /// A second picture (HDR data, 3D), perhaps with a video.
    Other,
}

pub fn jpeg_extras(data: &[u8]) -> JpegExtras {
    let Some(end) = jpeg_end(data) else { return JpegExtras::None };
    let extras = &data[end..];
    if contains(extras, &[0xFF, 0xD8, 0xFF]) {
        JpegExtras::Other
    } else if contains(extras, b"ftyp") {
        JpegExtras::Video
    } else {
        JpegExtras::None
    }
}

fn contains(data: &[u8], what: &[u8]) -> bool {
    data.windows(what.len()).any(|w| w == what)
}

/// The new EXIF block for JPEG, PNG and WebP (None: no block).
fn edit_exif(old: Option<&[u8]>, edit: &MetaEdit, dropped: &mut bool) -> Result<Option<Vec<u8>>, MetaError> {
    let mut tiff = match (edit.clean, old) {
        (_, None) => None,
        (Clean::Keep, Some(old)) => Some(Tiff::parse(old).ok_or(MetaError::Damaged)?),
        (Clean::Gps, Some(old)) => {
            let cleaned = Tiff::parse(old).and_then(|mut t| t.remove(|tag| tag == TAG_GPS_IFD).map(|_| t));
            // Unreadable: nobody knows what is in it, so it goes.
            *dropped |= cleaned.is_none();
            cleaned
        }
        (Clean::All, Some(old)) => match exif_orientation(old) {
            // Without it the photo would lie on its side.
            Some(turned @ 2..=8) => {
                let mut tiff = Tiff::empty();
                tiff.set_orientation(turned).ok_or(MetaError::Damaged)?;
                Some(tiff)
            }
            _ => None,
        },
    };
    if edit.artist.is_some() || edit.copyright.is_some() {
        let tiff = tiff.get_or_insert_with(Tiff::empty);
        set_texts(tiff, edit).ok_or(MetaError::Damaged)?;
    }
    Ok(tiff.map(Tiff::into_data))
}

fn set_texts(tiff: &mut Tiff, edit: &MetaEdit) -> Option<()> {
    if let Some(artist) = edit.artist {
        tiff.remove(|tag| tag == TAG_XP_AUTHOR)?;
        tiff.set_text(TAG_ARTIST, artist)?;
    }
    if let Some(copyright) = edit.copyright {
        tiff.set_text(TAG_COPYRIGHT, copyright)?;
    }
    Some(())
}

// ---------------------------------------------------------------------------------------------------------------
// JPEG

pub const XMP_HEAD: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_MORE_HEAD: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
const EXIF_HEAD: &[u8] = b"Exif\0\0";
const ICC_HEAD: &[u8] = b"ICC_PROFILE\0";
pub const MPF_HEAD: &[u8] = b"MPF\0";

fn edit_jpeg(data: &[u8], edit: &MetaEdit) -> Result<Edited, MetaError> {
    let mut dropped = false;
    let mut data = data;
    // Behind the image: a second picture (HDR, 3D) or a video (motion photo), each with its own metadata.
    let mut without_extras = edit.clean == Clean::All;
    let end = jpeg_end(data).unwrap_or(data.len());
    if edit.clean != Clean::Keep && end < data.len() {
        let extras = &data[end..];
        let suspicious = [EXIF_HEAD, b"ftyp", b":GPS", b":Gps"].iter().any(|sign| contains(extras, sign));
        without_extras |= suspicious;
        if without_extras {
            dropped = suspicious;
            data = &data[..end];
        }
    }
    let mut jpeg = Jpeg::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    let exif = edit_exif(jpeg.exif().as_deref(), edit, &mut dropped)?;

    let is_app = |marker: u8| (markers::APP0..=markers::APP15).contains(&marker);
    match edit.clean {
        Clean::Keep => {}
        Clean::All => jpeg.segments_mut().retain(|s| {
            let c = s.contents();
            match s.marker() {
                // APP14 "Adobe" says how the colours are stored: without it they would be wrong.
                markers::APP0 => c.starts_with(b"JFIF\0"),
                markers::APP2 => c.starts_with(ICC_HEAD),
                markers::APP14 => c.starts_with(b"Adobe"),
                markers::COM => false,
                marker => !is_app(marker),
            }
        }),
        Clean::Gps => {
            let more: Vec<u8> = jpeg
                .segments()
                .iter()
                .filter(|s| s.marker() == markers::APP1 && s.contents().starts_with(XMP_MORE_HEAD))
                // Head, 32 bytes id, 4 bytes length, 4 bytes position, then a part of the text.
                .flat_map(|s| s.contents().get(XMP_MORE_HEAD.len() + 40..).unwrap_or_default().to_vec())
                .collect();
            let more_has_gps = !matches!(clean_xmp(&more), Xmp::Same);
            dropped |= more_has_gps;
            let mut kept = Vec::new();
            for segment in jpeg.segments_mut().drain(..) {
                let c = segment.contents().clone();
                let marker = segment.marker();
                if marker == markers::APP1 && c.starts_with(XMP_HEAD) {
                    match clean_xmp(&c[XMP_HEAD.len()..]) {
                        Xmp::Same => kept.push(segment),
                        Xmp::Cleaned(text) => {
                            let contents = [XMP_HEAD, text.as_bytes()].concat();
                            kept.push(img_parts::jpeg::JpegSegment::new_with_contents(
                                marker,
                                contents.into(),
                            ));
                        }
                        Xmp::Drop => dropped = true,
                        Xmp::Only => {}
                    }
                    continue;
                }
                let standard = c.starts_with(EXIF_HEAD)
                    || c.starts_with(ICC_HEAD)
                    || c.starts_with(MPF_HEAD)
                    || matches!(marker, markers::APP0 | markers::APP13 | markers::APP14);
                let gone = (c.starts_with(XMP_MORE_HEAD) && more_has_gps)
                    || (c.starts_with(MPF_HEAD) && without_extras)
                    // A maker's own block (GoPro ...).
                    || (is_app(marker) && !standard && !c.starts_with(XMP_MORE_HEAD) && contains(&c, b"GPS"));
                if gone {
                    dropped = true;
                } else {
                    kept.push(segment);
                }
            }
            *jpeg.segments_mut() = kept;
        }
    }
    let wanted = exif.is_some();
    jpeg.set_exif(exif.map(Bytes::from));
    // A JPEG block holds at most 64 KB; the crate leaves out what does not fit.
    if wanted && jpeg.exif().is_none() {
        return Err(MetaError::TooLarge);
    }
    Ok(Edited { data: jpeg.encoder().bytes().to_vec(), extras_dropped: dropped })
}

/// Where the (first) image of a JPEG file ends; None if it has no end mark.
pub fn jpeg_end(data: &[u8]) -> Option<usize> {
    let mut at = 2;
    loop {
        if *data.get(at)? != 0xFF {
            return None;
        }
        let marker = *data.get(at + 1)?;
        match marker {
            0xFF => at += 1, // fill byte
            0xD9 => return Some(at + 2),
            0x01 | 0xD0..=0xD8 => at += 2,
            _ => {
                let len = usize::from(u16::from_be_bytes([*data.get(at + 2)?, *data.get(at + 3)?]));
                at += 2 + len;
                if marker == 0xDA {
                    // Compressed pixels up to the next real mark (FF 00 and the restart marks belong to them).
                    while !(*data.get(at)? == 0xFF && !matches!(*data.get(at + 1)?, 0x00 | 0xD0..=0xD7)) {
                        at += 1;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// PNG

fn edit_png(data: &[u8], edit: &MetaEdit) -> Result<Edited, MetaError> {
    let mut dropped = false;
    let mut png = Png::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    let exif = edit_exif(png.exif().as_deref(), edit, &mut dropped)?;
    let mut kept = Vec::new();
    for chunk in png.chunks_mut().drain(..) {
        let kind = chunk.kind();
        let text = matches!(&kind, b"tEXt" | b"zTXt" | b"iTXt");
        match edit.clean {
            Clean::All if text || matches!(&kind, b"tIME" | b"eXIf") => {}
            Clean::Gps if text => match clean_png_text(&kind, chunk.contents()) {
                Xmp::Same => kept.push(chunk),
                Xmp::Cleaned(text) => {
                    // Written back without compression: "keyword 0 0 0 (language) 0 (translated keyword) 0 text".
                    let contents = [b"XML:com.adobe.xmp\0\0\0\0\0", text.as_bytes()].concat();
                    kept.push(PngChunk::new(*b"iTXt", contents.into()));
                }
                Xmp::Drop => dropped = true,
                Xmp::Only => {}
            },
            _ => kept.push(chunk),
        }
    }
    *png.chunks_mut() = kept;
    png.set_exif(exif.map(Bytes::from));
    Ok(Edited { data: png.encoder().bytes().to_vec(), extras_dropped: dropped })
}

/// A PNG text block: XMP is cleaned; an EXIF block written as text (ImageMagick) goes as a whole.
fn clean_png_text(kind: &[u8; 4], contents: &[u8]) -> Xmp {
    let Some(end) = contents.iter().position(|b| *b == 0) else { return Xmp::Same };
    let (keyword, rest) = (&contents[..end], &contents[end + 1..]);
    if [&b"Raw profile type exif"[..], b"Raw profile type APP1", b"Raw profile type xmp"].contains(&keyword) {
        return Xmp::Drop;
    }
    // ImageMagick writes every EXIF field as a text of its own ("exif:GPSLatitude").
    if String::from_utf8_lossy(keyword).to_ascii_lowercase().contains("gps") {
        return Xmp::Only;
    }
    if ![&b"XML:com.adobe.xmp"[..], b"xmp", b"XMP"].contains(&keyword) {
        return Xmp::Same;
    }
    // XMP in one of the simpler text blocks: not standard, seldom.
    if kind != b"iTXt" {
        let mut text = Vec::new();
        let plain = match kind {
            b"zTXt" => rest.get(1..).and_then(|z| {
                flate2::read::ZlibDecoder::new(z).take(16 << 20).read_to_end(&mut text).ok().map(|_| text)
            }),
            _ => Some(rest.to_vec()),
        };
        return match plain.map(|text| clean_xmp(&text)) {
            Some(Xmp::Same) => Xmp::Same,
            _ => Xmp::Drop,
        };
    }
    // compressed?, method, language 0, translated keyword 0, text
    let text = rest.get(2..).and_then(|r| {
        let language = r.iter().position(|b| *b == 0)?;
        let translated = r[language + 1..].iter().position(|b| *b == 0)?;
        Some(&r[language + 1 + translated + 1..])
    });
    let Some(text) = text else { return Xmp::Drop };
    if rest[0] == 0 {
        return clean_xmp(text);
    }
    let mut plain = Vec::new();
    // XMP is small; the limit is for files made to fill the memory.
    match flate2::read::ZlibDecoder::new(text).take(16 << 20).read_to_end(&mut plain) {
        Ok(_) => clean_xmp(&plain),
        Err(_) => Xmp::Drop,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// WebP

fn edit_webp(data: &[u8], edit: &MetaEdit) -> Result<Edited, MetaError> {
    let mut dropped = false;
    let mut webp = WebP::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    let old = webp.exif();
    // An EXIF block without the usual start is not recognised as one: treated as unreadable.
    let unknown = old.is_none() && webp.has_chunk(img_parts::webp::CHUNK_EXIF);
    if unknown && edit.clean == Clean::Keep {
        return Err(MetaError::Damaged);
    }
    dropped |= unknown && edit.clean == Clean::Gps;
    let exif = edit_exif(old.as_deref(), edit, &mut dropped)?;
    let xmp = webp.chunk_by_id(CHUNK_XMP).and_then(|c| c.content().data()).cloned();
    if let Some(xmp) = xmp {
        let new = match edit.clean {
            Clean::Keep => Some(None),
            Clean::All => None,
            Clean::Gps => match clean_xmp(&xmp) {
                Xmp::Same => Some(None),
                Xmp::Cleaned(text) => Some(Some(text)),
                Xmp::Only => None,
                Xmp::Drop => {
                    dropped = true;
                    None
                }
            },
        };
        match new {
            Some(None) => {}
            Some(Some(text)) => {
                webp.remove_chunks_by_id(CHUNK_XMP);
                let content = RiffContent::Data(text.into_bytes().into());
                webp.chunks_mut().push(RiffChunk::new(CHUNK_XMP, content));
            }
            None => {
                webp.remove_chunks_by_id(CHUNK_XMP);
                // The header says which blocks there are; the crate keeps the XMP bit as it was.
                let head = webp.chunks_mut().iter_mut().find(|c| c.id() == CHUNK_VP8X);
                if let Some(RiffContent::Data(head)) = head.map(RiffChunk::content_mut) {
                    let mut bytes = head.to_vec();
                    if let Some(flags) = bytes.first_mut() {
                        *flags &= !0b0000_0100;
                    }
                    *head = bytes.into();
                }
            }
        }
    }
    if edit.clean != Clean::Keep || exif.is_some() {
        webp.set_exif(exif.map(Bytes::from));
    }
    Ok(Edited { data: webp.encoder().bytes().to_vec(), extras_dropped: dropped })
}

// ---------------------------------------------------------------------------------------------------------------
// TIFF

/// The fields of a TIFF file that describe the picture and not how it is stored.
fn is_descriptive_tag(tag: u16) -> bool {
    matches!(
        tag,
        // document name, description, maker, model
        0x010D | 0x010E | 0x010F | 0x0110
        // page name, software, date, artist, host computer
        | 0x011D | 0x0131 | 0x0132 | TAG_ARTIST | 0x013C
        // XMP, copyright, IPTC, Photoshop
        | TAG_XMP | TAG_COPYRIGHT | 0x83BB | 0x8649
        | TAG_EXIF_IFD | TAG_GPS_IFD
        // Windows: title, comment, author, keywords, subject
        | 0x9C9B..=0x9C9F
    )
}

/// GeoTIFF: which place on earth the picture shows (maps, aerial photos).
fn is_geo_tag(tag: u16) -> bool {
    matches!(tag, 33550 | 33920 | 33922 | 34264 | 34735 | 34736 | 34737)
}

fn edit_tiff(data: &[u8], edit: &MetaEdit) -> Result<Edited, MetaError> {
    let mut dropped = false;
    let mut tiff = Tiff::parse(data).ok_or(MetaError::Damaged)?;
    match edit.clean {
        Clean::Keep => {}
        Clean::All => {
            tiff.remove(|tag| is_descriptive_tag(tag) || is_geo_tag(tag)).ok_or(MetaError::Damaged)?
        }
        Clean::Gps => {
            tiff.remove(|tag| tag == TAG_GPS_IFD || is_geo_tag(tag)).ok_or(MetaError::Damaged)?;
            for range in tiff.value_ranges(TAG_XMP) {
                let text = tiff.bytes_mut(range);
                match clean_xmp(text) {
                    Xmp::Same => {}
                    Xmp::Cleaned(new) if new.len() <= text.len() => {
                        // In the old place, the rest filled with spaces (XMP allows them at the end).
                        text.fill(b' ');
                        text[..new.len()].copy_from_slice(new.as_bytes());
                    }
                    _ => {
                        dropped = true;
                        tiff.remove(|tag| tag == TAG_XMP).ok_or(MetaError::Damaged)?;
                        break;
                    }
                }
            }
        }
    }
    set_texts(&mut tiff, edit).ok_or(MetaError::Damaged)?;
    Ok(Edited { data: tiff.into_data(), extras_dropped: dropped })
}

// ---------------------------------------------------------------------------------------------------------------
// XMP

#[derive(Debug, PartialEq, Eq)]
enum Xmp {
    /// No position in it.
    Same,
    Cleaned(String),
    /// There is a position in it that cannot be cut out.
    Drop,
    /// Nothing but a position: goes without anything else being lost.
    Only,
}

/// Cuts every property whose name starts with "GPS" (exif:GPSLatitude, drone-dji:GpsLatitude ...) out of the XMP
/// text, as attribute (name="...") or as element (<name>...</name>).
fn clean_xmp(xmp: &[u8]) -> Xmp {
    let Ok(text) = std::str::from_utf8(xmp) else {
        // UTF-16 or damaged: look for the letters without the zeros between them.
        let letters: Vec<u8> = xmp.iter().copied().filter(|b| *b != 0).collect();
        return if letters.to_ascii_lowercase().windows(4).any(|w| w == b":gps") {
            Xmp::Drop
        } else {
            Xmp::Same
        };
    };
    let mut text = text.to_string();
    let mut changed = false;
    // ASCII lower case keeps every position.
    while let Some(colon) = text.to_ascii_lowercase().find(":gps") {
        let Some(range) = xmp_property(&text, colon) else { return Xmp::Drop };
        text.replace_range(range, "");
        changed = true;
    }
    if changed {
        Xmp::Cleaned(text)
    } else {
        Xmp::Same
    }
}

/// The whole property around the ":" of its name.
fn xmp_property(text: &str, colon: usize) -> Option<std::ops::Range<usize>> {
    let name_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let start = text[..colon].char_indices().rev().take_while(|(_, c)| name_char(*c)).last()?.0;
    let end = colon + 1 + text[colon + 1..].find(|c| !name_char(c))?;
    let name = &text[start..end];
    let before = text[..start].chars().next_back()?;
    if before == '<' {
        let tag_end = end + text[end..].find('>')?;
        if text[..tag_end].ends_with('/') {
            return Some(start - 1..tag_end + 1);
        }
        let close = format!("</{name}");
        let close_at = tag_end + text[tag_end..].find(&close)?;
        return Some(start - 1..close_at + text[close_at..].find('>')? + 1);
    }
    if before.is_whitespace() {
        let rest = text[end..].trim_start();
        let rest = rest.strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let value = text.len() - rest.len() + 1;
        let value_end = value + text[value..].find(quote)?;
        return Some(start - before.len_utf8()..value_end + 1);
    }
    None
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::image_io::{embed_metadata, Metadata};
    use exif::experimental::Writer;
    use exif::{Context, Field, In, Rational, Reader, Tag, Value};
    use image::ImageFormat;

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
        let img = image::DynamicImage::ImageRgb8(crate::test_fixtures::red_corner_image(64, 48));
        img.write_to(&mut out, format).unwrap();
        // embed_metadata would set the orientation to 1, so the EXIF block goes in directly.
        let icc = Metadata { icc: Some(b"a colour profile".to_vec()), ..Default::default() };
        let with_icc = embed_metadata(out.into_inner(), &icc);
        let mut image = img_parts::DynImage::from_bytes(with_icc.into()).unwrap().unwrap();
        image.set_exif(Some(camera_exif(orientation, orientation.is_multiple_of(2)).into()));
        image.encoder().bytes().to_vec()
    }

    const FORMATS: [ImageFormat; 3] = [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP];

    fn read(data: &[u8]) -> Option<exif::Exif> {
        Reader::new().read_from_container(&mut std::io::Cursor::new(data)).ok()
    }

    fn text_of(data: &[u8], tag: Tag) -> Option<String> {
        let exif = read(data)?;
        let Value::Ascii(parts) = &exif.get_field(tag, In::PRIMARY)?.value else { return None };
        Some(String::from_utf8(parts[0].clone()).unwrap())
    }

    fn icc_of(data: &[u8]) -> Option<Vec<u8>> {
        use img_parts::ImageICC;
        let image = img_parts::DynImage::from_bytes(data.to_vec().into()).unwrap().unwrap();
        image.icc_profile().map(|b| b.to_vec())
    }

    fn pixels(data: &[u8]) -> image::RgbImage {
        image::load_from_memory(data).unwrap().to_rgb8()
    }

    fn clean(data: &[u8], clean: Clean) -> Edited {
        edit_metadata(data, &MetaEdit { clean, ..MetaEdit::default() }).unwrap()
    }

    #[test]
    fn remove_gps_keeps_camera_tags() {
        for format in FORMATS {
            for orientation in [1, 6] {
                let file = camera_file(format, orientation);
                assert!(read(&file).unwrap().get_field(Tag::GPSLatitude, In::PRIMARY).is_some());
                let out = clean(&file, Clean::Gps);
                assert!(!out.extras_dropped);
                let exif = read(&out.data).unwrap();
                assert!(exif.fields().all(|f| f.tag.context() != Context::Gps), "{format:?}");
                assert_eq!(text_of(&out.data, Tag::Model).as_deref(), Some("Model Seven"));
                assert_eq!(text_of(&out.data, Tag::DateTimeOriginal).as_deref(), Some("2019:08:07 06:05:04"));
                let note = &exif.get_field(Tag::MakerNote, In::PRIMARY).unwrap().value;
                assert!(matches!(note, Value::Undefined(b, _) if b == b"maker note bytes"));
                assert_eq!(icc_of(&out.data).as_deref(), Some(&b"a colour profile"[..]));
                assert_eq!(pixels(&out.data), pixels(&file));
                // Not only unlinked: 5244/100 seconds are nowhere in the block any more.
                let seconds = [5244u32.to_be_bytes(), 5244u32.to_le_bytes()];
                let block = exif.buf();
                assert!(
                    seconds.iter().all(|s| !contains(block, s)),
                    "{format:?}: the position is still in the file"
                );
            }
        }
    }

    #[test]
    fn remove_all_keeps_icc() {
        for format in FORMATS {
            let file = camera_file(format, 1);
            let out = clean(&file, Clean::All).data;
            assert!(read(&out).is_none(), "{format:?}");
            assert!(!contains(&out, b"Model Seven"));
            assert_eq!(icc_of(&out).as_deref(), Some(&b"a colour profile"[..]));
            assert_eq!(pixels(&out), pixels(&file));
            // A photo that needs its orientation keeps this one field.
            let turned = clean(&camera_file(format, 6), Clean::All).data;
            let exif = read(&turned).unwrap();
            assert_eq!(exif.fields().count(), 1, "{format:?}");
            assert_eq!(exif.get_field(Tag::Orientation, In::PRIMARY).unwrap().value.get_uint(0), Some(6));
        }
    }

    #[test]
    fn set_artist_copyright_roundtrip() {
        for format in FORMATS {
            let edit = MetaEdit {
                clean: Clean::Keep,
                artist: Some("Őze Ágnes"),
                copyright: Some("© 2026 Őze Ágnes"),
            };
            let file = camera_file(format, 6);
            // A second time: the old texts are replaced, not doubled.
            let once =
                edit_metadata(&file, &MetaEdit { artist: Some("somebody else"), ..edit }).unwrap().data;
            let out = edit_metadata(&once, &edit).unwrap().data;
            assert_eq!(text_of(&out, Tag::Artist).as_deref(), Some("Őze Ágnes"), "{format:?}");
            assert_eq!(text_of(&out, Tag::Copyright).as_deref(), Some("© 2026 Őze Ágnes"));
            assert_eq!(text_of(&out, Tag::Model).as_deref(), Some("Model Seven"));
            assert!(!contains(&out, b"somebody else"));
            let exif = read(&out).unwrap();
            assert!(exif.get_field(Tag(Context::Tiff, 0x9C9D), In::PRIMARY).is_none(), "Windows' old author");
            assert!(exif.get_field(Tag::GPSLatitude, In::PRIMARY).is_some());
            assert_eq!(pixels(&out), pixels(&file));

            // A file without any metadata, and "remove all" together with a new copyright.
            let mut plain = std::io::Cursor::new(Vec::new());
            image::RgbImage::new(9, 7).write_to(&mut plain, format).unwrap();
            for (file, clean) in [(plain.into_inner(), Clean::Keep), (file, Clean::All)] {
                let out = edit_metadata(&file, &MetaEdit { clean, ..edit }).unwrap().data;
                assert_eq!(text_of(&out, Tag::Artist).as_deref(), Some("Őze Ágnes"));
                assert_eq!(text_of(&out, Tag::Model), None);
                assert_eq!(pixels(&out), pixels(&file));
            }
        }
    }

    #[test]
    fn tiff_file_in_place() {
        let mut file = std::io::Cursor::new(Vec::new());
        let img = crate::test_fixtures::red_corner_image(64, 48);
        img.write_to(&mut file, ImageFormat::Tiff).unwrap();
        let file = file.into_inner();
        let edit = MetaEdit { artist: Some("Őze Ágnes"), copyright: Some("ÁÉ"), ..MetaEdit::default() };
        let out = edit_metadata(&file, &edit).unwrap().data;
        assert_eq!(text_of(&out, Tag::Artist).as_deref(), Some("Őze Ágnes"));
        assert_eq!(pixels(&out), img);
        let cleaned = clean(&out, Clean::All).data;
        assert_eq!(text_of(&cleaned, Tag::Artist), None);
        assert!(!contains(&cleaned, "Ágnes".as_bytes()));
        assert_eq!(pixels(&cleaned), img);
    }

    #[test]
    fn other_formats() {
        let mut gif = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(3, 3).write_to(&mut gif, ImageFormat::Gif).unwrap();
        let gif = gif.into_inner();
        assert_eq!(clean(&gif, Clean::Gps).data, gif);
        let edit = MetaEdit { artist: Some("x"), ..MetaEdit::default() };
        assert_eq!(edit_metadata(&gif, &edit).unwrap_err(), MetaError::Unsupported);
        let gps = MetaEdit { clean: Clean::Gps, ..MetaEdit::default() };
        assert_eq!(edit_metadata(b"no image", &gps).unwrap_err(), MetaError::Unsupported);
    }

    const XMP_TEXT: &str = "<x:xmpmeta><rdf:Description rdf:about=\"\" exif:GPSLatitude=\"47,29.87N\"\n \
         drone-dji:GpsLongitude = '19.04' xmp:Rating=\"5\"><exif:GPSAltitude>120/1</exif:GPSAltitude>\
         <exif:GPSTrack/><dc:title>Város</dc:title></rdf:Description></x:xmpmeta>";
    const XMP_CLEAN: &str = "<x:xmpmeta><rdf:Description rdf:about=\"\"\n xmp:Rating=\"5\">\
         <dc:title>Város</dc:title></rdf:Description></x:xmpmeta>";

    #[test]
    fn xmp_text_cleaned() {
        assert_eq!(clean_xmp(XMP_TEXT.as_bytes()), Xmp::Cleaned(XMP_CLEAN.into()));
        assert_eq!(clean_xmp(XMP_CLEAN.as_bytes()), Xmp::Same);
        assert_eq!(clean_xmp(b""), Xmp::Same);
        // Not a property, or cut off in the middle: better all of it gone than a position left.
        for odd in ["<a>x:GPS 47.5</a>", "<exif:GPSLatitude>47", " exif:GPSLatitude=\"47", ":gps"] {
            assert_eq!(clean_xmp(odd.as_bytes()), Xmp::Drop, "{odd}");
        }
        let utf16: Vec<u8> = XMP_TEXT.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(clean_xmp(&[&[0xFF, 0xFE], utf16.as_slice()].concat()), Xmp::Drop);
    }

    #[test]
    fn xmp_gps_removed_from_files() {
        // JPEG
        let mut jpeg = Jpeg::from_bytes(camera_file(ImageFormat::Jpeg, 1).into()).unwrap();
        let app1 = |head: &[u8], text: &str| {
            let contents = [head, text.as_bytes()].concat();
            img_parts::jpeg::JpegSegment::new_with_contents(markers::APP1, contents.into())
        };
        jpeg.segments_mut().insert(1, app1(XMP_HEAD, XMP_TEXT));
        let out = clean(&jpeg.encoder().bytes(), Clean::Gps);
        assert!(!out.extras_dropped);
        assert!(contains(&out.data, XMP_CLEAN.as_bytes()));

        // PNG: plain and compressed text
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut z, XMP_TEXT.as_bytes()).unwrap();
        for tail in [
            [b"\0\0\0\0", XMP_TEXT.as_bytes()].concat(),
            [b"\x01\0\0\0".to_vec(), z.finish().unwrap()].concat(),
        ] {
            let mut png = Png::from_bytes(camera_file(ImageFormat::Png, 1).into()).unwrap();
            let contents = [b"XML:com.adobe.xmp\0", tail.as_slice()].concat();
            png.chunks_mut().insert(1, PngChunk::new(*b"iTXt", contents.into()));
            let raw =
                PngChunk::new(*b"tEXt", Bytes::from_static(b"Raw profile type exif\0\nexif\n 12\n4578"));
            let plain = clean(&png.clone().encoder().bytes(), Clean::Gps);
            assert!(!plain.extras_dropped && contains(&plain.data, XMP_CLEAN.as_bytes()));
            png.chunks_mut().insert(1, raw);
            let out = clean(&png.encoder().bytes(), Clean::Gps);
            assert!(out.extras_dropped && !contains(&out.data, b"Raw profile"));
            image::load_from_memory(&out.data).unwrap();
        }

        // WebP: the block and its bit in the header
        let mut webp = WebP::from_bytes(camera_file(ImageFormat::WebP, 1).into()).unwrap();
        let block = RiffContent::Data(Bytes::from_static(XMP_TEXT.as_bytes()));
        webp.chunks_mut().push(RiffChunk::new(CHUNK_XMP, block));
        let file = webp.encoder().bytes();
        let out = clean(&file, Clean::Gps);
        assert!(contains(&out.data, XMP_CLEAN.as_bytes()));
        let out = WebP::from_bytes(clean(&file, Clean::All).data.into()).unwrap();
        assert!(!out.has_chunk(CHUNK_XMP));
        let head = out.chunk_by_id(CHUNK_VP8X).unwrap().content().data().unwrap();
        assert_eq!(head[0] & 0b1100, 0, "no EXIF and no XMP in the header");
    }

    #[test]
    fn hidden_extras_of_a_jpeg() {
        let photo = camera_file(ImageFormat::Jpeg, 1);
        assert_eq!(jpeg_end(&photo), Some(photo.len()));
        // A motion photo: a video behind the image.
        let motion = [photo.as_slice(), b"\0\0\0\x18ftypmp42 video with a position"].concat();
        assert_eq!(jpeg_end(&motion), Some(photo.len()));
        let out = clean(&motion, Clean::Gps);
        assert!(out.extras_dropped && !contains(&out.data, b"ftyp"));
        assert_eq!(pixels(&out.data), pixels(&photo));
        // Something harmless stays, and nothing is lost when only the artist is set.
        let harmless = [photo.as_slice(), b"just some bytes"].concat();
        assert!(clean(&harmless, Clean::Gps).data.ends_with(b"just some bytes"));
        let edit = MetaEdit { artist: Some("me"), ..MetaEdit::default() };
        assert!(edit_metadata(&motion, &edit).unwrap().data.ends_with(b"video with a position"));
        assert!(!contains(&clean(&harmless, Clean::All).data, b"just some bytes"));
    }

    #[test]
    fn position_as_single_png_texts() {
        // As ImageMagick writes them.
        let mut png = Png::from_bytes(camera_file(ImageFormat::Png, 1).into()).unwrap();
        for text in [
            &b"exif:GPSLatitude\x0047/1, 29/1"[..],
            b"exif:Model\0Model Seven",
            b"xmp\0<a exif:GPSAltitude=\"5\"/>",
        ] {
            png.chunks_mut().insert(1, PngChunk::new(*b"tEXt", Bytes::copy_from_slice(text)));
        }
        let out = clean(&png.encoder().bytes(), Clean::Gps).data;
        assert!(!contains(&out, b"GPSLatitude") && !contains(&out, b"GPSAltitude"));
        assert!(contains(&out, b"exif:Model"));
    }

    #[test]
    fn gif_with_a_comment() {
        let mut gif = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(3, 3).write_to(&mut gif, ImageFormat::Gif).unwrap();
        let gif = gif.into_inner();
        assert!(!gif_has_text(&gif));
        let end = gif.len() - 1;
        let comment = [&gif[..end], b"\x21\xFE\x05hello\0", &gif[end..]].concat();
        assert!(gif_has_text(&comment) && gif_has_text(&gif[..end]));
        let all = MetaEdit { clean: Clean::All, ..MetaEdit::default() };
        assert_eq!(edit_metadata(&comment, &all).unwrap_err(), MetaError::Unsupported);
    }

    #[test]
    fn damaged_exif() {
        let mut jpeg = Jpeg::from_bytes(camera_file(ImageFormat::Jpeg, 1).into()).unwrap();
        jpeg.set_exif(Some(Bytes::from_static(b"II*\0\xff\xff\xff\0 47.4979 19.0402")));
        let file = jpeg.encoder().bytes();
        let out = clean(&file, Clean::Gps);
        assert!(out.extras_dropped && !contains(&out.data, b"47.4979"));
        let edit = MetaEdit { artist: Some("me"), ..MetaEdit::default() };
        assert_eq!(edit_metadata(&file, &edit).unwrap_err(), MetaError::Damaged);
        // Cut off anywhere, or with a changed byte: an answer, never a crash.
        let block = camera_exif(6, true);
        for i in 0..block.len() {
            let mut broken = block.clone();
            broken[i] ^= 0xFF;
            for exif in [&block[..i], &broken] {
                for clean in [Clean::Keep, Clean::Gps, Clean::All] {
                    let edit = MetaEdit { clean, artist: Some("somebody"), copyright: None };
                    let _ = edit_exif(Some(exif), &edit, &mut false);
                }
            }
        }
    }
}
