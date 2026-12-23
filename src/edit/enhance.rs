// "Improve image" (task 23): what a photographer does by hand to make a good picture out of a flat one, measured
// from the image itself and without AI. In this order:
//
//   1. white balance: a slight colour cast is taken back (a sunset is meant to be orange, so only a little)
//   2. haze: far away things get their contrast and colour back (dark channel method, He et al.)
//   3. light: black and white point, brightness, open shadows, held back highlights
//   4. local contrast: the image is split into large areas of light and the detail in them; the detail is made
//      stronger, so clouds and waves become plastic without harder light overall
//   5. colour: pale colours gain more than strong ones, skin gains little; no channel is cut off
//   6. a little sharpening; for dark photos noise is smoothed before all of this
//
// Everything that is measured (and the maps of haze and light) comes from a small copy of the image, so the preview
// and the full image get the same treatment and 24 megapixels are done quickly. The maps are "guided filter"
// coefficients (He et al.): used with the full image's own brightness they follow its edges exactly.

use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};

use super::filters::par_rows;
use super::overlay::same_kind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Look {
    /// Better, but nobody notices that something was done.
    #[default]
    Natural,
    /// The postcard: depth, deep sky, strong colours.
    Wow,
    /// Photos taken in the dark: recognisable, without grey blacks and without coloured noise.
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Enhance {
    pub look: Look,
    /// 0 = the original, 1 = the full effect.
    pub strength: f32,
    /// Smooth the noise (only does something when there is noise).
    pub denoise: bool,
}

impl Default for Enhance {
    fn default() -> Self {
        Enhance { look: Look::Natural, strength: 0.8, denoise: false }
    }
}

/// How strong each step is.
struct Recipe {
    white_balance: f32,
    haze: f32,
    /// The lightest part of a dark image is moved up to white only as far as from here.
    white_from: f32,
    /// Brightness the middle of the image is moved to, how far of the way, and the limits of the exponent.
    target: f32,
    toward: f32,
    exponent: (f32, f32),
    shadows: f32,
    highlights: f32,
    /// S curve around the middle.
    contrast: f32,
    /// Factor for the detail.
    detail: f32,
    vibrance: f32,
    sharpen: f32,
}

impl Look {
    fn recipe(self) -> Recipe {
        match self {
            Look::Natural => Recipe {
                white_balance: 0.5,
                haze: 0.25,
                white_from: 0.55,
                target: 0.46,
                toward: 0.45,
                exponent: (0.7, 1.15),
                shadows: 0.10,
                highlights: 0.08,
                contrast: 0.12,
                detail: 1.2,
                vibrance: 0.18,
                sharpen: 0.15,
            },
            Look::Wow => Recipe {
                white_balance: 0.4,
                haze: 0.55,
                white_from: 0.5,
                target: 0.50,
                toward: 0.65,
                exponent: (0.65, 1.3),
                shadows: 0.16,
                highlights: 0.18,
                contrast: 0.30,
                detail: 1.6,
                vibrance: 0.45,
                sharpen: 0.3,
            },
            Look::Dark => Recipe {
                white_balance: 0.5,
                haze: 0.0,
                white_from: 0.16,
                target: 0.40,
                toward: 0.9,
                exponent: (0.36, 1.0),
                shadows: 0.12,
                highlights: 0.12,
                contrast: 0.15,
                detail: 1.25,
                vibrance: 0.12,
                sharpen: 0.0,
            },
        }
    }
}

/// Longest side of the small copy everything is measured on.
const SMALL: u32 = 512;

/// Brightness as the eye weighs the colours (Rec. 601), 0..1.
fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A grey image with float values.
#[derive(Clone)]
struct Plane {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Plane {
    fn map2(&self, other: &Plane, f: impl Fn(f32, f32) -> f32) -> Plane {
        let v = self.v.iter().zip(&other.v).map(|(a, b)| f(*a, *b)).collect();
        Plane { w: self.w, h: self.h, v }
    }

    /// Average over a (2r+1)² square (cut at the edges), at the same speed for every r.
    fn blur(&self, r: usize) -> Plane {
        let line = |get: &dyn Fn(usize) -> f32, set: &mut dyn FnMut(usize, f32), n: usize| {
            let mut sum = 0.0f64;
            for i in 0..=r.min(n - 1) {
                sum += f64::from(get(i));
            }
            for i in 0..n {
                let (from, to) = (i.saturating_sub(r), (i + r).min(n - 1));
                set(i, (sum / (to - from + 1) as f64) as f32);
                if i + r + 1 < n {
                    sum += f64::from(get(i + r + 1));
                }
                if i >= r {
                    sum -= f64::from(get(i - r));
                }
            }
        };
        let mut across = vec![0.0; self.v.len()];
        for y in 0..self.h {
            let row = &self.v[y * self.w..][..self.w];
            let out = &mut across[y * self.w..][..self.w];
            line(&|x| row[x], &mut |x, v| out[x] = v, self.w);
        }
        let mut both = vec![0.0; self.v.len()];
        for x in 0..self.w {
            line(&|y| across[y * self.w + x], &mut |y, v| both[y * self.w + x] = v, self.h);
        }
        Plane { w: self.w, h: self.h, v: both }
    }

    /// The smallest value in a (2r+1)² square.
    fn minimum(&self, r: usize) -> Plane {
        let mut across = vec![0.0; self.v.len()];
        for y in 0..self.h {
            let row = &self.v[y * self.w..][..self.w];
            for x in 0..self.w {
                let part = &row[x.saturating_sub(r)..(x + r + 1).min(self.w)];
                across[y * self.w + x] = part.iter().copied().fold(f32::MAX, f32::min);
            }
        }
        let mut both = vec![f32::MAX; self.v.len()];
        for y in 0..self.h {
            for from in y.saturating_sub(r)..(y + r + 1).min(self.h) {
                for x in 0..self.w {
                    both[y * self.w + x] = both[y * self.w + x].min(across[from * self.w + x]);
                }
            }
        }
        Plane { w: self.w, h: self.h, v: both }
    }

    /// Value between the pixels; `x`, `y` from 0 to 1 over the whole image.
    fn at(&self, x: f32, y: f32) -> f32 {
        let fx = (x * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let fy = (y * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let v = |x: usize, y: usize| self.v[y * self.w + x];
        let top = v(x0, y0) + (v(x1, y0) - v(x0, y0)) * tx;
        let bottom = v(x0, y1) + (v(x1, y1) - v(x0, y1)) * tx;
        top + (bottom - top) * ty
    }
}

/// `input` smoothed but with the edges of `guide`: input ≈ a · guide + b in every neighbourhood.
struct Guided {
    a: Plane,
    b: Plane,
}

impl Guided {
    fn new(guide: &Plane, input: &Plane, r: usize, eps: f32) -> Guided {
        let mean_g = guide.blur(r);
        let mean_i = input.blur(r);
        let corr_gi = guide.map2(input, |g, i| g * i).blur(r);
        let corr_gg = guide.map2(guide, |g, h| g * h).blur(r);
        let cov = corr_gi.map2(&mean_g.map2(&mean_i, |g, i| g * i), |c, m| c - m);
        let var = corr_gg.map2(&mean_g, |c, m| (c - m * m).max(0.0));
        let a = cov.map2(&var, |c, v| c / (v + eps));
        let b = mean_i.map2(&a.map2(&mean_g, |a, g| a * g), |i, ag| i - ag);
        Guided { a: a.blur(r), b: b.blur(r) }
    }

    fn at(&self, x: f32, y: f32, guide: f32) -> f32 {
        self.a.at(x, y) * guide + self.b.at(x, y)
    }
}

/// Everything measured on the small copy.
struct Plan {
    recipe: Recipe,
    gains: [f32; 3],
    air: [f32; 3],
    /// How much of the light comes from the thing itself and not from the haze (None: no haze).
    clear: Option<Guided>,
    base: Guided,
    curve: Vec<f32>,
    /// Pale images get more colour, strong ones less.
    vibrance: f32,
}

/// The value below which `part` (0..1) of the values lie.
fn percentile(sorted: &[f32], part: f32) -> f32 {
    sorted[((sorted.len() - 1) as f32 * part).round() as usize]
}

impl Plan {
    /// None: nothing to measure (fully transparent image).
    fn measure(img: &RgbaImage, look: Look) -> Option<Plan> {
        let recipe = look.recipe();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let seen: Vec<bool> = img.pixels().map(|p| p.0[3] >= 16).collect();
        if !seen.iter().any(|s| *s) {
            return None;
        }
        let mut colours: Vec<[f32; 3]> =
            img.pixels().map(|p| [0, 1, 2].map(|k| f32::from(p.0[k]) / 255.0)).collect();
        let gains = white_balance(&colours, &seen, recipe.white_balance);
        for c in &mut colours {
            *c = balanced(*c, gains);
        }

        let (clear, air) = haze(&colours, w, h, recipe.haze);
        if let Some(clear) = &clear {
            for (i, c) in colours.iter_mut().enumerate() {
                let (x, y) = position(i % w, i / w, w, h);
                *c = remove_haze(*c, clear.at(x, y, luma(*c)), air);
            }
        }

        let light = Plane { w, h, v: colours.iter().map(|c| luma(*c)).collect() };
        let base = Guided::new(&light, &light, (w.max(h) / 16).max(2), 0.012);
        let mut sorted: Vec<f32> = light.v.iter().zip(&seen).filter(|(_, s)| **s).map(|(v, _)| *v).collect();
        sorted.sort_by(f32::total_cmp);
        let curve = tone_curve(&sorted, &recipe);
        let colourful: f32 =
            colours.iter().zip(&seen).filter(|(_, s)| **s).map(|(c, _)| saturation(*c)).sum();
        let vibrance = recipe.vibrance * (0.30 / (colourful / sorted.len() as f32).max(0.01)).clamp(0.7, 1.9);
        Some(Plan { recipe, gains, air, clear, base, curve, vibrance })
    }

    fn curve_at(&self, x: f32) -> f32 {
        let at = x.clamp(0.0, 1.0) * (self.curve.len() - 1) as f32;
        let i = (at as usize).min(self.curve.len() - 2);
        self.curve[i] + (self.curve[i + 1] - self.curve[i]) * (at - i as f32)
    }

    /// The new colour of one pixel. `x`, `y`: its place (0..1), `edge`: how much it differs from its neighbours.
    fn pixel(&self, c: [f32; 3], x: f32, y: f32, edge: f32) -> [f32; 3] {
        let r = &self.recipe;
        // Only what was at the limit before may be there again.
        let top = c[0].max(c[1]).max(c[2]).max(0.985);
        let mut c = balanced(c, self.gains);
        if let Some(clear) = &self.clear {
            c = remove_haze(c, clear.at(x, y, luma(c)), self.air);
        }
        let light = luma(c);
        let base = self.base.at(x, y, light).clamp(0.0, 1.0);
        let detail = light - base;
        // Weak differences are noise or a smooth sky: they are not made stronger.
        let more = 1.0 + (r.detail - 1.0) * smoothstep(0.004, 0.03, detail.abs());
        let new_base = self.curve_at(base);
        // Where the light is raised, the detail in it is raised too (not without limit: it holds the noise).
        let lift = (new_base / base.max(0.01)).clamp(0.6, 2.2);
        let wanted = new_base + detail * more * lift + edge * r.sharpen;
        // Never lighter than a black pixel deserves: 0 stays 0 even in a light area.
        let floor = smoothstep(0.0, 0.03, light);
        let new_light = soft_limit(wanted * floor);

        // The colour follows the light, a little less than in proportion: otherwise lifted shadows glow.
        let ratio = new_light / light.max(0.004);
        let follow = if ratio > 1.0 { ratio.powf(0.8) } else { ratio.powf(0.9) };
        let chroma = [0, 1, 2].map(|k| c[k] - light);
        // Nearly grey things stay grey; pale colours gain more than strong ones; skin gains little.
        let saturation = saturation(c);
        let gain = (1.4 * (1.0 - saturation).powi(2) + 0.25) * smoothstep(0.03, 0.16, saturation);
        let boost = 1.0 + self.vibrance * gain * (1.0 - 0.7 * skin(c, saturation));
        let mut k = follow.min(3.0) * boost;
        // As much colour as fits: a cut off channel would change the hue.
        for v in chroma {
            if v > 0.0 {
                k = k.min((top - new_light).max(0.0) / v);
            } else if v < 0.0 {
                k = k.min(new_light / -v);
            }
        }
        chroma.map(|v| new_light + v * k)
    }
}

/// 0 = grey, 1 = as strong as possible.
fn saturation(c: [f32; 3]) -> f32 {
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if max > 0.0 {
        (max - min) / max
    } else {
        0.0
    }
}

fn position(x: usize, y: usize, w: usize, h: usize) -> (f32, f32) {
    ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)
}

/// The last tenth before white is bent, so light areas keep their drawing.
fn soft_limit(x: f32) -> f32 {
    const KNEE: f32 = 0.92;
    if x <= KNEE {
        x.max(0.0)
    } else {
        let room = 1.0 - KNEE;
        KNEE + room * (1.0 - (-(x - KNEE) / room).exp())
    }
}

/// 0..1: how much the colour looks like skin (orange, medium strong).
fn skin(c: [f32; 3], saturation: f32) -> f32 {
    let [r, g, b] = c;
    if !(r > g && g > b) {
        return 0.0;
    }
    // 0 = red, 1 = yellow
    let hue = (g - b) / (r - b);
    smoothstep(0.1, 0.25, hue)
        * (1.0 - smoothstep(0.65, 0.85, hue))
        * smoothstep(0.1, 0.2, saturation)
        * (1.0 - smoothstep(0.6, 0.75, saturation))
}

/// Factors for red, green, blue that take back a colour cast. Measured on the pixels that are nearly grey: if they all
/// lean to one side, that is the light and not the things.
fn white_balance(colours: &[[f32; 3]], seen: &[bool], amount: f32) -> [f32; 3] {
    let mut sum = [0.0f64; 3];
    let (mut count, mut all) = (0u32, 0u32);
    for (c, seen) in colours.iter().zip(seen) {
        let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        if !seen || max > 0.97 || max < 0.08 {
            continue;
        }
        all += 1;
        if (max - min) / max < 0.22 {
            count += 1;
            (0..3).for_each(|k| sum[k] += f64::from(c[k]));
        }
    }
    // Few grey things: nothing to go by.
    let sure = smoothstep(0.04, 0.25, count as f32 / all.max(1) as f32) * amount;
    let grey = sum.iter().sum::<f64>() / 3.0;
    if sure <= 0.0 || grey <= 0.0 {
        return [1.0; 3];
    }
    let gains = sum.map(|s| (1.0 + ((grey / s.max(1e-6)) as f32 - 1.0) * sure).clamp(0.9, 1.1));
    // The brightness stays.
    let keep = luma(gains);
    gains.map(|g| g / keep)
}

/// White balance of one pixel. White stays white: a lamp or a white sky holds no cast that could be seen.
fn balanced(c: [f32; 3], gains: [f32; 3]) -> [f32; 3] {
    let part = 1.0 - smoothstep(0.8, 1.0, c[0].max(c[1]).max(c[2]));
    [0, 1, 2].map(|k| (c[k] * (1.0 + (gains[k] - 1.0) * part)).min(1.0))
}

/// The haze: a map of how clear the view is, and the colour of the air. In a clear view almost every place has
/// something dark or strongly coloured near it; where the darkest value around is light, there is haze between.
fn haze(colours: &[[f32; 3]], w: usize, h: usize, amount: f32) -> (Option<Guided>, [f32; 3]) {
    if amount <= 0.0 || w.min(h) < 16 {
        return (None, [1.0; 3]);
    }
    let r = (w.max(h) / 40).max(1);
    let darkest = |scale: [f32; 3]| {
        let v = colours.iter().map(|c| (c[0] / scale[0]).min(c[1] / scale[1]).min(c[2] / scale[2])).collect();
        Plane { w, h, v }.minimum(r)
    };
    // The air: the colour of the haziest places.
    let dark = darkest([1.0; 3]);
    let mut order: Vec<usize> = (0..dark.v.len()).collect();
    let few = (order.len() / 200).max(1);
    order.select_nth_unstable_by(few - 1, |a, b| dark.v[*b].total_cmp(&dark.v[*a]));
    let mut air = [0.0f32; 3];
    order[..few].iter().for_each(|i| (0..3).for_each(|k| air[k] += colours[*i][k] / few as f32));
    let air = air.map(|v| v.clamp(0.5, 1.0));
    let clear = darkest(air);
    let clear = Plane { v: clear.v.iter().map(|d| 1.0 - amount * d.min(1.0)).collect(), ..clear };
    let light = Plane { w, h, v: colours.iter().map(|c| luma(*c)).collect() };
    (Some(Guided::new(&light, &clear, r * 3, 0.001)), air)
}

fn remove_haze(c: [f32; 3], clear: f32, air: [f32; 3]) -> [f32; 3] {
    let clear = clear.clamp(0.35, 1.0);
    [0, 1, 2].map(|k| ((c[k] - air[k]) / clear + air[k]).clamp(0.0, 1.0))
}

/// New brightness for old (256 steps + 1), from the sorted brightness values of the image.
fn tone_curve(sorted: &[f32], r: &Recipe) -> Vec<f32> {
    // Black and white point. A night photo without any white may be stretched, but not until its lamps burn.
    let black = percentile(sorted, 0.004).min(0.12) * 0.6;
    let white = percentile(sorted, 0.996).max(r.white_from);
    let white = white + (0.15 * (1.0 - white)).min(0.1 * white);
    let stretch = |x: f32| ((x - black) / (white - black)).clamp(0.0, 1.0);
    // The middle, between the median and the average: neither one lamp nor a black background decides alone.
    let median = stretch(percentile(sorted, 0.5));
    let average = sorted.iter().map(|v| stretch(*v)).sum::<f32>() / sorted.len() as f32;
    let middle = (0.5 * (median + average)).clamp(0.01, 0.95);
    let wanted = middle + (r.target - middle) * r.toward;
    let exponent = (wanted.ln() / middle.ln()).clamp(r.exponent.0, r.exponent.1);
    (0..=256)
        .map(|i| {
            let mut x = stretch(i as f32 / 256.0).powf(exponent);
            // Shadows opened, highlights held back (both 0 at black and white).
            x += r.shadows * x * (1.0 - x).powi(3) * 1.6;
            x -= r.highlights * x.powi(3) * (1.0 - x) * 1.6;
            let s = x * x * (3.0 - 2.0 * x);
            x + (s - x) * r.contrast
        })
        .collect()
}

/// The strength of the noise (standard deviation, 0..1): how much pixels differ from what their neighbours suggest
/// (Immerkær). Measured in the calmest parts, so that a meadow does not count as noise.
fn noise_level(img: &RgbaImage) -> f32 {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 24 || h < 24 {
        return 0.0;
    }
    let raw = img.as_raw();
    let light = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        luma([0, 1, 2].map(|k| f32::from(raw[i + k]) / 255.0))
    };
    const TILE: usize = 8;
    // At most about 128 x 128 tiles, spread over the image.
    let (step_x, step_y) = ((w / 128).max(TILE + 2), (h / 128).max(TILE + 2));
    let mut tiles = Vec::new();
    for ty in (1..h - TILE - 1).step_by(step_y) {
        for tx in (1..w - TILE - 1).step_by(step_x) {
            let mut sum = 0.0;
            for y in ty..ty + TILE {
                for x in tx..tx + TILE {
                    let corners =
                        light(x - 1, y - 1) + light(x + 1, y - 1) + light(x - 1, y + 1) + light(x + 1, y + 1);
                    let sides = light(x, y - 1) + light(x, y + 1) + light(x - 1, y) + light(x + 1, y);
                    sum += (corners - 2.0 * sides + 4.0 * light(x, y)).abs();
                }
            }
            tiles.push(sum / (TILE * TILE) as f32);
        }
    }
    tiles.sort_by(f32::total_cmp);
    percentile(&tiles, 0.3) * (std::f32::consts::PI / 2.0).sqrt() / 6.0
}

/// Smooths noise but not edges: every pixel becomes the average of the neighbours that are about as bright. Colour
/// noise is smoothed over a wider area, the eye sees it more and misses colour detail less.
fn smooth_noise(img: &RgbaImage, noise: f32) -> RgbaImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let raw = img.as_raw();
    let light: Vec<u8> = {
        let mut light = vec![0u8; w * h];
        par_rows(&mut light, w, |y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                let p = &raw[(y * w + x) * 4..][..3];
                *v = ((299 * u32::from(p[0]) + 587 * u32::from(p[1]) + 114 * u32::from(p[2]) + 500) / 1000)
                    as u8;
            }
        });
        light
    };
    // Weight for a difference in brightness (0..255).
    let sigma = (noise * 255.0 * 2.5).max(1.0);
    let weight: [f32; 256] = std::array::from_fn(|d| (-(d as f32).powi(2) / (2.0 * sigma * sigma)).exp());
    let mut out = img.clone();
    par_rows(&mut out, w * 4, |y, row| {
        for x in 0..w {
            let own = light[y * w + x];
            let (mut sum, mut total) = (0.0f32, 0.0f32);
            let (mut colour, mut colour_total) = ([0.0f32; 3], 0.0f32);
            for dy in -2i64..=2 {
                for dx in -2i64..=2 {
                    let near = |step: i64| {
                        let nx = (x as i64 + dx * step).clamp(0, w as i64 - 1) as usize;
                        let ny = (y as i64 + dy * step).clamp(0, h as i64 - 1) as usize;
                        ny * w + nx
                    };
                    let i = near(1);
                    let k = weight[usize::from(own.abs_diff(light[i]))];
                    sum += k * f32::from(light[i]);
                    total += k;
                    let i = near(3);
                    let k = weight[usize::from(own.abs_diff(light[i]))];
                    (0..3).for_each(|c| colour[c] += k * (f32::from(raw[i * 4 + c]) - f32::from(light[i])));
                    colour_total += k;
                }
            }
            let new_light = sum / total;
            for c in 0..3 {
                row[x * 4 + c] = (new_light + colour[c] / colour_total).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

/// As much smoothed as the image has noise; None: it has none to speak of (below about one step of 255).
fn without_noise(img: &RgbaImage) -> Option<RgbaImage> {
    let noise = noise_level(img);
    (noise > 0.005).then(|| smooth_noise(img, noise.min(0.12)))
}

/// Only the noise smoothed, nothing else changed. `strength` 0..1; None: there is nothing to do.
pub fn denoise(img: &DynamicImage, strength: f32) -> Option<DynamicImage> {
    let strength = if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 0.0 };
    if strength <= 0.0 {
        return None;
    }
    let source = img.to_rgba8();
    let mut out = without_noise(&source)?;
    let row = source.width() as usize * 4;
    let old = source.as_raw();
    par_rows(&mut out, row, |y, line| {
        for (new, old) in line.iter_mut().zip(&old[y * row..]) {
            let old = f32::from(*old);
            *new = (old + (f32::from(*new) - old) * strength).round() as u8;
        }
    });
    Some(same_kind(img, out))
}

/// The improved image. Alpha is never touched; images without alpha come back as RGB.
pub fn auto_enhance(img: &DynamicImage, e: &Enhance) -> DynamicImage {
    // A hand-edited settings file may hold "nan".
    let strength = if e.strength.is_finite() { e.strength.clamp(0.0, 1.0) } else { 0.0 };
    if strength <= 0.0 || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    let mut source = img.to_rgba8();
    let original = source.clone();
    if e.denoise {
        if let Some(smooth) = without_noise(&source) {
            source = smooth;
        }
    }
    let small = if source.width().max(source.height()) > SMALL {
        let scale = f64::from(SMALL) / f64::from(source.width().max(source.height()));
        let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
        image::imageops::thumbnail(&source, side(source.width()), side(source.height()))
    } else {
        source.clone()
    };
    let Some(plan) = Plan::measure(&small, e.look) else { return img.clone() };

    let (w, h) = (source.width() as usize, source.height() as usize);
    let raw = source.as_raw();
    let mut out = original;
    par_rows(&mut out, w * 4, |y, row| {
        let colour = |x: usize, y: usize| -> [f32; 3] {
            let i = (y * w + x) * 4;
            [0, 1, 2].map(|k| f32::from(raw[i + k]) / 255.0)
        };
        for x in 0..w {
            let c = colour(x, y);
            let edge = if plan.recipe.sharpen > 0.0 {
                let around = luma(colour(x.saturating_sub(1), y))
                    + luma(colour((x + 1).min(w - 1), y))
                    + luma(colour(x, y.saturating_sub(1)))
                    + luma(colour(x, (y + 1).min(h - 1)));
                // Limited: hard edges need no more, and noise is no edge.
                let edge = luma(c) - around / 4.0;
                edge.clamp(-0.06, 0.06) * smoothstep(0.004, 0.02, edge.abs())
            } else {
                0.0
            };
            let (px, py) = position(x, y, w, h);
            let new = plan.pixel(c, px, py, edge);
            for k in 0..3 {
                let old = f32::from(row[x * 4 + k]);
                row[x * 4 + k] = (old + (new[k] * 255.0 - old) * strength).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    if img.color().has_alpha() {
        DynamicImage::ImageRgba8(out)
    } else {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(out).to_rgb8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba};

    fn full(look: Look) -> Enhance {
        Enhance { look, strength: 1.0, denoise: false }
    }

    fn average(img: &DynamicImage) -> f32 {
        let grey = img.to_luma8();
        grey.as_raw().iter().map(|v| f32::from(*v)).sum::<f32>() / grey.as_raw().len() as f32
    }

    /// A "photo": light falling from top to bottom between `dark` and `light`, some texture and colour.
    fn scene(dark: f32, light: f32) -> DynamicImage {
        let img = RgbImage::from_fn(320, 240, |x, y| {
            let ground = light + (dark - light) * y as f32 / 239.0;
            let texture = ((x as f32 / 5.0).sin() * (y as f32 / 7.0).cos()) * (light - dark) * 0.08;
            let v = ground + texture;
            let warm = if x < 160 { 1.12 } else { 0.92 };
            Rgb([v * warm, v, v / warm].map(|c| c.round().clamp(0.0, 255.0) as u8))
        });
        DynamicImage::ImageRgb8(img)
    }

    fn at_white(img: &DynamicImage) -> f32 {
        let rgb = img.to_rgb8();
        rgb.as_raw().iter().filter(|v| **v == 255).count() as f32 / rgb.as_raw().len() as f32
    }

    #[test]
    fn dark_image_gets_brighter() {
        let dark = scene(2.0, 60.0);
        assert!((25.0..36.0).contains(&average(&dark)), "{}", average(&dark));
        let new = average(&auto_enhance(&dark, &full(Look::Dark)));
        assert!((80.0..130.0).contains(&new), "{new}");
        let natural = average(&auto_enhance(&dark, &full(Look::Natural)));
        assert!(natural > average(&dark) && natural < new, "natural stays careful: {natural}");
    }

    #[test]
    fn blacks_stay_black() {
        for look in [Look::Natural, Look::Wow, Look::Dark] {
            let mut img = scene(5.0, 70.0).to_rgb8();
            for (x, y) in [(20, 20), (160, 120), (300, 230)] {
                for i in 0..36 {
                    img.put_pixel(x + i % 6, y + i / 6, Rgb([0, 0, 0]));
                }
            }
            let out = auto_enhance(&DynamicImage::ImageRgb8(img), &full(look)).to_rgb8();
            for (x, y) in [(22, 22), (162, 122), (302, 232)] {
                let p = out.get_pixel(x, y).0;
                assert!(p.iter().all(|v| *v < 10), "{look:?}: {p:?}");
            }
        }
    }

    #[test]
    fn no_new_clipping() {
        for look in [Look::Natural, Look::Wow, Look::Dark] {
            for img in [scene(2.0, 60.0), scene(20.0, 230.0), scene(120.0, 250.0)] {
                let new = at_white(&auto_enhance(&img, &full(look)));
                assert!(new - at_white(&img) <= 0.01, "{look:?}: {new}");
            }
        }
    }

    #[test]
    fn good_image_changes_little() {
        let good = scene(8.0, 235.0);
        let new = auto_enhance(&good, &Enhance::default());
        let (a, b) = (good.to_rgb8(), new.to_rgb8());
        let diff: f32 = a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| f32::from(a.abs_diff(*b))).sum();
        let diff = diff / a.as_raw().len() as f32;
        assert!(diff <= 8.0, "{diff}");
    }

    #[test]
    fn flat_image_gets_contrast_and_colour() {
        let flat = scene(95.0, 165.0);
        let spread = |img: &DynamicImage| {
            let mut v = img.to_luma8().into_raw();
            v.sort();
            i32::from(v[v.len() * 95 / 100]) - i32::from(v[v.len() * 5 / 100])
        };
        let colour = |img: &DynamicImage| {
            let rgb = img.to_rgb8();
            rgb.pixels()
                .map(|p| u64::from(p.0.iter().max().unwrap() - p.0.iter().min().unwrap()))
                .sum::<u64>()
        };
        let natural = auto_enhance(&flat, &full(Look::Natural));
        let wow = auto_enhance(&flat, &full(Look::Wow));
        assert!(spread(&natural) > spread(&flat) + 20, "{} {}", spread(&natural), spread(&flat));
        assert!(spread(&wow) > spread(&natural), "{} {}", spread(&wow), spread(&natural));
        assert!(colour(&wow) > colour(&natural) && colour(&natural) > colour(&flat));
    }

    #[test]
    fn strength_zero_is_identity() {
        let img = scene(20.0, 200.0);
        for look in [Look::Natural, Look::Wow, Look::Dark] {
            assert_eq!(auto_enhance(&img, &Enhance { look, strength: 0.0, denoise: true }), img);
        }
    }

    #[test]
    fn alpha_untouched() {
        let mut img = scene(5.0, 90.0).to_rgba8();
        img.enumerate_pixels_mut().for_each(|(x, y, p)| p.0[3] = (x + y) as u8);
        let img = DynamicImage::ImageRgba8(img);
        let e = Enhance { denoise: true, ..full(Look::Wow) };
        let out = auto_enhance(&img, &e);
        assert!(out.to_rgba8().pixels().zip(img.to_rgba8().pixels()).all(|(a, b)| a.0[3] == b.0[3]));
        // Nothing to see at all, and very small images.
        let nothing = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 40, Rgba([9, 9, 9, 0])));
        assert_eq!(auto_enhance(&nothing, &e), nothing);
        for (w, h) in [(1, 1), (1, 300), (700, 1), (3, 2)] {
            let tiny = DynamicImage::ImageRgb8(RgbImage::from_pixel(w, h, Rgb([40, 80, 120])));
            assert_eq!(auto_enhance(&tiny, &e).width(), w);
        }
    }

    #[test]
    fn grey_stays_grey() {
        let grey = DynamicImage::ImageLuma8(scene(20.0, 180.0).to_luma8());
        for look in [Look::Natural, Look::Wow, Look::Dark] {
            let out = auto_enhance(&grey, &full(look)).to_rgb8();
            assert!(out.pixels().all(|p| p.0[0].abs_diff(p.0[1]) <= 1 && p.0[1].abs_diff(p.0[2]) <= 1));
        }
    }

    #[test]
    fn preview_and_full_image_agree() {
        let big = scene(10.0, 120.0).resize_exact(1600, 1200, image::imageops::FilterType::Triangle);
        let small = big.thumbnail(400, 300);
        for look in [Look::Natural, Look::Wow, Look::Dark] {
            let a = auto_enhance(&big, &full(look)).thumbnail(400, 300).to_rgb8();
            let b = auto_enhance(&small, &full(look)).to_rgb8();
            let diff: f32 = a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| f32::from(a.abs_diff(*b))).sum();
            assert!(diff / (a.as_raw().len() as f32) < 3.0, "{look:?}: {}", diff / a.as_raw().len() as f32);
        }
    }

    #[test]
    fn noise_is_smoothed_and_edges_stay() {
        // Pseudo random, the same every time.
        let mut seed = 12345u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed >> 16) % 25) as i32 - 12
        };
        let clean = |x: u32| if x < 100 { 50 } else { 150 };
        let img = RgbaImage::from_fn(200, 120, |x, _| {
            let v = |n: i32| (clean(x) + n).clamp(0, 255) as u8;
            Rgba([v(noise()), v(noise()), v(noise()), 255])
        });
        let level = noise_level(&img);
        assert!((0.01..0.04).contains(&level), "{level}");
        let out = smooth_noise(&img, level);
        let error = |img: &RgbaImage| {
            let sum: i32 = img.enumerate_pixels().map(|(x, _, p)| (i32::from(p.0[1]) - clean(x)).abs()).sum();
            sum as f32 / 24000.0
        };
        assert!(error(&out) < error(&img) / 2.0, "{} {}", error(&out), error(&img));
        assert!(out.get_pixel(97, 60).0[1] < 75 && out.get_pixel(102, 60).0[1] > 125);
        assert!(noise_level(&scene(10.0, 200.0).to_rgba8()) < 0.005, "a clean image has none");
    }
}
