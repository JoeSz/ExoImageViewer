// The "Adjust" tab (round 3, task 30): levels, curves and the colour correction as one step. Everything except the
// saturation is one lookup table per channel, worked out in one go, so no shades are lost between the parts.

use image::DynamicImage;

use super::adjust::{channel_value, Adjustments};
use super::filters::map_pixels;

/// 0 red, green and blue together, 1 red, 2 green, 3 blue.
pub const CHANNELS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    /// This and everything darker becomes black.
    pub black: u8,
    /// This and everything lighter becomes white; above `black`.
    pub white: u8,
    /// Midtones: above 1 lighter, below 1 darker.
    pub gamma: f32,
}

impl Default for Levels {
    fn default() -> Self {
        Levels { black: 0, white: 255, gamma: 1.0 }
    }
}

impl Levels {
    fn is_identity(&self) -> bool {
        self.black == 0 && self.white == 255 && (self.gamma - 1.0).abs() < 1e-3
    }

    fn value(&self, x: f32) -> f32 {
        let (black, white) = (f32::from(self.black) / 255.0, f32::from(self.white) / 255.0);
        let x = ((x - black) / (white - black).max(1.0 / 255.0)).clamp(0.0, 1.0);
        x.powf(1.0 / self.gamma.clamp(0.1, 10.0))
    }
}

/// How near (0..1) two points may come to each other from left to right.
const GAP: f32 = 0.012;
const MOST_POINTS: usize = 16;

/// A line through points, from dark to light; 0..1 in both directions. Always at least the two ends.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    points: Vec<(f32, f32)>,
}

impl Default for Curve {
    fn default() -> Self {
        Curve { points: vec![(0.0, 0.0), (1.0, 1.0)] }
    }
}

impl Curve {
    pub fn points(&self) -> &[(f32, f32)] {
        &self.points
    }

    pub fn is_straight(&self) -> bool {
        self.points.iter().all(|p| (p.0 - p.1).abs() < 1e-3)
            && self.points[0].0 < 1e-3
            && self.points[self.points.len() - 1].0 > 1.0 - 1e-3
    }

    fn near(&self, at: (f32, f32), reach: f32) -> Option<usize> {
        let away = |i: &usize| (self.points[*i].0 - at.0).hypot(self.points[*i].1 - at.1);
        (0..self.points.len()).min_by(|a, b| away(a).total_cmp(&away(b))).filter(|i| away(i) <= reach)
    }

    /// Mouse down: the point there, or a new one on this place. None if there is no room for one more.
    pub fn press(&mut self, at: (f32, f32), reach: f32) -> Option<usize> {
        if let Some(i) = self.near(at, reach) {
            return Some(i);
        }
        let at = (at.0.clamp(0.0, 1.0), at.1.clamp(0.0, 1.0));
        if let Some(i) = self.points.iter().position(|p| (p.0 - at.0).abs() < GAP) {
            self.points[i].1 = at.1;
            return Some(i);
        }
        if self.points.len() >= MOST_POINTS {
            return None;
        }
        let i = self.points.partition_point(|p| p.0 < at.0);
        self.points.insert(i, at);
        Some(i)
    }

    /// A point follows the mouse, but never past its neighbours.
    pub fn drag(&mut self, i: usize, to: (f32, f32)) {
        if i >= self.points.len() {
            return;
        }
        let left = if i == 0 { 0.0 } else { self.points[i - 1].0 + GAP };
        let right = self.points.get(i + 1).map_or(1.0, |p| p.0 - GAP);
        self.points[i] = (to.0.max(left).min(right), to.1.clamp(0.0, 1.0));
    }

    /// Double click: removes the point there (the two ends stay).
    pub fn remove(&mut self, at: (f32, f32), reach: f32) {
        if let Some(i) = self.near(at, reach) {
            if i > 0 && i + 1 < self.points.len() {
                self.points.remove(i);
            }
        }
    }

    /// Slopes for a line that never overshoots between two points (Fritsch and Carlson).
    fn slopes(&self) -> Vec<f32> {
        let p = &self.points;
        let step: Vec<f32> = p.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0).max(1e-4)).collect();
        (0..p.len())
            .map(|i| match (i.checked_sub(1).map(|j| step[j]), step.get(i).copied()) {
                (Some(a), Some(b)) if a * b <= 0.0 => 0.0,
                (Some(a), Some(b)) => 2.0 * a * b / (a + b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => 0.0,
            })
            .collect()
    }

    fn value_with(&self, slopes: &[f32], x: f32) -> f32 {
        let p = &self.points;
        let last = p.len() - 1;
        if x <= p[0].0 {
            return p[0].1;
        }
        if x >= p[last].0 {
            return p[last].1;
        }
        let i = p.partition_point(|q| q.0 <= x).clamp(1, last) - 1;
        let width = (p[i + 1].0 - p[i].0).max(1e-4);
        let t = (x - p[i].0) / width;
        let (t2, t3) = (t * t, t * t * t);
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * p[i].1
            + (t3 - 2.0 * t2 + t) * width * slopes[i]
            + (3.0 * t2 - 2.0 * t3) * p[i + 1].1
            + (t3 - t2) * width * slopes[i + 1];
        y.clamp(0.0, 1.0)
    }

    /// `count` values from left to right, for drawing the line.
    pub fn values(&self, count: usize) -> Vec<f32> {
        let slopes = self.slopes();
        (0..count).map(|i| self.value_with(&slopes, i as f32 / (count.max(2) - 1) as f32)).collect()
    }
}

/// All settings of the tab.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tone {
    pub levels: [Levels; CHANNELS],
    pub curves: [Curve; CHANNELS],
    pub adjust: Adjustments,
}

impl Tone {
    pub fn is_identity(&self) -> bool {
        self.levels.iter().all(Levels::is_identity)
            && self.curves.iter().all(Curve::is_straight)
            && self.adjust.is_identity()
    }

    pub fn tables(&self) -> ToneTables {
        let a = &self.adjust;
        let slopes: Vec<Vec<f32>> = self.curves.iter().map(Curve::slopes).collect();
        let straight: Vec<bool> = self.curves.iter().map(Curve::is_straight).collect();
        let balance = [a.red, a.green, a.blue];
        ToneTables {
            luts: std::array::from_fn(|k| {
                std::array::from_fn(|v| {
                    let mut x = v as f32 / 255.0;
                    // The channel alone first, then all three together.
                    for i in [k + 1, 0] {
                        x = self.levels[i].value(x);
                    }
                    for i in [k + 1, 0] {
                        if !straight[i] {
                            x = self.curves[i].value_with(&slopes[i], x);
                        }
                    }
                    (channel_value(a, balance[k], x) * 255.0).round().clamp(0.0, 255.0) as u8
                })
            }),
            saturation: 1.0 + f32::from(a.saturation.clamp(-100, 100)) / 100.0,
            hue: (a.hue % 360 != 0).then(|| hue_matrix(f32::from(a.hue))),
        }
    }
}

/// Turns red, green and blue around the grey axis; the brightness stays (the weights are those of the saturation).
fn hue_matrix(degrees: f32) -> [[f32; 3]; 3] {
    const L: [f32; 3] = [0.299, 0.587, 0.114];
    // (The table below turns from red to blue; the usual way, as in HSV, is from red to green.)
    let (sin, cos) = (-degrees).to_radians().sin_cos();
    // What the turn by 90 degrees does to the part without the brightness.
    const TURN: [[f32; 3]; 3] = [[0.168, 0.330, -0.497], [-0.328, 0.035, 0.292], [1.250, -1.050, -0.203]];
    std::array::from_fn(|row| {
        std::array::from_fn(|col| {
            let own = if row == col { 1.0 } else { 0.0 };
            L[col] + cos * (own - L[col]) + sin * TURN[row][col]
        })
    })
}

/// A `Tone` ready to be used on pixels.
#[derive(Clone)]
pub struct ToneTables {
    luts: [[u8; 256]; 3],
    saturation: f32,
    hue: Option<[[f32; 3]; 3]>,
}

impl ToneTables {
    pub fn map(&self, p: &mut [u8]) {
        for (c, lut) in p.iter_mut().zip(&self.luts) {
            *c = lut[usize::from(*c)];
        }
        if self.saturation != 1.0 {
            let l = 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
            for c in &mut p[..3] {
                *c = (l + (f32::from(*c) - l) * self.saturation).round().clamp(0.0, 255.0) as u8;
            }
        }
        if let Some(turn) = &self.hue {
            let old = [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])];
            for (c, row) in p.iter_mut().zip(turn) {
                *c = (row[0] * old[0] + row[1] * old[1] + row[2] * old[2]).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    /// RGBA pixels whose colours are multiplied by alpha (the pictures the canvas is drawn from).
    pub fn map_premultiplied(&self, row: &mut [u8]) {
        for px in row.as_chunks_mut::<4>().0 {
            match px[3] {
                255 => self.map(&mut px[..3]),
                0 => {}
                alpha => {
                    let alpha = u32::from(alpha);
                    for c in &mut px[..3] {
                        *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
                    }
                    self.map(&mut px[..3]);
                    for c in &mut px[..3] {
                        *c = ((u32::from(*c) * alpha + 127) / 255) as u8;
                    }
                }
            }
        }
    }
}

pub fn apply_tone(img: &DynamicImage, tone: &Tone) -> DynamicImage {
    if tone.is_identity() {
        return img.clone();
    }
    let tables = tone.tables();
    map_pixels(img, |p| tables.map(p))
}

/// Colours from all over the image (about 250 000, enough for the charts and the automatic levels). Transparent
/// places do not count.
pub fn samples(img: &DynamicImage) -> Vec<[u8; 3]> {
    use image::GenericImageView;
    let (w, h) = img.dimensions();
    let step = ((f64::from(w) * f64::from(h) / 250_000.0).sqrt().max(1.0)) as usize;
    let mut out = Vec::new();
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            if a > 0 {
                out.push([r, g, b]);
            }
        }
    }
    out
}

/// Columns 0..1 of one channel (0 = brightness).
pub fn chart(samples: &[[u8; 3]], channel: usize, tables: Option<&ToneTables>, bins: usize) -> Vec<f32> {
    let mut counts = vec![0u32; bins];
    for sample in samples {
        let mut p = *sample;
        if let Some(tables) = tables {
            tables.map(&mut p);
        }
        let v = match channel {
            0 => 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]),
            k => f32::from(p[k - 1]),
        };
        counts[((v / 256.0 * bins as f32) as usize).min(bins - 1)] += 1;
    }
    // One huge column (a white background) must not press all the others flat.
    let mut sorted = counts.clone();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let top = sorted[0].min(sorted.get(2).copied().unwrap_or(0).saturating_mul(3) / 2).max(1) as f32;
    counts.into_iter().map(|c| (c as f32 / top).min(1.0)).collect()
}

/// Darkest and lightest value of every channel, without the last 0.1 % on both ends (single hot pixels).
fn ends(samples: &[[u8; 3]]) -> [(u8, u8); 3] {
    std::array::from_fn(|k| {
        let mut counts = [0usize; 256];
        samples.iter().for_each(|p| counts[usize::from(p[k])] += 1);
        let skip = samples.len() / 1000;
        let find = |values: Vec<usize>| {
            let mut seen = 0;
            let end = values.into_iter().find(|v| {
                seen += counts[*v];
                seen > skip
            });
            end.unwrap_or(0) as u8
        };
        (find((0..256).collect()), find((0..256).rev().collect()))
    })
}

/// Less than this between dark and light: a plain surface, stretching it would only show noise.
const LEAST_RANGE: u8 = 16;

fn stretched(black: u8, white: u8) -> Levels {
    if white.saturating_sub(black) < LEAST_RANGE {
        Levels::default()
    } else {
        Levels { black, white, gamma: 1.0 }
    }
}

/// Darkest to black, lightest to white, the same for all channels: the colours stay as they are.
pub fn auto_contrast(samples: &[[u8; 3]]) -> [Levels; CHANNELS] {
    let ends = ends(samples);
    let black = ends.iter().map(|e| e.0).min().unwrap_or(0);
    let white = ends.iter().map(|e| e.1).max().unwrap_or(255);
    let mut levels = [Levels::default(); CHANNELS];
    levels[0] = stretched(black, white);
    levels
}

/// The same for every channel alone: takes a colour cast away.
pub fn auto_levels(samples: &[[u8; 3]]) -> [Levels; CHANNELS] {
    let ends = ends(samples);
    std::array::from_fn(|i| match i {
        0 => Levels::default(),
        k => stretched(ends[k - 1].0, ends[k - 1].1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn gradient() -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(256, 8, |x, y| {
            Rgb([x as u8, 255 - x as u8, (y * 30) as u8])
        }))
    }

    fn lut(tone: &Tone, channel: usize) -> [u8; 256] {
        tone.tables().luts[channel]
    }

    #[test]
    fn nothing_set_changes_nothing() {
        assert!(Tone::default().is_identity());
        let straight: [u8; 256] = std::array::from_fn(|v| v as u8);
        assert!((0..3).all(|k| lut(&Tone::default(), k) == straight));
        assert_eq!(apply_tone(&gradient(), &Tone::default()).to_rgb8(), gradient().to_rgb8());
    }

    #[test]
    fn hue_turns_colours_but_not_grey() {
        let turned = |hue: i16, mut p: [u8; 3]| {
            let adjust = Adjustments { hue, ..Adjustments::default() };
            Tone { adjust, ..Tone::default() }.tables().map(&mut p);
            p
        };
        for hue in [-180, -90, 30, 120, 180] {
            let grey = turned(hue, [128, 128, 128]);
            assert!(grey.iter().all(|c| c.abs_diff(128) <= 1), "{hue}: {grey:?}");
        }
        assert_eq!(turned(0, [200, 40, 60]), [200, 40, 60]);
        // A third of the way round: red becomes green.
        let green = turned(120, [200, 60, 60]);
        assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
        // There and back.
        let back = turned(-40, turned(40, [150, 110, 100]));
        assert!(back.iter().zip([150, 110, 100]).all(|(a, b)| a.abs_diff(b) <= 3), "{back:?}");
    }

    #[test]
    fn levels_stretch_and_midtones() {
        let mut tone = Tone::default();
        tone.levels[0] = Levels { black: 50, white: 200, gamma: 1.0 };
        assert!(!tone.is_identity());
        let l = lut(&tone, 1);
        assert_eq!((l[0], l[50], l[200], l[255]), (0, 0, 255, 255));
        assert!(l[125].abs_diff(128) <= 1);
        tone.levels[0].gamma = 2.0;
        assert!(lut(&tone, 1)[125] > 170);
        // One channel alone.
        let mut tone = Tone::default();
        tone.levels[3].black = 100;
        assert_eq!((lut(&tone, 0)[100], lut(&tone, 2)[100]), (100, 0));
        // Both ends on one place must not divide by zero.
        tone.levels[0] = Levels { black: 80, white: 80, gamma: 0.0 };
        assert_eq!(lut(&tone, 0)[255], 255);
    }

    #[test]
    fn curve_goes_through_its_points_without_overshooting() {
        let mut curve = Curve::default();
        assert!(curve.is_straight());
        let i = curve.press((0.25, 0.6), 0.03).unwrap();
        assert_eq!((i, curve.points().len()), (1, 3));
        let values = curve.values(256);
        assert!((values[64] - 0.6).abs() < 0.01);
        assert!(values.windows(2).all(|w| w[1] >= w[0] - 1e-6), "never goes back down");
        assert_eq!((values[0], values[255]), (0.0, 1.0));
        // Not past its neighbours, not out of the box.
        curve.drag(i, (2.0, -1.0));
        assert!(curve.points()[1].0 < 1.0 && curve.points()[1].1 == 0.0);
        // The same place takes hold of the point instead of adding one.
        let at = curve.points()[1];
        assert_eq!(curve.press((at.0 - 0.01, at.1), 0.03), Some(1));
        curve.remove(at, 0.03);
        assert!(curve.is_straight());
        // The ends stay.
        curve.remove((0.0, 0.0), 0.03);
        assert_eq!(curve.points().len(), 2);
        // An end moved: flat outside.
        curve.drag(0, (0.2, 0.1));
        assert!((curve.values(11)[1] - 0.1).abs() < 1e-6 && !curve.is_straight());
    }

    #[test]
    fn curve_is_full_at_some_point() {
        let mut curve = Curve::default();
        for i in 0..100 {
            curve.press((i as f32 / 100.0, 0.5), 0.001);
        }
        assert_eq!(curve.points().len(), MOST_POINTS);
        assert!(curve.values(500).iter().all(|v| v.is_finite()));
        let max = curve.points().len();
        curve.drag(max + 3, (0.5, 0.5));
    }

    #[test]
    fn auto_contrast_keeps_colours_auto_levels_removes_the_cast() {
        // Yellowish and flat: red 60..200, green 50..180, blue 30..100.
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(200, 200, |x, _| {
            let t = x as f32 / 199.0;
            Rgb([(60.0 + 140.0 * t) as u8, (50.0 + 130.0 * t) as u8, (30.0 + 70.0 * t) as u8])
        }));
        let samples = samples(&img);
        let contrast = auto_contrast(&samples);
        assert_eq!((contrast[0].black, contrast[0].white), (30, 200));
        assert!(contrast[1..].iter().all(Levels::is_identity));
        let levels = auto_levels(&samples);
        assert!(levels[0].is_identity());
        let out = apply_tone(&img, &Tone { levels, ..Tone::default() }).to_rgb8();
        let (dark, light) = (out.get_pixel(0, 0).0, out.get_pixel(199, 0).0);
        assert!(dark.iter().all(|c| *c < 5) && light.iter().all(|c| *c > 250), "{dark:?} {light:?}");
        // A plain surface stays.
        let plain = [[120, 121, 122]; 500];
        assert!(auto_contrast(&plain).iter().chain(&auto_levels(&plain)).all(Levels::is_identity));
        assert!(auto_levels(&[]).iter().all(Levels::is_identity));
    }

    #[test]
    fn transparent_pixels() {
        let img = RgbaImage::from_fn(4, 1, |x, _| Rgba([200, 100, 50, [0, 90, 128, 255][x as usize]]));
        let mut tone = Tone::default();
        tone.adjust.brightness = 30;
        let out = apply_tone(&DynamicImage::ImageRgba8(img.clone()), &tone).to_rgba8();
        assert!(img.pixels().zip(out.pixels()).all(|(a, b)| a[3] == b[3]));
        // The way of the canvas gives the same colours.
        let mut row: Vec<u8> = img
            .pixels()
            .flat_map(|p| {
                let m = |c: u8| ((u32::from(c) * u32::from(p[3]) + 127) / 255) as u8;
                [m(p[0]), m(p[1]), m(p[2]), p[3]]
            })
            .collect();
        tone.tables().map_premultiplied(&mut row);
        for (px, want) in row.as_chunks::<4>().0.iter().zip(out.pixels()).skip(1) {
            for k in 0..3 {
                let shown = f32::from(px[k]) / f32::from(px[3]) * 255.0;
                assert!((shown - f32::from(want[k])).abs() < 4.0, "{px:?} {want:?}");
            }
        }
        assert_eq!(samples(&DynamicImage::ImageRgba8(img)).len(), 3);
    }

    #[test]
    fn chart_columns() {
        let samples = samples(&gradient());
        let before = chart(&samples, 1, None, 64);
        assert_eq!(before.len(), 64);
        assert!(before.iter().all(|v| *v > 0.5));
        let mut tone = Tone::default();
        tone.adjust.brightness = -100;
        let after = chart(&samples, 0, Some(&tone.tables()), 64);
        assert!(after[0] == 1.0 && after[1..].iter().all(|v| *v == 0.0));
        assert_eq!(chart(&[], 2, None, 8), vec![0.0; 8]);
    }
}
