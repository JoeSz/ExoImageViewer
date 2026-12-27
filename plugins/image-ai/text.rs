// Reading the text in a picture with PP-OCR: one network (of version 5) finds where lines of text are, a second one (of version
// 6, the first that tells ő from ö) reads each of them.
// Lines may lie at an angle or stand upright.

use crate::engine::{Engine, Network};
use crate::hungarian::Hungarian;
use crate::layout::{self, Piece};
use crate::messages::{say, ActionNews};
use crate::resample::shrink;
use crate::tiles::Picture;
use crate::{Stop, Talk};

// (Small, and with another size for every line: a graphics card would only lose time with them.)
const FINDS: Network = Network { file: "ppocrv5_det.onnx", memory: 0, graphics: false };
const READS: Network = Network { file: "ppocrv6_medium_rec.onnx", memory: 0, graphics: false };
/// The description of the second one; at its end stand the letters that it knows.
const LETTERS: &str = "ppocrv6_medium_rec.yml";

/// The longer side of the picture in which lines are looked for: a small picture is enlarged, a very large one made smaller.
const LONGEST: f32 = 3840.0;
const SHORTEST: f32 = 1920.0;
/// How sure it has to be that a pixel, and then a whole line, is text.
const PIXEL: f32 = 0.3;
const LINE: f32 = 0.55;
/// What is found is the core of a line; it is made larger by this share of it.
const LARGER: f32 = 1.6;
/// The height of a line for the second network.
const HEIGHT: usize = 48;
/// Letters read with less certainty are no text.
const CERTAIN: f32 = 0.6;

type Point = (f32, f32);

pub fn run(engine: &mut Engine, talk: &mut Talk, picture: &Picture) -> Result<(), Stop> {
    let file = engine.folder().join(LETTERS);
    let description = std::fs::read_to_string(&file).map_err(|err| format!("{}: {err}", file.display()))?;
    let letters = letters_in(&description);
    let lines = find(engine, picture)?;
    talk.progress(0.3)?;
    let mut found = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        // An upright one may be read from below or from above; or it is a single narrow letter.
        let ways: &[Line] = if line.height > 1.5 * line.width {
            &[*line, line.turned(-1.0), line.turned(1.0)]
        } else {
            &[*line]
        };
        let mut best = (0.0, String::new(), *line);
        for way in ways {
            let (certain, text) = read(engine, picture, way, &letters)?;
            if certain > best.0 {
                best = (certain, text, *way);
            }
        }
        if best.0 > CERTAIN && !best.1.trim().is_empty() {
            found.push((best.2, best.1.trim().to_string()));
        }
        talk.progress(0.3 + 0.7 * (number + 1) as f32 / lines.len() as f32)?;
    }
    let text = layout::read(upright(&found));
    let text = Hungarian::for_text(&text).map_or(text.clone(), |hungarian| hungarian.correct_page(&text));
    say(&ActionNews::Text { text });
    Ok(())
}

/// A rectangle at any angle: its middle, the direction of the text (of length 1), and its size along and across it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
    middle: Point,
    along: Point,
    width: f32,
    height: f32,
}

impl Line {
    /// Read from below (-1) or from above (1).
    fn turned(self, side: f32) -> Line {
        let along = (-self.along.1 * side, self.along.0 * side);
        Line { along, width: self.height, height: self.width, ..self }
    }

    fn angle(self) -> f32 {
        self.along.1.atan2(self.along.0)
    }
}

/// The list "character_dict" of the YAML file, and the space, which is not in it.
fn letters_in(description: &str) -> Vec<String> {
    let list = description.lines().skip_while(|line| line.trim() != "character_dict:").skip(1);
    let one = |line: &str| {
        let letter = line.trim_start().strip_prefix("- ")?;
        // ('"', or ''''' for the sign itself.)
        let inside = letter.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\''));
        Some(inside.map_or(letter.to_string(), |inside| inside.replace("''", "'")))
    };
    list.map_while(one).chain([" ".to_string()]).collect()
}

fn find(engine: &mut Engine, picture: &Picture) -> Result<Vec<Line>, Stop> {
    let longer = picture.width.max(picture.height) as f32;
    let scale = if longer > LONGEST { LONGEST / longer } else { (SHORTEST / longer).clamp(1.0, 2.0) };
    let side = |side: usize| ((side as f32 * scale / 32.0).round() as usize).max(1) * 32;
    let (width, height) = (side(picture.width), side(picture.height));
    let small = shrink(picture, width, height);
    let mut input = Vec::with_capacity(width * height * 3);
    // (Blue first, but with the numbers for red first: so it was trained.)
    for (colour, mean, spread) in [(2, 0.485, 0.229), (1, 0.456, 0.224), (0, 0.406, 0.225)] {
        input.extend(small.values.iter().skip(colour).step_by(3).map(|value| (value - mean) / spread));
    }
    let mut output = Vec::new();
    let shape = engine.run(FINDS, &[([1, 3, height, width], &input)], &mut output)?;
    if shape != [1, 1, height, width] {
        return Err(Stop::Failed(format!("{}: {shape:?}", FINDS.file)));
    }
    let back = (picture.width as f32 / width as f32, picture.height as f32 / height as f32);
    let to_picture = |line: Line| {
        // (The two scales differ only by the rounding to 32.)
        let mean = (back.0 + back.1) / 2.0;
        let middle = (line.middle.0 * back.0, line.middle.1 * back.1);
        Line { middle, width: line.width * mean, height: line.height * mean, ..line }
    };
    Ok(lines_in(&output, width, height).into_iter().map(to_picture).collect())
}

/// Every connected spot of likely text becomes a line.
fn lines_in(likely: &[f32], width: usize, height: usize) -> Vec<Line> {
    let mut open: Vec<bool> = likely.iter().map(|value| *value > PIXEL).collect();
    let (mut lines, mut next) = (Vec::new(), Vec::new());
    for start in 0..open.len() {
        if !std::mem::take(&mut open[start]) {
            continue;
        }
        next.push(start);
        // Of every row only the two ends are needed for the rectangle.
        let mut ends = std::collections::BTreeMap::<usize, (usize, usize)>::new();
        let (mut sum, mut count) = (0.0, 0);
        while let Some(at) = next.pop() {
            let (x, y) = (at % width, at / width);
            let end = ends.entry(y).or_insert((x, x));
            *end = (end.0.min(x), end.1.max(x));
            sum += likely[at];
            count += 1;
            for near_y in y.saturating_sub(1)..(y + 2).min(height) {
                for near_x in x.saturating_sub(1)..(x + 2).min(width) {
                    let near = near_y * width + near_x;
                    if std::mem::take(&mut open[near]) {
                        next.push(near);
                    }
                }
            }
        }
        if count < 12 || sum / (count as f32) < LINE {
            continue;
        }
        let corner = |(y, (left, right)): (&usize, &(usize, usize))| {
            let (y, left, right) = (*y as f32, *left as f32, *right as f32 + 1.0);
            [(left, y), (left, y + 1.0), (right, y), (right, y + 1.0)]
        };
        let Some(mut line) = around(ends.iter().flat_map(corner).collect()) else { continue };
        let more = line.width * line.height * LARGER / (line.width + line.height);
        line.width += more;
        line.height += more;
        lines.push(line);
    }
    lines
}

/// The smallest rectangle around these points, with the text running to the right.
fn around(mut points: Vec<Point>) -> Option<Line> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let hull = [hull_side(points.iter().copied()), hull_side(points.iter().rev().copied())].concat();
    let mut best: Option<(f32, Line)> = None;
    for (place, from) in hull.iter().enumerate() {
        let to = hull[(place + 1) % hull.len()];
        let length = (to.0 - from.0).hypot(to.1 - from.1);
        if length < 0.5 {
            continue;
        }
        let mut along = ((to.0 - from.0) / length, (to.1 - from.1) / length);
        // Between -45 and 45 degrees.
        while along.0 < along.1.abs() || along.0 == -along.1 {
            along = (-along.1, along.0);
        }
        let range = |direction: Point| {
            hull.iter()
                .map(|point| point.0 * direction.0 + point.1 * direction.1)
                .fold((f32::MAX, f32::MIN), |(low, high), value| (low.min(value), high.max(value)))
        };
        let across = (-along.1, along.0);
        let ((left, right), (top, bottom)) = (range(along), range(across));
        let (width, height) = (right - left, bottom - top);
        if best.as_ref().is_none_or(|(area, _)| width * height < *area) {
            let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
            let middle = (x * along.0 + y * across.0, x * along.1 + y * across.1);
            best = Some((width * height, Line { middle, along, width, height }));
        }
    }
    best.map(|(_, line)| line)
}

/// One side of the convex hull of points sorted from left to right (or the other way round), without its last point.
fn hull_side(points: impl Iterator<Item = Point>) -> Vec<Point> {
    let mut side: Vec<Point> = Vec::new();
    for point in points {
        while let [.., a, b] = side[..] {
            if (b.0 - a.0) * (point.1 - a.1) - (b.1 - a.1) * (point.0 - a.0) > 0.0 {
                break;
            }
            side.pop();
        }
        side.push(point);
    }
    side.pop();
    side
}

/// The text of a line, and how certain it is (0 to 1).
fn read(
    engine: &mut Engine,
    picture: &Picture,
    line: &Line,
    letters: &[String],
) -> Result<(f32, String), Stop> {
    let scale = line.height / HEIGHT as f32;
    let used = ((line.width / scale).round() as usize).clamp(8, 4096);
    let width = used.next_multiple_of(32);
    let across = (-line.along.1, line.along.0);
    // Several places in the picture for one pixel, if it is much larger there.
    let steps = (scale.ceil() as usize).clamp(1, 6);
    // (What is right of the text stays in the middle between black and white.)
    let mut input = vec![0.0; 3 * HEIGHT * width];
    for y in 0..HEIGHT {
        for x in 0..used {
            let mut sum = [0.0; 3];
            for step in 0..steps * steps {
                let part = |step: usize| (step as f32 + 0.5) / steps as f32;
                let right = (x as f32 + part(step % steps)) * line.width / used as f32 - line.width / 2.0;
                let down = (y as f32 + part(step / steps)) * scale - line.height / 2.0;
                let place = (
                    line.middle.0 + right * line.along.0 + down * across.0,
                    line.middle.1 + right * line.along.1 + down * across.1,
                );
                let colour = colour_at(picture, place);
                (0..3).for_each(|c| sum[c] += colour[c]);
            }
            for c in 0..3 {
                // (Blue first.)
                input[(2 - c) * HEIGHT * width + y * width + x] =
                    sum[c] / (steps * steps) as f32 / 127.5 - 1.0;
            }
        }
    }
    let mut output = Vec::new();
    let shape = engine.run(READS, &[([1, 3, HEIGHT, width], &input)], &mut output)?;
    match shape[..] {
        [1, _, known] if known == letters.len() + 1 => Ok(spell(&output, known, letters)),
        _ => Err(Stop::Failed(format!("{}: {shape:?}", READS.file))),
    }
}

/// Between the four nearest pixels.
fn colour_at(picture: &Picture, (x, y): Point) -> [f32; 3] {
    let place = |at: f32, side: usize| {
        let at = (at - 0.5).clamp(0.0, (side - 1) as f32);
        (at as usize, (at as usize + 1).min(side - 1), at.fract())
    };
    let ((left, right, across), (top, bottom, down)) = (place(x, picture.width), place(y, picture.height));
    let value = |x: usize, y: usize, c: usize| {
        f32::from(picture.bytes[(y * picture.width + x) * picture.channels + c])
    };
    [0, 1, 2].map(|c| {
        let row = |y: usize| value(left, y, c) * (1.0 - across) + value(right, y, c) * across;
        row(top) * (1.0 - down) + row(bottom) * down
    })
}

/// For every small step along the line there is a likelihood for each letter; the first one stands for "nothing new". The same
/// letter in several steps is one letter.
fn spell(output: &[f32], known: usize, letters: &[String]) -> (f32, String) {
    let (mut text, mut sum, mut count, mut before) = (String::new(), 0.0, 0, 0);
    for step in output.chunks_exact(known) {
        let (letter, likely) =
            step.iter().enumerate().fold((0, 0.0), |best, (at, v)| if *v > best.1 { (at, *v) } else { best });
        if letter != 0 && letter != before {
            text.push_str(&letters[letter - 1]);
            sum += likely;
            count += 1;
        }
        before = letter;
    }
    (if count == 0 { 0.0 } else { sum / count as f32 }, text)
}

/// The page turned so that most of its lines are level.
fn upright(found: &[(Line, String)]) -> Vec<Piece> {
    let mut angles: Vec<f32> = found.iter().map(|(line, _)| line.angle()).collect();
    angles.sort_by(f32::total_cmp);
    let turn = angles.get(angles.len() / 2).copied().unwrap_or(0.0);
    // (A hair's breadth is only the uncertainty of the rectangles.)
    let turn = if turn.abs() < 0.01 { 0.0 } else { turn };
    let (sine, cosine) = turn.sin_cos();
    let piece = |(line, text): &(Line, String)| {
        let (x, y) = line.middle;
        let (x, y) = (x * cosine + y * sine, y * cosine - x * sine);
        let (own_sine, own_cosine) = (line.angle() - turn).sin_cos();
        let width = (line.width * own_cosine).abs() + (line.height * own_sine).abs();
        let height = (line.width * own_sine).abs() + (line.height * own_cosine).abs();
        let (left, top) = (x - width / 2.0, y - height / 2.0);
        Piece { left, top, right: left + width, bottom: top + height, text: text.clone() }
    };
    found.iter().map(piece).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_become_lines_also_at_an_angle() {
        let (width, height) = (200, 120);
        let spot = |angle: f32| -> Vec<f32> {
            let (sine, cosine) = angle.to_radians().sin_cos();
            let inside = |at: usize| {
                let (x, y) = ((at % width) as f32 + 0.5 - 100.0, (at / width) as f32 + 0.5 - 60.0);
                (x * cosine + y * sine).abs() < 60.0 && (y * cosine - x * sine).abs() < 6.0
            };
            (0..width * height).map(|at| if inside(at) { 0.9 } else { 0.0 }).collect()
        };
        for angle in [0.0, 12.0, -30.0] {
            let lines = lines_in(&spot(angle), width, height);
            assert_eq!(lines.len(), 1);
            let line = lines[0];
            assert!((line.angle().to_degrees() - angle).abs() < 1.5, "{angle}: {line:?}");
            assert!((line.middle.0 - 100.0).hypot(line.middle.1 - 60.0) < 1.5, "{angle}: {line:?}");
            // 120 x 12, and larger by 17 on both sides together.
            assert!(
                (line.width - 137.0).abs() < 4.0 && (line.height - 29.0).abs() < 4.0,
                "{angle}: {line:?}"
            );
        }
        let upright = around(vec![(10.0, 10.0), (20.0, 10.0), (20.0, 90.0), (10.0, 90.0)]).unwrap();
        assert_eq!((upright.width, upright.height, upright.along), (10.0, 80.0, (1.0, 0.0)));
        assert_eq!(upright.turned(-1.0).along, (0.0, -1.0));
        assert_eq!((upright.turned(1.0).along, upright.turned(1.0).width), ((0.0, 1.0), 80.0));
    }

    #[test]
    fn steps_become_letters() {
        let steps = [0, 1, 1, 0, 1, 3, 3, 2, 0];
        let output: Vec<f32> = steps
            .iter()
            .flat_map(|letter| (0..4).map(move |at| if at == *letter { 0.8 } else { 0.1 }))
            .collect();
        let letters = ["o", "ő", " "].map(String::from);
        let (certain, text) = spell(&output, 4, &letters);
        assert_eq!(text, "oo ő");
        assert!((certain - 0.8).abs() < 1e-5);
        assert_eq!(spell(&output[..4], 4, &letters), (0.0, String::new()));
    }

    #[test]
    fn the_letters_of_the_description() {
        let file = "PostProcess:\n  name: CTC\n  character_dict:\n  - '!'\n  - '\"'\n  - ''''\n  - $\n  - ő\nEnd: 1\n";
        assert_eq!(letters_in(file), ["!", "\"", "'", "$", "ő", " "]);
    }
}
