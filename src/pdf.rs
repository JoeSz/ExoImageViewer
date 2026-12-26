// Documents that are shown page by page (PDF, DjVu ...): only looking, printing and saving pages as pictures; nothing changes
// a document here. (The name is that of the first kind there was.)
//
// Everything outside this file sees a `Document`: what draws the pages is a plugin, see documents.rs.

mod layout;
mod worker;

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use image::{ImageFormat, RgbaImage};

pub use layout::{Fit, Layout};
pub use worker::{Event, Worker};

/// Side of the pieces a large picture of a page is drawn in, pixels.
const PIECE: u32 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    Io(String),
    /// Needs a password, or the one given is wrong.
    Password,
    /// Encrypted in a way the engine does not know.
    Encryption,
    /// Damaged, or no PDF at all.
    Damaged,
    TooLarge,
    /// The plugin for it is switched off, or not there.
    NoPlugin,
    /// The program of the plugin has ended.
    Gone,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdfInfo {
    /// Width and height of each page as it is shown, in points (1/72 inch).
    pub pages: Vec<(f64, f64)>,
    pub title: String,
    pub author: String,
}

/// A piece of a page: the page is `page_w` × `page_h` pixels, the piece starts at `x`, `y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tile {
    pub page: usize,
    pub page_w: u32,
    pub page_h: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub trait Document {
    fn info(&self) -> &PdfInfo;

    /// Draws what `next` asks for (on white, no transparency) until it answers None. `done` gets no picture if the
    /// page cannot be drawn.
    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Option<RgbaImage>));

    /// The text that the file has for this page; None: it has none (a scan, for example).
    fn text(&self, page: usize) -> Option<String>;
}

/// By the name; a PDF without a known ending by its first bytes.
pub fn is_document(path: &Path) -> bool {
    match crate::filetypes::kind_of(path) {
        Some(kind) => kind == crate::filetypes::Kind::Document,
        None => {
            let mut start = [0; 5];
            fs::File::open(path).and_then(|mut file| file.read_exact(&mut start)).is_ok()
                && &start == b"%PDF-"
        }
    }
}

pub use crate::documents::open;

/// A page as a picture. None if it cannot be drawn or would be too large.
pub fn page_picture(document: &dyn Document, page: usize, dpi: f64) -> Option<RgbaImage> {
    let (w, h) = document.info().pages.get(page)?;
    let pixels = |points: f64| (points / 72.0 * dpi).round().clamp(1.0, 1e9) as u32;
    let (page_w, page_h) = (pixels(*w), pixels(*h));
    if u64::from(page_w) * u64::from(page_h) > crate::image_io::MAX_PIXELS {
        return None;
    }
    let mut pieces = tiles_of(page, page_w, page_h, PIECE).into_iter();
    let mut picture = RgbaImage::new(page_w, page_h);
    let mut complete = true;
    document.draw(&mut || pieces.next(), &mut |tile, piece| match piece {
        Some(piece) => image::imageops::replace(&mut picture, &piece, tile.x.into(), tile.y.into()),
        None => complete = false,
    });
    complete.then_some(picture)
}

/// The whole page in pieces of at most `side` pixels.
pub fn tiles_of(page: usize, page_w: u32, page_h: u32, side: u32) -> Vec<Tile> {
    let starts = |length: u32| (0..length).step_by(side as usize);
    let tile = |x: u32, y: u32| Tile {
        page,
        page_w,
        page_h,
        x,
        y,
        w: side.min(page_w - x),
        h: side.min(page_h - y),
    };
    starts(page_h).flat_map(|y| starts(page_w).map(move |x| tile(x, y))).collect()
}

/// Writes the resolution into a finished JPEG or PNG, so that it is printed in the size of the page.
pub fn with_dpi(mut data: Vec<u8>, format: ImageFormat, dpi: f64) -> Vec<u8> {
    match format {
        ImageFormat::Jpeg if data.get(2..4) == Some(&[0xFF, 0xE0]) && data.get(6..11) == Some(b"JFIF\0") => {
            let density = (dpi.round().clamp(1.0, 65_535.0) as u16).to_be_bytes();
            data[13] = 1; // dots per inch
            data[14..16].copy_from_slice(&density);
            data[16..18].copy_from_slice(&density);
        }
        // After the IHDR block, which always is the first one and has a fixed length.
        ImageFormat::Png if data.len() > 33 && !data.windows(4).take(200).any(|name| name == b"pHYs") => {
            let per_metre = ((dpi / 0.0254).round() as u32).to_be_bytes();
            let mut block = b"pHYs".to_vec();
            block.extend_from_slice(&per_metre);
            block.extend_from_slice(&per_metre);
            block.push(1);
            let sum = crc32(&block).to_be_bytes();
            let block: Vec<u8> = [&9u32.to_be_bytes()[..], &block, &sum].concat();
            data.splice(33..33, block);
        }
        _ => {}
    }
    data
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| (sum >> 1) ^ if sum & 1 == 1 { 0xEDB8_8320 } else { 0 })
    })
}

/// Shared by the threads that open the same file again (printing, saving a page).
#[derive(Debug, Clone)]
pub struct PdfFile {
    pub path: Arc<Path>,
    pub password: String,
}

impl PdfFile {
    pub fn open(&self) -> Result<Box<dyn Document>, PdfError> {
        open(&self.path, &self.password)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PDF of plain pages (points), each with a black square of 20 points in its top left corner.
    pub(crate) fn sample(pages: &[(u32, u32)]) -> Vec<u8> {
        let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string()];
        let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
        objects.push(format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")));
        for (i, (w, h)) in pages.iter().enumerate() {
            let square = format!("0 g 0 {} 20 20 re f", h.saturating_sub(20));
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R >>",
                4 + i * 2
            ));
            objects.push(format!("<< /Length {} >>\nstream\n{square}\nendstream", square.len()));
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

    /// Times with a real file. Not part of the normal run:
    /// `PDF_FILE=... cargo test --release --lib -- --ignored --nocapture time_of_a_file`
    #[test]
    #[ignore]
    fn time_of_a_file() {
        let Some(file) = std::env::var_os("PDF_FILE") else { return };
        let ms = |since: std::time::Instant| since.elapsed().as_secs_f64() * 1000.0;
        for round in 1..=3 {
            let start = std::time::Instant::now();
            crate::documents::tests::use_built_plugin();
            let document = open(Path::new(&file), "").unwrap();
            let opened = ms(start);
            let pages = document.info().pages.len();
            let draw = |pages: std::ops::Range<usize>| {
                let mut tiles =
                    pages.flat_map(|page| tiles_of(page, 1240, 1754, 512)).collect::<Vec<_>>().into_iter();
                let mut good = 0;
                document.draw(&mut || tiles.next(), &mut |_, piece| good += usize::from(piece.is_some()));
                good
            };
            let good = draw(0..1);
            let first = ms(start);
            let good = good + draw(1..pages.min(30));
            // Tiny pieces: nearly only the way to the plugin and back.
            let start_tiny = std::time::Instant::now();
            let mut tiny =
                (0..200).map(|x| Tile { page: 0, page_w: 1240, page_h: 1754, x, y: 0, w: 1, h: 1 });
            document.draw(&mut || tiny.next(), &mut |_, _| {});
            println!("{round}: a tiny piece {:.2} ms", ms(start_tiny) / 200.0);
            println!("{round}: {pages} pages, open {opened:.1} ms, first page {first:.1} ms, 30 pages {:.0} ms, {good} pieces", ms(start));
        }
    }

    fn opened(name: &str, data: &[u8]) -> Result<Box<dyn Document>, PdfError> {
        crate::documents::tests::use_built_plugin();
        let folder = crate::test_fixtures::temp_dir(name);
        let file = folder.join("a.pdf");
        fs::write(&file, data).unwrap();
        let document = open(&file, "");
        fs::remove_dir_all(folder).unwrap();
        document
    }

    #[test]
    fn a_page_becomes_a_picture_in_the_resolution_asked_for() {
        let document = opened("pdf-picture", &sample(&[(200, 300), (400, 100)])).unwrap();
        assert_eq!(document.info().pages, [(200.0, 300.0), (400.0, 100.0)]);
        assert_eq!((document.info().title.as_str(), document.info().author.as_str()), ("Próba", "Joe"));
        let picture = page_picture(document.as_ref(), 0, 144.0).unwrap();
        assert_eq!(picture.dimensions(), (400, 600));
        assert_eq!(picture.get_pixel(10, 10).0, [0, 0, 0, 255]);
        assert_eq!(picture.get_pixel(60, 10).0, [255; 4]);
        assert!(page_picture(document.as_ref(), 2, 144.0).is_none(), "no such page");
        assert!(page_picture(document.as_ref(), 0, 1e6).is_none(), "too large");
        // The pieces together are the whole page.
        let whole = page_picture(document.as_ref(), 0, 72.0).unwrap();
        let mut joined = RgbaImage::new(200, 300);
        let mut pieces = tiles_of(0, 200, 300, 15).into_iter();
        document.draw(&mut || pieces.next(), &mut |tile, piece| {
            image::imageops::replace(&mut joined, &piece.unwrap(), tile.x.into(), tile.y.into());
        });
        assert_eq!(whole, joined);
    }

    #[test]
    fn damaged_files_are_refused() {
        for data in [&b""[..], b"%PDF-1.4", b"no pdf at all", &sample(&[]), &sample(&[(9, 9)])[..60]] {
            assert_eq!(opened("pdf-damaged", data).err(), Some(PdfError::Damaged));
        }
    }

    #[test]
    fn the_resolution_is_written_into_the_picture() {
        let picture = image::DynamicImage::new_rgb8(8, 8);
        for format in [ImageFormat::Jpeg, ImageFormat::Png] {
            let options = crate::image_io::SaveOptions {
                format,
                jpeg_quality: 90,
                png_compression: crate::settings::PngLevel::Fast,
                webp_lossless: true,
                webp_quality: 90.0,
                background: [255; 3],
            };
            let data = with_dpi(crate::image_io::encode(&picture, &options).unwrap(), format, 300.0);
            let folder = crate::test_fixtures::temp_dir("pdf-dpi");
            fs::write(folder.join("page"), &data).unwrap();
            let dpi = crate::print::file_dpi(&folder.join("page")).unwrap();
            fs::remove_dir_all(folder).unwrap();
            assert!((dpi - 300.0).abs() < 0.1, "{format:?}: {dpi}");
            // Also a strict reader accepts the block (its check sum is right).
            assert!(image::load_from_memory_with_format(&data, format).is_ok());
        }
    }
}
