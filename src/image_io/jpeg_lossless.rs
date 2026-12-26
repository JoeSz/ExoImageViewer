// Lossless JPEG rotate / flip / crop with libjpeg-turbo: the compressed blocks are rearranged, nothing is
// decoded and encoded again, so the quality does not drop. Linux: the system's libturbojpeg; Windows: built from
// source into the exe. Elsewhere (macOS for now) `Unavailable` is returned and the caller re-encodes.
//
// The edits in the history refer to the upright image (EXIF orientation already applied). So the stored
// orientation is turned into a transform first, then the edits follow, and at the end the EXIF orientation is
// set to 1.

use crate::edit::{is_jpeg_lossless_op, EditOp};
use crate::view::Selection;
use exoimage_core::image_io::meta_edit::{jpeg_end, jpeg_extras, JpegExtras, MPF_HEAD};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum LosslessError {
    #[error("the crop is not on the JPEG block grid ({mcu_w} x {mcu_h})")]
    NotAligned { mcu_w: u32, mcu_h: u32 },
    #[error("a resize cannot be done without re-encoding")]
    NotLossless,
    #[error("lossless JPEG transforms are not available on this system")]
    Unavailable,
    #[error("libjpeg-turbo: {0}")]
    Turbo(String),
}

/// Moves the crop start back onto the block grid; width and height grow by the same amount, so the selected area
/// is still fully inside.
pub fn align_crop_to_mcu(sel: Selection, mcu_w: u32, mcu_h: u32) -> Selection {
    let x = sel.x / mcu_w * mcu_w;
    let y = sel.y / mcu_h * mcu_h;
    Selection { x, y, w: sel.w + (sel.x - x), h: sel.h + (sel.y - y) }
}

/// The ops with every crop aligned to the block grid (for the "align" answer).
pub fn align_all_crops(ops: &[EditOp], mcu_w: u32, mcu_h: u32) -> Vec<EditOp> {
    ops.iter()
        .map(|op| match op {
            EditOp::Crop(sel) => EditOp::Crop(align_crop_to_mcu(*sel, mcu_w, mcu_h)),
            other => other.clone(),
        })
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub fn transform_jpeg(jpeg: &[u8], orientation: u8, ops: &[EditOp]) -> Result<Vec<u8>, LosslessError> {
    use turbojpeg::{Transform, TransformCrop, TransformOp};

    if !ops.iter().all(is_jpeg_lossless_op) {
        return Err(LosslessError::NotLossless);
    }
    let turbo = |e: turbojpeg::Error| LosslessError::Turbo(e.to_string());
    let upright = match orientation {
        2 => Some(TransformOp::Hflip),
        3 => Some(TransformOp::Rot180),
        4 => Some(TransformOp::Vflip),
        5 => Some(TransformOp::Transpose),
        6 => Some(TransformOp::Rot90),
        7 => Some(TransformOp::Transverse),
        8 => Some(TransformOp::Rot270),
        _ => None,
    };
    let mut data = jpeg.to_vec();
    let run = |data: &[u8], transform: Transform| -> Result<Vec<u8>, LosslessError> {
        Ok(turbojpeg::transform(&transform, data).map_err(turbo)?.to_vec())
    };
    // "perfect": refuse instead of leaving odd strips at the edges when the size is not a multiple of the block.
    let perfect = |op: TransformOp| {
        let mut transform = Transform::op(op);
        transform.perfect = true;
        transform
    };
    if let Some(op) = upright {
        data = run(&data, perfect(op))?;
    }
    for op in ops {
        let transform = match *op {
            EditOp::Rotate90 => perfect(TransformOp::Rot90),
            EditOp::Rotate180 => perfect(TransformOp::Rot180),
            EditOp::Rotate270 => perfect(TransformOp::Rot270),
            EditOp::FlipH => perfect(TransformOp::Hflip),
            EditOp::FlipV => perfect(TransformOp::Vflip),
            EditOp::Crop(sel) => {
                let (mcu_w, mcu_h) = mcu_size(&data).ok_or(LosslessError::Turbo("no JPEG header".into()))?;
                if sel.x % mcu_w != 0 || sel.y % mcu_h != 0 {
                    return Err(LosslessError::NotAligned { mcu_w, mcu_h });
                }
                let crop = TransformCrop {
                    x: sel.x as usize,
                    y: sel.y as usize,
                    width: Some(sel.w as usize),
                    height: Some(sel.h as usize),
                };
                let mut transform = Transform::op(TransformOp::None);
                transform.crop = Some(crop);
                transform
            }
            EditOp::Resize { .. }
            | EditOp::CropShape(..)
            | EditOp::RotateAngle { .. }
            | EditOp::Straighten(_)
            | EditOp::Filter(_)
            | EditOp::Tone(_)
            | EditOp::Enhance(_)
            | EditOp::Text(_)
            | EditOp::Effect(_)
            | EditOp::RedEye(_)
            | EditOp::Replace(_)
            | EditOp::Draw(_)
            | EditOp::Watermark(_) => return Err(LosslessError::NotLossless),
        };
        data = run(&data, transform)?;
    }
    // The pixels are upright now: EXIF orientation 1 (the EXIF block itself was copied by libjpeg-turbo).
    let mut meta = super::Metadata::default();
    if let Ok(Some(image)) = img_parts::DynImage::from_bytes(img_parts::Bytes::from(data.clone())) {
        use img_parts::ImageEXIF;
        meta.exif = image.exif().map(|b| b.to_vec());
    }
    let mut out = super::embed_metadata(data, &meta);
    match jpeg_extras(jpeg) {
        // The video of a motion photo is found from the end of the file: it goes behind the new image.
        JpegExtras::Video => {
            if let Some(end) = jpeg_end(jpeg) {
                out.extend_from_slice(&jpeg[end..]);
            }
        }
        // A second picture (HDR data) would have to be turned too. Its table of contents would point into nothing.
        JpegExtras::Other | JpegExtras::None => {
            if let Ok(mut parts) = img_parts::jpeg::Jpeg::from_bytes(img_parts::Bytes::from(out.clone())) {
                let before = parts.segments().len();
                parts.segments_mut().retain(|s| !s.contents().starts_with(MPF_HEAD));
                if parts.segments().len() != before {
                    out = parts.encoder().bytes().to_vec();
                }
            }
        }
    }
    Ok(out)
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub fn transform_jpeg(_jpeg: &[u8], _orientation: u8, ops: &[EditOp]) -> Result<Vec<u8>, LosslessError> {
    if !ops.iter().all(is_jpeg_lossless_op) {
        return Err(LosslessError::NotLossless);
    }
    Err(LosslessError::Unavailable)
}

/// Block (MCU) size of a JPEG: 8 x 8 without chroma subsampling, 16 x 16 for the usual 4:2:0.
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub fn mcu_size(jpeg: &[u8]) -> Option<(u32, u32)> {
    let header = turbojpeg::read_header(jpeg).ok()?;
    Some((header.subsamp.mcu_width() as u32, header.subsamp.mcu_height() as u32))
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub fn mcu_size(_jpeg: &[u8]) -> Option<(u32, u32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_crop() {
        let sel = Selection { x: 3, y: 18, w: 10, h: 10 };
        assert_eq!(align_crop_to_mcu(sel, 16, 16), Selection { x: 0, y: 16, w: 13, h: 12 });
        assert_eq!(align_crop_to_mcu(Selection { x: 32, y: 0, w: 5, h: 5 }, 16, 16).x, 32);
    }

    #[test]
    fn resize_is_not_lossless() {
        let ops = [EditOp::Rotate90, EditOp::Resize { w: 10, h: 10 }];
        assert_eq!(transform_jpeg(&[], 1, &ops), Err(LosslessError::NotLossless));
    }

    #[cfg(target_os = "linux")]
    mod turbo {
        use super::super::*;
        use crate::test_fixtures::{red_corner_image, temp_dir};
        use image::DynamicImage;

        fn fixture() -> Vec<u8> {
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
                .encode_image(&red_corner_image(64, 48))
                .unwrap();
            out
        }

        fn decode(data: &[u8]) -> image::RgbImage {
            image::load_from_memory(data).unwrap().to_rgb8()
        }

        #[test]
        fn lossless_rotate_is_lossless() {
            let original = fixture();
            let mut data = original.clone();
            for _ in 0..4 {
                data = transform_jpeg(&data, 1, &[EditOp::Rotate90]).unwrap();
            }
            assert_eq!(decode(&data), decode(&original));
            let once = transform_jpeg(&original, 1, &[EditOp::Rotate90]).unwrap();
            let img = decode(&once);
            assert_eq!((img.width(), img.height()), (48, 64));
            assert_eq!(img, DynamicImage::ImageRgb8(decode(&original)).rotate90().to_rgb8());
        }

        #[test]
        fn lossless_crop_aligned_and_unaligned() {
            let data = fixture();
            let (mcu_w, mcu_h) = mcu_size(&data).unwrap();
            let unaligned = Selection { x: 3, y: 0, w: 20, h: 16 };
            assert_eq!(
                transform_jpeg(&data, 1, &[EditOp::Crop(unaligned)]),
                Err(LosslessError::NotAligned { mcu_w, mcu_h })
            );
            let aligned = align_all_crops(&[EditOp::Crop(unaligned)], mcu_w, mcu_h);
            let out = transform_jpeg(&data, 1, &aligned).unwrap();
            let img = decode(&out);
            assert_eq!((img.width(), img.height()), (23, 16));
            let p = img.get_pixel(2, 2).0;
            assert!(p[0] > 200 && p[2] < 80, "the red corner is in the crop: {p:?}");
            let _ = temp_dir; // (fixture lives in memory)
        }
    }
}
