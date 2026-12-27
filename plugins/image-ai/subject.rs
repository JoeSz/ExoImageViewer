// Selecting what the picture shows: the mask of the background model as closed lines around the things. The viewer makes a
// selection "drawn by hand" out of them.

use serde_json::json;

use crate::background::{look, sharpened};
use crate::engine::Engine;
use crate::messages::{say, ActionNews};
use crate::outline::around;
use crate::resample::{blur, shrink, Plane};
use crate::tiles::Picture;
use crate::{tell_used, Stop, Talk};

/// The lines are looked for in a picture of at most this size: finer ones would only follow the noise.
const LONGEST: usize = 2048;
/// What is smaller than this part of the picture is a speck, or a hole not worth a line.
const SMALLEST: f32 = 0.0005;

/// How sure the model has to be of what it has found (0.5 to 1). A landscape has no subject; there it only guesses (0.81 instead
/// of 0.98 and more).
const LEAST_SURE: f32 = 0.9;

pub fn run(engine: &mut Engine, talk: &mut Talk, picture: &Picture) -> Result<(), Stop> {
    let (small, mask) = look(engine, talk, picture)?;
    let sure = sure(&mask);
    let scale = (LONGEST as f32 / picture.width.max(picture.height) as f32).min(1.0);
    let side = |length: usize| ((length as f32 * scale).round() as usize).max(1);
    let (width, height) = (side(picture.width), side(picture.height));
    let work = shrink(picture, width, height);
    let mask = Plane { width, height, channels: 1, values: sharpened(&small, &mask, &work) };
    let lines = if sure < LEAST_SURE {
        Vec::new()
    } else {
        around(&blur(&mask, 1).values, width, height, SMALLEST * (width * height) as f32)
    };
    let (across, down) = (picture.width as f32 / width as f32, picture.height as f32 / height as f32);
    let place = |(x, y): &(f32, f32)| [(x * across * 10.0).round() / 10.0, (y * down * 10.0).round() / 10.0];
    let lines: Vec<Vec<f32>> = lines.iter().map(|line| line.iter().flat_map(place).collect()).collect();
    tell_used(engine);
    say(&ActionNews::Data { data: json!({ "lines": lines }) });
    Ok(())
}

/// How sure the model is on average where it sees something; 0: it sees nothing.
fn sure(mask: &Plane) -> f32 {
    let (sum, count) = mask
        .values
        .iter()
        .filter(|value| **value >= 0.5)
        .fold((0.0, 0u32), |(sum, count), value| (sum + value, count + 1));
    if count == 0 {
        0.0
    } else {
        sum / count as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_sure_it_is() {
        let plane =
            |values: &[f32]| Plane { width: values.len(), height: 1, channels: 1, values: values.to_vec() };
        assert_eq!((sure(&plane(&[0.4, 0.1])), sure(&plane(&[0.9, 0.1, 0.9]))), (0.0, 0.9));
    }
}
