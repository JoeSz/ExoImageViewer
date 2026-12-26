// PDF with `hayro` (pure Rust). It has no way to stop in the middle of a page.

use document_host::{Document, Info, Pixels, Refusal, Tile};
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask,
};
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::{Affine, BezPath, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};

/// After so many pieces the engine's cache (which only grows) starts anew.
const CACHE_FOR: usize = 200;

pub struct Hayro {
    pdf: Pdf,
    info: Info,
}

impl Hayro {
    pub fn open(data: Vec<u8>, password: &str) -> Result<Hayro, Refusal> {
        let pdf = Pdf::new_with_password(data, password).map_err(|err| match err {
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Refusal::Password,
            LoadPdfError::Decryption(_) => Refusal::Encryption,
            LoadPdfError::Invalid => Refusal::Damaged,
        })?;
        let pages: Vec<(f64, f64)> = pdf
            .pages()
            .iter()
            .map(|page| {
                let (w, h) = page.render_dimensions();
                let usable = |v: f32| v.is_finite() && (1.0..=1_000_000.0).contains(&v);
                // Nonsense in the file: A4.
                if usable(w) && usable(h) {
                    (f64::from(w), f64::from(h))
                } else {
                    (595.0, 842.0)
                }
            })
            .collect();
        if pages.is_empty() {
            return Err(Refusal::Damaged);
        }
        let text = |value: &Option<Box<[u8]>>| value.as_deref().map(text_of).unwrap_or_default();
        let metadata = pdf.metadata();
        let info = Info { pages, title: text(&metadata.title), author: text(&metadata.author) };
        Ok(Hayro { pdf, info })
    }
}

impl Document for Hayro {
    fn info(&self) -> &Info {
        &self.info
    }

    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Pixels)) {
        let settings = InterpreterSettings::default();
        let render_settings = RenderSettings::default();
        let mut resources = Resources::default();
        let mut cache = RenderCache::new();
        let mut drawn = 0;
        while let Some(tile) = next() {
            if drawn == CACHE_FOR {
                (cache, drawn) = (RenderCache::new(), 0);
            }
            drawn += 1;
            let piece = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let page = self.pdf.pages().get(tile.page)?;
                let (w, h) = (u16::try_from(tile.w).ok()?, u16::try_from(tile.h).ok()?);
                let (points_w, points_h) = page.render_dimensions();
                let transform = Affine::translate((-f64::from(tile.x), -f64::from(tile.y)))
                    * Affine::scale_non_uniform(
                        f64::from(tile.page_w) / f64::from(points_w).max(1.0),
                        f64::from(tile.page_h) / f64::from(points_h).max(1.0),
                    )
                    * page.initial_transform(true).to_kurbo();
                let mut context = RenderContext::new(w, h);
                hayro::render_into(page, &cache, &settings, &render_settings, &mut context, transform);
                context.flush();
                let mut pixels = Pixmap::new(w, h);
                let raster =
                    RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() };
                context.render_with(&mut pixels, &mut resources, raster);
                Some(pixels.data_as_u8_slice().to_vec())
            }));
            if piece.is_err() {
                // What was left half done may not be used again.
                (cache, drawn, resources) = (RenderCache::new(), 0, Resources::default());
            }
            done(tile, piece.ok().flatten());
        }
    }

    fn text(&self, page: usize) -> Option<String> {
        let page = self.pdf.pages().get(page)?;
        let (w, h) = page.render_dimensions();
        let area = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
        let cache = InterpreterCache::new();
        // (Turned as the page is seen: lines go to the right, one below the other.)
        let upright = page.initial_transform(true).to_kurbo();
        let mut context = Context::new(upright, area, &cache, page.xref(), InterpreterSettings::default());
        let mut letters = Letters { area, found: Vec::new() };
        interpret_page(page, &mut context, &mut letters);
        let text = joined(&letters.found);
        // A scan often has a page number or a stamp as text: that is not the text of the page.
        (!text.trim().is_empty()).then_some(text)
    }
}

/// A text of the file: UTF-16 or UTF-8 with a mark at the start, otherwise (nearly) Latin-1.
fn text_of(bytes: &[u8]) -> String {
    let text = match bytes {
        [0xFE, 0xFF, rest @ ..] => {
            let units: Vec<u16> =
                rest.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
            String::from_utf16_lossy(&units)
        }
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => bytes.iter().map(|byte| char::from(*byte)).collect(),
    };
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

// ---------------------------------------------------------------------------------------------------------------
// The text of a page

/// A letter (or a few, "fi") and where it stands, in points of the page as it is seen.
#[derive(Debug, Clone, PartialEq)]
struct Letter {
    text: String,
    x: f64,
    /// The line it stands on.
    y: f64,
    /// Where the next one begins without a gap.
    end: f64,
    size: f64,
}

/// Collects the letters instead of drawing them.
struct Letters {
    area: Rect,
    found: Vec<Letter>,
}

impl<'a> Device<'a> for Letters {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    /// (Also invisible letters: scanners put them over the picture of the page.)
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(text)) => text,
                None => continue,
            };
            let place = props.transform * glyph.transform();
            let advance = match &**glyph {
                Glyph::Outline(outline) => outline.advance_width(),
                Glyph::Type3(drawn) => drawn.advance_width(),
            };
            let at = place * Point::ORIGIN;
            if !self.area.contains(at) {
                continue;
            }
            // Letters are described in thousandths of their size.
            let up = place * Point::new(0.0, 1000.0) - at;
            let end = place * Point::new(f64::from(advance.unwrap_or(500.0)), 0.0);
            self.found.push(Letter { text, x: at.x, y: at.y, end: end.x, size: up.hypot().max(0.1) });
        }
    }
}

/// In the order of the file, which nearly always is the one to read in: a new line where the letters go down or back.
fn joined(letters: &[Letter]) -> String {
    let mut text = String::new();
    let mut before: Option<&Letter> = None;
    for letter in letters {
        if let Some(before) = before {
            let size = before.size.max(letter.size);
            let down = letter.y - before.y;
            if down.abs() > 0.6 * size {
                text.truncate(text.trim_end().len());
                // More than a line further: a new paragraph (or another column).
                text.push_str(if down > 1.9 * size || down < -0.6 * size { "\n\n" } else { "\n" });
            } else if (letter.x - before.end > 0.18 * size || letter.x < before.x - size)
                && !text.ends_with(char::is_whitespace)
            {
                text.push(' ');
            }
        }
        if !(letter.text.trim().is_empty() && text.ends_with(char::is_whitespace)) {
            text.extend(letter.text.chars().filter(|c| !c.is_control()));
        }
        before = Some(letter);
    }
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF of plain pages (points), each with a black square of 20 points in its top left corner and these lines.
    fn sample(pages: &[(u32, u32)], lines: &[&str]) -> Vec<u8> {
        let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string()];
        let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
        objects.push(format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")));
        for (i, (w, h)) in pages.iter().enumerate() {
            let shown: String = lines.iter().map(|line| format!("({line}) Tj 0 -14 Td ")).collect();
            let content = format!(
                "0 g 0 {} 20 20 re f BT /F1 12 Tf 30 {} Td {shown}ET",
                h.saturating_sub(20),
                h.saturating_sub(50)
            );
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R /Resources << /Font << /F1 << \
                 /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>",
                4 + i * 2
            ));
            objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
        }
        objects.push("<< /Title (Pr\\363ba) /Author <FEFF004A006F0065> >>".into());
        let mut file = b"%PDF-1.4\n".to_vec();
        let mut places = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            places.push(file.len());
            file.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
        }
        let xref = file.len();
        let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1);
        for place in &places {
            end.push_str(&format!("{place:010} 00000 n \n"));
        }
        end.push_str(&format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info {} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            places.len() + 1,
            places.len()
        ));
        file.extend_from_slice(end.as_bytes());
        file
    }

    fn drawn(document: &Hayro, tile: Tile) -> Pixels {
        let (mut wanted, mut got) = (Some(tile), None);
        document.draw(&mut || wanted.take(), &mut |_, pixels| got = pixels);
        got
    }

    #[test]
    fn pages_and_texts_are_read() {
        let document = Hayro::open(sample(&[(200, 300), (400, 100)], &[]), "").unwrap();
        assert_eq!(document.info().pages, [(200.0, 300.0), (400.0, 100.0)]);
        assert_eq!((document.info().title.as_str(), document.info().author.as_str()), ("Próba", "Joe"));
        assert_eq!(document.text(0), None);
        assert!(matches!(Hayro::open(b"%PDF-1.4 nothing".to_vec(), ""), Err(Refusal::Damaged)));
    }

    #[test]
    fn a_piece_is_the_part_of_the_page_asked_for() {
        let document = Hayro::open(sample(&[(200, 300)], &[]), "").unwrap();
        let tile = |x, y| Tile { page: 0, page_w: 400, page_h: 600, x, y, w: 100, h: 60 };
        let (corner, below) = (drawn(&document, tile(0, 0)).unwrap(), drawn(&document, tile(0, 60)).unwrap());
        assert_eq!(corner.len(), 100 * 60 * 4);
        assert_eq!((&corner[..4], &corner[60 * 4..61 * 4]), (&[0, 0, 0, 255][..], &[255; 4][..]));
        assert_eq!(&below[..4], [255; 4]);
        assert!(drawn(&document, Tile { page: 1, ..tile(0, 0) }).is_none(), "no such page");
    }

    #[test]
    fn the_text_of_a_page_comes_line_by_line() {
        let document = Hayro::open(sample(&[(300, 300)], &["The first line", "and the second"]), "").unwrap();
        assert_eq!(document.text(0).as_deref(), Some("The first line\nand the second"));
        assert_eq!(document.text(7), None);
    }

    #[test]
    fn letters_become_words_and_lines() {
        let letter =
            |text: &str, x: f64, y: f64| Letter { text: text.into(), x, y, end: x + 5.0, size: 10.0 };
        // A gap without a letter for it is a space; a raised letter stays in its line; far below: a paragraph.
        let page = [
            letter("a", 0.0, 10.0),
            letter("b", 5.0, 10.0),
            letter("c", 13.0, 10.0),
            letter("2", 18.0, 6.0),
            letter("d", 0.0, 22.0),
            letter(" ", 5.0, 22.0),
            letter("e", 12.0, 22.0),
            letter("f", 0.0, 60.0),
            letter("g", 200.0, 10.0),
        ];
        assert_eq!(joined(&page), "ab c2\nd e\n\nf\n\ng");
    }

    /// `PDF_FILE=... cargo test -p pdf-djvu -- --ignored --nocapture text_of_a_file`
    #[test]
    #[ignore]
    fn text_of_a_file() {
        let Some(file) = std::env::var_os("PDF_FILE") else { return };
        let document = Hayro::open(std::fs::read(file).unwrap(), "").unwrap();
        for page in [0, 5, 20] {
            let start = std::time::Instant::now();
            let text = document.text(page).unwrap_or_default();
            println!("== page {page}, {:.1} ms\n{text}", start.elapsed().as_secs_f64() * 1000.0);
        }
    }

    /// The time of the engine alone, to compare with `time_of_a_file` of the viewer:
    /// `PDF_FILE=... cargo test --release -p pdf-djvu -- --ignored --nocapture time_in_the_plugin`
    #[test]
    #[ignore]
    fn time_in_the_plugin() {
        let Some(file) = std::env::var_os("PDF_FILE") else { return };
        let document = Hayro::open(std::fs::read(file).unwrap(), "").unwrap();
        for _ in 0..3 {
            let mut tiles = (0..30)
                .flat_map(|page| (0..4).flat_map(move |y| (0..3).map(move |x| (page, x * 512, y * 512))))
                .map(|(page, x, y)| {
                    let (w, h) = (512.min(1240 - x), 512.min(1754 - y));
                    Tile { page, page_w: 1240, page_h: 1754, x, y, w, h }
                });
            let start = std::time::Instant::now();
            document.draw(&mut || tiles.next(), &mut |_, piece| assert!(piece.is_some()));
            println!("30 pages {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
        }
    }
}
