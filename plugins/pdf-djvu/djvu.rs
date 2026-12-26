// DjVu with `djvu-rs` (pure Rust).

use std::cell::RefCell;

use djvu_rs::{Document as File, Pixmap};
use document_host::{Document, Info, Pixels, Refusal, Tile};

/// The engine draws nothing but grey below half of the size that a page has (0.46.0): such a page is drawn in half its size
/// and made smaller here.
const SMALLEST: f64 = 0.5;

/// A page that was drawn whole: its number, the size it was asked for, its pixels.
type Whole = (usize, (u32, u32), Vec<u8>);

pub struct Djvu {
    file: File,
    info: Info,
    /// All pieces of a small page are cut out of the same picture.
    last: RefCell<Option<Whole>>,
}

impl Djvu {
    pub fn open(data: Vec<u8>) -> Result<Djvu, Refusal> {
        let file = File::from_bytes(data).map_err(|_| Refusal::Damaged)?;
        let pages: Vec<(f64, f64)> = (0..file.page_count())
            .map(|page| {
                // (Turned as it is seen; a hundred times larger, as the engine rounds.)
                let size = file.page(page).map(|page| page.size_at_dpi(7200.0)).unwrap_or_default();
                match size {
                    (w, h) if w > 0 && h > 0 => (f64::from(w) / 100.0, f64::from(h) / 100.0),
                    _ => (595.0, 842.0),
                }
            })
            .collect();
        if pages.is_empty() {
            return Err(Refusal::Damaged);
        }
        Ok(Djvu { file, info: Info { pages, ..Info::default() }, last: RefCell::default() })
    }

    fn piece(&self, tile: Tile) -> Pixels {
        let page = self.file.page(tile.page).ok()?;
        let (own_w, own_h) = page.size_at_dpi(f32::from(page.dpi().max(1)));
        let scale = f64::from(tile.page_w) / f64::from(own_w.max(1));
        if scale >= SMALLEST {
            let piece = page.render_region(tile.page_w, tile.page_h, tile.x, tile.y, tile.w, tile.h).ok()?;
            return Some(piece.data);
        }
        let asked = (tile.page, (tile.page_w, tile.page_h));
        let mut last = self.last.borrow_mut();
        if last.as_ref().is_none_or(|(page, size, _)| (*page, *size) != asked) {
            let half = |side: u32| (f64::from(side) * SMALLEST).ceil().max(1.0) as u32;
            let large = page.render_to_size(half(own_w), half(own_h)).ok()?;
            *last = Some((asked.0, asked.1, smaller(&large, asked.1)));
        }
        let (.., whole) = last.as_ref()?;
        let row = tile.page_w as usize * 4;
        let (from, length) = (tile.x as usize * 4, tile.w as usize * 4);
        let lines = whole.chunks_exact(row).skip(tile.y as usize).take(tile.h as usize);
        Some(lines.flat_map(|line| &line[from..from + length]).copied().collect())
    }
}

/// Every new pixel is the average of those that it covers.
fn smaller(large: &Pixmap, (w, h): (u32, u32)) -> Vec<u8> {
    let covered = |place: u32, new: u32, old: u32| {
        let at = |place: u32| (u64::from(place) * u64::from(old) / u64::from(new)) as usize;
        let from = at(place).min(old as usize - 1);
        from..at(place + 1).clamp(from + 1, old as usize)
    };
    let columns: Vec<_> = (0..w).map(|x| covered(x, w, large.width)).collect();
    let row = large.width as usize * 4;
    let mut small = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        let rows = covered(y, h, large.height);
        for column in &columns {
            let mut sum = [0u32; 3];
            for line in rows.clone() {
                let pixels = &large.data[line * row + column.start * 4..line * row + column.end * 4];
                for pixel in pixels.as_chunks::<4>().0 {
                    (0..3).for_each(|k| sum[k] += u32::from(pixel[k]));
                }
            }
            let count = (rows.len() * column.len()) as u32;
            small.extend(sum.map(|sum| ((sum + count / 2) / count) as u8));
            small.push(255);
        }
    }
    small
}

impl Document for Djvu {
    fn info(&self) -> &Info {
        &self.info
    }

    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Pixels)) {
        while let Some(tile) = next() {
            let piece = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.piece(tile)));
            done(tile, piece.ok().flatten());
        }
    }

    fn text(&self, page: usize) -> Option<String> {
        let text = self.file.page(page).ok()?.text().ok()??;
        // (Separators between columns, regions and paragraphs are control characters.)
        let line_end = |c: char| if matches!(c, '\u{b}' | '\u{1d}' | '\u{1f}') { '\n' } else { c };
        let text: String = text.chars().map(line_end).filter(|c| *c == '\n' || !c.is_control()).collect();
        (!text.trim().is_empty()).then(|| text.trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use djvu_rs::djvu_encode::{EncodeQuality, PageEncoder};

    /// A page of 800 × 1200 pixels with 200 dots per inch: white, its left half blue, a black bar at the top.
    fn sample() -> Djvu {
        let mut page = Pixmap::white(800, 1200);
        for (place, pixel) in page.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (place % 800, place / 800);
            if y < 100 {
                pixel[..3].copy_from_slice(&[0, 0, 0]);
            } else if x < 400 {
                pixel[..3].copy_from_slice(&[40, 80, 200]);
            }
        }
        let quality = EncodeQuality::Photo;
        let file = PageEncoder::from_pixmap(&page).with_dpi(200).with_quality(quality).encode().unwrap();
        Djvu::open(file).unwrap()
    }

    #[test]
    fn a_page_is_drawn_in_every_size() {
        let document = sample();
        assert_eq!(document.info().pages, [(288.0, 432.0)]);
        assert_eq!(document.text(0), None);
        let near = |pixel: &[u8], color: [u8; 3]| {
            pixel.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 30) && pixel.len() == 3
        };
        // Larger than the file, as large, and much smaller.
        for (page_w, page_h) in [(1600, 2400), (800, 1200), (200, 300), (80, 120)] {
            let (w, h) = (page_w / 4, page_h / 4);
            let piece = |x, y| document.piece(Tile { page: 0, page_w, page_h, x, y, w, h }).unwrap();
            let middle = ((h / 2 * w + w / 2) * 4) as usize;
            let (left, right, top) = (piece(w / 2, h), piece(w * 5 / 2, h), piece(0, 0));
            assert_eq!(left.len(), (w * h * 4) as usize);
            assert!(
                near(&left[middle..middle + 3], [40, 80, 200]),
                "{page_w}: {:?}",
                &left[middle..middle + 3]
            );
            assert!(near(&right[middle..middle + 3], [255; 3]), "{page_w}: {:?}", &right[middle..middle + 3]);
            assert!(near(&top[..3], [0; 3]), "{page_w}: {:?}", &top[..3]);
        }
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(matches!(Djvu::open(b"AT&TFORM\0\0\0\x04DJVU".to_vec()), Err(Refusal::Damaged)));
    }
}
