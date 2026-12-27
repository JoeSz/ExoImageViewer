// Red eyes of flash photos (round 3, task 37): finds the red pupil at a click or in a frame and makes it dark; the
// glint of the light stays. The automatic search (src/app/redeye.rs) says where eyes are, and the same is done there.

use image::DynamicImage;

use crate::view::Selection;

/// Where the user says the eye is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EyeAt {
    Point(u32, u32),
    Frame(Selection),
    /// Found by a program: the middle of the eye, and how far from there the pupil can be. Most eyes are not red, so this one
    /// has to be sure.
    Found {
        x: u32,
        y: u32,
        reach: u32,
    },
}

/// A red pupil: its place, and for each pixel how strongly it is changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Pupil {
    pub area: Selection,
    mask: Vec<u8>,
}

/// Redder than this can be a pupil. Skin has about 1 to 1.7 (`redness`), a red pupil 2 to 15.
const RED: f32 = 1.9;
/// The same if nobody has said that this eye is red.
const SURELY_RED: f32 = 2.4;
/// Redder than this belongs to the pupil in any case, however red its reddest place is.
const VERY_RED: f32 = 3.0;
/// Darker than this in all colours: the pupil in the middle of a brown iris.
const DARK: u8 = 70;

/// How much stronger red is than the two other colours; dark noise counts little.
fn redness([r, g, b]: [u8; 3]) -> f32 {
    let square = |v: u8| f32::from(v) * f32::from(v);
    square(r) / (square(g) + square(b) + 300.0)
}

/// The part of the image that is looked at.
struct Patch {
    area: Selection,
    red: Vec<f32>,
    /// The same of each pixel alone.
    own: Vec<f32>,
    dark: Vec<bool>,
}

impl Patch {
    fn of(img: &DynamicImage, area: Selection) -> Patch {
        let picture = img.crop_imm(area.x, area.y, area.w, area.h).to_rgb8();
        // Each pixel with its neighbours: a flash photo is noisy, and one pixel says little.
        let mean = |x: u32, y: u32| {
            let mut sum = [0_u32; 3];
            let mut count = 0;
            for near_y in y.saturating_sub(1)..=(y + 1).min(area.h - 1) {
                for near_x in x.saturating_sub(1)..=(x + 1).min(area.w - 1) {
                    let near = picture.get_pixel(near_x, near_y).0;
                    sum.iter_mut().zip(near).for_each(|(sum, value)| *sum += u32::from(value));
                    count += 1;
                }
            }
            sum.map(|sum| (sum / count) as u8)
        };
        let pixels: Vec<[u8; 3]> =
            (0..area.h).flat_map(|y| (0..area.w).map(move |x| (x, y))).map(|(x, y)| mean(x, y)).collect();
        let dark = pixels.iter().map(|p| p.iter().all(|v| *v < DARK)).collect();
        let own = picture.pixels().map(|p| redness(p.0)).collect();
        Patch { area, red: pixels.into_iter().map(redness).collect(), own, dark }
    }

    fn width(&self) -> usize {
        self.area.w as usize
    }

    fn height(&self) -> usize {
        self.area.h as usize
    }

    /// The connected pixels around `seed` that are at least this red.
    fn region(&self, seed: usize, least: f32) -> Vec<bool> {
        let (w, h) = (self.width(), self.height());
        let mut inside = vec![false; w * h];
        let mut open = vec![seed];
        inside[seed] = true;
        while let Some(at) = open.pop() {
            let (x, y) = (at % w, at / w);
            let next = [
                (x > 0).then(|| at - 1),
                (x + 1 < w).then_some(at + 1),
                (y > 0).then(|| at - w),
                (y + 1 < h).then_some(at + w),
            ];
            for near in next.into_iter().flatten() {
                if !inside[near] && self.red[near] >= least {
                    inside[near] = true;
                    open.push(near);
                }
            }
        }
        inside
    }

    /// First and last column and row of a region.
    fn bounds(&self, region: &[bool]) -> [usize; 4] {
        let w = self.width();
        let mut found = [usize::MAX, 0, usize::MAX, 0];
        for at in (0..region.len()).filter(|at| region[*at]) {
            let (x, y) = (at % w, at / w);
            found = [found[0].min(x), found[1].max(x), found[2].min(y), found[3].max(y)];
        }
        found
    }

    /// What is not red but surrounded by it (the glint and its edge) belongs to the pupil.
    fn fill_holes(&self, region: &mut [bool]) {
        let (w, h) = (self.width(), self.height());
        let mut outside = vec![false; w * h];
        let edge =
            (0..w).flat_map(|x| [x, (h - 1) * w + x]).chain((0..h).flat_map(|y| [y * w, y * w + w - 1]));
        let mut open: Vec<usize> = edge.filter(|at| !region[*at]).collect();
        open.iter().for_each(|at| outside[*at] = true);
        while let Some(at) = open.pop() {
            let (x, y) = (at % w, at / w);
            let next = [
                (x > 0).then(|| at - 1),
                (x + 1 < w).then_some(at + 1),
                (y > 0).then(|| at - w),
                (y + 1 < h).then_some(at + w),
            ];
            for near in next.into_iter().flatten() {
                if !region[near] && !outside[near] {
                    outside[near] = true;
                    open.push(near);
                }
            }
        }
        region.iter_mut().zip(outside).for_each(|(inside, outside)| *inside = !outside);
    }
}

/// The red pupil at this place; None if nothing there looks like one.
pub fn find_pupil(img: &DynamicImage, at: EyeAt) -> Option<Pupil> {
    let (width, height) = (img.width(), img.height());
    let framed = matches!(at, EyeAt::Frame(_));
    let (reach, sure) = match at {
        EyeAt::Found { reach, .. } => (reach.max(4), true),
        // A click: a pupil is at most about a thirtieth of the photo wide.
        _ => ((width.max(height) / 30).max(16), false),
    };
    let (area, near) = match at {
        EyeAt::Point(x, y) | EyeAt::Found { x, y, .. } => {
            if x >= width || y >= height {
                return None;
            }
            let (left, top) = (x.saturating_sub(reach), y.saturating_sub(reach));
            let (right, bottom) = ((x + reach + 1).min(width), (y + reach + 1).min(height));
            let area = Selection { x: left, y: top, w: right - left, h: bottom - top };
            (area, Some((x - left, y - top)))
        }
        EyeAt::Frame(frame) => {
            let (x, y) = (frame.x.min(width - 1), frame.y.min(height - 1));
            (Selection { x, y, w: frame.w.clamp(1, width - x), h: frame.h.clamp(1, height - y) }, None)
        }
    };
    let patch = Patch::of(img, area);
    let w = patch.width();

    // Begins at the reddest place: anywhere in the frame, or close to the click (it may have hit the glint).
    // (Not as far as the corner of the eye, which is reddish in every face.)
    let close = if sure { f64::from(reach) * 0.6 } else { (f64::from(reach) / 3.0).max(6.0) };
    let candidates = (0..patch.red.len()).filter(|at| match near {
        Some((x, y)) => {
            let (dx, dy) = ((at % w) as f64 - f64::from(x), (at / w) as f64 - f64::from(y));
            dx.hypot(dy) <= close
        }
        None => true,
    });
    let seed = candidates.max_by(|a, b| patch.red[*a].total_cmp(&patch.red[*b]))?;
    let reddest = patch.red[seed];
    if reddest < if sure { SURELY_RED } else { RED } {
        return None;
    }

    // As much as is red; where that runs out into red skin or cloth, only the redder part.
    let mut least = (reddest * 0.15).clamp(RED, VERY_RED);
    let mut region = loop {
        let region = patch.region(seed, least);
        let [left, right, top, bottom] = patch.bounds(&region);
        let (rw, rh) = ((right - left + 1) as f64, (bottom - top + 1) as f64);
        let runs_out = left == 0 || top == 0 || right + 1 == w || bottom + 1 == patch.height();
        let round = rw / rh < 2.6 && rh / rw < 2.6;
        if framed || (!runs_out && round) {
            break region;
        }
        least *= 1.25;
        if least > reddest * 0.8 {
            return None;
        }
    };
    let red = region.clone();
    patch.fill_holes(&mut region);
    if sure {
        let [left, right, top, bottom] = patch.bounds(&region);
        let too_large = (right - left).max(bottom - top) as u32 > reach;
        let all = region.iter().filter(|inside| **inside).count();
        let hole = (0..region.len()).filter(|at| region[*at] && !red[*at] && patch.dark[*at]).count();
        if too_large || hole * 10 > all {
            return None;
        }
    }
    // Single red points are noise.
    if region.iter().filter(|inside| **inside).count() < 4 {
        return None;
    }
    Some(patch.pupil(&region, least))
}

impl Patch {
    /// The mask: full inside, and the reddish edge around it as far as it is red.
    fn pupil(&self, region: &[bool], least: f32) -> Pupil {
        let (w, h) = (self.width(), self.height());
        let [left, right, top, bottom] = self.bounds(region);
        // (One more, and there each pixel counts for itself, too: next to other colours, also around the glint, the mean is less red.)
        let wide = ((right - left + 1) / 12).clamp(1, 6) + 1;
        let (left, top) = (left.saturating_sub(wide), top.saturating_sub(wide));
        let (right, bottom) = ((right + wide).min(w - 1), (bottom + wide).min(h - 1));
        let mut mask = Vec::with_capacity((right - left + 1) * (bottom - top + 1));
        for y in top..=bottom {
            for x in left..=right {
                let at = y * w + x;
                let part = if region[at] {
                    1.0
                } else {
                    let rows = y.saturating_sub(wide)..=(y + wide).min(h - 1);
                    let touches = rows
                        .flat_map(|ny| {
                            (x.saturating_sub(wide)..=(x + wide).min(w - 1)).map(move |nx| (nx, ny))
                        })
                        .any(|(nx, ny)| region[ny * w + nx]);
                    // From skin to pupil without a visible border.
                    let from = RED * 0.7;
                    if touches {
                        ((self.red[at].max(self.own[at]) - from) / (least.max(RED) - from)).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                };
                mask.push((part * 255.0).round() as u8);
            }
        }
        let area = Selection {
            x: self.area.x + left as u32,
            y: self.area.y + top as u32,
            w: (right - left + 1) as u32,
            h: (bottom - top + 1) as u32,
        };
        Pupil { area, mask }
    }
}

/// Red becomes dark grey; what is bright in all colours (the glint) stays.
fn corrected([r, g, b]: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(f32::from);
    let other = (g + b) / 2.0;
    // 0 for the glint (it may be a little warm), 1 for clear red.
    let red = ((r - other - 12.0) / 50.0).clamp(0.0, 1.0);
    [r, g, b].map(|v| v + (other * 0.5 - v) * red)
}

pub fn apply_red_eye(img: &DynamicImage, pupil: &Pupil) -> DynamicImage {
    fn change<const N: usize>(data: &mut [u8], width: u32, height: u32, pupil: &Pupil) {
        let area = pupil.area;
        for (row, mask) in pupil.mask.chunks(area.w.max(1) as usize).enumerate() {
            let y = area.y + row as u32;
            for (column, part) in mask.iter().enumerate() {
                let x = area.x + column as u32;
                if *part == 0 || x >= width || y >= height {
                    continue;
                }
                let at = (y as usize * width as usize + x as usize) * N;
                let pixel = &mut data[at..at + 3];
                let new = corrected([pixel[0], pixel[1], pixel[2]]);
                let part = f32::from(*part) / 255.0;
                for (old, new) in pixel.iter_mut().zip(new) {
                    let value = f32::from(*old);
                    *old = (value + (new - value) * part).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    let (width, height) = (img.width(), img.height());
    if img.color().has_alpha() {
        let mut out = img.to_rgba8();
        change::<4>(&mut out, width, height, pupil);
        DynamicImage::ImageRgba8(out)
    } else {
        let mut out = img.to_rgb8();
        change::<3>(&mut out, width, height, pupil);
        DynamicImage::ImageRgb8(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    const SKIN: [u8; 3] = [214, 160, 135];

    /// A face-coloured picture with an eye: white, a blue-grey iris, a red pupil (radius 9) with a glint.
    fn eye(pupil: [u8; 3]) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(600, 400, |x, y| {
            let (dx, dy) = (f64::from(x) - 300.0, f64::from(y) - 200.0);
            let away = dx.hypot(dy);
            Rgb(if (dx + 3.0).hypot(dy + 3.0) < 2.5 {
                [250, 248, 245]
            } else if away < 9.0 {
                pupil
            } else if away < 17.0 {
                [95, 110, 125]
            } else if (dx / 34.0).hypot(dy / 18.0) < 1.0 {
                [225, 220, 215]
            } else {
                SKIN
            })
        }))
    }

    fn at(img: &DynamicImage, x: u32, y: u32) -> [u8; 3] {
        img.to_rgb8().get_pixel(x, y).0
    }

    #[test]
    fn a_click_makes_the_pupil_dark() {
        for red in [[200, 40, 45], [235, 110, 100], [120, 20, 25]] {
            let img = eye(red);
            // In the middle, on the glint, and a little beside it.
            for (x, y) in [(300, 200), (297, 197), (308, 206)] {
                let pupil = find_pupil(&img, EyeAt::Point(x, y)).unwrap_or_else(|| panic!("{red:?} {x} {y}"));
                assert!(pupil.area.w < 26 && pupil.area.h < 26, "{:?}", pupil.area);
                let done = apply_red_eye(&img, &pupil);
                let [r, g, b] = at(&done, 304, 203);
                assert!(r.abs_diff(g) < 12 && r.abs_diff(b) < 12 && r < 90, "{red:?}: {r} {g} {b}");
                assert_eq!(at(&done, 297, 197), at(&img, 297, 197), "the glint");
                assert_eq!(at(&done, 313, 200), at(&img, 313, 200), "the iris");
                assert_eq!(at(&done, 300, 260), SKIN);
            }
        }
    }

    #[test]
    fn a_frame_works_too_and_keeps_transparency() {
        let mut img = eye([200, 40, 45]).to_rgba8();
        img.get_pixel_mut(300, 204).0[3] = 77;
        let img = DynamicImage::ImageRgba8(img);
        let frame = Selection { x: 270, y: 180, w: 60, h: 40 };
        let done = apply_red_eye(&img, &find_pupil(&img, EyeAt::Frame(frame)).unwrap()).to_rgba8();
        let pixel = done.get_pixel(300, 204).0;
        assert!(pixel[0] < 60 && pixel[3] == 77, "{pixel:?}");
        // Also a frame that is partly outside, or in the middle of the pupil.
        let inside = Selection { x: 298, y: 200, w: 5, h: 5 };
        assert!(find_pupil(&img, EyeAt::Frame(inside)).is_some());
        assert!(find_pupil(&img, EyeAt::Frame(Selection { x: 590, y: 390, w: 50, h: 50 })).is_none());
    }

    /// Found by the program: only a red pupil, not a brown eye, a red corner of the eye or a red cheek.
    #[test]
    fn a_found_eye_has_to_be_red() {
        let found = |img: &DynamicImage| find_pupil(img, EyeAt::Found { x: 302, y: 199, reach: 34 });
        for red in [[200, 40, 45], [235, 110, 100], [120, 20, 25]] {
            let area = found(&eye(red)).unwrap_or_else(|| panic!("{red:?}")).area;
            assert!(area.w < 26 && area.h < 26, "{area:?}");
        }
        assert_eq!(found(&eye([30, 28, 26])), None, "a dark pupil");
        let painted = |colour: [u8; 3], inside: fn(f64, f64) -> bool| {
            let mut img = eye([30, 28, 26]).to_rgb8();
            for (x, y, pixel) in img.enumerate_pixels_mut() {
                if inside(f64::from(x) - 300.0, f64::from(y) - 200.0) {
                    pixel.0 = colour;
                }
            }
            DynamicImage::ImageRgb8(img)
        };
        let brown = painted([125, 62, 35], |x, y| (9.0..17.0).contains(&x.hypot(y)));
        assert!(brown.to_rgb8().pixels().any(|p| redness(p.0) > SURELY_RED));
        assert_eq!(found(&brown), None, "a brown iris");
        assert_eq!(
            found(&painted([200, 70, 70], |x, y| (x - 28.0).hypot(y) < 4.0)),
            None,
            "the corner of the eye"
        );
        assert_eq!(found(&painted([190, 40, 50], |x, y| x.hypot(y) > 17.0)), None, "red around it");
        let all_red = DynamicImage::ImageRgb8(RgbImage::from_pixel(600, 400, Rgb([190, 30, 40])));
        assert_eq!(found(&all_red), None);
    }

    /// As with a high ISO number: all of the pupil gets dark at the first time, not some dots of it.
    #[test]
    fn noise_does_not_break_the_pupil_up() {
        for red in [[214, 46, 48], [235, 100, 95], [130, 25, 28]] {
            let mut img = eye(red).to_rgb8();
            for (x, y, pixel) in img.enumerate_pixels_mut() {
                let mixed =
                    (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)).wrapping_mul(1_274_126_177);
                let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(2_246_822_519).to_le_bytes();
                for (value, dot) in pixel.0.iter_mut().zip(mixed) {
                    *value = (i32::from(*value) + i32::from(dot) / 4 - 32).clamp(0, 255) as u8;
                }
            }
            let img = DynamicImage::ImageRgb8(img);
            for place in [EyeAt::Point(303, 202), EyeAt::Found { x: 302, y: 199, reach: 34 }] {
                let pupil = find_pupil(&img, place).unwrap_or_else(|| panic!("{red:?} {place:?}"));
                assert!(pupil.area.w < 28 && pupil.area.h < 28, "{:?}", pupil.area);
                let done = apply_red_eye(&img, &pupil).to_rgb8();
                let still_red = done.enumerate_pixels().filter(|(x, y, p)| {
                    let away = (f64::from(*x) - 300.0).hypot(f64::from(*y) - 200.0);
                    away < 8.0 && i32::from(p[0]) - i32::from(p[1].max(p[2])) > 60
                });
                assert_eq!(still_red.count(), 0, "{red:?} {place:?}");
                let done = DynamicImage::ImageRgb8(done);
                assert_eq!(
                    find_pupil(&done, EyeAt::Found { x: 302, y: 199, reach: 34 }),
                    None,
                    "a second time"
                );
            }
        }
    }

    #[test]
    fn nothing_red_nothing_changed() {
        let img = eye([30, 28, 26]);
        assert_eq!(find_pupil(&img, EyeAt::Point(300, 200)), None);
        assert_eq!(find_pupil(&img, EyeAt::Point(100, 100)), None, "skin");
        assert_eq!(find_pupil(&img, EyeAt::Point(5000, 100)), None);
        // A red pullover is no eye.
        let red = DynamicImage::ImageRgb8(RgbImage::from_pixel(600, 400, Rgb([190, 30, 40])));
        assert_eq!(find_pupil(&red, EyeAt::Point(300, 200)), None);
        // Very small pictures, the corner.
        let tiny = DynamicImage::ImageRgb8(RgbImage::from_pixel(1, 1, Rgb([190, 30, 40])));
        assert_eq!(find_pupil(&tiny, EyeAt::Point(0, 0)), None);
    }
}
