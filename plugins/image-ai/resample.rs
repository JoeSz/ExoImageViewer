// Pictures of numbers (0 to 1), and changing their size: down for a model, up for what it gives.

use crate::tiles::Picture;

/// `channels` numbers per pixel.
pub struct Plane {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    pub values: Vec<f32>,
}

/// Which pixels one new pixel is made of, and how much of each. Going down everything under it counts, so nothing flickers.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f32 / to as f32;
    let reach = step.max(1.0);
    let one = |at: usize| {
        let middle = (at as f32 + 0.5) * step - 0.5;
        let first = (middle - reach).ceil().max(0.0) as usize;
        let last = ((middle + reach).floor() as usize).min(from - 1);
        let mut parts: Vec<f32> =
            (first..=last).map(|place| (1.0 - (place as f32 - middle).abs() / reach).max(0.0)).collect();
        let sum: f32 = parts.iter().sum();
        parts.iter_mut().for_each(|part| *part /= sum);
        (first, parts)
    };
    (0..to).map(one).collect()
}

/// The colours of the picture in this size.
pub fn shrink(picture: &Picture, width: usize, height: usize) -> Plane {
    let (across, down) = (weights(picture.width, width), weights(picture.height, height));
    let mut result = Plane { width, height, channels: 3, values: vec![0.0; width * height * 3] };
    // Row by row, so only one row of the large picture is held in numbers.
    let mut row = vec![0.0_f32; width * 3];
    let mut held = usize::MAX;
    for (target, (first, parts)) in result.values.chunks_exact_mut(width * 3).zip(&down) {
        for (offset, part) in parts.iter().enumerate() {
            let y = first + offset;
            if held != y {
                let bytes = &picture.bytes[y * picture.width * picture.channels..];
                for (pixel, (first, parts)) in row.as_chunks_mut::<3>().0.iter_mut().zip(&across) {
                    *pixel = [0.0; 3];
                    for (offset, part) in parts.iter().enumerate() {
                        let source = &bytes[(first + offset) * picture.channels..];
                        (0..3).for_each(|colour| pixel[colour] += f32::from(source[colour]) * part / 255.0);
                    }
                }
                held = y;
            }
            target.iter_mut().zip(&row).for_each(|(to, from)| *to += from * part);
        }
    }
    result
}

/// Gives the rows of a plane in a larger size, one after the other.
pub struct Enlarged<'a> {
    plane: &'a Plane,
    across: Vec<(usize, Vec<f32>)>,
    down: Vec<(usize, Vec<f32>)>,
}

impl<'a> Enlarged<'a> {
    pub fn new(plane: &'a Plane, width: usize, height: usize) -> Self {
        Enlarged { plane, across: weights(plane.width, width), down: weights(plane.height, height) }
    }

    pub fn row(&self, y: usize, target: &mut Vec<f32>) {
        let (channels, line) = (self.plane.channels, self.plane.width * self.plane.channels);
        let (first, parts) = &self.down[y];
        let mut middle = vec![0.0; line];
        for (offset, part) in parts.iter().enumerate() {
            let source = &self.plane.values[(first + offset) * line..][..line];
            middle.iter_mut().zip(source).for_each(|(to, from)| *to += from * part);
        }
        target.clear();
        for (first, parts) in &self.across {
            for channel in 0..channels {
                let from = middle[first * channels + channel..].iter().step_by(channels);
                target.push(from.zip(parts).map(|(value, part)| value * part).sum());
            }
        }
    }
}

/// The mean of every value with those up to `reach` pixels around it.
pub fn blur(plane: &Plane, reach: usize) -> Plane {
    let (width, height, channels) = (plane.width, plane.height, plane.channels);
    let mut middle = vec![0.0_f32; plane.values.len()];
    let mut result = vec![0.0_f32; plane.values.len()];
    let line = |source: &[f32], target: &mut [f32], start: usize, step: usize, length: usize| {
        let at = |place: usize| source[start + place * step];
        let mut sum: f64 = (0..reach.min(length)).map(|place| f64::from(at(place))).sum();
        for place in 0..length {
            if place + reach < length {
                sum += f64::from(at(place + reach));
            }
            if place > reach {
                sum -= f64::from(at(place - reach - 1));
            }
            let count = (place + reach).min(length - 1) - place.saturating_sub(reach) + 1;
            target[start + place * step] = (sum / count as f64) as f32;
        }
    };
    for y in 0..height {
        (0..channels)
            .for_each(|c| line(&plane.values, &mut middle, y * width * channels + c, channels, width));
    }
    for x in 0..width * channels {
        line(&middle, &mut result, x, width * channels, height);
    }
    Plane { width, height, channels, values: result }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_change_and_the_mean_stays() {
        let bytes: Vec<u8> = (0..40 * 30).flat_map(|at| [(at % 40 * 6) as u8, 100, 255]).collect();
        let picture = Picture { bytes: &bytes, width: 40, height: 30, channels: 3 };
        for (width, height) in [(10, 10), (40, 30), (64, 64)] {
            let small = shrink(&picture, width, height);
            let mean = |colour: usize| {
                let sum: f32 = small.values.iter().skip(colour).step_by(3).sum();
                sum / (width * height) as f32 * 255.0
            };
            assert!((mean(0) - 117.0).abs() < 1.5, "{width}: {}", mean(0));
            assert!((mean(1) - 100.0).abs() < 0.1 && (mean(2) - 255.0).abs() < 0.1);
        }
        let small = shrink(&picture, 10, 10);
        let large = Enlarged::new(&small, 40, 30);
        let mut row = Vec::new();
        large.row(15, &mut row);
        assert_eq!(row.len(), 120);
        assert!((row[60] * 255.0 - 120.0).abs() < 4.0, "{}", row[60] * 255.0);
    }

    #[test]
    fn blur_is_the_mean_of_the_neighbours() {
        let plane = Plane { width: 5, height: 1, channels: 1, values: vec![0.0, 0.0, 9.0, 0.0, 3.0] };
        assert_eq!(blur(&plane, 1).values, [0.0, 3.0, 3.0, 4.0, 1.5]);
        assert_eq!(blur(&plane, 9).values, [2.4; 5]);
    }
}
