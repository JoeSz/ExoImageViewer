// Krita (.kra) and OpenRaster (.ora): a zip archive with the layers, and with the finished picture as "mergedimage.png".

use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};

use image::codecs::png::PngDecoder;
use image::{DynamicImage, ImageDecoder};

use crate::{damaged, fits, Error, Kind, Picture};

const PICTURE: &str = "mergedimage.png";
/// Larger parts are not unpacked.
const LARGEST: u64 = 2 << 30;
/// The end of an archive: 22 bytes and a comment.
const LONGEST_END: u64 = 22 + 65_535;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The first part of such an archive is not packed and says what it is.
pub fn kind(head: &[u8]) -> Option<Kind> {
    if !head.starts_with(b"PK\x03\x04") || head.get(30..38)? != b"mimetype" {
        return None;
    }
    let text = head.get(38 + usize::from(u16_at(head, 28)?)..)?;
    if text.starts_with(b"application/x-krita") {
        Some(Kind::Krita)
    } else if text.starts_with(b"image/openraster") {
        Some(Kind::OpenRaster)
    } else {
        None
    }
}

/// Where a part lies, its packed length, and whether it is packed.
fn find(file: &mut (impl Read + Seek), wanted: &str) -> Result<Option<(u64, u64, bool)>, Error> {
    let length = file.seek(SeekFrom::End(0))?;
    let from = length.saturating_sub(LONGEST_END);
    file.seek(SeekFrom::Start(from))?;
    let mut end = Vec::new();
    file.by_ref().take(LONGEST_END).read_to_end(&mut end)?;
    let broken = || damaged("the archive has no end");
    let at = end.windows(4).rposition(|four| four == b"PK\x05\x06").ok_or_else(broken)?;
    let (size, start) = u32_at(&end, at + 12).zip(u32_at(&end, at + 16)).ok_or_else(broken)?;
    file.seek(SeekFrom::Start(u64::from(start)))?;
    let mut list = Vec::new();
    file.by_ref().take(u64::from(size)).read_to_end(&mut list)?;
    let mut rest = &list[..];
    while rest.starts_with(b"PK\x01\x02") {
        let number = |at| u16_at(rest, at).map(usize::from).ok_or_else(broken);
        let (name, more) = (number(28)?, number(30)? + number(32)?);
        if rest.get(46..46 + name) == Some(wanted.as_bytes()) {
            let packed = match number(10)? {
                0 => false,
                8 => true,
                _ => return Err(Error::Unsupported),
            };
            let (length, head) = u32_at(rest, 20).zip(u32_at(rest, 42)).ok_or_else(broken)?;
            // Its own head has a name and notes of its own length.
            file.seek(SeekFrom::Start(u64::from(head)))?;
            let mut own = [0; 30];
            file.read_exact(&mut own)?;
            let before =
                30 + u64::from(u16_at(&own, 26).unwrap_or(0)) + u64::from(u16_at(&own, 28).unwrap_or(0));
            return Ok(Some((u64::from(head) + before, u64::from(length), packed)));
        }
        rest = rest.get(46 + name + more..).unwrap_or_default();
    }
    Ok(None)
}

/// At most `most` bytes of the finished picture.
fn picture(file: &mut (impl Read + Seek), most: u64) -> Result<Vec<u8>, Error> {
    let (start, length, packed) = find(file, PICTURE)?.ok_or(Error::OnlyLayers)?;
    file.seek(SeekFrom::Start(start))?;
    let from = BufReader::new(file.take(length));
    let mut data = Vec::new();
    if packed {
        flate2::bufread::DeflateDecoder::new(from).take(most).read_to_end(&mut data)
    } else {
        from.take(most).read_to_end(&mut data)
    }
    .map_err(|err| damaged(&err.to_string()))?;
    Ok(data)
}

fn wrong(err: image::ImageError) -> Error {
    damaged(&err.to_string())
}

pub fn size(file: &mut (impl Read + Seek)) -> Result<(u32, u32), Error> {
    // The signature, and the first part with the size.
    let head = picture(file, 33)?;
    let side = |at| head.get(at..at + 4).and_then(|four| four.try_into().ok()).map(u32::from_be_bytes);
    match side(16).zip(side(20)) {
        Some(size) if head.starts_with(b"\x89PNG") => Ok(size),
        _ => Err(damaged("the finished picture is no PNG")),
    }
}

pub fn read(file: &mut (impl Read + Seek)) -> Result<Picture, Error> {
    let (width, height) = size(file)?;
    fits(width, height)?;
    let data = picture(file, LARGEST)?;
    let mut decoder =
        PngDecoder::with_limits(Cursor::new(data), image::Limits::no_limits()).map_err(wrong)?;
    let profile = decoder.icc_profile().ok().flatten();
    Ok(Picture { image: DynamicImage::from_decoder(decoder).map_err(wrong)?, profile })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// An archive with these parts (name, content, packed).
    pub fn archive(parts: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let (mut file, mut list) = (Vec::new(), Vec::new());
        for (name, content, packed) in parts {
            let data = if *packed {
                let mut to = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                to.write_all(content).unwrap();
                to.finish().unwrap()
            } else {
                content.to_vec()
            };
            let start = file.len() as u32;
            let mut middle = vec![20, 0, 0, 0, if *packed { 8 } else { 0 }, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            middle.extend((data.len() as u32).to_le_bytes());
            middle.extend((content.len() as u32).to_le_bytes());
            middle.extend((name.len() as u16).to_le_bytes());
            file.extend(b"PK\x03\x04");
            file.extend(&middle);
            file.extend([0, 0]);
            file.extend(name.as_bytes());
            file.extend(&data);
            list.extend(b"PK\x01\x02\x14\0");
            list.extend(&middle);
            list.extend([0; 12]);
            list.extend(start.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let start = file.len() as u32;
        file.extend(&list);
        file.extend(b"PK\x05\x06\0\0\0\0\0\0\0\0");
        file.extend((list.len() as u32).to_le_bytes());
        file.extend(start.to_le_bytes());
        file.extend([0, 0]);
        file
    }

    fn png() -> Vec<u8> {
        let mut data = Cursor::new(Vec::new());
        let image = image::RgbaImage::from_fn(5, 3, |x, y| image::Rgba([x as u8 * 40, y as u8 * 80, 7, 200]));
        image.write_to(&mut data, image::ImageFormat::Png).unwrap();
        data.into_inner()
    }

    #[test]
    fn the_finished_picture() {
        let png = png();
        for (mime, kind, packed) in
            [("application/x-krita", Kind::Krita, true), ("image/openraster", Kind::OpenRaster, false)]
        {
            let file = archive(&[
                ("mimetype", mime.as_bytes(), false),
                ("maindoc.xml", b"<DOC/>", true),
                ("mergedimage.png", &png, packed),
            ]);
            assert_eq!(crate::kind(&file[..file.len().min(crate::HEAD)]), Some(kind));
            assert_eq!(crate::size(&mut Cursor::new(&file)).unwrap(), (5, 3));
            let picture = crate::read(&mut Cursor::new(&file)).unwrap();
            assert_eq!(picture.image.as_rgba8().unwrap().get_pixel(4, 2).0, [160, 160, 7, 200]);
            for length in (0..file.len()).step_by(7) {
                assert!(crate::read(&mut Cursor::new(&file[..length])).is_err(), "{length}");
            }
        }
    }

    #[test]
    fn other_archives_are_nothing_for_us() {
        let book = archive(&[("mimetype", b"application/epub+zip", false)]);
        let office = archive(&[("[Content_Types].xml", b"<Types/>", true)]);
        assert_eq!((kind(&book), kind(&office)), (None, None));
        let empty = archive(&[("mimetype", b"application/x-krita", false)]);
        assert!(matches!(crate::read(&mut Cursor::new(empty)), Err(Error::OnlyLayers)));
    }
}
