// Flattening a bent or crumpled page with UVDoc: the model sees the picture small, and says where each point of the flat page
// lies in it. The flat page itself is made from the picture in its full size, so letters stay as sharp as they were.

use crate::engine::{Engine, Network};
use crate::resample::shrink;
use crate::tiles::Picture;
use crate::{say, Stop, Talk};

const MODEL: Network = Network { file: "uvdoc_grid_v1.onnx", memory: 0, graphics: false };
/// What the model sees.
const SEEN: (usize, usize) = (488, 712);
/// Part of a side that is added all around, as a dark edge, for a page that fills the picture: it would lose its own edge.
/// (With a desk around the page the whole photo would then be taken for the page.)
const FRAME: f32 = 0.06;
/// The page fills the picture if its edge is nearer to that of the picture than this part of a side, on average. (Seen in the
/// trials: 0.03 to 0.05 without a desk, 0.09 to 0.11 with one.)
const NEAR: f32 = 0.07;
const DARK: f32 = 0.25;
/// More pixels than the picture had are of no use.
const LARGEST: f32 = 1.3;

/// Where the points of the flat page lie, in pixels of the picture.
struct Grid {
    columns: usize,
    rows: usize,
    points: Vec<(f32, f32)>,
}

impl Grid {
    fn at(&self, column: usize, row: usize) -> (f32, f32) {
        self.points[row * self.columns + column]
    }

    /// Between the points; `x` and `y` from 0 to 1.
    fn between(&self, x: f32, y: f32) -> (f32, f32) {
        let part = |place: f32, count: usize| {
            let place = place * (count - 1) as f32;
            let first = (place as usize).min(count - 2);
            (first, place - first as f32)
        };
        let ((column, right), (row, down)) = (part(x, self.columns), part(y, self.rows));
        let mix =
            |a: (f32, f32), b: (f32, f32), share: f32| (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
        let upper = mix(self.at(column, row), self.at(column + 1, row), right);
        let lower = mix(self.at(column, row + 1), self.at(column + 1, row + 1), right);
        mix(upper, lower, down)
    }

    /// How far the edge of the page is from that of the picture, as part of a side.
    fn inset(&self, width: usize, height: usize) -> f32 {
        let rows = (0..self.rows).map(|row| {
            let (left, right) = (self.at(0, row).0, self.at(self.columns - 1, row).0);
            (width as f32 - (right - left)) / width as f32 / self.rows as f32
        });
        let columns = (0..self.columns).map(|column| {
            let (upper, lower) = (self.at(column, 0).1, self.at(column, self.rows - 1).1);
            (height as f32 - (lower - upper)) / height as f32 / self.columns as f32
        });
        (rows.sum::<f32>() + columns.sum::<f32>()) / 4.0
    }

    /// Width and height of the flat page: as long as its lines are in the picture, on average.
    fn size(&self) -> (f32, f32) {
        let far = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
        let mut size = (0.0, 0.0);
        for row in 0..self.rows {
            for column in 1..self.columns {
                size.0 += far(self.at(column - 1, row), self.at(column, row)) / self.rows as f32;
            }
        }
        for column in 0..self.columns {
            for row in 1..self.rows {
                size.1 += far(self.at(column, row - 1), self.at(column, row)) / self.columns as f32;
            }
        }
        size
    }
}

pub fn run(engine: &mut Engine, talk: &mut Talk, picture: &Picture) -> Result<(), Stop> {
    let (width, height, channels) = (picture.width, picture.height, picture.channels);
    let mut grid = grid_of(engine, picture, 0.0)?;
    if grid.inset(width, height) < NEAR {
        grid = grid_of(engine, picture, FRAME)?;
    }
    talk.progress(0.5)?;
    let (w, h) = grid.size();
    if !(w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0) {
        return Err(Stop::Failed(MODEL.file.into()));
    }
    let shrunk = (LARGEST * (width * height) as f32 / (w * h)).sqrt().min(1.0);
    let (new_width, new_height) =
        ((w * shrunk).round().max(1.0) as usize, (h * shrunk).round().max(1.0) as usize);
    let room = talk.room(new_width, new_height, channels)?;
    // SAFETY: the viewer reads it only after "done".
    let target = unsafe { room.bytes_mut(0, new_width * new_height * channels) };
    for (y, row) in target.chunks_exact_mut(new_width * channels).enumerate() {
        for (x, pixel) in row.chunks_exact_mut(channels).enumerate() {
            let place = |at: usize, count: usize| (at as f32 + 0.5) / count as f32;
            sample(picture, grid.between(place(x, new_width), place(y, new_height)), pixel);
        }
        if y % 256 == 255 {
            talk.progress(0.5 + 0.5 * y as f32 / new_height as f32)?;
        }
    }
    say(&["used", if engine.is_on_graphics() { "graphics" } else { "processor" }, engine.refusal()]);
    Ok(())
}

/// `frame`: the part of a side that is added all around.
fn grid_of(engine: &mut Engine, picture: &Picture, frame: f32) -> Result<Grid, Stop> {
    // The picture without the frame.
    let inner = (
        (SEEN.0 as f32 * (1.0 - 2.0 * frame)).round() as usize,
        (SEEN.1 as f32 * (1.0 - 2.0 * frame)).round() as usize,
    );
    let edge = ((SEEN.0 - inner.0) / 2, (SEEN.1 - inner.1) / 2);
    let small = shrink(picture, inner.0, inner.1);
    let mut input = vec![DARK; SEEN.0 * SEEN.1 * 3];
    for y in 0..inner.1 {
        for x in 0..inner.0 {
            for colour in 0..3 {
                input[(colour * SEEN.1 + edge.1 + y) * SEEN.0 + edge.0 + x] =
                    small.values[(y * inner.0 + x) * 3 + colour];
            }
        }
    }
    let mut output = Vec::new();
    let shape = engine.run(MODEL, &[([1, 3, SEEN.1, SEEN.0], &input)], &mut output)?;
    let &[1, 2, rows, columns] = shape.as_slice() else {
        return Err(Stop::Failed(format!("{}: {shape:?}", MODEL.file)));
    };
    if rows < 2 || columns < 2 {
        return Err(Stop::Failed(format!("{}: {shape:?}", MODEL.file)));
    }
    // From -1 to 1 over all that the model has seen.
    let place = |value: f32, seen: usize, edge: usize, inner: usize, side: usize| {
        ((value + 1.0) / 2.0 * (seen - 1) as f32 + 0.5 - edge as f32) / inner as f32 * side as f32 - 0.5
    };
    let (across, down) = output.split_at(rows * columns);
    let points = across.iter().zip(down).map(|(x, y)| {
        (
            place(*x, SEEN.0, edge.0, inner.0, picture.width),
            place(*y, SEEN.1, edge.1, inner.1, picture.height),
        )
    });
    Ok(Grid { columns, rows, points: points.collect() })
}

/// The colour between four pixels; beyond the edge that of the edge.
fn sample(picture: &Picture, (x, y): (f32, f32), pixel: &mut [u8]) {
    let part = |place: f32, side: usize| {
        let place = place.clamp(0.0, (side - 1) as f32);
        let first = place as usize;
        (first, (first + 1).min(side - 1), place - first as f32)
    };
    let ((left, right, across), (upper, lower, down)) = (part(x, picture.width), part(y, picture.height));
    for (channel, value) in pixel.iter_mut().enumerate() {
        let at = |x: usize, y: usize| {
            f32::from(picture.bytes[(y * picture.width + x) * picture.channels + channel])
        };
        let mix = |a: f32, b: f32, share: f32| a + (b - a) * share;
        let row = |y: usize| mix(at(left, y), at(right, y), across);
        *value = (mix(row(upper), row(lower), down) + 0.5) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_follows_the_lines_of_the_page() {
        // 3 x 2 points: a page of 200 x 50, turned by a right angle.
        let points = vec![(50.0, 0.0), (50.0, 100.0), (50.0, 200.0), (0.0, 0.0), (0.0, 100.0), (0.0, 200.0)];
        let grid = Grid { columns: 3, rows: 2, points };
        assert_eq!(grid.size(), (200.0, 50.0));
        assert_eq!(grid.between(0.0, 0.0), (50.0, 0.0));
        assert_eq!(grid.between(1.0, 1.0), (0.0, 200.0));
        assert_eq!(grid.between(0.25, 0.5), (25.0, 50.0));
        // A page of 80 x 60 in the middle of 100 x 100.
        let points = vec![(10.0, 20.0), (90.0, 20.0), (10.0, 80.0), (90.0, 80.0)];
        let inset = Grid { columns: 2, rows: 2, points }.inset(100, 100);
        assert!((inset - 0.15).abs() < 1e-5, "{inset}");
    }

    #[test]
    fn colours_between_pixels_and_beyond_the_edge() {
        let picture = Picture { bytes: &[0, 100, 200, 100], width: 2, height: 2, channels: 1 };
        let colour = |place| {
            let mut pixel = [0];
            sample(&picture, place, &mut pixel);
            pixel[0]
        };
        assert_eq!((colour((0.5, 0.0)), colour((0.0, 0.5)), colour((0.5, 0.5))), (50, 100, 100));
        assert_eq!((colour((-9.0, -9.0)), colour((9.0, 0.0)), colour((f32::NAN, 0.0))), (0, 100, 0));
    }
}
