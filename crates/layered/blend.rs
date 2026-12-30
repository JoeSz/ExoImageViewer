// How a layer of GIMP is laid over what is below it. The colours are sRGB values from 0 to 1, not multiplied by the opacity; for most
// of the newer modes the work is done with amounts of light, as the file says (`Space`).

pub type Pixel = [f32; 4];
type Rgb = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Space {
    Light,
    Seen,
}

/// Where the result is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    Union,
    /// Only where there is something below.
    Below,
    /// Only where the layer is.
    Layer,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    /// The number in the file.
    pub number: u32,
    pub blend: Space,
    pub composite: Space,
    pub cut: Cut,
}

/// The layers of such a group lie directly on what is below the group.
pub const PASS_THROUGH: u32 = 61;

impl Mode {
    /// What GIMP takes if the file does not say more.
    pub fn new(number: u32) -> Mode {
        let light = matches!(number, 28 | 29 | 30 | 33 | 34 | 41 | 54 | 55 | 56 | 58 | 59 | 60 | 61 | 62);
        let old = number < 23;
        let union = matches!(number, 0..=2 | 28 | 29 | 58..=62);
        Mode {
            number,
            blend: if light { Space::Light } else { Space::Seen },
            composite: if old { Space::Seen } else { Space::Light },
            cut: if union { Cut::Union } else { Cut::Below },
        }
    }

    fn is_plain(self) -> bool {
        matches!(self.number, 0 | 1 | 28)
    }
}

pub fn to_light(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn from_light(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn in_space(pixel: Rgb, from: Space, to: Space) -> Rgb {
    match (from, to) {
        (Space::Seen, Space::Light) => pixel.map(to_light),
        (Space::Light, Space::Seen) => pixel.map(from_light),
        _ => pixel,
    }
}

/// `layer` (its opacity and mask are in its last value already) over `below`.
pub fn lay(below: Pixel, layer: Pixel, mode: Mode) -> Pixel {
    let ([br, bg, bb, ba], [lr, lg, lb, la]) = (below, layer);
    let (b, l) = ([br, bg, bb], [lr, lg, lb]);
    match mode.number {
        // Behind: the other way round.
        2 | 29 => {
            return lay(layer, below, Mode { number: 28, cut: Cut::Union, ..mode });
        }
        // It only takes away.
        58 => return [br, bg, bb, ba * (1.0 - la)],
        60 => return [br, bg, bb, (ba - la).max(0.0)],
        // Taking a colour out is not done here: the picture stays as it is below.
        22 | 57 => return below,
        _ => {}
    }
    if la <= 0.0 && matches!(mode.cut, Cut::Union | Cut::Below) {
        return below;
    }
    if mode.is_plain() && la >= 1.0 && (ba >= 1.0 || mode.cut == Cut::Union) {
        return layer;
    }
    let old = mode.number < 23;
    let mixed = if mode.is_plain() || matches!(mode.number, 59 | 62) {
        in_space(l, Space::Seen, mode.composite)
    } else if ba <= 0.0 || la <= 0.0 {
        [0.0; 3]
    } else {
        let mixed = blended(
            in_space(b, Space::Seen, mode.blend),
            in_space(l, Space::Seen, mode.blend),
            mode.number,
            mode.blend,
        );
        let mixed = if old { mixed.map(|v| v.clamp(0.0, 1.0)) } else { mixed };
        in_space(mixed, mode.blend, mode.composite)
    };
    let (b, l) = (in_space(b, Space::Seen, mode.composite), in_space(l, Space::Seen, mode.composite));
    let (alpha, parts) = match mode.cut {
        _ if mode.number == 59 => {
            let alpha = (ba + la).min(1.0);
            let la = la.min(alpha);
            (alpha, [alpha - la, 0.0, la])
        }
        Cut::Union => (la + ba - la * ba, [(1.0 - la) * ba, la * (1.0 - ba), la * ba]),
        Cut::Below => (ba, [(1.0 - la) * ba, 0.0, la * ba]),
        Cut::Layer => (la, [0.0, la * (1.0 - ba), la * ba]),
        Cut::Both => (la * ba, [0.0, 0.0, la * ba]),
    };
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let sum = [0, 1, 2].map(|i| (parts[0] * b[i] + parts[1] * l[i] + parts[2] * mixed[i]) / alpha);
    let [r, g, b] = in_space(sum, mode.composite, Space::Seen);
    [r, g, b, alpha]
}

/// From `a` to `b`, `part` of the way.
pub fn between(a: Pixel, b: Pixel, part: f32, space: Space) -> Pixel {
    let alpha = a[3] + (b[3] - a[3]) * part;
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let share = part * b[3] / alpha;
    let of = |p: Pixel| in_space([p[0], p[1], p[2]], Space::Seen, space);
    let (from, to) = (of(a), of(b));
    let [r, g, b] = in_space([0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * share), space, Space::Seen);
    [r, g, b, alpha]
}

fn luminance([r, g, b]: Rgb) -> f32 {
    0.2225 * r + 0.7169 * g + 0.0606 * b
}

/// The colour where both are.
fn blended(b: Rgb, l: Rgb, number: u32, space: Space) -> Rgb {
    let each = |f: fn(f32, f32) -> f32| [f(b[0], l[0]), f(b[1], l[1]), f(b[2], l[2])];
    let light = |p: Rgb| luminance(in_space(p, space, Space::Light));
    match number {
        3 | 30 => each(|b, l| b * l),
        4 | 31 => each(|b, l| 1.0 - (1.0 - b) * (1.0 - l)),
        5 | 19 | 45 => each(|b, l| (1.0 - b) * (b * l) + b * (1.0 - (1.0 - b) * (1.0 - l))),
        6 | 32 => each(|b, l| (b - l).abs()),
        7 | 33 => each(|b, l| b + l),
        8 | 34 => each(|b, l| b - l),
        9 | 35 => each(f32::min),
        10 | 36 => each(f32::max),
        11 | 37 => {
            let ([h, s, _], [_, bs, bv]) = (hsv(l), hsv(b));
            if s > 0.0 {
                from_hsv([h, bs, bv])
            } else {
                b
            }
        }
        12 | 38 => {
            let ([bh, bs, bv], [_, s, _]) = (hsv(b), hsv(l));
            // (Grey has no hue that could become stronger.)
            from_hsv([bh, if bs > 0.0 { s } else { 0.0 }, bv])
        }
        13 | 39 => {
            let ([h, s, _], [_, _, bl]) = (hsl(l), hsl(b));
            from_hsl([h, s, bl])
        }
        14 | 40 => {
            let ([bh, bs, _], [_, _, v]) = (hsv(b), hsv(l));
            from_hsv([bh, bs, v])
        }
        41 => each(divided),
        42 => each(|b, l| divided(b, 1.0 - l)),
        43 => each(|b, l| 1.0 - divided(1.0 - b, l)),
        15 => each(|b, l| {
            if l.abs() < 1e-5 {
                if b.abs() < 1e-5 {
                    0.0
                } else {
                    1.0
                }
            } else {
                b / l
            }
        }),
        16 => each(|b, l| (b / (1.0 - l).max(1e-5)).min(1.0)),
        17 => each(|b, l| (1.0 - (1.0 - b) / l.max(1e-5)).max(0.0)),
        18 | 44 => each(hard),
        20 => each(|b, l| b - l + 128.0 / 255.0),
        46 => each(|b, l| b - l + 0.5),
        21 => each(|b, l| b + l - 128.0 / 255.0),
        47 => each(|b, l| b + l - 0.5),
        23 => each(|b, l| hard(l, b)),
        24..=27 => {
            let to_lab = |p| lab(in_space(p, space, Space::Light));
            let ([bl, ba, bb], [ll, la, lb]) = (to_lab(b), to_lab(l));
            let (bc, lc) = (ba.hypot(bb), la.hypot(lb));
            let turned = |a: f32, b: f32, is: f32, wanted: f32| {
                if is > 1e-4 {
                    [a * wanted / is, b * wanted / is]
                } else {
                    [0.0, 0.0]
                }
            };
            let [l, [a, b]] = match number {
                24 if lc > 1e-4 => [[bl; 2], turned(la, lb, lc, bc)],
                24 => [[bl; 2], [ba, bb]],
                25 => [[bl; 2], turned(ba, bb, bc, lc)],
                26 => [[bl; 2], [la, lb]],
                _ => [[ll; 2], [ba, bb]],
            };
            in_space(from_lab([l[0], a, b]), Space::Light, space)
        }
        48 => each(|b, l| {
            if l <= 0.5 {
                (1.0 - (1.0 - b) / (2.0 * l).max(1e-5)).max(0.0)
            } else {
                (b / (2.0 * (1.0 - l)).max(1e-5)).min(1.0)
            }
        }),
        49 => each(|b, l| if l > 0.5 { b.max(2.0 * (l - 0.5)) } else { b.min(2.0 * l) }),
        50 => each(|b, l| b + 2.0 * l - 1.0),
        51 => each(|b, l| if b + l < 1.0 { 0.0 } else { 1.0 }),
        52 => each(|b, l| 0.5 - 2.0 * (b - 0.5) * (l - 0.5)),
        53 => each(|b, l| b + l - 1.0),
        54 => {
            if light(b) <= light(l) {
                b
            } else {
                l
            }
        }
        55 => {
            if light(b) >= light(l) {
                b
            } else {
                l
            }
        }
        56 => {
            let ratio = light(l) / light(b).max(1e-5);
            in_space(in_space(b, space, Space::Light).map(|v| v * ratio), Space::Light, space)
        }
        _ => l,
    }
}

/// The newer modes do not stop at white and black.
fn divided(a: f32, b: f32) -> f32 {
    let b = if b.abs() < 1.0 / 65536.0 { 1.0 / 65536.0 } else { b };
    (a / b).clamp(-1024.0, 1024.0)
}

fn hard(b: f32, l: f32) -> f32 {
    if l > 0.5 {
        1.0 - (1.0 - b) * (1.0 - 2.0 * (l - 0.5))
    } else {
        b * 2.0 * l
    }
}

/// The hue goes from 0 to 6.
fn hue(p: Rgb, max: f32, span: f32) -> f32 {
    let [r, g, b] = p;
    if span <= 0.0 {
        0.0
    } else if max == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if max == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    }
}

fn ends([r, g, b]: Rgb) -> (f32, f32) {
    (r.min(g).min(b), r.max(g).max(b))
}

fn hsv(p: Rgb) -> Rgb {
    let (min, max) = ends(p);
    [hue(p, max, max - min), if max > 0.0 { (max - min) / max } else { 0.0 }, max]
}

/// The colour with this hue whose largest value is `max` and whose smallest is `min`.
fn colour(hue: f32, min: f32, max: f32) -> Rgb {
    let middle = |up: f32| min + (max - min) * up;
    let part = hue.fract();
    match hue as i32 {
        0 => [max, middle(part), min],
        1 => [middle(1.0 - part), max, min],
        2 => [min, max, middle(part)],
        3 => [min, middle(1.0 - part), max],
        4 => [middle(part), min, max],
        _ => [max, min, middle(1.0 - part)],
    }
}

fn from_hsv([h, s, v]: Rgb) -> Rgb {
    colour(h, v * (1.0 - s), v)
}

fn hsl(p: Rgb) -> Rgb {
    let (min, max) = ends(p);
    let (sum, span) = (max + min, max - min);
    let wide = if sum <= 1.0 { sum } else { 2.0 - sum };
    [hue(p, max, span), if wide > 0.0 { span / wide } else { 0.0 }, sum / 2.0]
}

fn from_hsl([h, s, l]: Rgb) -> Rgb {
    let half = s * l.min(1.0 - l);
    colour(h, l - half, l + half)
}

/// Amounts of light (sRGB, seen from the white D50) to Lab.
fn lab([r, g, b]: Rgb) -> Rgb {
    let f = |t: f32| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let x = f((0.4361 * r + 0.3851 * g + 0.1431 * b) / 0.9642);
    let y = f(luminance([r, g, b]));
    let z = f((0.0139 * r + 0.0971 * g + 0.7142 * b) / 0.8249);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn from_lab([l, a, b]: Rgb) -> Rgb {
    let y = (l + 16.0) / 116.0;
    let f = |t: f32| if t > 6.0 / 29.0 { t.powi(3) } else { (116.0 * t - 16.0) * 27.0 / 24389.0 };
    let (x, y, z) = (0.9642 * f(y + a / 500.0), f(y), 0.8249 * f(y - b / 200.0));
    [
        3.1339 * x - 1.6169 * y - 0.4906 * z,
        -0.9788 * x + 1.9161 * y + 0.0335 * z,
        0.0719 * x - 0.2290 * y + 1.4052 * z,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Pixel, b: Pixel) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.004)
    }

    #[test]
    fn plain_layers() {
        let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.5]);
        assert_eq!(lay(blue, red, Mode::new(28)), red);
        assert_eq!(lay(red, [0.0, 1.0, 0.0, 0.0], Mode::new(0)), red);
        // The old mode mixes the numbers, the new one the light.
        assert!(near(lay(red, blue, Mode::new(0)), [0.5, 0.0, 0.5, 1.0]));
        assert!(near(lay(red, blue, Mode::new(28)), [0.735, 0.0, 0.735, 1.0]));
        // On nothing the layer keeps its colour.
        assert!(near(lay([0.0; 4], blue, Mode::new(28)), blue));
        // Behind, and taken away.
        assert_eq!(lay(red, blue, Mode::new(29)), red);
        assert!(near(lay(red, blue, Mode::new(58)), [1.0, 0.0, 0.0, 0.5]));
        assert!(near(between(red, [0.0; 4], 0.25, Space::Seen), [1.0, 0.0, 0.0, 0.75]));
        assert!(near(between(red, [0.0, 0.0, 1.0, 1.0], 0.5, Space::Light), [0.735, 0.0, 0.735, 1.0]));
    }

    #[test]
    fn modes() {
        let (b, l) = ([0.8, 0.4, 0.2, 1.0], [0.5, 0.25, 0.75, 1.0]);
        for (number, want) in [
            (3, [0.4, 0.1, 0.15]),
            (4, [0.9, 0.55, 0.8]),
            (6, [0.3, 0.15, 0.55]),
            (7, [1.0, 0.65, 0.95]),
            (8, [0.3, 0.15, 0.0]),
            (9, [0.5, 0.25, 0.2]),
            (10, [0.8, 0.4, 0.75]),
            (15, [1.0, 1.0, 0.2667]),
            (18, [0.8, 0.2, 0.6]),
            (23, [0.8, 0.2, 0.3]),
            (14, [0.75, 0.375, 0.1875]),
        ] {
            let [r, g, b, a] = lay(b, l, Mode { cut: Cut::Below, ..Mode::new(number) });
            let [wr, wg, wb] = want;
            // (Mode 23 goes through light when it is put together; an opaque layer comes out the same.)
            assert!(near([r, g, b, a], [wr, wg, wb, 1.0]), "{number}: {r} {g} {b}");
        }
        // Not where nothing is below.
        assert_eq!(lay([0.0; 4], l, Mode::new(3))[3], 0.0);
        assert_eq!(lay([0.0; 4], l, Mode { cut: Cut::Union, ..Mode::new(3) }), l);
    }

    #[test]
    fn there_and_back() {
        for p in [[0.8, 0.4, 0.2], [0.1, 0.9, 0.3], [0.2, 0.3, 0.7], [0.5, 0.5, 0.5], [0.9, 0.1, 0.6]] {
            for q in [from_hsv(hsv(p)), from_hsl(hsl(p)), from_lab(lab(p))] {
                assert!((0..3).all(|i| (p[i] - q[i]).abs() < 0.002), "{p:?} {q:?}");
            }
        }
    }
}
