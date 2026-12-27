// Where the eyes in a picture are, with YuNet: it finds faces, and in each of them five points. The viewer looks there for red
// pupils (src/edit/redeye.rs); this program changes nothing itself.

use serde_json::{json, Value};

use crate::engine::{Engine, Network};
use crate::messages::{say, ActionNews};
use crate::resample::shrink;
use crate::tiles::Picture;
use crate::{Stop, Talk};

const MODEL: Network = Network { file: "face_detection_yunet_2026may.onnx", memory: 0, graphics: false };
/// It knows faces from about 10 to 300 pixels: so it sees the picture in several sizes (the longer side).
const SIDES: [usize; 3] = [320, 640, 1280];
/// It answers for squares of 8, 16 and 32 pixels.
const STEPS: [usize; 3] = [8, 16, 32];
/// What it gives for each of them, in this order.
const NAMES: [&str; 12] = [
    "cls_8", "cls_16", "cls_32", "obj_8", "obj_16", "obj_32", "bbox_8", "bbox_16", "bbox_32", "kps_8",
    "kps_16", "kps_32",
];
/// How sure it has to be.
const SURE: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Face {
    sure: f32,
    /// Left, top, width, height, in pixels of the picture.
    area: [f32; 4],
    eyes: [[f32; 2]; 2],
}

/// The answer is a list of the eyes: the middle of each, and how far from there the pupil can be.
pub fn run(engine: &mut Engine, talk: &mut Talk, picture: &Picture) -> Result<(), Stop> {
    let longer = picture.width.max(picture.height);
    let mut faces = Vec::new();
    let mut outputs = vec![Vec::new(); NAMES.len()];
    for (number, side) in SIDES.into_iter().enumerate() {
        // (A small picture is not made larger.)
        if number > 0 && SIDES[number - 1] >= longer {
            break;
        }
        let scale = (side as f32 / longer as f32).min(1.0);
        let size = [picture.width, picture.height].map(|n| ((n as f32 * scale).round() as usize).max(1));
        let small = shrink(picture, size[0], size[1]);
        // Whole squares, black where the picture has ended; first blue, then green, then red, from 0 to 255.
        let [width, height] = size.map(|n| n.next_multiple_of(32));
        let mut input = vec![0.0_f32; 3 * width * height];
        for (at, pixel) in small.values.as_chunks::<3>().0.iter().enumerate() {
            let place = at / size[0] * width + at % size[0];
            (0..3).for_each(|colour| input[(2 - colour) * width * height + place] = pixel[colour] * 255.0);
        }
        engine.run_all(MODEL, &[([1, 3, height, width], &input)], &NAMES, &mut outputs)?;
        let back = [picture.width as f32 / size[0] as f32, picture.height as f32 / size[1] as f32];
        faces.extend(found(&outputs, width, back));
        talk.progress((number + 1) as f32 / SIDES.len() as f32)?;
    }
    let eyes: Vec<Value> = best(faces).iter().flat_map(eyes_of).collect();
    say(&ActionNews::Data { data: eyes.into() });
    Ok(())
}

/// The faces in what the model says. `width`: that of the picture it has seen; `back`: from there to the real one.
fn found(outputs: &[Vec<f32>], width: usize, back: [f32; 2]) -> Vec<Face> {
    let mut faces = Vec::new();
    for (number, step) in STEPS.into_iter().enumerate() {
        let [kind, thing, boxes, points] = [0, 1, 2, 3].map(|part| &outputs[part * STEPS.len() + number]);
        let across = width / step;
        let boxes = boxes.as_chunks::<4>().0.iter().zip(points.as_chunks::<10>().0);
        for (at, ((kind, thing), (area, points))) in kind.iter().zip(thing).zip(boxes).enumerate() {
            let sure = (kind.clamp(0.0, 1.0) * thing.clamp(0.0, 1.0)).sqrt();
            if sure < SURE {
                continue;
            }
            let step = step as f32;
            let place = |x: f32, y: f32| {
                [((at % across) as f32 + x) * step * back[0], ((at / across) as f32 + y) * step * back[1]]
            };
            let [x, y] = place(area[0], area[1]);
            let (w, h) = (area[2].exp() * step * back[0], area[3].exp() * step * back[1]);
            faces.push(Face {
                sure,
                area: [x - w / 2.0, y - h / 2.0, w, h],
                eyes: [place(points[0], points[1]), place(points[2], points[3])],
            });
        }
    }
    faces
}

/// Each face once: the surest of those that lie on each other.
fn best(mut faces: Vec<Face>) -> Vec<Face> {
    faces.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    let mut kept: Vec<Face> = Vec::new();
    for face in faces {
        if kept.iter().all(|other| shared(&face.area, &other.area) < 0.3) {
            kept.push(face);
        }
    }
    kept
}

/// How much of two areas is the same, from 0 to 1.
fn shared(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let along = |at: usize| ((a[at] + a[at + 2]).min(b[at] + b[at + 2]) - a[at].max(b[at])).max(0.0);
    let both = along(0) * along(1);
    both / (a[2] * a[3] + b[2] * b[3] - both).max(1.0)
}

fn eyes_of(face: &Face) -> [Value; 2] {
    let reach = (face.area[2] * 0.13).max(4.0);
    let whole = |number: f32| number.round() as i64;
    face.eyes.map(|[x, y]| json!({ "x": whole(x), "y": whole(y), "reach": whole(reach) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One face of 40 × 50 pixels in the square (3, 2) of the middle size, in a picture that was made half as large.
    #[test]
    fn the_numbers_of_the_model_become_places() {
        let (width, height) = (160, 96);
        let mut outputs: Vec<Vec<f32>> = [1, 1, 4, 10]
            .into_iter()
            .flat_map(|each| STEPS.map(|step| vec![0.0; width / step * (height / step) * each]))
            .collect();
        let at = 2 * (width / 16) + 3;
        outputs[1][at] = 0.9;
        outputs[4][at] = 0.9;
        outputs[7][at * 4..][..4].copy_from_slice(&[
            0.5,
            0.25,
            (40.0_f32 / 16.0).ln(),
            (50.0_f32 / 16.0).ln(),
        ]);
        outputs[10][at * 10..][..4].copy_from_slice(&[0.0, 0.0, 1.0, 0.0]);
        let faces = found(&outputs, width, [2.0, 2.0]);
        assert_eq!(faces.len(), 1);
        let Face { sure, area, eyes } = faces[0];
        assert!((sure - 0.9).abs() < 1e-5);
        for (is, wanted) in area.iter().zip([72.0, 22.0, 80.0, 100.0]) {
            assert!((is - wanted).abs() < 0.01, "{area:?}");
        }
        assert_eq!(eyes, [[96.0, 64.0], [128.0, 64.0]]);
        let eyes = [json!({ "x": 96, "y": 64, "reach": 10 }), json!({ "x": 128, "y": 64, "reach": 10 })];
        assert_eq!(eyes_of(&faces[0]), eyes);
    }

    #[test]
    fn a_face_seen_in_two_sizes_counts_once() {
        let face = |sure, x| Face { sure, area: [x, 0.0, 100.0, 100.0], eyes: [[0.0; 2]; 2] };
        let kept = best(vec![face(0.7, 5.0), face(0.9, 0.0), face(0.8, 300.0)]);
        assert_eq!(kept, [face(0.9, 0.0), face(0.8, 300.0)]);
    }
}
