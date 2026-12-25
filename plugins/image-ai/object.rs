// Taking a thing out of the picture with LaMa: the user has painted over it, and the model draws what could be behind it. It
// sees a square of 512 x 512 with the hole in the middle; everything outside of the hole stays as it was, to the pixel.

use std::collections::VecDeque;

use crate::engine::{Engine, Network};
use crate::resample::{blur, shrink, Enlarged, Plane};
use crate::tiles::{byte, Picture};
use crate::{say, upscale, Stop, Talk};

const MODEL: Network = Network { file: "lama_fp32.onnx", memory: 0, graphics: true };
const SIDE: usize = 512;
/// The hole is looked at together with this much around it: its larger side times this number.
const AROUND: f32 = 2.2;
/// Holes nearer to each other than this many cells belong together.
const TOGETHER: usize = 4;
const CELL: usize = 8;

/// A part of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

/// `picture`: four channels, see-through (0) where something is to be taken away.
pub fn run(engine: &mut Engine, talk: &mut Talk, picture: &Picture) -> Result<(), Stop> {
    if picture.channels != 4 {
        return Err(Stop::Failed("nothing is marked".into()));
    }
    let (width, height) = (picture.width, picture.height);
    let holes = holes(picture);
    let room = talk.room(width, height, 4)?;
    // SAFETY: the viewer reads it only after "done".
    let target = unsafe { room.bytes_mut(0, width * height * 4) };
    target.copy_from_slice(picture.bytes);
    for (number, hole) in holes.iter().enumerate() {
        fill(engine, target, (width, height), picture, *hole)?;
        talk.progress((number + 1) as f32 / holes.len() as f32)?;
    }
    target.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
    say(&["used", if engine.is_on_graphics() { "graphics" } else { "processor" }, engine.refusal()]);
    Ok(())
}

fn is_hole(alpha: u8) -> bool {
    alpha < 128
}

/// Every hole with a frame around it; near ones as one.
fn holes(picture: &Picture) -> Vec<Area> {
    let (columns, rows) = (picture.width.div_ceil(CELL), picture.height.div_ceil(CELL));
    let mut cells = vec![false; columns * rows];
    for (number, pixel) in picture.bytes.as_chunks::<4>().0.iter().enumerate() {
        if is_hole(pixel[3]) {
            let (x, y) = (number % picture.width, number / picture.width);
            cells[y / CELL * columns + x / CELL] = true;
        }
    }
    let mut found = Vec::new();
    for start in 0..cells.len() {
        if !std::mem::take(&mut cells[start]) {
            continue;
        }
        let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
        let mut next = VecDeque::from([start]);
        while let Some(cell) = next.pop_front() {
            let (x, y) = (cell % columns, cell / columns);
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
            for near_y in y.saturating_sub(TOGETHER)..(y + TOGETHER + 1).min(rows) {
                for near_x in x.saturating_sub(TOGETHER)..(x + TOGETHER + 1).min(columns) {
                    let near = near_y * columns + near_x;
                    if std::mem::take(&mut cells[near]) {
                        next.push_back(near);
                    }
                }
            }
        }
        let (x, y) = (left * CELL, top * CELL);
        found.push(Area {
            x,
            y,
            width: ((right + 1) * CELL).min(picture.width) - x,
            height: ((bottom + 1) * CELL).min(picture.height) - y,
        });
    }
    found
}

/// What the model gets to see: at least as much as it can take in without being made smaller.
fn seen(hole: Area, width: usize, height: usize) -> Area {
    let side = ((hole.width.max(hole.height) as f32 * AROUND) as usize).max(SIDE);
    let along = |from: usize, length: usize, all: usize| {
        let size = side.min(all);
        let middle = from + length / 2;
        (middle.saturating_sub(size / 2).min(all - size), size)
    };
    let ((x, width), (y, height)) = (along(hole.x, hole.width, width), along(hole.y, hole.height, height));
    Area { x, y, width, height }
}

fn fill(
    engine: &mut Engine,
    target: &mut [u8],
    (width, height): (usize, usize),
    picture: &Picture,
    hole: Area,
) -> Result<(), Stop> {
    let area = seen(hole, width, height);
    let rows = |bytes: &[u8]| -> Vec<u8> {
        let row = |y: usize| &bytes[((area.y + y) * width + area.x) * 4..][..area.width * 4];
        (0..area.height).flat_map(|y| row(y).iter().copied()).collect()
    };
    // (From the target: a hole that was filled before is seen filled.)
    let part = rows(target);
    let part = Picture { bytes: &part, width: area.width, height: area.height, channels: 4 };
    let marks = rows(picture.bytes);
    let own = |x: usize, y: usize| {
        let (x, y) = (area.x + x, area.y + y);
        x >= hole.x && y >= hole.y && x < hole.x + hole.width && y < hole.y + hole.height
    };
    let values = marks.as_chunks::<4>().0.iter().enumerate().map(|(at, pixel)| {
        let inside = is_hole(pixel[3]) && own(at % area.width, at / area.width);
        if inside {
            1.0
        } else {
            0.0
        }
    });
    let marked = Plane { width: area.width, height: area.height, channels: 1, values: values.collect() };

    // A little more than what is marked: the soft edge of the thing has to go, too.
    let smaller = area.width.max(area.height) as f32 / SIDE as f32;
    let more = (3.0 * smaller.max(1.0)).round() as usize;
    let wide = grown(&marked, more);

    let small = shrink(&part, SIDE, SIDE);
    let small_marks = resized(&wide, SIDE, SIDE);
    let mask: Vec<f32> = small_marks.values.iter().map(|value| f32::from(*value > 0.02)).collect();
    let image: Vec<f32> =
        (0..3).flat_map(|colour| small.values.iter().skip(colour).step_by(3).copied()).collect();
    let mut output = Vec::new();
    let inputs = [([1, 3, SIDE, SIDE], &image[..]), ([1, 1, SIDE, SIDE], &mask[..])];
    let shape = engine.run(MODEL, &inputs, &mut output)?;
    if shape != [1, 3, SIDE, SIDE] {
        return Err(Stop::Failed(format!("{}: {shape:?}", MODEL.file)));
    }
    output.iter_mut().for_each(|value| *value = (*value / 255.0).clamp(0.0, 1.0));
    // In a large hole the answer would be blurred: enlarged by the other model, if it is there, it gets its details back.
    let answer = match upscale::sharper(engine, &output, SIDE, smaller)? {
        Some(larger) => larger,
        None => together(&output, SIDE),
    };

    // Goes over softly into what was there.
    let soft = blur(&wide, more.max(2) / 2 + 1);
    let large = Enlarged::new(&answer, area.width, area.height);
    let mut row = Vec::new();
    for y in 0..area.height {
        large.row(y, &mut row);
        let line = &mut target[((area.y + y) * width + area.x) * 4..][..area.width * 4];
        for (x, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = y * area.width + x;
            let share = if marked.values[at] > 0.5 { 1.0 } else { soft.values[at] };
            if share > 0.0 {
                for c in 0..3 {
                    let before = f32::from(pixel[c]) / 255.0;
                    pixel[c] = byte(before + (row[x * 3 + c] - before) * share);
                }
            }
        }
    }
    Ok(())
}

/// Three planes one after the other become pixels.
fn together(values: &[f32], side: usize) -> Plane {
    let size = side * side;
    let pixels = (0..size).flat_map(|at| [values[at], values[size + at], values[2 * size + at]]);
    Plane { width: side, height: side, channels: 3, values: pixels.collect() }
}

/// Everything up to `by` pixels beside what is marked is marked, too.
fn grown(plane: &Plane, by: usize) -> Plane {
    let mut wide = blur(plane, by);
    // (One marked pixel in the square around it is enough.)
    let least = 0.5 / ((2 * by + 1) * (2 * by + 1)) as f32;
    wide.values.iter_mut().for_each(|value| *value = f32::from(*value > least));
    wide
}

fn resized(plane: &Plane, width: usize, height: usize) -> Plane {
    let (enlarged, mut row) = (Enlarged::new(plane, width, height), Vec::new());
    let mut values = Vec::with_capacity(width * height * plane.channels);
    for y in 0..height {
        enlarged.row(y, &mut row);
        values.extend_from_slice(&row);
    }
    Plane { width, height, channels: plane.channels, values }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_holes_are_one() {
        let mut bytes = vec![255; 400 * 300 * 4];
        let mut mark = |x: usize, y: usize| bytes[(y * 400 + x) * 4 + 3] = 0;
        (100..120).for_each(|x| mark(x, 50));
        (140..150).for_each(|x| mark(x, 60));
        mark(399, 299);
        let picture = Picture { bytes: &bytes, width: 400, height: 300, channels: 4 };
        let found = holes(&picture);
        assert_eq!(found[0], Area { x: 96, y: 48, width: 56, height: 16 });
        assert_eq!((found.len(), found[1]), (2, Area { x: 392, y: 296, width: 8, height: 4 }));
    }

    #[test]
    fn the_hole_is_in_the_middle_of_what_is_seen() {
        let hole = Area { x: 1000, y: 800, width: 100, height: 50 };
        assert_eq!(seen(hole, 3000, 2000), Area { x: 794, y: 569, width: 512, height: 512 });
        // Large: more around it; at the edge: moved inside; a small picture: all of it.
        assert_eq!(seen(Area { width: 600, ..hole }, 3000, 2000).width, 1320);
        assert_eq!(
            seen(Area { x: 0, y: 0, ..hole }, 3000, 2000),
            Area { x: 0, y: 0, width: 512, height: 512 }
        );
        assert_eq!(
            seen(Area { x: 10, y: 10, ..hole }, 300, 700),
            Area { x: 0, y: 0, width: 300, height: 512 }
        );
    }

    #[test]
    fn marks_grow_on_every_side() {
        let mut plane = Plane { width: 9, height: 9, channels: 1, values: vec![0.0; 81] };
        plane.values[4 * 9 + 4] = 1.0;
        let wide = grown(&plane, 2);
        assert_eq!(wide.values.iter().sum::<f32>(), 25.0);
        assert_eq!((wide.values[2 * 9 + 2], wide.values[9 + 4]), (1.0, 0.0));
    }
}
