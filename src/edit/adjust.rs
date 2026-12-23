// Colour correction (B9): brightness, contrast, gamma, saturation and the red / green / blue balance in one step.
// Used through `tone.rs`, together with the levels and the curves.

/// All values 0 (gamma 1.0) = no change. Ranges: -100..=100, gamma 0.10..=5.00.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Adjustments {
    pub brightness: i16,
    pub contrast: i16,
    /// Like FreeImage / JSImageViewer: above 1 lighter, below 1 darker.
    pub gamma: f32,
    pub saturation: i16,
    /// Turns the colours, degrees: -180..=180.
    pub hue: i16,
    pub red: i16,
    pub green: i16,
    pub blue: i16,
}

impl Default for Adjustments {
    fn default() -> Self {
        Adjustments {
            brightness: 0,
            contrast: 0,
            gamma: 1.0,
            saturation: 0,
            hue: 0,
            red: 0,
            green: 0,
            blue: 0,
        }
    }
}

impl Adjustments {
    pub fn is_identity(&self) -> bool {
        let gamma_neutral = (self.gamma - 1.0).abs() < 1e-3;
        gamma_neutral
            && [self.brightness, self.contrast, self.saturation, self.hue, self.red, self.green, self.blue]
                .iter()
                .all(|v| *v == 0)
    }
}

/// Moves `x` (0..1) toward white for positive, toward black for negative `amount` (-100..100).
fn lighten(x: f32, amount: i16) -> f32 {
    let a = f32::from(amount.clamp(-100, 100)) / 100.0;
    if a >= 0.0 {
        x + (1.0 - x) * a
    } else {
        x * (1.0 + a)
    }
}

/// Brightness, contrast, gamma and `channel` (that channel's balance, -100..100) on a value 0..1.
pub fn channel_value(a: &Adjustments, channel: i16, x: f32) -> f32 {
    let c = f32::from(a.contrast.clamp(-100, 100)) / 100.0;
    // Contrast: -100 = flat grey, +100 = four times steeper around the middle.
    let contrast = if c >= 0.0 { 1.0 + 3.0 * c } else { 1.0 + c };
    let x = (lighten(x, a.brightness) - 0.5) * contrast + 0.5;
    let x = x.clamp(0.0, 1.0).powf(1.0 / a.gamma.clamp(0.1, 5.0));
    lighten(x, channel)
}

#[cfg(test)]
mod tests {
    use super::super::tone::{apply_tone, Tone};
    use super::*;
    use image::DynamicImage;

    fn apply_adjustments(img: &DynamicImage, a: &Adjustments) -> DynamicImage {
        apply_tone(img, &Tone { adjust: *a, ..Tone::default() })
    }

    fn channel_lut(a: &Adjustments, channel: i16) -> [u8; 256] {
        std::array::from_fn(|v| (channel_value(a, channel, v as f32 / 255.0) * 255.0).round() as u8)
    }

    fn gradient() -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 4, |x, y| {
            image::Rgb([(x * 4) as u8, (255 - x * 4) as u8, (y * 60 + 10) as u8])
        }))
    }

    fn with(f: impl FnOnce(&mut Adjustments)) -> Adjustments {
        let mut a = Adjustments::default();
        f(&mut a);
        a
    }

    #[test]
    fn identity_is_noop() {
        assert!(Adjustments::default().is_identity());
        let img = gradient();
        assert_eq!(apply_adjustments(&img, &Adjustments::default()).to_rgb8(), img.to_rgb8());
        assert!(!with(|a| a.gamma = 1.5).is_identity());
    }

    #[test]
    fn brightness_extremes() {
        let img = gradient();
        let white = apply_adjustments(&img, &with(|a| a.brightness = 100)).to_rgb8();
        assert!(white.pixels().all(|p| p.0 == [255, 255, 255]));
        let black = apply_adjustments(&img, &with(|a| a.brightness = -100)).to_rgb8();
        assert!(black.pixels().all(|p| p.0 == [0, 0, 0]));
        let lighter = apply_adjustments(&img, &with(|a| a.brightness = 30)).to_rgb8();
        assert!(lighter.get_pixel(10, 0)[0] > img.to_rgb8().get_pixel(10, 0)[0]);
    }

    #[test]
    fn saturation_minus_100_is_gray() {
        let gray = apply_adjustments(&gradient(), &with(|a| a.saturation = -100)).to_rgb8();
        assert!(gray.pixels().all(|p| p[0] == p[1] && p[1] == p[2]), "R = G = B everywhere");
    }

    #[test]
    fn gamma_moves_midtones_only() {
        let lut = channel_lut(&with(|a| a.gamma = 2.0), 0);
        assert!(lut[128] > 128, "gamma 2 lightens like JSImageViewer: {}", lut[128]);
        assert_eq!((lut[0], lut[255]), (0, 255));
        let lut = channel_lut(&with(|a| a.gamma = 0.5), 0);
        assert!(lut[128] < 128);
        assert_eq!((lut[0], lut[255]), (0, 255));
    }

    #[test]
    fn contrast_minus_100_is_flat() {
        let lut = channel_lut(&with(|a| a.contrast = -100), 0);
        assert!(lut.iter().all(|v| v.abs_diff(128) <= 1));
    }

    #[test]
    fn red_balance_changes_red_only() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([100, 100, 100])));
        let out = apply_adjustments(&img, &with(|a| a.red = 40)).to_rgb8();
        // 100 + (255 - 100) * 0.4 = 162
        assert_eq!(out.get_pixel(0, 0).0, [162, 100, 100]);
    }

    #[test]
    fn alpha_untouched() {
        let rgba =
            image::RgbaImage::from_fn(8, 8, |x, y| image::Rgba([x as u8 * 30, 90, 200, (y * 30) as u8]));
        let out = apply_adjustments(&DynamicImage::ImageRgba8(rgba.clone()), &with(|a| a.brightness = 40));
        let out = out.to_rgba8();
        assert!(rgba.pixels().zip(out.pixels()).all(|(a, b)| a[3] == b[3]));
    }
}
