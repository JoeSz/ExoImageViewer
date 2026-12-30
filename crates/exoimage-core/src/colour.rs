// Colour profiles (ICC): what the numbers of a picture mean. Pictures of cameras and phones can be in Adobe RGB or Display P3; shown as
// if they were the usual sRGB, they look pale. The pixels stay as they are in the file, so nothing is lost when a picture is changed
// and saved; only what is seen (on the screen, on paper, in a small picture) is turned into the colours for that.

use std::sync::Arc;

use image::DynamicImage;
use moxcms::{
    ColorProfile, DataColorSpace, Layout, ProfileText, RenderingIntent, Transform8BitExecutor,
    TransformOptions,
};

/// The data of an ICC profile.
pub type Profile = Arc<Vec<u8>>;

/// Values that differ by no more look the same (and come from rounding).
const SAME: u8 = 2;

/// The profile of a picture if it matters: not one that means sRGB (or nearly), not one for ink, and not a damaged one.
/// `coloured`: the picture is not grey.
pub fn own(icc: Vec<u8>, coloured: bool) -> Option<Profile> {
    let wanted: &[u8] = if coloured { b"RGB " } else { b"GRAY" };
    if icc.get(16..20) != Some(wanted) {
        return None;
    }
    let icc = Arc::new(icc);
    Change::between(Some(&icc), None).map(|_| icc)
}

/// Adobe RGB. Many cameras say only in the EXIF data that they have used it.
pub fn adobe_rgb() -> Option<Profile> {
    ColorProfile::new_adobe_rgb().encode().ok().map(Arc::new)
}

/// "Display P3", for people.
pub fn name(icc: &[u8]) -> Option<String> {
    let text = match ColorProfile::new_from_slice(icc).ok()?.description? {
        ProfileText::PlainString(text) => text,
        ProfileText::Localizable(all) => {
            let english = all.iter().find(|one| one.language == "en").or(all.first())?;
            english.value.clone()
        }
        ProfileText::Description(text) => text.ascii_string,
    };
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!text.is_empty()).then(|| text.chars().filter(|c| !c.is_control()).take(80).collect())
}

/// From the colours of one profile to those of another one.
pub struct Change(Way);

enum Way {
    Colours(Arc<Transform8BitExecutor>),
    Grey(Box<[u8; 256]>),
}

fn read(icc: Option<&Profile>) -> Option<ColorProfile> {
    icc.map_or_else(|| Some(ColorProfile::new_srgb()), |icc| ColorProfile::new_from_slice(icc).ok())
}

impl Change {
    /// None (a picture or a screen without a profile): sRGB. The result is None if there is nothing to change, or if it cannot be done.
    pub fn between(from: Option<&Profile>, to: Option<&Profile>) -> Option<Change> {
        if from.is_none() && to.is_none() {
            return None;
        }
        let (from, to) = (read(from)?, read(to)?);
        if to.color_space != DataColorSpace::Rgb {
            return None;
        }
        let options = TransformOptions {
            rendering_intent: RenderingIntent::RelativeColorimetric,
            ..Default::default()
        };
        if from.color_space == DataColorSpace::Gray {
            let grey: Vec<u8> = (0..=255).collect();
            let mut seen = vec![0; 256 * 3];
            let way = from.create_transform_8bit(Layout::Gray, &to, Layout::Rgb, options).ok()?;
            way.transform(&grey, &mut seen).ok()?;
            let table: Box<[u8; 256]> = Box::new(std::array::from_fn(|i| seen[i * 3 + 1]));
            let same = table.iter().zip(0..=255u8).all(|(new, old)| new.abs_diff(old) <= SAME);
            return (!same).then_some(Change(Way::Grey(table)));
        }
        let way = from.create_transform_8bit(Layout::Rgba, &to, Layout::Rgba, options).ok()?;
        // Colours from everywhere.
        let steps = [0u8, 32, 64, 128, 192, 255];
        let some: Vec<u8> = steps
            .iter()
            .flat_map(|r| steps.iter().flat_map(|g| steps.iter().flat_map(|b| [*r, *g, *b, 255])))
            .collect();
        let mut seen = vec![0; some.len()];
        way.transform(&some, &mut seen).ok()?;
        let same = some.iter().zip(&seen).all(|(old, new)| old.abs_diff(*new) <= SAME);
        (!same).then_some(Change(Way::Colours(way)))
    }

    /// RGBA pixels, their colours not multiplied by the opacity.
    pub fn plain(&self, row: &mut [u8]) {
        match &self.0 {
            Way::Grey(table) => {
                for pixel in row.as_chunks_mut::<4>().0 {
                    pixel[..3].iter_mut().for_each(|v| *v = table[usize::from(*v)]);
                }
            }
            Way::Colours(way) => {
                let old = row.to_vec();
                if way.transform(&old, row).is_err() {
                    row.copy_from_slice(&old);
                    return;
                }
                // (The opacity is none of its business.)
                row.iter_mut().zip(&old).skip(3).step_by(4).for_each(|(new, old)| *new = *old);
            }
        }
    }

    /// RGBA pixels whose colours are multiplied by the opacity (as the canvas is drawn).
    pub fn premultiplied(&self, row: &mut [u8]) {
        let solid = |row: &[u8]| row.iter().skip(3).step_by(4).all(|alpha| *alpha == 255);
        if solid(row) {
            return self.plain(row);
        }
        for pixel in row.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]).max(1);
            pixel[..3]
                .iter_mut()
                .for_each(|v| *v = ((u32::from(*v) * 255 + alpha / 2) / alpha).min(255) as u8);
        }
        self.plain(row);
        for pixel in row.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            pixel[..3].iter_mut().for_each(|v| *v = ((u32::from(*v) * alpha + 127) / 255) as u8);
        }
    }

    /// A whole picture, on all cores (8 bits per colour).
    pub fn picture(&self, image: &DynamicImage) -> DynamicImage {
        let mut pixels = image.to_rgba8();
        let row = pixels.width() as usize * 4;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
        let rows = (pixels.height() as usize).div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for part in pixels.chunks_mut((rows * row).max(1)) {
                scope.spawn(move || part.chunks_mut(row).for_each(|row| self.plain(row)));
            }
        });
        let pixels = DynamicImage::ImageRgba8(pixels);
        if image.color().has_alpha() {
            pixels
        } else {
            DynamicImage::ImageRgb8(pixels.into_rgb8())
        }
    }
}

/// The picture in sRGB; None: it is already.
pub fn to_srgb(image: &DynamicImage, profile: Option<&Profile>) -> Option<DynamicImage> {
    Change::between(Some(profile?), None).map(|change| change.picture(image))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Rgb, RgbImage, Rgba, RgbaImage};

    fn p3() -> Vec<u8> {
        ColorProfile::new_display_p3().encode().unwrap()
    }

    fn near(a: &[u8], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
    }

    #[test]
    fn only_profiles_that_matter() {
        let srgb = ColorProfile::new_srgb().encode().unwrap();
        assert!(own(srgb, true).is_none());
        assert!(own(p3(), true).is_some() && own(p3(), false).is_none());
        assert!(own(b"nonsense".to_vec(), true).is_none());
        let mut broken = p3();
        broken.truncate(200);
        assert!(own(broken, true).is_none());
        assert!(Change::between(None, None).is_none());
        let names = [name(&p3()).unwrap(), name(&adobe_rgb().unwrap()).unwrap()];
        assert!(names[0].contains("P3") && names[1].contains("Adobe"), "{names:?}");
    }

    #[test]
    fn colours_as_they_are_meant() {
        // Known pairs: this green of Adobe RGB is the green of sRGB, and a red of Display P3.
        let adobe = adobe_rgb().unwrap();
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(9, 40, Rgb([144, 255, 60])));
        let seen = to_srgb(&image, Some(&adobe)).unwrap();
        assert!(near(&seen.as_bytes()[..3], [0, 255, 0]), "{:?}", &seen.as_bytes()[..3]);
        let red = DynamicImage::ImageRgb8(RgbImage::from_pixel(3, 3, Rgb([234, 51, 35])));
        let seen = to_srgb(&red, own(p3(), true).as_ref()).unwrap();
        assert!(near(&seen.as_bytes()[..3], [255, 0, 0]), "{:?}", &seen.as_bytes()[..3]);
        // Grey stays grey, and there and back is the same.
        let p3 = own(p3(), true).unwrap();
        let mut row = [128, 128, 128, 255, 90, 120, 60, 255];
        Change::between(None, Some(&p3)).unwrap().plain(&mut row);
        assert!(near(&row[..3], [128; 3]) && !near(&row[4..7], [90, 120, 60]));
        Change::between(Some(&p3), None).unwrap().plain(&mut row);
        assert!(near(&row[4..7], [90, 120, 60]), "{row:?}");
    }

    #[test]
    fn transparent_pixels_and_grey() {
        let change = Change::between(Some(&adobe_rgb().unwrap()), None).unwrap();
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(5, 5, Rgba([144, 255, 60, 100])));
        let seen = change.picture(&image);
        assert_eq!((seen.color(), seen.as_bytes()[3]), (image::ColorType::Rgba8, 100));
        // The same drawn the way of the canvas, beside a solid and an invisible one.
        let mut row = [56, 100, 24, 100, 144, 255, 60, 255, 0, 0, 0, 0];
        change.premultiplied(&mut row);
        assert!(near(&row[..3], [0, 100, 0]) && near(&row[4..7], [0, 255, 0]), "{row:?}");
        assert_eq!([row[3], row[7], row[11]], [100, 255, 0]);

        let grey = ColorProfile::new_gray_with_gamma(1.0).encode().unwrap();
        let grey = own(grey, false).expect("light, not sRGB");
        let image = DynamicImage::ImageLuma8(GrayImage::from_pixel(4, 4, image::Luma([55])));
        let seen = to_srgb(&image, Some(&grey)).unwrap();
        assert!(near(&seen.as_bytes()[..3], [128; 3]), "{:?}", &seen.as_bytes()[..3]);
    }
}
