// The resolution (dots per inch) noted in an image file: how large it is printed. Only the note is changed, neither the
// pixels nor the other metadata.

use image::ImageFormat;
use img_parts::jpeg::{markers, Jpeg, JpegSegment};
use img_parts::png::{Png, PngChunk};
use img_parts::webp::{WebP, CHUNK_EXIF};
use img_parts::{Bytes, ImageEXIF};

use super::exif_write::Tiff;
use super::meta_edit::{jpeg_end, MetaError};

const JFIF: &[u8] = b"JFIF\0";

pub fn set_dpi(data: &[u8], dpi: u16) -> Result<Vec<u8>, MetaError> {
    let dpi = dpi.max(1);
    match image::guess_format(data) {
        Ok(ImageFormat::Jpeg) => jpeg(data, dpi),
        Ok(ImageFormat::Png) => png(data, dpi),
        Ok(ImageFormat::WebP) => webp(data, dpi),
        Ok(ImageFormat::Tiff) => {
            let mut tiff = Tiff::parse(data).ok_or(MetaError::Damaged)?;
            tiff.set_dpi(dpi).ok_or(MetaError::Damaged)?;
            Ok(tiff.into_data())
        }
        Ok(ImageFormat::Bmp) => bmp(data, dpi),
        _ => Err(MetaError::Unsupported),
    }
}

fn per_metre(dpi: u16) -> u32 {
    (f64::from(dpi) / 0.0254).round() as u32
}

/// An EXIF block with the resolution; None: it cannot be read.
fn exif_with(exif: &[u8], dpi: u16) -> Option<Bytes> {
    let mut tiff = Tiff::parse(exif)?;
    tiff.set_dpi(dpi)?;
    Some(tiff.into_data().into())
}

fn jpeg(data: &[u8], dpi: u16) -> Result<Vec<u8>, MetaError> {
    // What is hidden behind the image (motion photo, HDR) stays as it is.
    let (image, extras) = data.split_at(jpeg_end(data).unwrap_or(data.len()));
    let mut jpeg = Jpeg::from_bytes(Bytes::copy_from_slice(image)).map_err(|_| MetaError::Damaged)?;
    let exif = jpeg.exif().and_then(|exif| exif_with(&exif, dpi));
    let in_exif = exif.is_some();
    if in_exif {
        jpeg.set_exif(exif);
        // More than 64 KB: the crate leaves it out.
        if jpeg.exif().is_none() {
            return Err(MetaError::TooLarge);
        }
    }
    let [high, low] = dpi.to_be_bytes();
    let head = jpeg
        .segments_mut()
        .iter_mut()
        .find(|s| s.marker() == markers::APP0 && s.contents().starts_with(JFIF) && s.contents().len() >= 14);
    if let Some(head) = head {
        let mut contents = head.contents().to_vec();
        contents[7..12].copy_from_slice(&[1, high, low, high, low]);
        *head = JpegSegment::new_with_contents(markers::APP0, contents.into());
    } else if !in_exif {
        let contents = [JFIF, &[1, 1, 1, high, low, high, low, 0, 0]].concat();
        jpeg.segments_mut().insert(0, JpegSegment::new_with_contents(markers::APP0, contents.into()));
    }
    Ok([&jpeg.encoder().bytes()[..], extras].concat())
}

fn png(data: &[u8], dpi: u16) -> Result<Vec<u8>, MetaError> {
    let mut png = Png::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    if let Some(exif) = png.exif().and_then(|exif| exif_with(&exif, dpi)) {
        png.set_exif(Some(exif));
    }
    let side = per_metre(dpi).to_be_bytes();
    let contents = [&side[..], &side, &[1]].concat();
    png.chunks_mut().retain(|chunk| &chunk.kind() != b"pHYs");
    // Right after the header.
    let at = png.chunks().len().min(1);
    png.chunks_mut().insert(at, PngChunk::new(*b"pHYs", contents.into()));
    Ok(png.encoder().bytes().to_vec())
}

/// WebP knows no resolution of its own, only the one in the EXIF block.
fn webp(data: &[u8], dpi: u16) -> Result<Vec<u8>, MetaError> {
    let mut webp = WebP::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    let old = match webp.exif() {
        Some(exif) => exif.to_vec(),
        None if webp.has_chunk(CHUNK_EXIF) => return Err(MetaError::Damaged),
        None => Tiff::empty().into_data(),
    };
    webp.set_exif(Some(exif_with(&old, dpi).ok_or(MetaError::Damaged)?));
    Ok(webp.encoder().bytes().to_vec())
}

fn bmp(data: &[u8], dpi: u16) -> Result<Vec<u8>, MetaError> {
    let header = data.get(14..18).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes);
    if header < 40 || data.len() < 54 {
        return Err(MetaError::Unsupported);
    }
    let mut data = data.to_vec();
    let side = per_metre(dpi).to_le_bytes();
    data[38..42].copy_from_slice(&side);
    data[42..46].copy_from_slice(&side);
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::super::meta_edit::tests::camera_file;
    use super::*;

    fn exif_dpi(exif: Option<Bytes>) -> Option<f64> {
        Tiff::parse(&exif?)?.dpi()
    }

    #[test]
    fn dpi_in_every_format() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(9, 7, |x, y| {
            image::Rgb([x as u8 * 20, y as u8 * 30, 7])
        }));
        for format in
            [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP, ImageFormat::Tiff, ImageFormat::Bmp]
        {
            let mut data = std::io::Cursor::new(Vec::new());
            img.write_to(&mut data, format).unwrap();
            let data = data.into_inner();
            // Twice: the second value replaces the first one.
            let out = set_dpi(&set_dpi(&data, 72).unwrap(), 300).unwrap();
            let same = image::load_from_memory(&out).unwrap();
            assert_eq!(same, image::load_from_memory(&data).unwrap(), "{format:?}");
            let bytes = Bytes::copy_from_slice(&out);
            match format {
                ImageFormat::Jpeg => assert_eq!(out[13..18], [1, 1, 44, 1, 44]),
                ImageFormat::Png => {
                    let info = png::Decoder::new(std::io::Cursor::new(&out)).read_info().unwrap();
                    let dims = info.info().pixel_dims.unwrap();
                    assert_eq!((dims.xppu, dims.yppu, dims.unit), (11811, 11811, png::Unit::Meter));
                }
                ImageFormat::WebP => {
                    assert_eq!(exif_dpi(WebP::from_bytes(bytes).unwrap().exif()), Some(300.0));
                }
                ImageFormat::Tiff => assert_eq!(Tiff::parse(&out).unwrap().dpi(), Some(300.0)),
                _ => assert_eq!(out[38..42], 11811u32.to_le_bytes()),
            }
        }
        assert_eq!(set_dpi(b"GIF89a", 300), Err(MetaError::Unsupported));
    }

    #[test]
    fn camera_photo_keeps_everything_else() {
        let video = b"\0\0\0\x18ftypmp42 the video";
        let photo = [camera_file(ImageFormat::Jpeg, 6), video.to_vec()].concat();
        let out = set_dpi(&photo, 240).unwrap();
        assert!(out.ends_with(video));
        let exif = |data: &[u8]| Jpeg::from_bytes(Bytes::copy_from_slice(data)).unwrap().exif().unwrap();
        assert_eq!(exif_dpi(Some(exif(&out))), Some(240.0));
        assert_eq!(super::super::metadata::exif_orientation(&exif(&out)), Some(6));
        assert_eq!(set_dpi(&out, 240).unwrap(), out, "already right: byte by byte the same");
    }
}
