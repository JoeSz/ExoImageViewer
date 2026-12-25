// A picture goes through a model in squares of one size: a large one would not fit into the memory of a graphics card, and
// between two of them the work can be stopped. Every square also gets a border of what lies around it, which is thrown away
// afterwards, so no edges are seen where they meet.

pub struct Picture<'a> {
    pub bytes: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub channels: usize,
}

/// The part of the picture that one square is for (without its border).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// Squares of `side` with a border of `border` on each side.
#[derive(Debug, Clone, Copy)]
pub struct Cut {
    pub side: usize,
    pub border: usize,
}

impl Cut {
    pub fn tiles(self, width: usize, height: usize) -> Vec<Tile> {
        let step = self.side - 2 * self.border;
        let columns = |y: usize| {
            (0..width).step_by(step).map(move |x| Tile {
                x,
                y,
                width: step.min(width - x),
                height: step.min(height - y),
            })
        };
        (0..height).step_by(step).flat_map(columns).collect()
    }

    /// The square for this part: red, then green, then blue, each from 0 to 1. Beyond the edge the picture goes on as in
    /// a mirror.
    pub fn read(self, picture: &Picture, tile: Tile, values: &mut Vec<f32>) {
        let place = |from: usize, side: usize| {
            (0..self.side).map(move |step| mirrored(from as i64 + step as i64 - self.border as i64, side))
        };
        let columns: Vec<usize> = place(tile.x, picture.width).map(|x| x * picture.channels).collect();
        values.clear();
        for colour in 0..3 {
            for y in place(tile.y, picture.height) {
                let row = &picture.bytes[y * picture.width * picture.channels..];
                values.extend(columns.iter().map(|x| f32::from(row[x + colour]) / 255.0));
            }
        }
    }
}

/// … 2 1 | 0 1 2 3 | 2 1 0 1 …
fn mirrored(at: i64, side: usize) -> usize {
    let last = side as i64 - 1;
    if last <= 0 {
        return 0;
    }
    let place = at.rem_euclid(2 * last);
    place.min(2 * last - place) as usize
}

pub fn byte(value: f32) -> u8 {
    (value * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_everything_once() {
        let cut = Cut { side: 32, border: 4 };
        for (width, height) in [(1, 1), (24, 24), (25, 24), (100, 61)] {
            let mut seen = vec![0; width * height];
            for tile in cut.tiles(width, height) {
                for y in tile.y..tile.y + tile.height {
                    seen[y * width + tile.x..][..tile.width].iter_mut().for_each(|count| *count += 1);
                }
            }
            assert!(seen.iter().all(|count| *count == 1), "{width} x {height}");
        }
    }

    #[test]
    fn the_border_shows_what_lies_around() {
        assert_eq!((-3..7).map(|at| mirrored(at, 4)).collect::<Vec<_>>(), [3, 2, 1, 0, 1, 2, 3, 2, 1, 0]);
        assert_eq!((mirrored(-9, 1), mirrored(9, 1)), (0, 0));
        // 6 x 1, red = place, blue = 255; four channels.
        let bytes: Vec<u8> = (0..6).flat_map(|x| [x * 10, 0, 255, 128]).collect();
        let picture = Picture { bytes: &bytes, width: 6, height: 1, channels: 4 };
        let cut = Cut { side: 4, border: 1 };
        let (tiles, mut values) = (cut.tiles(6, 1), Vec::new());
        assert_eq!(tiles.len(), 3);
        cut.read(&picture, tiles[1], &mut values);
        assert_eq!(values.len(), 3 * 4 * 4);
        let red: Vec<u8> = values[..4].iter().map(|value| byte(*value)).collect();
        assert_eq!(red, [10, 20, 30, 40]);
        assert!(
            values[16..32].iter().all(|green| *green == 0.0) && values[32..].iter().all(|blue| *blue == 1.0)
        );
    }
}
