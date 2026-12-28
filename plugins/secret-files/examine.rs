//! Is something hidden in a file? Two ways to find out: how the file is built (additional data that no picture needs), and the
//! statistics of the lowest bits. The second one finds programs that simply put their bits in the place of the lowest ones. What
//! changes a value by one up or down, as this plugin does, leaves no trace there; so "nothing found" is no proof.

use std::path::Path;

use serde::Serialize;

use crate::container;
use crate::formats::{self, Format};
use crate::jpeg::Jpeg;
use crate::pixels::Pixels;

/// Additional data in the file.
#[derive(Debug, Serialize, PartialEq)]
pub struct Extra {
    /// "behind" the picture, a "part" with a name that no program knows, a "field" of a tag, a "free" box.
    pub place: &'static str,
    pub name: String,
    pub bytes: u64,
    /// What it begins like: "zip", "video" ..., "" for anything else.
    pub kind: &'static str,
}

#[derive(Debug, Default, Serialize)]
pub struct Findings {
    pub extras: Vec<Extra>,
    /// How much of the lowest bits was replaced, by the statistics of neighbours (0 to 1). None: cannot be said.
    pub replaced: Option<f32>,
    /// The part of the picture, from the top, whose lowest bits look like put in one after the other (0: none).
    pub in_order: f32,
    /// The same as `in_order` for the numbers inside of a JPEG file, all of them together.
    pub in_numbers: bool,
}

/// From this share on it is told: photos without anything reach a few percent.
pub const NOTICEABLE: f32 = 0.08;

pub fn examine(path: &Path) -> Option<Findings> {
    let format = formats::of(path)?;
    let mut found = Findings { extras: container::extras(path, format), ..Findings::default() };
    if format == Format::Jpeg {
        // (Its pixels are calculated; only the numbers in the file can say something.)
        let data = std::fs::read(path).ok()?;
        if let Ok(jpeg) = Jpeg::read(&data) {
            found.in_numbers = pairs_are_equal(&histogram_of_numbers(&jpeg), true) > 0.95;
        }
    } else if let Some(pixels) = of_pixels(format).then(|| Pixels::read(path, format).ok()).flatten() {
        let (size, colours) = pixels.colours();
        found.replaced = replaced(&colours, size, 0..size.1);
        found.in_order = in_order(&colours, size);
    }
    Some(found)
}

/// Kinds without loss: only there the lowest bits are what somebody has put there. (WebP with loss and GIF: not.)
fn of_pixels(format: Format) -> bool {
    matches!(format, Format::Png | Format::WebpLossless | Format::Bmp | Format::Tiff)
}

/// What data begins like.
pub fn kind_of(data: &[u8]) -> &'static str {
    let at = |from: usize, what: &[u8]| data.get(from..from + what.len()) == Some(what);
    if at(0, b"PK\x03\x04") {
        "zip"
    } else if at(0, b"Rar!")
        || at(0, b"7z\xBC\xAF\x27\x1C")
        || at(0, b"\x1F\x8B")
        || at(0, b"\x28\xB5\x2F\xFD")
    {
        "archive"
    } else if at(4, b"ftyp") {
        "video"
    } else if at(0, b"\xFF\xD8\xFF") || at(0, b"\x89PNG") || at(0, b"RIFF") {
        "picture"
    } else if at(0, b"%PDF") {
        "document"
    } else if at(0, b"age-encryption.org") || at(0, b"Salted__") {
        "encrypted"
    } else if data.len() >= 64 && data[..data.len().min(4096)].iter().all(|b| (9..127).contains(b)) {
        "text"
    } else if data.len() >= 1024 && looks_random(&data[..data.len().min(65536)]) {
        // Encrypted or compressed, and it does not say by what.
        "random"
    } else {
        ""
    }
}

/// All bytes are about equally frequent.
fn looks_random(data: &[u8]) -> bool {
    let mut count = [0f64; 256];
    data.iter().for_each(|byte| count[usize::from(*byte)] += 1.0);
    let usual = data.len() as f64 / 256.0;
    let away: f64 = count.iter().map(|count| (count - usual).powi(2) / usual).sum();
    // (255 on average for random bytes; compressed ones are a little above.)
    away < 400.0
}

// ---------------------------------------------------------------------------------------------------------------
// Statistics

/// How likely it is that the two values of each pair (2i, 2i + 1) are equally frequent: near 1 if the lowest bits were
/// replaced (Westfeld and Pfitzmann).
fn pairs_are_equal(count: &[u32], without_zero: bool) -> f64 {
    let (mut away, mut pairs) = (0.0, 0);
    for (at, pair) in count.as_chunks::<2>().0.iter().enumerate() {
        let usual = f64::from(pair[0] + pair[1]) / 2.0;
        if usual < 5.0 || without_zero && at == count.len() / 4 {
            continue;
        }
        away += (f64::from(pair[0]) - usual).powi(2) / usual;
        pairs += 1;
    }
    if pairs < 4 {
        return 0.0;
    }
    more_than(away, f64::from(pairs - 1))
}

/// The chance that a sum of `free` squares of random numbers is larger than this (Wilson and Hilferty's approximation).
fn more_than(sum: f64, free: f64) -> f64 {
    let part = 2.0 / (9.0 * free);
    let z = ((sum / free).cbrt() - (1.0 - part)) / part.sqrt();
    // The upper end of the normal distribution.
    let t = 1.0 / (1.0 + 0.231_641_9 * z.abs());
    let powers = [0.319_381_530, -0.356_563_782, 1.781_477_937, -1.821_255_978, 1.330_274_429];
    let sum: f64 = powers.iter().rev().fold(0.0, |sum, factor| (sum + factor) * t);
    let end = (-z * z / 2.0).exp() / std::f64::consts::TAU.sqrt() * sum;
    if z >= 0.0 {
        end
    } else {
        1.0 - end
    }
}

/// The numbers from -512 to 511, those that are 0 in the middle.
fn histogram_of_numbers(jpeg: &Jpeg) -> Vec<u32> {
    let mut count = vec![0; 1024];
    for part in &jpeg.components {
        for block in part.places() {
            for number in part.blocks[block][1..].iter().filter(|number| (-512..512).contains(*number)) {
                count[(*number + 512) as usize] += 1;
            }
        }
    }
    count
}

/// Simple programs begin at the top and go on pixel by pixel: looked at in strips, nearly all bits of the upper ones are
/// replaced and those of the lower ones are not. How far down that goes.
fn in_order(colours: &[u8], (width, height): (usize, usize)) -> f32 {
    // (A strip needs enough pixels for the statistics.)
    let strips = (width * height / 16_384).min(height).min(40);
    if strips < 4 {
        return 0.0;
    }
    let share = |strip: usize| {
        let rows = strip * height / strips..(strip + 1) * height / strips;
        replaced(colours, (width, height), rows).unwrap_or(0.0)
    };
    let measured: Vec<f32> = (0..strips).map(share).collect();
    // One strip may be misjudged (about one picture in thirty): it is seen with the two beside it.
    let shares: Vec<f32> = (0..strips)
        .map(|strip| {
            let from = strip.saturating_sub(1).min(strips - 3);
            let mut three = [measured[from], measured[from + 1], measured[from + 2]];
            three.sort_by(f32::total_cmp);
            // (The first one counts for itself, too: a small file is only there.)
            if strip == 0 {
                three[1].max(measured[0])
            } else {
                three[1]
            }
        })
        .collect();
    let upper = shares.iter().take_while(|share| **share > 0.7).count();
    let lower = shares.iter().skip(upper + 1).filter(|share| **share > 0.3).count();
    if upper == 0 || upper == strips || lower * 4 > strips - upper {
        return 0.0;
    }
    // The strip in which it ends counts by its share.
    (upper as f32 + shares.get(upper).copied().unwrap_or(0.0)) / strips as f32
}

/// How much of the lowest bits was replaced, wherever they are: "sample pairs" (Dumitrescu, Wu and Wang). Two neighbours of
/// a natural picture differ by an odd step upwards from an even value as often as downwards; replacing bits breaks that.
fn replaced(colours: &[u8], (width, height): (usize, usize), rows: std::ops::Range<usize>) -> Option<f32> {
    let (mut x, mut y, mut same, mut all) = (0f64, 0f64, 0f64, 0f64);
    let mut look = |one: u8, other: u8| {
        all += 1.0;
        if one >> 1 == other >> 1 {
            same += 1.0;
        }
        if one != other {
            let up = one > other;
            if up == (other & 1 == 1) {
                x += 1.0;
            } else {
                y += 1.0;
            }
        }
    };
    // `colours` has one colour after the other, each in rows.
    for colour in colours.chunks_exact(width * height) {
        for row in colour[rows.start * width..rows.end * width].chunks_exact(width) {
            row.as_chunks::<2>().0.iter().for_each(|[one, other]| look(*one, *other));
        }
    }
    if all < 4096.0 || same == 0.0 {
        return None;
    }
    // a z^2 + b z + c = 0, the smaller solution; z is the share.
    let (a, b, c) = (same / 2.0, 2.0 * x - all, y - x);
    let inside = b * b - 4.0 * a * c;
    if inside < 0.0 {
        // (No real solution: nearly everything was replaced.)
        return Some(1.0);
    }
    let (first, second) = ((-b + inside.sqrt()) / (2.0 * a), (-b - inside.sqrt()) / (2.0 * a));
    let share = if first.abs() < second.abs() { first } else { second };
    Some(share.clamp(0.0, 1.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like a photo: smooth, with noise. One row after the other.
    fn photo(width: usize, height: usize) -> Vec<u8> {
        let mut seed = 7u64;
        let mut noise = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 40) % 7) as f64 - 3.0
        };
        let at = |place: usize| ((place % width) as f64, (place / width) as f64);
        (0..width * height)
            .map(|place| {
                let (x, y) = at(place);
                (120.0 + 70.0 * (x / 47.0).sin() + 40.0 * (y / 31.0).cos() + noise()) as u8
            })
            .collect()
    }

    fn noise(length: usize, mut seed: u64) -> Vec<u8> {
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 40) as u8
        };
        (0..length).map(|_| next()).collect()
    }

    #[test]
    fn replaced_bits_are_noticed() {
        let (size, plain) = ((600, 500), photo(600, 500));
        // (Always the same ones: with others a limit is missed now and then, that is how statistics are.)
        let bits = noise(plain.len(), 5);
        assert!(
            replaced(&plain, size, 0..size.1).unwrap() < NOTICEABLE,
            "{:?}",
            replaced(&plain, size, 0..size.1)
        );
        assert_eq!(in_order(&plain, size), 0.0);
        // Every third value, all over the picture.
        let mut spread = plain.clone();
        spread
            .iter_mut()
            .zip(&bits)
            .filter(|(_, bit)| *bit % 3 == 0)
            .for_each(|(v, b)| *v = *v & !1 | b >> 4 & 1);
        let share = replaced(&spread, size, 0..size.1).unwrap();
        assert!((share - 0.33).abs() < 0.1, "{share}");
        // From the top down to 40 %.
        let end = plain.len() * 2 / 5;
        // With any noise: one strip out of many is always misjudged now and then.
        for seed in 0..60 {
            let mut ordered = plain.clone();
            ordered[..end].iter_mut().zip(noise(end, seed)).for_each(|(v, b)| *v = *v & !1 | b & 1);
            let found = in_order(&ordered, size);
            assert!((found - 0.4).abs() < 0.06, "{seed}: {found}");
        }
        // One up or one down, as this plugin does it: no trace.
        let mut own = plain.clone();
        own.iter_mut()
            .zip(&bits)
            .filter(|(v, b)| (**v ^ **b) & 1 == 1)
            .for_each(|(v, b)| *v = v.wrapping_add(if b & 2 == 0 { 1 } else { 255 }));
        assert!(
            replaced(&own, size, 0..size.1).unwrap() < NOTICEABLE,
            "{:?}",
            replaced(&own, size, 0..size.1)
        );
    }

    #[test]
    fn the_chance() {
        // Known values: the middle and the ends of the distribution.
        for (sum, free, right) in
            [(9.342, 10.0, 0.5), (18.307, 10.0, 0.05), (3.940, 10.0, 0.95), (124.342, 100.0, 0.05)]
        {
            assert!((more_than(sum, free) - right).abs() < 0.005, "{sum} {free}: {}", more_than(sum, free));
        }
        assert_eq!(
            (kind_of(b"PK\x03\x04abc"), kind_of(b"....ftypmp42"), kind_of(&[0; 3000])),
            ("zip", "video", "")
        );
    }
}
