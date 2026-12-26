// PDF files (round 3, task 35): only looking, printing and saving pages as pictures; nothing changes a PDF here.
//
// Everything outside this file sees a `Document`: another engine only has to provide that. The engine is `hayro`
// (pure Rust). It has no way to stop in the middle of a page, so all drawing happens in threads of its own.

mod layout;
mod worker;

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use image::{ImageFormat, RgbaImage};

pub use layout::{Fit, Layout};
pub use worker::{Event, Worker};

/// Larger files are not read into the memory.
const MAX_FILE: u64 = 2 << 30;
/// Side of the pieces a large picture of a page is drawn in, pixels.
const PIECE: u32 = 4096;
/// After so many pieces the engine's cache (which only grows) starts anew.
const CACHE_FOR: usize = 200;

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
}

/// By the name; for a file without a known extension by its first bytes.
pub fn is_pdf(path: &Path) -> bool {
    if crate::filetypes::kind_of(path) == Some(crate::filetypes::Kind::Pdf) {
        return true;
    }
    if crate::folder::is_supported_image(path) {
        return false;
    }
    let mut start = [0; 5];
    fs::File::open(path).and_then(|mut file| file.read_exact(&mut start)).is_ok() && &start == b"%PDF-"
}

pub fn open(path: &Path, password: &str) -> Result<Box<dyn Document>, PdfError> {
    let io = |err: std::io::Error| PdfError::Io(err.to_string());
    if fs::metadata(path).map_err(io)?.len() > MAX_FILE {
        return Err(PdfError::TooLarge);
    }
    let data = fs::read(path).map_err(io)?;
    // A damaged file may trip the engine up.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Hayro::open(data, password)))
        .unwrap_or(Err(PdfError::Damaged))
        .map(|document| Box::new(document) as Box<dyn Document>)
}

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

struct Hayro {
    pdf: Pdf,
    info: PdfInfo,
}

impl Hayro {
    fn open(data: Vec<u8>, password: &str) -> Result<Hayro, PdfError> {
        let pdf = Pdf::new_with_password(data, password).map_err(|err| match err {
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) => PdfError::Password,
            LoadPdfError::Decryption(_) => PdfError::Encryption,
            LoadPdfError::Invalid => PdfError::Damaged,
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
            return Err(PdfError::Damaged);
        }
        let text = |value: &Option<Box<[u8]>>| value.as_deref().map(pdf_text).unwrap_or_default();
        let metadata = pdf.metadata();
        let info = PdfInfo { pages, title: text(&metadata.title), author: text(&metadata.author) };
        Ok(Hayro { pdf, info })
    }
}

impl Document for Hayro {
    fn info(&self) -> &PdfInfo {
        &self.info
    }

    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Option<RgbaImage>)) {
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
                RgbaImage::from_raw(tile.w, tile.h, pixels.data_as_u8_slice().to_vec())
            }));
            if piece.is_err() {
                // What was left half done may not be used again.
                (cache, drawn, resources) = (RenderCache::new(), 0, Resources::default());
            }
            done(tile, piece.ok().flatten());
        }
    }
}

/// A text of the file: UTF-16 or UTF-8 with a mark at the start, otherwise (nearly) Latin-1.
fn pdf_text(bytes: &[u8]) -> String {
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

    #[test]
    fn pages_and_texts_are_read() {
        let document = Hayro::open(sample(&[(200, 300), (400, 100)]), "").unwrap();
        assert_eq!(document.info().pages, [(200.0, 300.0), (400.0, 100.0)]);
        assert_eq!(document.info().title, "Próba");
        assert_eq!(document.info().author, "Joe");
    }

    #[test]
    fn a_page_becomes_a_picture_in_the_resolution_asked_for() {
        let document = Hayro::open(sample(&[(200, 300)]), "").unwrap();
        let picture = page_picture(&document, 0, 144.0).unwrap();
        assert_eq!(picture.dimensions(), (400, 600));
        assert_eq!(picture.get_pixel(10, 10).0, [0, 0, 0, 255]);
        assert_eq!(picture.get_pixel(60, 10).0, [255; 4]);
        assert_eq!(picture.get_pixel(10, 60).0, [255; 4]);
        assert!(page_picture(&document, 1, 144.0).is_none(), "no such page");
        assert!(page_picture(&document, 0, 1e6).is_none(), "too large");
    }

    #[test]
    fn pieces_together_are_the_whole_page() {
        let document = Hayro::open(sample(&[(200, 300)]), "").unwrap();
        let whole = page_picture(&document, 0, 72.0).unwrap();
        let mut joined = RgbaImage::new(200, 300);
        let mut pieces = tiles_of(0, 200, 300, 15).into_iter();
        document.draw(&mut || pieces.next(), &mut |tile, piece| {
            let piece = piece.unwrap();
            assert_eq!(piece.dimensions(), (tile.w, tile.h));
            image::imageops::replace(&mut joined, &piece, tile.x.into(), tile.y.into());
        });
        assert_eq!(whole, joined);
    }

    #[test]
    fn damaged_files_are_refused() {
        for data in [&b""[..], b"%PDF-1.4", b"no pdf at all", &sample(&[]), &sample(&[(9, 9)])[..60]] {
            assert_eq!(Hayro::open(data.to_vec(), "").err(), Some(PdfError::Damaged));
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
