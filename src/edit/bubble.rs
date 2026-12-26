// The speech bubble of the drawing: where its lines break, how large it is, and its outline with the tail.
// Sizes are in letter heights, so it looks the same at every zoom.

use tiny_skia::{Path, PathBuilder};

use super::drawing::{text_width, Point};

/// Longer lines are broken.
const LONGEST_LINE: f32 = 12.0;
/// From one line to the next.
pub const LINE_STEP: f32 = 1.1;
const BESIDE: f32 = 0.6;
const ABOVE: f32 = 0.35;

/// The lines of the text and the size of the box around them.
pub struct Layout {
    pub lines: Vec<String>,
    pub width: f32,
    pub height: f32,
}

/// `size`: the height of the letters.
pub fn layout(text: &str, size: f32) -> Layout {
    let words: Vec<&str> = text.split_whitespace().collect();
    let widths: Vec<f32> = words.iter().map(|word| text_width(word, size)).collect();
    let space = text_width(" ", size);
    let mut breaks = broken(&widths, space, LONGEST_LINE * size);
    // As many lines, but about equally long: no single word is left over at the end.
    let (mut low, mut high) = (0.0, LONGEST_LINE * size);
    for _ in 0..8 {
        let middle = (low + high) / 2.0;
        let tried = broken(&widths, space, middle);
        if tried.len() > breaks.len() {
            low = middle;
        } else {
            (breaks, high) = (tried, middle);
        }
    }
    let mut lines = Vec::new();
    let mut from = 0;
    for to in breaks {
        lines.push(words[from..to].join(" "));
        from = to;
    }
    let longest = lines.iter().map(|line| text_width(line, size)).fold(size, f32::max);
    let rows = lines.len().max(1) as f32;
    let height = (rows - 1.0).mul_add(LINE_STEP, 1.0) + 2.0 * ABOVE;
    Layout { lines, width: longest + 2.0 * BESIDE * size, height: height * size }
}

/// After which word each line ends, if none is wider than `most` (a longer word has a line of its own).
fn broken(widths: &[f32], space: f32, most: f32) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut line = 0.0;
    for (index, width) in widths.iter().enumerate() {
        let longer = line + space + width;
        if index == 0 {
            line = *width;
        } else if longer <= most {
            line = longer;
        } else {
            breaks.push(index);
            line = *width;
        }
    }
    if !widths.is_empty() {
        breaks.push(widths.len());
    }
    breaks
}

/// Where the box goes after a click without pulling: beside the place, above it or (at the top of the image) below.
pub fn usual_place(tip: Point, size: f32) -> Point {
    let size = f64::from(size);
    let up = if tip.1 > 4.0 * size { -1.0 } else { 1.0 };
    (tip.0 + 2.0 * size, tip.1 + up * 2.6 * size)
}

/// The box (left, top, right, bottom) with round corners and the tail to `tip`, as one outline. No tail if the tip is
/// under the box.
pub fn outline((l, t, r, b): (f32, f32, f32, f32), tip: (f32, f32), size: f32) -> Option<Path> {
    let (half_w, half_h) = ((r - l) / 2.0, (b - t) / 2.0);
    let radius = (size * 0.45).min(half_w).min(half_h);
    let middle = ((l + r) / 2.0, (t + b) / 2.0);
    let (dx, dy) = (tip.0 - middle.0, tip.1 - middle.1);
    // The side it leaves the box on (top, right, bottom, left), and where.
    let side = match (dx.abs() * half_h > dy.abs() * half_w, dx > 0.0, dy > 0.0) {
        _ if dx.abs() <= half_w && dy.abs() <= half_h => None,
        (true, true, _) => Some((1, dy * half_w / dx.abs())),
        (true, false, _) => Some((3, -dy * half_w / dx.abs())),
        (false, _, true) => Some((2, -dx * half_h / dy.abs())),
        (false, _, false) => Some((0, dx * half_h / dy.abs())),
    };
    let corners = [(l, t), (r, t), (r, b), (l, b)];
    let directions = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
    let mut path = PathBuilder::new();
    path.move_to(l + radius, t);
    for index in 0..4 {
        let (from, to) = (corners[index], corners[(index + 1) % 4]);
        let ((ux, uy), (next_x, next_y)) = (directions[index], directions[(index + 1) % 4]);
        let length = (to.0 - from.0).abs() + (to.1 - from.1).abs();
        if let Some((_, beside)) = side.filter(|(number, _)| *number == index) {
            // (A long tail is a little wider, or it would be only a line.)
            let half = (size * 0.35).max(dx.hypot(dy) * 0.05).min(length / 2.0 - radius).max(0.5);
            let free = (length / 2.0 - radius - half).max(0.0);
            let foot = length / 2.0 + beside.clamp(-free, free);
            path.line_to(from.0 + ux * (foot - half), from.1 + uy * (foot - half));
            path.line_to(tip.0, tip.1);
            path.line_to(from.0 + ux * (foot + half), from.1 + uy * (foot + half));
        }
        let end = (to.0 - ux * radius, to.1 - uy * radius);
        let start = (to.0 + next_x * radius, to.1 + next_y * radius);
        path.line_to(end.0, end.1);
        // (A quarter of a circle.)
        let bend = radius * 0.5523;
        path.cubic_to(
            end.0 + ux * bend,
            end.1 + uy * bend,
            start.0 - next_x * bend,
            start.1 - next_y * bend,
            start.0,
            start.1,
        );
    }
    path.close();
    path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_gets_lines_of_about_the_same_length() {
        assert_eq!(layout("Ide kattints", 20.0).lines, ["Ide kattints"]);
        let long = layout("Itt add meg a jelszót, utána várj egy kicsit, amíg a lap betölt", 20.0);
        assert!(long.lines.len() > 1, "{:?}", long.lines);
        assert!(long.width <= (LONGEST_LINE + 2.0 * BESIDE) * 20.0);
        let widths: Vec<f32> = long.lines.iter().map(|line| text_width(line, 20.0)).collect();
        let shortest = widths.iter().copied().fold(f32::MAX, f32::min);
        assert!(shortest > 0.5 * widths.iter().copied().fold(0.0, f32::max), "{widths:?}");
        // The same lines in every size; nothing typed yet is a small box, one long word stays whole.
        assert_eq!(
            layout("Itt add meg a jelszót, utána várj egy kicsit, amíg a lap betölt", 90.0).lines,
            long.lines
        );
        assert!(layout("  ", 20.0).lines.is_empty() && layout("", 20.0).width > 20.0);
        assert_eq!(layout("Donaudampfschifffahrtsgesellschaftskapitän", 20.0).lines.len(), 1);
    }

    #[test]
    fn the_tail_reaches_its_place_on_every_side() {
        let rect = (100.0, 100.0, 200.0, 140.0);
        for tip in [(150.0, 20.0), (300.0, 125.0), (110.0, 300.0), (10.0, 110.0), (260.0, 200.0)] {
            let edge = outline(rect, tip, 20.0).unwrap().bounds();
            assert!(tip.0 >= edge.left() && tip.0 <= edge.right(), "{tip:?} {edge:?}");
            assert!(tip.1 >= edge.top() && tip.1 <= edge.bottom(), "{tip:?} {edge:?}");
        }
        let edge = outline(rect, (150.0, 120.0), 20.0).unwrap().bounds();
        assert_eq!((edge.left(), edge.top(), edge.right(), edge.bottom()), rect);
    }
}
