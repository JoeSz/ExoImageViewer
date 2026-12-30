// EXIF, ICC profile, XMP and IPTC of an image file: read from the original, put back into the saved file (JPEG, PNG,
// WebP, TIFF).
// The pixels are saved upright, so the EXIF orientation is set to 1 ("as stored").

use std::path::Path;

use img_parts::{Bytes, DynImage, ImageEXIF, ImageICC};

use super::exif_write::Tiff;
use super::notes;
use super::{special_format, FileFormat, LayeredKind};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    /// The TIFF structure of the EXIF block (without the "Exif\0\0" prefix of JPEG).
    pub exif: Option<Vec<u8>>,
    pub icc: Option<Vec<u8>>,
    /// Title, description, tags ... without what is only right for the old file.
    pub xmp: Option<String>,
    pub iptc: Option<Vec<u8>>,
}

/// The EXIF data of any file that can have them, for looking things up.
pub fn read_exif(path: &Path) -> Option<exif::Exif> {
    let reader = exif::Reader::new();
    match special_format(path) {
        Ok(Some(FileFormat::Jxl)) => return reader.read_raw(super::jxl::exif(path)?).ok(),
        Ok(Some(FileFormat::Heic | FileFormat::Avif)) => {
            return reader.read_raw(super::heic::exif(path)?).ok();
        }
        Ok(Some(FileFormat::Raw)) => return reader.read_raw(crate::raw::exif(path)?).ok(),
        Ok(Some(FileFormat::Layered(LayeredKind::Photoshop))) => {
            return reader.read_raw(super::layers::notes(path)?.exif?).ok();
        }
        _ => {}
    }
    reader.read_from_container(&mut std::io::BufReader::new(super::opened::open(path).ok()?)).ok()
}

/// EXIF, ICC, XMP and IPTC of a JPEG, PNG or WebP file; of a JPEG XL, HEIC, AVIF or RAW file without the ICC profile
/// (their pixels are read as sRGB); empty for other formats or unreadable files.
pub fn read_metadata(path: &Path) -> Metadata {
    let (xmp, iptc) = notes::carried(path);
    Metadata { xmp, iptc, ..exif_and_icc(path) }
}

fn exif_and_icc(path: &Path) -> Metadata {
    match special_format(path) {
        Ok(Some(FileFormat::Jxl)) => return Metadata { exif: super::jxl::exif(path), ..Default::default() },
        Ok(Some(FileFormat::Heic | FileFormat::Avif)) => {
            return Metadata { exif: super::heic::exif(path), ..Default::default() };
        }
        Ok(Some(FileFormat::Raw)) => return Metadata { exif: crate::raw::exif(path), ..Default::default() },
        Ok(Some(FileFormat::Layered(LayeredKind::Photoshop))) => {
            let notes = super::layers::notes(path).unwrap_or_default();
            return Metadata { exif: notes.exif, icc: notes.icc, ..Default::default() };
        }
        _ => {}
    }
    let Ok(data) = super::opened::read(path) else { return Metadata::default() };
    if is_tiff(&data) {
        // The EXIF data of a TIFF file are spread over it; only the colour profile is taken.
        use image::ImageDecoder;
        let decoder = image::codecs::tiff::TiffDecoder::new(std::io::Cursor::new(&data));
        let icc = decoder.ok().and_then(|mut d| d.icc_profile().ok().flatten());
        return Metadata { icc, ..Default::default() };
    }
    match DynImage::from_bytes(Bytes::from(data)) {
        Ok(Some(image)) => Metadata {
            exif: image.exif().map(|b| b.to_vec()),
            icc: image.icc_profile().map(|b| b.to_vec()),
            ..Default::default()
        },
        _ => Metadata::default(),
    }
}

/// Puts the metadata into an encoded JPEG / PNG / WebP file (EXIF orientation set to 1). Other formats come back
/// unchanged.
pub fn embed_metadata(encoded: Vec<u8>, meta: &Metadata) -> Vec<u8> {
    let mut out = embed_exif_and_icc(encoded, meta);
    // One after the other: when one does not fit, the other one is still there.
    for (xmp, iptc) in [(meta.xmp.as_deref(), None), (None, meta.iptc.as_deref())] {
        if let Some(with_it) = notes::carry(&out, xmp, iptc) {
            out = with_it;
        }
    }
    out
}

fn embed_exif_and_icc(encoded: Vec<u8>, meta: &Metadata) -> Vec<u8> {
    if meta.exif.is_none() && meta.icc.is_none() {
        return encoded;
    }
    // A profile for other colours than the new file has (CMYK from a print shop, grey) would only do harm.
    let icc = meta.icc.as_ref().filter(|icc| profile_fits(icc, &encoded));
    if is_tiff(&encoded) {
        let with_icc = icc.and_then(|icc| {
            let mut tiff = Tiff::parse(&encoded)?;
            tiff.set_icc(icc)?;
            Some(tiff.into_data())
        });
        return with_icc.unwrap_or(encoded);
    }
    let Ok(Some(mut image)) = DynImage::from_bytes(Bytes::from(encoded.clone())) else { return encoded };
    if let Some(exif) = &meta.exif {
        let mut exif = exif_with_orientation_1(exif);
        // The small preview inside shows the image as it was before.
        if let Some(mut tiff) = Tiff::parse(&exif) {
            if tiff.drop_thumbnail().is_some() {
                exif = tiff.into_data();
            }
        }
        image.set_exif(Some(Bytes::from(exif)));
    }
    if let Some(icc) = icc {
        image.set_icc_profile(Some(Bytes::from(icc.clone())));
    }
    let mut out = Vec::with_capacity(encoded.len() + 64 * 1024);
    match image.encoder().write_to(&mut out) {
        Ok(_) => out,
        Err(_) => encoded,
    }
}

fn is_tiff(data: &[u8]) -> bool {
    data.starts_with(b"II*\0") || data.starts_with(b"MM\0*")
}

/// Whether the colour profile is for the kind of colours the file holds.
fn profile_fits(icc: &[u8], file: &[u8]) -> bool {
    // PNG is the only format written in grey (colour type 0 and 4 in its first block).
    let grey = file.starts_with(b"\x89PNG") && matches!(file.get(25), Some(0 | 4));
    match icc.get(16..20) {
        Some(b"RGB ") => !grey,
        Some(b"GRAY") => grey,
        Some(b"CMYK" | b"YCCK" | b"CMY ") => false,
        _ => true,
    }
}

/// The EXIF block with the orientation tag (0x0112 in IFD0) set to 1; unchanged if there is no such tag or the
/// block is not valid.
pub fn exif_with_orientation_1(exif: &[u8]) -> Vec<u8> {
    let mut out = exif.to_vec();
    if out.len() < 8 {
        return out;
    }
    let big_endian = match &out[0..2] {
        b"MM" => true,
        b"II" => false,
        _ => return out,
    };
    let read16 = |b: &[u8], at: usize| {
        let v = [b[at], b[at + 1]];
        if big_endian {
            u16::from_be_bytes(v)
        } else {
            u16::from_le_bytes(v)
        }
    };
    let read32 = |b: &[u8], at: usize| {
        let v = [b[at], b[at + 1], b[at + 2], b[at + 3]];
        if big_endian {
            u32::from_be_bytes(v)
        } else {
            u32::from_le_bytes(v)
        }
    };
    let ifd = read32(&out, 4) as usize;
    if ifd + 2 > out.len() {
        return out;
    }
    let count = read16(&out, ifd) as usize;
    for i in 0..count {
        let entry = ifd + 2 + i * 12;
        if entry + 12 > out.len() {
            break;
        }
        if read16(&out, entry) == 0x0112 {
            // Type SHORT, one value, stored in the first two bytes of the value field.
            let one = if big_endian { 1u16.to_be_bytes() } else { 1u16.to_le_bytes() };
            out[entry + 8..entry + 10].copy_from_slice(&one);
            break;
        }
    }
    out
}

/// The EXIF orientation value (1..8) of an EXIF block, if it has one.
pub fn exif_orientation(exif: &[u8]) -> Option<u8> {
    let reader = exif::Reader::new();
    let parsed = reader.read_raw(exif.to_vec()).ok()?;
    let field = parsed.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?;
    field.value.get_uint(0).map(|v| v as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, write_jpeg_with_orientation};

    #[test]
    fn orientation_is_reset_and_metadata_moves() {
        let dir = temp_dir("meta");
        let path = dir.join("o6.jpg");
        write_jpeg_with_orientation(&path, 64, 48, 6);
        let meta = read_metadata(&path);
        let exif = meta.exif.clone().expect("the fixture has EXIF");
        assert_eq!(exif_orientation(&exif), Some(6));
        assert_eq!(exif_orientation(&exif_with_orientation_1(&exif)), Some(1));
        // Put into another JPEG: read back with orientation 1.
        let other = dir.join("plain.jpg");
        write_jpeg_with_orientation(&other, 32, 32, 1);
        let mut plain = std::fs::read(&other).unwrap();
        plain = embed_metadata(plain, &meta);
        std::fs::write(&other, &plain).unwrap();
        let back = read_metadata(&other);
        assert_eq!(back.exif.as_deref().and_then(exif_orientation), Some(1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn colour_profiles_that_fit() {
        let encode = |img: &image::DynamicImage, format| {
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, format).unwrap();
            out.into_inner()
        };
        let profile = |space: &[u8; 4]| [&[0u8; 16][..], space, b" the rest of it"].concat();
        let rgb = image::DynamicImage::new_rgb8(5, 4);
        let grey = image::DynamicImage::new_luma8(5, 4);
        let dir = temp_dir("meta-icc");
        let back = |img: &image::DynamicImage, format, icc: &Vec<u8>| {
            let meta = Metadata { icc: Some(icc.clone()), ..Default::default() };
            let file = dir.join("x");
            std::fs::write(&file, embed_metadata(encode(img, format), &meta)).unwrap();
            assert!(image::load_from_memory(&std::fs::read(&file).unwrap()).is_ok());
            read_metadata(&file).icc
        };
        use image::ImageFormat::{Jpeg, Png, Tiff};
        for format in [Jpeg, Png, Tiff] {
            assert_eq!(back(&rgb, format, &profile(b"RGB ")), Some(profile(b"RGB ")), "{format:?}");
            assert_eq!(back(&rgb, format, &profile(b"CMYK")), None, "{format:?}");
            assert_eq!(back(&rgb, format, &profile(b"GRAY")), None, "{format:?}");
        }
        assert_eq!(back(&grey, Png, &profile(b"GRAY")), Some(profile(b"GRAY")));
    }

    #[test]
    fn old_preview_is_removed() {
        use exif::experimental::Writer;
        let small = b"\xFF\xD8 the small preview \xFF\xD9";
        let field = |tag, ifd_num, value| exif::Field { tag, ifd_num, value };
        let text = |s: &str| exif::Value::Ascii(vec![s.as_bytes().to_vec()]);
        let model = field(exif::Tag::Model, exif::In::PRIMARY, text("Model Seven"));
        let note = field(exif::Tag::ImageDescription, exif::In::THUMBNAIL, text("preview text"));
        let mut writer = Writer::new();
        writer.push_field(&model);
        writer.push_field(&note);
        writer.set_jpeg(small, exif::In::THUMBNAIL);
        let mut block = std::io::Cursor::new(Vec::new());
        writer.write(&mut block, true).unwrap();
        let block = block.into_inner();
        let has = |data: &[u8], what: &[u8]| data.windows(what.len()).any(|w| w == what);
        assert!(has(&block, small));
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(4, 4).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        let out = embed_metadata(jpeg.into_inner(), &Metadata { exif: Some(block), ..Default::default() });
        assert!(!has(&out, b"small preview") && !has(&out, b"preview text"));
        let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
        assert!(exif.get_field(exif::Tag::Model, exif::In::PRIMARY).is_some());
        assert!(exif.fields().all(|f| f.ifd_num == exif::In::PRIMARY));
    }
}
