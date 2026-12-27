// From a mask to the lines around what is in it. The viewer and the plugin with the AI tools (plugins/image-ai/subject.rs) both
// include this file.

use std::collections::HashMap;

/// So far a line may be away from the true edge (in pixels of the mask) if it gets simpler by that.
const LOOSE: f32 = 0.4;

pub type Line = Vec<(f32, f32)>;

/// Closed lines where the mask goes through one half; those around holes, too. What is smaller than `smallest` (in
/// pixels) gets no line.
pub fn around(mask: &[f32], width: usize, height: usize, smallest: f32) -> Vec<Line> {
    // One more pixel on every side, with nothing in it: so the lines are closed at the edge of the picture.
    let row = width + 2;
    let at = |x: usize, y: usize| {
        if x == 0 || y == 0 || x > width || y > height {
            0.0
        } else {
            mask[(y - 1) * width + x - 1]
        }
    };
    // Between two pixels beside each other (even) or below each other (odd) the line crosses. From crossing to crossing:
    let mut next: HashMap<usize, usize> = HashMap::new();
    for y in 0..=height {
        for x in 0..=width {
            let inside = [at(x, y), at(x + 1, y), at(x + 1, y + 1), at(x, y + 1)].map(|value| value >= 0.5);
            if inside == [false; 4] || inside == [true; 4] {
                continue;
            }
            let place = y * row + x;
            let sides = [2 * place, 2 * (place + 1) + 1, 2 * (place + row), 2 * place + 1];
            for from in 0..4 {
                // It leaves the inside here, and comes back at the next side where that begins again.
                if inside[from] && !inside[(from + 1) % 4] {
                    let back = (1..4).map(|step| (from + step) % 4).find(|side| inside[(side + 1) % 4]);
                    next.insert(sides[from], sides[back.expect("it is inside somewhere")]);
                }
            }
        }
    }
    let point = |side: usize| {
        let (x, y) = (side / 2 % row, side / 2 / row);
        let across = side.is_multiple_of(2);
        let (one, other) = (at(x, y), if across { at(x + 1, y) } else { at(x, y + 1) });
        let part = (0.5 - one) / (other - one);
        // (The middle of the first real pixel is at 0.5.)
        let (x, y) = (x as f32 - 0.5, y as f32 - 0.5);
        let (x, y) = if across { (x + part, y) } else { (x, y + part) };
        (x.clamp(0.0, width as f32), y.clamp(0.0, height as f32))
    };
    let mut starts: Vec<usize> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut lines = Vec::new();
    for start in starts {
        let (mut line, mut side) = (Vec::new(), start);
        while let Some(other) = next.remove(&side) {
            line.push(point(side));
            side = other;
        }
        if area(&line) >= smallest {
            lines.push(simpler(&line));
        }
    }
    lines
}

fn area(line: &[(f32, f32)]) -> f32 {
    turned_area(line).abs()
}

/// Below 0 for a line that goes round the other way: that of a hole.
fn turned_area(line: &[(f32, f32)]) -> f32 {
    let next = line.iter().cycle().skip(1);
    let twice: f64 = line
        .iter()
        .zip(next)
        .map(|(a, b)| f64::from(a.0) * f64::from(b.1) - f64::from(b.0) * f64::from(a.1))
        .sum();
    (twice / 2.0) as f32
}

/// The line with only the points it needs (Douglas and Peucker).
fn simpler(line: &[(f32, f32)]) -> Line {
    let mut keep = vec![false; line.len()];
    // From the first point to the one farthest away, and back.
    let away = |point: &(f32, f32)| (point.0 - line[0].0).hypot(point.1 - line[0].1);
    let far = (0..line.len()).max_by(|a, b| away(&line[*a]).total_cmp(&away(&line[*b]))).unwrap_or(0);
    let mut parts = vec![(0, far), (far, line.len())];
    while let Some((from, to)) = parts.pop() {
        keep[from] = true;
        let (a, b) = (line[from], line[to % line.len()]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        let off = |at: usize| {
            let (x, y) = (line[at].0 - a.0, line[at].1 - a.1);
            if length > 0.0 {
                (x * dy - y * dx).abs() / length
            } else {
                x.hypot(y)
            }
        };
        let worst = (from + 1..to).max_by(|a, b| off(*a).total_cmp(&off(*b)));
        if let Some(worst) = worst.filter(|worst| off(*worst) > LOOSE) {
            parts.extend([(from, worst), (worst, to)]);
        }
    }
    line.iter().zip(keep).filter(|(_, keep)| *keep).map(|(point, _)| *point).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(width: usize, height: usize, value: impl Fn(f32, f32) -> f32) -> Vec<Line> {
        let at = |place: usize| value((place % width) as f32 + 0.5, (place / width) as f32 + 0.5);
        around(&(0..width * height).map(at).collect::<Vec<_>>(), width, height, 12.0)
    }

    /// A disc: 1 inside, 0 outside, soft over one pixel.
    fn disc(x: f32, y: f32, middle: (f32, f32), radius: f32) -> f32 {
        (radius + 0.5 - (x - middle.0).hypot(y - middle.1)).clamp(0.0, 1.0)
    }

    #[test]
    fn lines_around_two_things_and_a_hole() {
        let ring = |x, y| disc(x, y, (60.0, 60.0), 40.0) - disc(x, y, (60.0, 60.0), 15.0);
        // The other one goes beyond the edge of the picture; and a speck.
        let lines = lines_of(200, 120, |x, y| {
            ring(x, y) + disc(x, y, (200.0, 60.0), 30.0) + disc(x, y, (120.0, 10.0), 1.5)
        });
        let mut areas: Vec<f32> = lines.iter().map(|line| area(line)).collect();
        areas.sort_by(f32::total_cmp);
        let pi = std::f32::consts::PI;
        let right = [pi * 15.0 * 15.0, pi * 30.0 * 30.0 / 2.0, pi * 40.0 * 40.0];
        assert_eq!(areas.len(), 3, "{areas:?}");
        for (found, right) in areas.iter().zip(right) {
            assert!((found - right).abs() < right * 0.03, "{areas:?}");
        }
        // Few points, and none outside.
        assert!(lines.iter().map(Vec::len).sum::<usize>() < 130);
        assert!(lines.iter().flatten().all(|(x, y)| (0.0..=200.0).contains(x) && (0.0..=120.0).contains(y)));
    }

    #[test]
    fn nothing_and_everything() {
        assert!(lines_of(50, 40, |_, _| 0.1).is_empty());
        let all = lines_of(50, 40, |_, _| 1.0);
        assert_eq!((all.len(), area(&all[0]).round()), (1, 2000.0));
        // Corners that only touch each other do not confuse it.
        let board =
            lines_of(40, 40, |x, y| f32::from(((x / 10.0) as u8 + (y / 10.0) as u8).is_multiple_of(2)));
        let sum: f32 = board.iter().map(|line| turned_area(line)).sum();
        assert!((sum.abs() - 800.0).abs() < 60.0, "{sum}");
    }
}
