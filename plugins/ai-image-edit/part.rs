//! What the model gets of the picture, and how its answer comes back. These models draw the whole picture anew, and small things
//! change everywhere. So the model gets only the surroundings of the painted part, and only the painted part is taken from
//! its answer, with a soft edge and the light of the place where it goes.

use image::imageops::{resize, FilterType};
use image::{GrayImage, Luma, RgbImage};

/// The models are made for about this size, and want sides that are multiples of 16.
const USUAL: f64 = 1024.0;
const STEP: u32 = 16;

/// The picture with the painted part (255 in the mask).
pub struct Marked {
    pub picture: RgbImage,
    pub mask: GrayImage,
}

/// The cut-out piece, in the size in which the model gets it.
pub struct Piece {
    /// Left, top, width and height in the picture.
    pub place: (u32, u32, u32, u32),
    pub picture: RgbImage,
    pub mask: GrayImage,
}

impl Marked {
    /// Pixels with 3 or 4 bytes; painted is what is see-through.
    pub fn new(bytes: &[u8], width: u32, height: u32, channels: usize) -> Option<Marked> {
        let pixels = bytes.chunks_exact(channels);
        let colours = pixels.clone().flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect();
        let mask = pixels.map(|pixel| if channels == 4 { 255 - pixel[3] } else { 0 }).collect();
        Some(Marked {
            picture: RgbImage::from_raw(width, height, colours)?,
            mask: GrayImage::from_raw(width, height, mask)?,
        })
    }

    /// Left, top, right and bottom of what is painted. None: nothing is.
    fn painted(&self) -> Option<(u32, u32, u32, u32)> {
        let painted = self.mask.enumerate_pixels().filter(|(.., share)| share.0[0] > 0);
        painted.fold(None, |found, (x, y, _)| {
            let (left, top, right, bottom) = found.unwrap_or((x, y, x, y));
            Some((left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1)))
        })
    }

    /// The painted part with enough around it that the model sees where it is.
    pub fn piece(&self) -> Option<Piece> {
        let (left, top, right, bottom) = self.painted()?;
        let (width, height) = self.picture.dimensions();
        let (w, h) = (right - left, bottom - top);
        // As much on every side as the part is large, but at least so much that it is not enlarged more than twice.
        let side = (w.max(h) * 2).max(512);
        let along = |from: u32, length: u32, all: u32| {
            let wanted = side.max(length + length / 2).min(all);
            let start = (from + length / 2).saturating_sub(wanted / 2).min(all - wanted);
            (start, wanted)
        };
        let ((x, piece_w), (y, piece_h)) = (along(left, w, width), along(top, h, height));
        let cut = image::imageops::crop_imm(&self.picture, x, y, piece_w, piece_h).to_image();
        let mask = image::imageops::crop_imm(&self.mask, x, y, piece_w, piece_h).to_image();
        // The same area as a square of the usual size.
        let scale = (USUAL * USUAL / (f64::from(piece_w) * f64::from(piece_h))).sqrt();
        let round =
            |length: u32| ((f64::from(length) * scale / f64::from(STEP)).round() as u32).max(16) * STEP;
        let (to_w, to_h) = (round(piece_w), round(piece_h));
        // Everything that is touched by the brush counts: a mask with half values means something else to every program.
        let mut mask = resize(&mask, to_w, to_h, FilterType::Triangle);
        mask.iter_mut().for_each(|share| *share = if *share > 8 { 255 } else { 0 });
        Some(Piece {
            place: (x, y, piece_w, piece_h),
            picture: resize(&cut, to_w, to_h, FilterType::Lanczos3),
            mask,
        })
    }

    /// The picture with the painted part from the answer of the model.
    pub fn with(mut self, piece: &Piece, answer: &RgbImage) -> RgbImage {
        let (x, y, width, height) = piece.place;
        let new = resize(answer, width, height, FilterType::Lanczos3);
        let old = image::imageops::crop_imm(&self.picture, x, y, width, height).to_image();
        let mask = image::imageops::crop_imm(&self.mask, x, y, width, height).to_image();
        let other = difference(&old, &new, &mask);
        // The edge goes over a few pixels outwards: there the model has drawn what was there before, so it fits.
        let soft = softened(&mask, (width.max(height) / 200).clamp(2, 12));
        for (px, py, share) in soft.enumerate_pixels() {
            let share = f32::from(share.0[0]) / 255.0;
            if share > 0.0 {
                let to = self.picture.get_pixel_mut(x + px, y + py);
                let from = new.get_pixel(px, py);
                for c in 0..3 {
                    let value = f32::from(from.0[c]) + other[c];
                    to.0[c] =
                        (f32::from(to.0[c]) * (1.0 - share) + value * share).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        self.picture
    }
}

/// How much darker or lighter the model has made what it should have left alone: the painted part gets that back. (Only a small
/// shift: a large one means that it has drawn something else there.)
fn difference(old: &RgbImage, new: &RgbImage, mask: &GrayImage) -> [f32; 3] {
    let (mut sum, mut count) = ([0f64; 3], 0f64);
    for ((old, new), mask) in old.pixels().zip(new.pixels()).zip(mask.pixels()) {
        let apart: [f64; 3] = std::array::from_fn(|c| f64::from(old.0[c]) - f64::from(new.0[c]));
        if mask.0[0] == 0 && apart.iter().all(|apart| apart.abs() < 40.0) {
            count += 1.0;
            (0..3).for_each(|c| sum[c] += apart[c]);
        }
    }
    if count < 100.0 {
        [0.0; 3]
    } else {
        sum.map(|sum| (sum / count).clamp(-15.0, 15.0) as f32)
    }
}

/// Full where it is painted, and less and less within `reach` pixels around it.
fn softened(mask: &GrayImage, reach: u32) -> GrayImage {
    let hard = GrayImage::from_fn(mask.width(), mask.height(), |x, y| {
        Luma([if mask.get_pixel(x, y).0[0] > 8 { 255 } else { 0 }])
    });
    let blurred = image::imageops::blur(&hard, reach as f32 / 2.0);
    GrayImage::from_fn(mask.width(), mask.height(), |x, y| {
        let outside = u16::from(blurred.get_pixel(x, y).0[0]) * 2;
        Luma([hard.get_pixel(x, y).0[0].max(outside.min(255) as u8)])
    })
}

/// The mask as the programs want it: white is drawn anew (Lemonade, stable-diffusion.cpp), or see-through is (OpenAI). One file is
/// both: white and see-through where it is painted, black and opaque elsewhere.
pub fn mask_file(mask: &GrayImage) -> image::RgbaImage {
    image::RgbaImage::from_fn(mask.width(), mask.height(), |x, y| {
        if mask.get_pixel(x, y).0[0] > 0 {
            image::Rgba([255, 255, 255, 0])
        } else {
            image::Rgba([0, 0, 0, 255])
        }
    })
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    fn marked(width: u32, height: u32, painted: (u32, u32, u32, u32)) -> Marked {
        let (x0, y0, x1, y1) = painted;
        let bytes: Vec<u8> = (0..width * height)
            .flat_map(|at| {
                let (x, y) = (at % width, at / width);
                let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
                [(x % 200) as u8, (y % 200) as u8, 90, if inside { 0 } else { 255 }]
            })
            .collect();
        Marked::new(&bytes, width, height, 4).unwrap()
    }

    #[test]
    fn the_piece_around_what_is_painted() {
        let piece = marked(4000, 3000, (1000, 1200, 1300, 1400)).piece().unwrap();
        assert_eq!(piece.place, (850, 1000, 600, 600));
        assert_eq!((piece.picture.dimensions(), piece.mask.dimensions()), ((1024, 1024), (1024, 1024)));
        let painted = piece.mask.pixels().filter(|share| share.0[0] == 255).count() as f64;
        assert!((painted / (1024.0 * 1024.0) - 300.0 * 200.0 / 360_000.0).abs() < 0.01);
        // In a corner, and larger than the usual size; sides are multiples of 16.
        let piece = marked(3000, 700, (0, 0, 1500, 300)).piece().unwrap();
        assert_eq!(piece.place, (0, 0, 3000, 700));
        let (w, h) = piece.picture.dimensions();
        assert!(w % 16 == 0 && h % 16 == 0 && (900_000..1_200_000).contains(&(w * h)), "{w} {h}");
        // A small picture as a whole; nothing painted.
        assert_eq!(marked(90, 60, (10, 10, 20, 20)).piece().unwrap().place, (0, 0, 90, 60));
        assert!(marked(90, 60, (0, 0, 0, 0)).piece().is_none());
    }

    #[test]
    fn only_the_painted_part_changes() {
        let before = marked(1200, 900, (500, 400, 700, 500));
        let old = before.picture.clone();
        let piece = before.piece().unwrap();
        // The model has made everything a little darker, and the painted part red.
        let answer = RgbImage::from_fn(piece.picture.width(), piece.picture.height(), |x, y| {
            if piece.mask.get_pixel(x, y).0[0] > 0 {
                Rgb([200, 0, 0])
            } else {
                Rgb(piece.picture.get_pixel(x, y).0.map(|value| value.saturating_sub(6)))
            }
        });
        let new = before.with(&piece, &answer);
        let far = |x: u32, y: u32| !(480..720).contains(&x) || !(380..520).contains(&y);
        assert!(old
            .enumerate_pixels()
            .filter(|(x, y, _)| far(*x, *y))
            .all(|(x, y, pixel)| new.get_pixel(x, y) == pixel));
        let middle = new.get_pixel(600, 450).0;
        assert!(middle[0] > 200 && middle[0] < 210 && middle[1] < 10, "brighter again: {middle:?}");
    }

    #[test]
    fn a_mask_for_all() {
        let file = mask_file(&GrayImage::from_raw(2, 1, vec![255, 0]).unwrap());
        assert_eq!(file.into_raw(), [255, 255, 255, 0, 0, 0, 0, 255]);
    }
}
