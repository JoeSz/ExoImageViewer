// Straightening a paper that was photographed at an angle (round 3, task 29): the four corners, the regular rectangle
// made of them, and the look of a scanned document (white paper, no shadows).

use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};

use super::drawing::Point;
use super::filters::par_rows;
use super::overlay::same_kind;

/// Top left, top right, bottom right, bottom left, in image pixels.
pub type Quad = [Point; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PaperRatio {
    /// From the four corners.
    #[default]
    Auto,
    A4Portrait,
    A4Landscape,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PaperLook {
    /// As photographed.
    #[default]
    Photo,
    /// White paper, shadows evened out.
    Color,
    BlackWhite,
}

/// What the next straightening starts with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StraightenSettings {
    pub ratio: PaperRatio,
    /// Width and height for `PaperRatio::Free`, in any unit.
    pub free: (f32, f32),
    pub look: PaperLook,
}

impl Default for StraightenSettings {
    fn default() -> Self {
        Self { ratio: PaperRatio::Auto, free: (3.0, 4.0), look: PaperLook::Photo }
    }
}

impl StraightenSettings {
    /// Width / height, None: from the corners.
    pub fn aspect(&self) -> Option<f64> {
        match self.ratio {
            PaperRatio::Auto => None,
            PaperRatio::A4Portrait => Some(210.0 / 297.0),
            PaperRatio::A4Landscape => Some(297.0 / 210.0),
            PaperRatio::Free => {
                let aspect = f64::from(self.free.0) / f64::from(self.free.1);
                (aspect.is_finite() && aspect > 0.0).then_some(aspect.clamp(0.05, 20.0))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Straighten {
    pub corners: Quad,
    pub aspect: Option<f64>,
    pub look: PaperLook,
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Going round, every corner turns the same way and none is squashed flat.
pub fn is_usable(q: &Quad) -> bool {
    (0..4).all(|i| {
        let (a, b, c) = (q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
        let cross = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
        let lengths = distance(a, b) * distance(b, c);
        lengths > 1.0 && cross > 0.02 * lengths
    })
}

/// The corners a little inside the image, for a start without anything better.
pub fn inset(w: u32, h: u32, part: f64) -> Quad {
    let (w, h) = (f64::from(w), f64::from(h));
    let (dx, dy) = (w * part, h * part);
    [(dx, dy), (w - dx, dy), (w - dx, h - dy), (dx, h - dy)]
}

/// Width / height of the real paper. The perspective tells it (Zhang and He, "Whiteboard scanning"), as long as the
/// middle of the image is the middle of the photo; where that gives nothing sensible: from the lengths of the sides.
pub fn natural_aspect(q: &Quad, w: u32, h: u32) -> f64 {
    let sides = (distance(q[0], q[1]) + distance(q[3], q[2])) / (distance(q[0], q[3]) + distance(q[1], q[2]));
    let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
    let m = |p: Point| [p.0 - cx, p.1 - cy, 1.0];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (m1, m2, m3, m4) = (m(q[0]), m(q[1]), m(q[3]), m(q[2]));
    let k2 = dot(cross(m1, m4), m3) / dot(cross(m2, m4), m3);
    let k3 = dot(cross(m1, m4), m2) / dot(cross(m3, m4), m2);
    let n2: [f64; 3] = std::array::from_fn(|i| k2 * m2[i] - m1[i]);
    let n3: [f64; 3] = std::array::from_fn(|i| k3 * m3[i] - m1[i]);
    // Focal length of the camera in pixels: known only when both directions run together somewhere.
    let f2 = -(n2[0] * n3[0] + n2[1] * n3[1]) / (n2[2] * n3[2]);
    let longer = f64::from(w.max(h));
    let sensible = f2.is_finite() && f2 > (0.4 * longer).powi(2) && f2 < (6.0 * longer).powi(2);
    let f2 = if sensible { f2 } else { longer * longer };
    let len = |n: [f64; 3]| ((n[0] * n[0] + n[1] * n[1]) / f2 + n[2] * n[2]).sqrt();
    let aspect = len(n2) / len(n3);
    if aspect.is_finite() && aspect > sides / 2.5 && aspect < sides * 2.5 {
        aspect
    } else {
        sides
    }
}

/// Size of the result: as many pixels as the paper has in the image, in the wanted shape.
pub fn output_size(q: &Quad, aspect: Option<f64>, w: u32, h: u32) -> (u32, u32) {
    let aspect = aspect.unwrap_or_else(|| natural_aspect(q, w, h)).clamp(0.02, 50.0);
    let across = distance(q[0], q[1]).max(distance(q[3], q[2]));
    let down = distance(q[0], q[3]).max(distance(q[1], q[2]));
    let (mut ow, mut oh) =
        if across / down < aspect { (down * aspect, down) } else { (across, across / aspect) };
    // A very flat view would be blown up without gaining anything.
    let most = (f64::from(w) * f64::from(h) * 1.5).max(10_000.0);
    let shrink = (most / (ow * oh)).sqrt().min(1.0);
    ow *= shrink;
    oh *= shrink;
    ((ow.round() as u32).max(1), (oh.round() as u32).max(1))
}

/// Maps the unit square onto the corners.
struct Projection {
    m: [f64; 8],
}

impl Projection {
    fn new(q: &Quad) -> Projection {
        let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = *q;
        let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
        let (dx1, dx2, dy1, dy2) = (x1 - x2, x3 - x2, y1 - y2, y3 - y2);
        let den = dx1 * dy2 - dx2 * dy1;
        let (g, h) = ((sx * dy2 - dx2 * sy) / den, (dx1 * sy - sx * dy1) / den);
        Projection {
            m: [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h],
        }
    }

    fn at(&self, u: f64, v: f64) -> Point {
        let m = &self.m;
        let w = m[6] * u + m[7] * v + 1.0;
        ((m[0] * u + m[1] * v + m[2]) / w, (m[3] * u + m[4] * v + m[5]) / w)
    }
}

/// Weights of the four neighbours (Catmull-Rom: letters stay sharp).
fn cubic(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [-0.5 * t + t2 - 0.5 * t3, 1.0 - 2.5 * t2 + 1.5 * t3, 0.5 * t + 2.0 * t2 - 1.5 * t3, -0.5 * t2 + 0.5 * t3]
}

/// The paper between the corners as a regular rectangle of `w` x `h`.
fn warp(src: &RgbaImage, q: &Quad, w: u32, h: u32) -> RgbaImage {
    let projection = Projection::new(q);
    let (sw, sh) = (src.width() as i64, src.height() as i64);
    let raw = src.as_raw();
    let mut out = RgbaImage::new(w, h);
    par_rows(&mut out, w as usize * 4, |y, row| {
        let v = (y as f64 + 0.5) / f64::from(h);
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (fx, fy) = projection.at((x as f64 + 0.5) / f64::from(w), v);
            let (fx, fy) = (fx - 0.5, fy - 0.5);
            let (x0, y0) = (fx.floor(), fy.floor());
            let (wx, wy) = (cubic((fx - x0) as f32), cubic((fy - y0) as f32));
            // Premultiplied, so transparent neighbours do not colour the edge.
            let mut sum = [0f32; 4];
            for (j, wy) in wy.iter().enumerate() {
                let sy = (y0 as i64 + j as i64 - 1).clamp(0, sh - 1);
                for (i, wx) in wx.iter().enumerate() {
                    let sx = (x0 as i64 + i as i64 - 1).clamp(0, sw - 1);
                    let p = &raw[((sy * sw + sx) * 4) as usize..][..4];
                    let alpha = wx * wy * f32::from(p[3]);
                    for k in 0..3 {
                        sum[k] += f32::from(p[k]) * alpha;
                    }
                    sum[3] += alpha;
                }
            }
            if sum[3] > 0.5 {
                for k in 0..3 {
                    px[k] = (sum[k] / sum[3]).round().clamp(0.0, 255.0) as u8;
                }
                px[3] = sum[3].round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

pub fn apply_straighten(img: &DynamicImage, s: &Straighten) -> DynamicImage {
    if !is_usable(&s.corners) {
        return img.clone();
    }
    let (w, h) = output_size(&s.corners, s.aspect, img.width(), img.height());
    straighten_to(img, s, w, h)
}

/// The same in a given size (the small preview).
pub fn straighten_to(img: &DynamicImage, s: &Straighten, w: u32, h: u32) -> DynamicImage {
    let mut out = warp(&img.to_rgba8(), &s.corners, w.max(1), h.max(1));
    match s.look {
        PaperLook::Photo => {}
        PaperLook::Color => clean_paper(&mut out, false),
        PaperLook::BlackWhite => clean_paper(&mut out, true),
    }
    same_kind(img, out)
}

// ---------------------------------------------------------------------------------------------------------------
// The look of a scan

/// A grey image with float values (0..255).
struct Grey {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Grey {
    /// Every value becomes the best (by `better`) within `r` pixels, first along the rows, then the columns.
    fn extreme(&mut self, r: usize, better: fn(f32, f32) -> f32) {
        let mut line = Vec::new();
        for y in 0..self.h {
            let row = &mut self.v[y * self.w..][..self.w];
            line.clear();
            line.extend_from_slice(row);
            for (x, v) in row.iter_mut().enumerate() {
                let near = &line[x.saturating_sub(r)..(x + r + 1).min(line.len())];
                *v = near.iter().copied().fold(near[0], better);
            }
        }
        for x in 0..self.w {
            line.clear();
            line.extend((0..self.h).map(|y| self.v[y * self.w + x]));
            for y in 0..self.h {
                let near = &line[y.saturating_sub(r)..(y + r + 1).min(line.len())];
                self.v[y * self.w + x] = near.iter().copied().fold(near[0], better);
            }
        }
    }

    /// Dark things narrower than 2r (letters, lines) disappear; edges of large areas stay where they are.
    fn without_ink(&mut self, r: usize) {
        self.extreme(r, f32::max);
        self.extreme(r, f32::min);
    }

    fn blur(&mut self, r: usize) {
        let mean = |line: &[f32], i: usize| {
            let near = &line[i.saturating_sub(r)..(i + r + 1).min(line.len())];
            near.iter().sum::<f32>() / near.len() as f32
        };
        let mut line = Vec::new();
        for y in 0..self.h {
            line.clear();
            line.extend_from_slice(&self.v[y * self.w..][..self.w]);
            for x in 0..self.w {
                self.v[y * self.w + x] = mean(&line, x);
            }
        }
        for x in 0..self.w {
            line.clear();
            line.extend((0..self.h).map(|y| self.v[y * self.w + x]));
            for y in 0..self.h {
                self.v[y * self.w + x] = mean(&line, y);
            }
        }
    }

    /// Between the pixels, the edge goes on outside.
    fn at(&self, x: f64, y: f64) -> f32 {
        let x = (x - 0.5).clamp(0.0, (self.w - 1) as f64);
        let y = (y - 0.5).clamp(0.0, (self.h - 1) as f64);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let v = |x: usize, y: usize| self.v[y * self.w + x];
        mix(mix(v(x0, y0), v(x1, y0), tx), mix(v(x0, y1), v(x1, y1), tx), ty)
    }

    fn part(&self, part: f64) -> f32 {
        let mut sorted = self.v.clone();
        sorted.sort_by(f32::total_cmp);
        sorted[((sorted.len() - 1) as f64 * part) as usize]
    }
}

fn luma(p: &[f32]) -> f32 {
    0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]
}

/// The paper becomes white everywhere: every place is divided by the brightness (and tint) of the paper around it.
fn clean_paper(img: &mut RgbaImage, black_white: bool) {
    let (w, h) = img.dimensions();
    let shrink = (640.0 / f64::from(w.max(h))).min(1.0);
    let side = |v: u32| ((f64::from(v) * shrink).round() as u32).max(1);
    let small = image::imageops::thumbnail(img, side(w), side(h));
    let (sw, sh) = (small.width() as usize, small.height() as usize);
    let r = (sw.max(sh) / 48).max(2);
    let paper: [Grey; 3] = std::array::from_fn(|k| {
        let v = small.pixels().map(|p| f32::from(p[k])).collect();
        let mut plane = Grey { w: sw, h: sh, v };
        plane.without_ink(r);
        plane.blur(r / 3 + 1);
        // Something large and dark is a picture on the paper, not a shadow.
        let least = plane.part(0.9) * 0.45;
        plane.v.iter_mut().for_each(|v| *v = v.max(least).max(1.0));
        plane
    });
    // How dark the ink is, compared with the paper.
    let mut ink: Vec<f32> = small
        .pixels()
        .enumerate()
        .map(|(i, p)| luma(&std::array::from_fn::<f32, 3, _>(|k| f32::from(p[k]) / paper[k].v[i])))
        .collect();
    ink.sort_by(f32::total_cmp);
    let black = ink[ink.len() / 200].clamp(0.0, 0.45);
    let white = 0.92;
    let (sx, sy) = (sw as f64 / f64::from(w), sh as f64 / f64::from(h));
    par_rows(img, w as usize * 4, |y, row| {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let place = ((x as f64 + 0.5) * sx, (y as f64 + 0.5) * sy);
            let mut c: [f32; 3] = std::array::from_fn(|k| {
                let part = f32::from(px[k]) / paper[k].at(place.0, place.1);
                (part - black) / (white - black)
            });
            if black_white {
                // Steep, but not hard: the edges of the letters stay smooth.
                let t = ((luma(&c) - 0.42) / 0.36).clamp(0.0, 1.0);
                c = [t * t * (3.0 - 2.0 * t); 3];
            }
            for k in 0..3 {
                px[k] = (c[k] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Finding the corners

/// x * cos + y * sin = rho
#[derive(Debug, Clone, Copy)]
struct Line {
    cos: f64,
    sin: f64,
    rho: f64,
}

impl Line {
    fn meet(&self, other: &Line) -> Option<Point> {
        let det = self.cos * other.sin - self.sin * other.cos;
        (det.abs() > 0.1).then(|| {
            (
                (self.rho * other.sin - other.rho * self.sin) / det,
                (self.cos * other.rho - other.cos * self.rho) / det,
            )
        })
    }
}

fn grey_copy(img: &DynamicImage, longest: u32) -> (Grey, f64) {
    let (w, h) = (img.width(), img.height());
    let scale = (f64::from(longest) / f64::from(w.max(h))).min(1.0);
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    let small = img.thumbnail_exact(side(w), side(h)).to_rgb8();
    let v = small.pixels().map(|p| luma(&p.0.map(f32::from))).collect();
    (Grey { w: small.width() as usize, h: small.height() as usize, v }, scale)
}

/// The corners of a sheet of paper on the image, if there is one that can be told apart from what is around it.
/// Straight edges are looked for (Hough transform); of all four-sided shapes made of them the one wins whose edges are
/// real all the way round, with the same side brighter everywhere.
pub fn find_paper(img: &DynamicImage) -> Option<Quad> {
    if img.width().min(img.height()) < 40 {
        return None;
    }
    let (mut grey, scale) = grey_copy(img, 480);
    grey.without_ink(5);
    grey.blur(1);
    let (across, down) = strong_lines(&grey);
    let (w, h) = (grey.w as f64, grey.h as f64);
    let mut best: Option<(f64, Quad, bool)> = None;
    for (i, a) in across.iter().enumerate() {
        for b in &across[i + 1..] {
            for (j, c) in down.iter().enumerate() {
                for d in &down[j + 1..] {
                    let Some(quad) = shape(a, b, c, d) else { continue };
                    let inside =
                        |p: &Point| p.0 > -0.02 * w && p.0 < 1.02 * w && p.1 > -0.02 * h && p.1 < 1.02 * h;
                    if !quad.iter().all(inside) || !is_usable(&quad) {
                        continue;
                    }
                    let area = area(&quad) / (w * h);
                    if area < 0.1 {
                        continue;
                    }
                    for bright in [true, false] {
                        let sides: [f64; 4] =
                            std::array::from_fn(|i| support(&grey, quad[i], quad[(i + 1) % 4], bright));
                        let (mean, least) =
                            (sides.iter().sum::<f64>() / 4.0, sides.iter().copied().fold(1.0, f64::min));
                        if mean < 0.75 || least < 0.5 {
                            continue;
                        }
                        // Paper is mostly brighter than what it lies on, and the biggest shape is meant.
                        let score = mean * (0.6 + 0.4 * area.sqrt()) * if bright { 1.0 } else { 0.85 };
                        if best.as_ref().is_none_or(|(s, ..)| score > *s) {
                            best = Some((score, quad, bright));
                        }
                    }
                }
            }
        }
    }
    let (_, mut quad, bright) = best?;
    // Exact places: first on the small copy, then on a bigger one.
    quad = refine(&grey, &quad, 7.0, bright);
    let to = |q: &Quad, f: f64| q.map(|p| (p.0 * f, p.1 * f));
    let (fine, fine_scale) = grey_copy(img, 1920);
    let factor = fine_scale / scale;
    quad = refine(&fine, &to(&quad, factor), 2.5 * factor, bright);
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let quad = to(&quad, 1.0 / fine_scale).map(|p| (p.0.clamp(0.0, w), p.1.clamp(0.0, h)));
    is_usable(&quad).then_some(quad)
}

fn area(q: &Quad) -> f64 {
    (0..4).map(|i| q[i].0 * q[(i + 1) % 4].1 - q[(i + 1) % 4].0 * q[i].1).sum::<f64>().abs() / 2.0
}

/// Two lines from left to right and two from top to bottom, as corners in the right order.
fn shape(a: &Line, b: &Line, c: &Line, d: &Line) -> Option<Quad> {
    let (p, q, r, s) = (a.meet(c)?, a.meet(d)?, b.meet(d)?, b.meet(c)?);
    let quad = [p, q, r, s];
    let middle = quad.iter().fold((0.0, 0.0), |m, p| (m.0 + p.0 / 4.0, m.1 + p.1 / 4.0));
    let mut sorted = [None; 4];
    for p in quad {
        let place = match (p.0 < middle.0, p.1 < middle.1) {
            (true, true) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, false) => 3,
        };
        sorted[place] = Some(p);
    }
    Some([sorted[0]?, sorted[1]?, sorted[2]?, sorted[3]?])
}

/// How much of the side from `a` to `b` is a real edge (0..1), the inside being brighter (or darker).
fn support(grey: &Grey, a: Point, b: Point, bright: bool) -> f64 {
    const SAMPLES: usize = 32;
    let length = distance(a, b).max(1.0);
    // Going round clockwise (y points down) the inside is on the right hand.
    let (nx, ny) = (-(b.1 - a.1) / length, (b.0 - a.0) / length);
    let hits = (0..SAMPLES)
        .filter(|i| {
            let t = (*i as f64 + 0.5) / SAMPLES as f64;
            let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let inside = grey.at(x + nx * 4.0, y + ny * 4.0);
            let outside = grey.at(x - nx * 4.0, y - ny * 4.0);
            let step = if bright { inside - outside } else { outside - inside };
            step > 9.0
        })
        .count();
    hits as f64 / SAMPLES as f64
}

/// The strongest straight edges: from left to right, and from top to bottom.
fn strong_lines(grey: &Grey) -> (Vec<Line>, Vec<Line>) {
    const STEPS: usize = 360; // half degrees
    let (w, h) = (grey.w, grey.h);
    let reach = (w as f64).hypot(h as f64).ceil() as usize + 1;
    let angles: Vec<(f64, f64)> =
        (0..STEPS).map(|i| (i as f64 * std::f64::consts::PI / STEPS as f64).sin_cos()).collect();
    let mut votes = vec![0f32; STEPS * reach * 2];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let v = |dx: usize, dy: usize| grey.v[(y + dy - 1) * w + x + dx - 1];
            let gx = v(2, 0) + 2.0 * v(2, 1) + v(2, 2) - v(0, 0) - 2.0 * v(0, 1) - v(0, 2);
            let gy = v(0, 2) + 2.0 * v(1, 2) + v(2, 2) - v(0, 0) - 2.0 * v(1, 0) - v(2, 0);
            let strength = gx.hypot(gy) / 4.0;
            if strength < 5.0 {
                continue;
            }
            // An edge votes only for lines in its own direction.
            let angle = f64::from(gy).atan2(f64::from(gx)).rem_euclid(std::f64::consts::PI);
            let middle = (angle / std::f64::consts::PI * STEPS as f64).round() as i64;
            for step in middle - 5..=middle + 5 {
                let step = step.rem_euclid(STEPS as i64) as usize;
                let (sin, cos) = angles[step];
                let rho = (x as f64 + 0.5) * cos + (y as f64 + 0.5) * sin;
                votes[step * reach * 2 + (rho + reach as f64) as usize] += strength.min(30.0);
            }
        }
    }
    let mut across = Vec::new();
    let mut down = Vec::new();
    let least = 4.0 * w.min(h) as f32 * 0.2;
    // The strongest first; its neighbours are the same edge.
    for _ in 0..40 {
        let Some((index, &strength)) = votes.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)) else {
            break;
        };
        if strength < least {
            break;
        }
        let (step, place) = (index / (reach * 2), index % (reach * 2));
        let (sin, cos) = angles[step];
        let line = Line { cos, sin, rho: place as f64 + 0.5 - reach as f64 };
        let list = if (STEPS / 4..STEPS * 3 / 4).contains(&step) { &mut across } else { &mut down };
        if list.len() < 11 {
            list.push(line);
        }
        for near in -10i64..=10 {
            let other = step as i64 + near;
            // Past 180 degrees the same line has the other sign.
            let turned = !(0..STEPS as i64).contains(&other);
            let other = other.rem_euclid(STEPS as i64) as usize;
            let place = if turned { reach * 2 - 1 - place } else { place };
            for p in place.saturating_sub(7)..(place + 8).min(reach * 2) {
                votes[other * reach * 2 + p] = 0.0;
            }
        }
    }
    (across, down)
}

/// Moves every side onto the strongest edge within `r` pixels and takes the corners from there.
fn refine(grey: &Grey, quad: &Quad, r: f64, bright: bool) -> Quad {
    const SAMPLES: usize = 60;
    let lines: Vec<Option<Line>> = (0..4)
        .map(|i| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            let length = distance(a, b).max(1.0);
            let (nx, ny) = (-(b.1 - a.1) / length, (b.0 - a.0) / length);
            let window = (r / 3.0).clamp(1.0, 4.0);
            let mut points: Vec<Point> = (0..SAMPLES)
                .filter_map(|i| {
                    let t = 0.06 + 0.88 * (i as f64 + 0.5) / SAMPLES as f64;
                    let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    let side = |from: f64, sign: f64| {
                        let mut sum = 0.0;
                        for k in [0.25, 0.6, 1.0] {
                            let d = from + sign * window * k;
                            sum += grey.at(x + nx * d, y + ny * d);
                        }
                        sum / 3.0
                    };
                    let steps = (r * 4.0) as i64;
                    let best = (-steps..=steps)
                        .map(|s| {
                            let d = s as f64 / 4.0;
                            let step = side(d, 1.0) - side(d, -1.0);
                            (d, if bright { step } else { -step })
                        })
                        .max_by(|a, b| a.1.total_cmp(&b.1))?;
                    (best.1 > 5.0).then_some((x + nx * best.0, y + ny * best.0))
                })
                .collect();
            // Without the points that are off (a pen beside the paper, a grain in the wood).
            let mut line = fit(&points)?;
            for limit in [r / 2.0, r / 4.0, 1.0] {
                points.retain(|p| (p.0 * line.cos + p.1 * line.sin - line.rho).abs() <= limit.max(1.0));
                if points.len() < SAMPLES / 4 {
                    return None;
                }
                line = fit(&points)?;
            }
            Some(line)
        })
        .collect();
    std::array::from_fn(|i| {
        let corner = lines[(i + 3) % 4].zip(lines[i]).and_then(|(a, b)| a.meet(&b));
        corner.filter(|p| distance(*p, quad[i]) < r * 3.0).unwrap_or(quad[i])
    })
}

/// The straight line through the points (least squares).
fn fit(points: &[Point]) -> Option<Line> {
    if points.len() < 2 {
        return None;
    }
    let n = points.len() as f64;
    let (mx, my) = points.iter().fold((0.0, 0.0), |m, p| (m.0 + p.0 / n, m.1 + p.1 / n));
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for p in points {
        let (dx, dy) = (p.0 - mx, p.1 - my);
        xx += dx * dx;
        xy += dx * dy;
        yy += dy * dy;
    }
    // Direction of the line, a quarter turn further its normal.
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy) + std::f64::consts::FRAC_PI_2;
    let (sin, cos) = angle.sin_cos();
    Some(Line { cos, sin, rho: mx * cos + my * sin })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// Inverse of the projection by trying (enough for a test picture): is the point on the paper, and where?
    fn place_on(q: &Quad, p: Point) -> Option<Point> {
        let projection = Projection::new(q);
        let (mut u, mut v) = (0.5, 0.5);
        for _ in 0..12 {
            let e = 1e-5;
            let (f, fu, fv) = (projection.at(u, v), projection.at(u + e, v), projection.at(u, v + e));
            let (a, b, c, d) = ((fu.0 - f.0) / e, (fv.0 - f.0) / e, (fu.1 - f.1) / e, (fv.1 - f.1) / e);
            let det = a * d - b * c;
            let (rx, ry) = (p.0 - f.0, p.1 - f.1);
            u = (u + (rx * d - ry * b) / det).clamp(-0.5, 1.5);
            v = (v + (ry * a - rx * c) / det).clamp(-0.5, 1.5);
        }
        ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some((u, v))
    }

    /// A photographed page: wood underneath, lines of text, a shadow over one half.
    fn photo(w: u32, h: u32, q: &Quad) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
            let noise = f64::from((x * 7919 + y * 104_729) % 13) - 6.0;
            match place_on(q, (f64::from(x) + 0.5, f64::from(y) + 0.5)) {
                Some((u, v)) => {
                    let text = u > 0.1
                        && u < 0.9
                        && v > 0.08
                        && v < 0.9
                        && (v * 40.0).fract() < 0.4
                        && (u * 60.0).fract() < 0.6;
                    let light = if u > 0.55 { 0.7 } else { 1.0 };
                    let c = if text { 50.0 } else { 225.0 + noise };
                    Rgb([(c * light) as u8, (c * light * 0.97) as u8, (c * light * 0.88) as u8])
                }
                None => {
                    let grain = (f64::from(y) / 9.0 + (f64::from(x) / 60.0).sin() * 2.0).sin() * 14.0;
                    let c = 105.0 + grain + noise;
                    Rgb([c as u8, (c * 0.75) as u8, (c * 0.5) as u8])
                }
            }
        }))
    }

    #[test]
    fn paper_is_found() {
        for q in [
            [(130.0, 90.0), (480.0, 120.0), (540.0, 700.0), (60.0, 660.0)],
            [(60.0, 160.0), (520.0, 60.0), (560.0, 640.0), (150.0, 740.0)],
        ] {
            let found = find_paper(&photo(600, 800, &q)).expect("a page on a table");
            for (a, b) in found.iter().zip(q) {
                assert!(distance(*a, b) < 3.0, "{found:?} instead of {q:?}");
            }
        }
    }

    #[test]
    fn no_paper_no_corners() {
        let empty = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 200, Rgb([120; 3])));
        assert!(find_paper(&empty).is_none());
        let stripes = DynamicImage::ImageRgb8(RgbImage::from_fn(300, 200, |_, y| {
            Rgb([if y / 20 % 2 == 0 { 40 } else { 200 }; 3])
        }));
        assert!(find_paper(&stripes).is_none());
        assert!(find_paper(&DynamicImage::ImageRgb8(RgbImage::new(3, 3))).is_none());
    }

    #[test]
    fn projection_hits_the_corners() {
        let q = [(10.0, 20.0), (200.0, 40.0), (180.0, 220.0), (30.0, 150.0)];
        let projection = Projection::new(&q);
        for (uv, p) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].into_iter().zip(q) {
            assert!(distance(projection.at(uv.0, uv.1), p) < 1e-9);
        }
    }

    #[test]
    fn whole_image_stays_the_same() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(60, 40, |x, y| {
            Rgb([(x * 4) as u8, (y * 6) as u8, ((x * y) % 256) as u8])
        }));
        let s = Straighten { corners: inset(60, 40, 0.0), aspect: None, look: PaperLook::Photo };
        assert_eq!(apply_straighten(&img, &s).to_rgb8(), img.to_rgb8());
    }

    #[test]
    fn shape_of_the_paper_comes_from_the_perspective() {
        // A4 seen by a camera with a focal length of 900 pixels, tilted and turned.
        let (w, h) = (1200u32, 900u32);
        let corners: [[f64; 2]; 4] = [[-105.0, -148.5], [105.0, -148.5], [105.0, 148.5], [-105.0, 148.5]];
        let (tilt, turn) = (0.6f64, 0.35f64);
        let q: Quad = corners.map(|[x, y]| {
            let (x, z) = (x * turn.cos(), x * turn.sin());
            let (y, z) = (y * tilt.cos() - z * tilt.sin(), y * tilt.sin() + z * tilt.cos());
            let z = z + 420.0;
            (900.0 * x / z + 600.0, 900.0 * y / z + 450.0)
        });
        let aspect = natural_aspect(&q, w, h);
        assert!((aspect - 210.0 / 297.0).abs() < 0.01, "{aspect}");
        // Seen straight from above there is no perspective: the sides tell it.
        let flat = natural_aspect(&[(100.0, 100.0), (310.0, 100.0), (310.0, 397.0), (100.0, 397.0)], w, h);
        assert!((flat - 210.0 / 297.0).abs() < 0.001, "{flat}");
        let (ow, oh) = output_size(&q, Some(2.0), w, h);
        assert!((f64::from(ow) / f64::from(oh) - 2.0).abs() < 0.02);
    }

    #[test]
    fn document_is_white_without_shadow() {
        let q = [(130.0, 90.0), (480.0, 120.0), (540.0, 700.0), (60.0, 660.0)];
        let img = photo(600, 800, &q);
        for look in [PaperLook::Color, PaperLook::BlackWhite] {
            let out = apply_straighten(&img, &Straighten { corners: q, aspect: None, look }).to_rgb8();
            let (w, h) = out.dimensions();
            // Free margin on the lit side and in the shadow.
            for u in [0.05, 0.95] {
                let p = out.get_pixel((f64::from(w) * u) as u32, h / 2).0;
                assert!(p.iter().all(|c| *c > 240), "{look:?} {u} {p:?}");
            }
            let dark = out.pixels().filter(|p| p.0.iter().all(|c| *c < 60)).count();
            assert!(dark > (w * h / 20) as usize, "{look:?}: the letters are black ({dark} of {})", w * h);
        }
    }

    /// cargo test --release document_speed -- --ignored --nocapture
    #[test]
    #[ignore = "speed measurement"]
    fn document_speed() {
        // A 12 MP photo from a phone, and the "Adjust" tab on a 4K canvas.
        let small = [(130.0, 90.0), (480.0, 120.0), (540.0, 700.0), (60.0, 660.0)];
        let img = photo(600, 800, &small).resize_exact(3000, 4000, image::imageops::FilterType::Triangle);
        let time = |name: &str, f: &mut dyn FnMut()| {
            let started = std::time::Instant::now();
            (0..5).for_each(|_| f());
            println!("{name}: {:.1} ms", started.elapsed().as_secs_f64() * 200.0);
        };
        let mut corners = inset(3000, 4000, 0.1);
        time("find", &mut || corners = find_paper(&img).expect("paper"));
        for look in [PaperLook::Photo, PaperLook::Color, PaperLook::BlackWhite] {
            time(&format!("{look:?}"), &mut || {
                apply_straighten(&img, &Straighten { corners, aspect: None, look });
            });
        }
        let mut tone = super::super::tone::Tone::default();
        tone.adjust.saturation = 20;
        let tables = tone.tables();
        let mut canvas = vec![90u8; 3840 * 2160 * 4];
        time("tone on 4K", &mut || par_rows(&mut canvas, 3840 * 4, |_, row| tables.map_premultiplied(row)));
        let mut samples = Vec::new();
        time("samples", &mut || samples = super::super::tone::samples(&img));
        time("chart", &mut || {
            super::super::tone::chart(&samples, 0, Some(&tables), 90);
        });
    }

    #[test]
    fn crossed_corners_are_refused() {
        assert!(is_usable(&inset(100, 80, 0.1)));
        assert!(!is_usable(&[(0.0, 0.0), (100.0, 80.0), (100.0, 0.0), (0.0, 80.0)]));
        assert!(!is_usable(&[(0.0, 0.0), (100.0, 0.0), (20.0, 20.0), (0.0, 80.0)]));
        assert!(!is_usable(&[(5.0, 5.0); 4]));
        let img = DynamicImage::ImageRgb8(RgbImage::new(20, 20));
        let s = Straighten { corners: [(5.0, 5.0); 4], aspect: None, look: PaperLook::Color };
        assert_eq!(apply_straighten(&img, &s).width(), 20);
    }
}
