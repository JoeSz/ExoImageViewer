// Taking the background away with BiRefNet: it says for every pixel how much of it belongs to what the picture shows. It
// sees the picture in 1024 x 1024; the exact edge comes from the picture itself in its full size.

use crate::engine::{Engine, Network};
use crate::resample::{blur, shrink, Enlarged, Plane};
use crate::tiles::{byte, Picture};
use crate::{tell_used, Stop, Talk};

const MODEL: Network =
    Network { file: "birefnet_lite_webgpu_fp16.onnx", memory: 4_500_000_000, graphics: true };
const SIDE: usize = 1024;
/// The colours it was trained with: their mean and how far they spread.
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const SPREAD: [f32; 3] = [0.229, 0.224, 0.225];

/// The picture as the model has seen it, and its mask.
pub fn look(engine: &mut Engine, talk: &mut Talk, picture: &Picture) -> Result<(Plane, Plane), Stop> {
    let small = shrink(picture, SIDE, SIDE);
    talk.progress(0.05)?;
    let input: Vec<f32> = (0..3)
        .flat_map(|colour| {
            small
                .values
                .iter()
                .skip(colour)
                .step_by(3)
                .map(move |value| (value - MEAN[colour]) / SPREAD[colour])
        })
        .collect();
    let mut output = Vec::new();
    let shape = engine.run(MODEL, &[([1, 3, SIDE, SIDE], &input)], &mut output)?;
    if shape != [1, 1, SIDE, SIDE] {
        return Err(Stop::Failed(format!("{}: {shape:?}", MODEL.file)));
    }
    let values = output.iter().map(|value| 1.0 / (1.0 + (-value).exp())).collect();
    talk.progress(0.8)?;
    Ok((small, Plane { width: SIDE, height: SIDE, channels: 1, values }))
}

pub fn run(engine: &mut Engine, talk: &mut Talk, picture: &Picture) -> Result<(), Stop> {
    let (small, mask) = look(engine, talk, picture)?;
    let room = talk.room(picture.width, picture.height, 4)?;
    // SAFETY: the viewer reads it only after "done".
    let target = unsafe { room.bytes_mut(0, picture.width * picture.height * 4) };
    cut_out(picture, &small, &mask, target);
    tell_used(engine);
    Ok(())
}

/// How bright a pixel is.
fn brightness(colour: &[f32]) -> f32 {
    0.299 * colour[0] + 0.587 * colour[1] + 0.114 * colour[2]
}

fn cut_out(picture: &Picture, small: &Plane, mask: &Plane, target: &mut [u8]) {
    let (width, height) = (picture.width, picture.height);
    let edge = follow_edges(small, mask);
    let (own, behind) = both_colours(small, mask);
    let large = [&edge, &own, &behind].map(|plane| Enlarged::new(plane, width, height));
    let mut rows = [const { Vec::new() }; 3];
    for (y, line) in target.chunks_exact_mut(width * 4).enumerate() {
        large.iter().zip(&mut rows).for_each(|(plane, row)| plane.row(y, row));
        let source = picture.bytes[y * width * picture.channels..].chunks_exact(picture.channels);
        for (x, (to, from)) in line.as_chunks_mut::<4>().0.iter_mut().zip(source).enumerate() {
            let colour = [from[0], from[1], from[2]].map(|value| f32::from(value) / 255.0);
            let part = exact(&rows[0][x * 4..][..4], &colour);
            for c in 0..3 {
                // At the edge a pixel is a mixture with the background; only its own colour stays.
                let (own, behind) = (rows[1][x * 3 + c], rows[2][x * 3 + c]);
                to[c] = byte(own + part * (colour[c] - part * own - (1.0 - part) * behind));
            }
            let before = if picture.channels == 4 { f32::from(from[3]) / 255.0 } else { 1.0 };
            to[3] = byte(part * before);
        }
    }
}

/// How much of a pixel belongs to the thing, from the four numbers of `follow_edges` and its colour.
fn exact(edge: &[f32], colour: &[f32]) -> f32 {
    let part = (edge[0] * brightness(colour) + edge[1]).clamp(edge[2], edge[3].max(edge[2]));
    // (The ends are made clean: no veil over the background, no holes in the middle.)
    ((part - 0.03) / 0.94).clamp(0.0, 1.0)
}

/// The mask in the size of `picture`, with its edge where the picture has one.
pub fn sharpened(small: &Plane, mask: &Plane, picture: &Plane) -> Vec<f32> {
    let edge = follow_edges(small, mask);
    let large = Enlarged::new(&edge, picture.width, picture.height);
    let mut row = Vec::new();
    let mut values = Vec::with_capacity(picture.width * picture.height);
    for (y, line) in picture.values.chunks_exact(picture.width * 3).enumerate() {
        large.row(y, &mut row);
        let pixels = line.as_chunks::<3>().0.iter().zip(row.as_chunks::<4>().0);
        values.extend(pixels.map(|(colour, edge)| exact(edge, colour)));
    }
    values
}

/// A guided filter: near every pixel the mask is written as "slope x brightness + base". Used with the brightness of the
/// large picture, its edge lies exactly where the picture has one. Returns the two numbers for every pixel, and between which
/// values the mask lies right around it: leaves behind the edge must not become dots.
fn follow_edges(small: &Plane, mask: &Plane) -> Plane {
    const REACH: usize = 3;
    const SMOOTH: f32 = 5e-4;
    let light: Vec<f32> = small.values.as_chunks::<3>().0.iter().map(|colour| brightness(colour)).collect();
    let values = light.iter().zip(&mask.values).flat_map(|(i, p)| [*i, *p, i * i, i * p]).collect();
    let means = blur(&Plane { channels: 4, values, ..*mask }, REACH);
    let one = |mean: &[f32; 4]| {
        let [i, p, ii, ip] = *mean;
        let slope = (ip - i * p) / (ii - i * i + SMOOTH);
        [slope, p - slope * i]
    };
    let values = means.values.as_chunks::<4>().0.iter().flat_map(one).collect();
    let numbers = blur(&Plane { channels: 2, values, ..*mask }, REACH);
    let around = |at: usize| {
        let (x, y) = (at % mask.width, at / mask.width);
        let rows = y.saturating_sub(1)..=(y + 1).min(mask.height - 1);
        let columns = x.saturating_sub(1)..=(x + 1).min(mask.width - 1);
        let near = rows.flat_map(|y| columns.clone().map(move |x| mask.values[y * mask.width + x]));
        near.fold([1.0_f32, 0.0_f32], |[low, high], value| [low.min(value), high.max(value)])
    };
    let values = numbers.values.as_chunks::<2>().0.iter().enumerate().flat_map(|(at, [slope, base])| {
        let [low, high] = around(at);
        [*slope, *base, low, high]
    });
    Plane { channels: 4, values: values.collect(), ..*mask }
}

/// The colour of the thing and that of the background around every pixel, each spread into the other.
fn both_colours(small: &Plane, mask: &Plane) -> (Plane, Plane) {
    const NOTHING: f32 = 1e-5;
    let spread = |reach: usize, share: &dyn Fn(f32) -> f32| {
        let weighed = small.values.as_chunks::<3>().0.iter().zip(&mask.values).flat_map(|(colour, part)| {
            let part = share(*part);
            [colour[0] * part, colour[1] * part, colour[2] * part, part]
        });
        blur(&Plane { channels: 4, values: weighed.collect(), ..*mask }, reach)
    };
    let colours = |share: &dyn Fn(f32) -> f32| {
        // Near ones count most; far ones only where there is nothing near.
        let (near, far) = (spread(4, share), spread(60, share));
        let both = near.values.as_chunks::<4>().0.iter().zip(far.values.as_chunks::<4>().0);
        let values = both.flat_map(|(near, far)| {
            let sum = near[3] + far[3] * 0.02 + NOTHING;
            [0, 1, 2].map(|c| (near[c] + far[c] * 0.02) / sum)
        });
        Plane { channels: 3, values: values.collect(), ..*mask }
    };
    (colours(&|part| part * part), colours(&|part| (1.0 - part) * (1.0 - part)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A red disc on green, drawn with a soft edge; the mask of the model is a little blurred.
    #[test]
    fn the_edge_is_clean_and_in_its_place() {
        let (side, radius) = (300, 90.0);
        let share = |x: usize, y: usize| {
            let away = (x as f32 - 150.0).hypot(y as f32 - 150.0);
            (radius + 0.5 - away).clamp(0.0, 1.0)
        };
        let pixels = (0..side * side).map(|at| share(at % side, at / side));
        let bytes: Vec<u8> =
            pixels.flat_map(|part| [byte(0.8 * part), byte(0.7 * (1.0 - part)), 25]).collect();
        let picture = Picture { bytes: &bytes, width: side, height: side, channels: 3 };
        let small = shrink(&picture, 100, 100);
        let mask = (0..100 * 100).map(|at| share(at % 100 * 3 + 1, at / 100 * 3 + 1)).collect();
        let mask = blur(&Plane { width: 100, height: 100, channels: 1, values: mask }, 1);
        let mut target = vec![0; side * side * 4];
        cut_out(&picture, &small, &mask, &mut target);
        let at = |x: usize, y: usize| &target[(y * side + x) * 4..][..4];
        assert_eq!((at(150, 150), at(10, 10)[3], at(150, 20)[3]), (&[204, 0, 25, 255][..], 0, 0));
        for y in 0..side {
            for x in 0..side {
                let (pixel, part) = (at(x, y), share(x, y));
                let wrong = (f32::from(pixel[3]) / 255.0 - part).abs();
                assert!(wrong < 0.35, "{x},{y}: {} instead of {part}", pixel[3]);
                assert!(pixel[3] < 40 || pixel[1] < 60, "green edge at {x},{y}: {pixel:?}");
            }
        }
    }
}
