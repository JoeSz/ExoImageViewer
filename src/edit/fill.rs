// Filling an area of the drawing: every pixel that hangs together with the clicked one and has about its colour.

use image::{DynamicImage, RgbaImage};

use super::drawing::{apply_drawing, Item, Point};
use super::picture::Picture;

/// The area around `seed`, seen with the elements that lie below, in this colour; and its corners. `tolerance`: percent.
/// None: beside the image.
pub fn fill_area(
    img: &DynamicImage,
    below: &[Item],
    seed: Point,
    tolerance: f32,
    color: [u8; 3],
) -> Option<(Picture, [Point; 2])> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let inside = |v: f64, size: usize| (v >= 0.0 && v < size as f64).then_some(v as usize);
    let start = (inside(seed.0, w)?, inside(seed.1, h)?);
    let seen = apply_drawing(img, below).into_rgba8();
    let pixels = seen.as_raw().as_chunks::<4>().0;
    let wanted = pixels[start.1 * w + start.0];
    let limit = (tolerance.clamp(0.0, 100.0) * 2.55).round() as u8;
    // What is transparent has no colour.
    let same = |p: &[u8; 4]| {
        (p[3] == 0 && wanted[3] == 0) || p.iter().zip(&wanted).all(|(a, b)| a.abs_diff(*b) <= limit)
    };

    let mut filled = vec![false; w * h];
    let (mut l, mut t, mut r, mut b) = (start.0, start.1, start.0, start.1);
    let mut open = vec![start];
    while let Some((x, y)) = open.pop() {
        let row = y * w;
        if filled[row + x] {
            continue;
        }
        // The whole run of this row, then the beginnings of new runs above and below it.
        let free = |x: usize| !filled[row + x] && same(&pixels[row + x]);
        let from = (0..x).rev().take_while(|x| free(*x)).last().unwrap_or(x);
        let to = (x + 1..w).take_while(|x| free(*x)).last().unwrap_or(x);
        filled[row + from..=row + to].fill(true);
        (l, t, r, b) = (l.min(from), t.min(y), r.max(to), b.max(y));
        for next in [y.checked_sub(1), Some(y + 1).filter(|y| *y < h)].into_iter().flatten() {
            let mut in_run = false;
            for x in from..=to {
                let free = !filled[next * w + x] && same(&pixels[next * w + x]);
                if free && !in_run {
                    open.push((x, next));
                }
                in_run = free;
            }
        }
    }

    let [red, green, blue] = color;
    let mut area = RgbaImage::new((r - l + 1) as u32, (b - t + 1) as u32);
    for (y, row) in area.as_mut().chunks_exact_mut((r - l + 1) * 4).enumerate() {
        let start = (t + y) * w + l;
        for (pixel, filled) in row.as_chunks_mut::<4>().0.iter_mut().zip(&filled[start..]) {
            if *filled {
                *pixel = [red, green, blue, 255];
            }
        }
    }
    let corner = |x: usize, y: usize| (x as f64, y as f64);
    Some((Picture::new(area)?, [corner(l, t), corner(r + 1, b + 1)]))
}

#[cfg(test)]
mod tests {
    use super::super::drawing::{Tool, ToolStyle};
    use super::*;
    use image::Rgba;

    /// A white image with a grey wall (one hole in it) and a slightly darker right part.
    fn room() -> DynamicImage {
        RgbaImage::from_fn(60, 40, |x, y| match (x, y) {
            (20, 0..=29 | 31..) => Rgba([90, 90, 90, 255]),
            (40.., _) => Rgba([235, 235, 235, 255]),
            _ => Rgba([255; 4]),
        })
        .into()
    }

    #[test]
    fn stops_at_other_colours_and_finds_the_hole() {
        let area = |tolerance| fill_area(&room(), &[], (5.5, 5.5), tolerance, [255, 0, 0]).unwrap();
        // The darker part counts from 8 percent on.
        assert_eq!(area(2.0).1, [(0.0, 0.0), (40.0, 40.0)]);
        let (picture, corners) = area(12.0);
        assert_eq!(corners, [(0.0, 0.0), (60.0, 40.0)]);
        assert!(picture.covers(5, 5) && picture.covers(20, 30) && picture.covers(59, 39));
        assert!(!picture.covers(20, 29) && !picture.covers(20, 0));
        assert!(fill_area(&room(), &[], (60.0, 5.0), 12.0, [0; 3]).is_none());
        assert!(fill_area(&room(), &[], (-0.5, 5.0), 12.0, [0; 3]).is_none());
    }

    #[test]
    fn drawn_lines_are_walls_and_the_result_is_solid() {
        let style = ToolStyle::default_for(Tool::Rect);
        let mut frame = Item::new(Tool::Rect, vec![(25.0, 5.0), (35.0, 15.0)], &style);
        (frame.size, frame.shadow) = (2.0, false);
        let below = [frame];
        let (picture, corners) = fill_area(&room(), &below, (30.0, 10.0), 12.0, [0, 0, 255]).unwrap();
        assert_eq!(corners, [(26.0, 6.0), (34.0, 14.0)]);
        let mut fill = Item::new(Tool::Fill, corners.to_vec(), &ToolStyle::default_for(Tool::Fill));
        fill.picture = Some(picture);
        assert!(fill.is_hit((30.0, 10.0), 0.0) && !fill.is_hit((24.0, 10.0), 0.0));
        let out = apply_drawing(&room(), &[below[0].clone(), fill]).to_rgba8();
        assert_eq!(out.get_pixel(26, 6).0, [0, 0, 255, 255]);
        assert_eq!(out.get_pixel(33, 13).0, [0, 0, 255, 255]);
        assert_eq!(out.get_pixel(10, 10).0, [255; 4]);
    }
}
