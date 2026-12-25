// Enlarging with Real-ESRGAN: it was trained with small, damaged pictures beside their good originals, and so draws the
// details that are usually there. Both models make every side four times as long; for "twice" four pixels become one.

use crate::engine::{Engine, Network};
use crate::resample::Plane;
use crate::tiles::{byte, Cut, Picture, Tile};
use crate::{say, Stop, Talk};

#[derive(Clone, Copy)]
pub struct Model {
    network: Network,
    /// The processor needs seconds for a square of the slow one: smaller ones, so that it can be stopped soon.
    on_processor: usize,
}

pub const FAST: Model = Model {
    network: Network { file: "realesr-general-x4v3.onnx", memory: 0, graphics: true },
    on_processor: 256,
};
pub const FINE: Model = Model {
    network: Network { file: "realesrgan-x4plus.onnx", memory: 0, graphics: true },
    on_processor: 160,
};

const TIMES: usize = 4;
const BORDER: usize = 16;

pub fn run(
    engine: &mut Engine,
    talk: &mut Talk,
    picture: &Picture,
    model: Model,
    factor: usize,
) -> Result<(), Stop> {
    let (width, height, channels) = (picture.width * factor, picture.height * factor, picture.channels);
    let room = talk.room(width, height, channels)?;
    // SAFETY: the viewer reads it only after "done".
    let target = unsafe { room.bytes_mut(0, width * height * channels) };
    let (mut input, mut output) = (Vec::new(), Vec::new());
    'again: loop {
        let on_graphics = engine.is_on_graphics();
        let cut = Cut { side: if on_graphics { 256 } else { model.on_processor }, border: BORDER };
        let tiles = cut.tiles(picture.width, picture.height);
        for (number, tile) in tiles.iter().enumerate() {
            cut.read(picture, *tile, &mut input);
            let shape = engine.run(model.network, &[([1, 3, cut.side, cut.side], &input)], &mut output)?;
            if shape != [1, 3, cut.side * TIMES, cut.side * TIMES] {
                return Err(Stop::Failed(format!("{}: {shape:?}", model.network.file)));
            }
            write(&output, cut, *tile, (TIMES, factor), target, (width, channels));
            talk.progress((number + 1) as f32 / tiles.len() as f32)?;
            // The card has given up: from the start, with the squares for the processor.
            if on_graphics && !engine.is_on_graphics() && cut.side != model.on_processor {
                continue 'again;
            }
        }
        break;
    }
    if channels == 4 {
        write_alpha(picture, factor, target);
    }
    say(&["used", if engine.is_on_graphics() { "graphics" } else { "processor" }, engine.refusal()]);
    Ok(())
}

/// A square (three planes one after the other) four times as large, for something that will be shown `times` as large. None:
/// not worth it, or none of the models is there. The slow one only with a graphics card.
pub fn sharper(engine: &mut Engine, values: &[f32], side: usize, times: f32) -> Result<Option<Plane>, Stop> {
    let fine = engine.is_on_graphics() && engine.has(FINE.network);
    let model = if fine { FINE } else { FAST };
    if times < 1.3 || !engine.has(model.network) {
        return Ok(None);
    }
    let mut output = Vec::new();
    let shape = engine.run(model.network, &[([1, 3, side, side], values)], &mut output)?;
    let side = side * TIMES;
    if shape != [1, 3, side, side] {
        return Err(Stop::Failed(format!("{}: {shape:?}", model.network.file)));
    }
    let (red, green, blue) = (&output[..side * side], &output[side * side..], &output[2 * side * side..]);
    let values = red.iter().zip(green).zip(blue).flat_map(|((r, g), b)| [*r, *g, *b]).collect();
    Ok(Some(Plane { width: side, height: side, channels: 3, values }))
}

/// Puts what a model has made of a square into the result, without its border. The model has made it `times` as large, and
/// the result is `factor` as large as the picture.
pub fn write(
    values: &[f32],
    cut: Cut,
    tile: Tile,
    (times, factor): (usize, usize),
    target: &mut [u8],
    (width, channels): (usize, usize),
) {
    let (side, together) = (cut.side * times, times / factor);
    let share = 1.0 / (together * together) as f32;
    for y in 0..tile.height * factor {
        let start = ((tile.y * factor + y) * width + tile.x * factor) * channels;
        let row = &mut target[start..start + tile.width * factor * channels];
        for (x, pixel) in row.chunks_exact_mut(channels).enumerate() {
            let (left, top) = (cut.border * times + x * together, cut.border * times + y * together);
            for (colour, value) in pixel.iter_mut().take(3).enumerate() {
                let plane = &values[colour * side * side..];
                let sum: f32 = (0..together)
                    .map(|down| plane[(top + down) * side + left..][..together].iter().sum::<f32>())
                    .sum();
                *value = byte(sum * share);
            }
        }
    }
}

/// How see-through the picture is: the models do not know that, so it is enlarged in the usual way.
fn write_alpha(picture: &Picture, factor: usize, target: &mut [u8]) {
    let place = |at: usize, side: usize| {
        let at = ((at as f32 + 0.5) / factor as f32 - 0.5).clamp(0.0, (side - 1) as f32);
        (at as usize, (at as usize + 1).min(side - 1), at.fract())
    };
    let alpha = |x: usize, y: usize| f32::from(picture.bytes[(y * picture.width + x) * 4 + 3]);
    for (number, pixel) in target.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (number % (picture.width * factor), number / (picture.width * factor));
        let ((left, right, across), (top, bottom, down)) =
            (place(x, picture.width), place(y, picture.height));
        let row = |y: usize| alpha(left, y) * (1.0 - across) + alpha(right, y) * across;
        pixel[3] = (row(top) * (1.0 - down) + row(bottom) * down + 0.5) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_goes_to_its_place() {
        // The square is 4 x 4 with a border of 1, so its middle is 2 x 2 and 8 x 8 in the result.
        let cut = Cut { side: 4, border: 1 };
        let tile = Tile { x: 2, y: 0, width: 1, height: 2 };
        let side = 16;
        let values: Vec<f32> =
            (0..3 * side * side).map(|at| ((at % (side * side)) / side) as f32 / 255.0).collect();
        let mut four = vec![9; 12 * 8 * 3];
        write(&values, cut, tile, (4, 4), &mut four, (12, 3));
        let red = |bytes: &[u8], x: usize, y: usize, width: usize| bytes[(y * width + x) * 3];
        assert_eq!((red(&four, 7, 0, 12), red(&four, 8, 0, 12), red(&four, 11, 7, 12)), (9, 4, 11));
        let mut two = vec![9; 6 * 4 * 3];
        write(&values, cut, tile, (4, 2), &mut two, (6, 3));
        // Rows 4 and 5 together are 4.5.
        assert_eq!((red(&two, 3, 0, 6), red(&two, 4, 0, 6), red(&two, 5, 3, 6)), (9, 5, 11));
    }

    #[test]
    fn the_see_through_part_stays() {
        let bytes: Vec<u8> = [0, 200].iter().flat_map(|alpha| [1, 2, 3, *alpha]).collect();
        let picture = Picture { bytes: &bytes, width: 2, height: 1, channels: 4 };
        let mut target = vec![7; 4 * 2 * 4];
        write_alpha(&picture, 2, &mut target);
        let row: Vec<u8> = target.as_chunks::<4>().0.iter().take(4).map(|pixel| pixel[3]).collect();
        assert_eq!((row, target[0]), (vec![0, 50, 150, 200], 7));
    }
}
