// A document of parts that are HTML.

use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use document_host::{Document, Info, Pixels, Refusal, Tile};

use crate::layout::{Files, Laid, NoFiles, Part, Shape, Sheet};

/// Parts that stay laid out.
const KEPT: usize = 4;

pub struct Book {
    parts: Vec<Part>,
    files: Arc<dyn Files>,
    info: Info,
    /// For every page: its part, and the page in that.
    places: Vec<(usize, usize)>,
    /// The last used one comes last.
    laid: RefCell<Vec<(usize, Laid)>>,
}

impl Book {
    pub fn new(parts: Vec<Part>) -> Result<Book, Refusal> {
        Book::with_files(parts, Box::new(NoFiles))
    }

    /// Lays out everything once, to know the pages: several parts at a time.
    pub fn with_files(parts: Vec<Part>, files: Box<dyn Files>) -> Result<Book, Refusal> {
        let files: Arc<dyn Files> = files.into();
        let sizes: Mutex<Vec<(Sheet, usize)>> =
            Mutex::new(parts.iter().map(|part| (part.sheet, 1)).collect());
        let next = AtomicUsize::new(0);
        let open: Vec<usize> = (0..parts.len()).filter(|part| parts[*part].shape != Shape::One).collect();
        let work = || {
            while let Some(part) = open.get(next.fetch_add(1, Ordering::Relaxed)) {
                let laid = Laid::new(&parts[*part], &files);
                sizes.lock().unwrap_or_else(PoisonError::into_inner)[*part] = (laid.sheet, laid.pages.len());
            }
        };
        let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8).min(open.len());
        std::thread::scope(|scope| {
            // (Room for deeply nested files.)
            let start = || std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, work).ok();
            let threads: Vec<_> = (0..threads).filter_map(|_| start()).collect();
            // A part that trips the engine up is one white page.
            threads.into_iter().for_each(|thread| drop(thread.join()));
        });
        let sizes = sizes.into_inner().unwrap_or_else(PoisonError::into_inner);
        let (mut pages, mut places) = (Vec::new(), Vec::new());
        for (part, (sheet, count)) in sizes.iter().enumerate() {
            for page in 0..*count {
                // (96 CSS pixels are an inch, and so are 72 points.)
                pages.push((f64::from(sheet.w) * 0.75, f64::from(sheet.h) * 0.75));
                places.push((part, page));
            }
        }
        if pages.is_empty() {
            return Err(Refusal::Damaged);
        }
        let info = Info { pages, ..Info::default() };
        Ok(Book { parts, files, info, places, laid: RefCell::default() })
    }

    pub fn named(mut self, title: String, author: String) -> Book {
        (self.info.title, self.info.author) = (title, author);
        self
    }

    #[cfg(test)]
    pub fn lowest(&self, page: usize) -> f32 {
        self.with_laid(self.places[page].0, |laid| laid.lowest())
    }

    fn with_laid<R>(&self, part: usize, work: impl FnOnce(&mut Laid) -> R) -> R {
        let mut laid = self.laid.borrow_mut();
        let found = match laid.iter().position(|(known, _)| *known == part) {
            Some(place) => laid.remove(place),
            None => (part, Laid::new(&self.parts[part], &self.files)),
        };
        if laid.len() == KEPT {
            laid.remove(0);
        }
        laid.push(found);
        let last = laid.len() - 1;
        work(&mut laid[last].1)
    }
}

impl Document for Book {
    fn info(&self) -> &Info {
        &self.info
    }

    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Pixels)) {
        while let Some(tile) = next() {
            let piece = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (part, page) = *self.places.get(tile.page)?;
                self.with_laid(part, |laid| laid.draw(page, tile))
            }));
            done(tile, piece.ok().flatten());
        }
    }

    fn text(&self, page: usize) -> Option<String> {
        let (part, page) = *self.places.get(page)?;
        let text = self.with_laid(part, |laid| laid.text(page));
        (!text.is_empty()).then_some(text)
    }
}

/// The folder of a web page: pictures and styles that lie in it or below it.
pub struct Folder(PathBuf);

impl Folder {
    pub fn of(file: &Path) -> Folder {
        Folder(file.parent().unwrap_or(Path::new("")).to_path_buf())
    }
}

impl Files for Folder {
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        // (Not out of the folder, and no address of another computer.)
        let plain = Path::new(name).components().all(|part| matches!(part, Component::Normal(_)));
        let file = self.0.join(Path::new(name));
        let small = std::fs::metadata(&file).is_ok_and(|meta| meta.is_file() && meta.len() < 64 << 20);
        (plain && !name.contains(['\\', ':']) && small).then(|| std::fs::read(file).ok()).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page;

    fn piece(book: &Book, tile: Tile) -> Vec<u8> {
        let (mut wanted, mut got) = (Some(tile), None);
        book.draw(&mut || wanted.take(), &mut |_, pixels| got = pixels);
        got.unwrap()
    }

    #[test]
    fn a_long_text_has_pages_that_join() {
        let lines: String = (1..=200).map(|n| format!("<p>Line {n} of the text</p>")).collect();
        let book = Book::new(vec![Part::flow(page(&lines)), Part::flow(page("<p>End</p>"))]).unwrap();
        let pages = book.info().pages.len();
        assert!((4..12).contains(&pages), "{pages}");
        // Every line is on exactly one page, in order.
        let text: Vec<String> = (0..pages).map(|page| book.text(page).unwrap()).collect();
        let all = text.join("\n");
        let expected: Vec<String> =
            (1..=200).map(|n| format!("Line {n} of the text")).chain(["End".to_string()]).collect();
        assert_eq!(all.lines().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn a_piece_shows_its_part_of_the_page() {
        // A red box of 100 × 100 at the top left corner of the text, on A4 with an edge of 56.
        let html = page("<div style=\"width:100px;height:100px;background:#f00\"></div><script>x</script>");
        let book = Book::new(vec![Part::flow(html)]).unwrap();
        for zoom in [1, 2] {
            let tile = |x, y| Tile { page: 0, page_w: 794 * zoom, page_h: 1123 * zoom, x, y, w: 64, h: 64 };
            let pixel = |pixels: &[u8], x: usize, y: usize| pixels[(y * 64 + x) * 4..][..4].to_vec();
            let corner = piece(&book, tile(0, 0));
            assert_eq!(pixel(&corner, 10, 10), [255; 4]);
            if zoom == 1 {
                assert_eq!(
                    (pixel(&corner, 60, 60), pixel(&corner, 54, 60)),
                    (vec![255, 0, 0, 255], vec![255; 4])
                );
            }
            let inside = piece(&book, tile(80 * zoom, 80 * zoom));
            assert_eq!(pixel(&inside, 5, 5), [255, 0, 0, 255]);
            assert_eq!(pixel(&piece(&book, tile(200 * zoom, 80 * zoom)), 5, 5), [255; 4]);
        }
        assert!(book.text(0).is_none(), "a script is no text");
    }

    #[test]
    fn a_page_gets_only_files_of_its_folder() {
        let dir = std::env::temp_dir().join(format!("exoimageviewer-test-folder-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("site/img")).unwrap();
        std::fs::write(dir.join("site/img/a.png"), "a").unwrap();
        std::fs::write(dir.join("secret.txt"), "s").unwrap();
        let folder = Folder::of(&dir.join("site/index.html"));
        assert_eq!(folder.get("img/a.png").as_deref(), Some(&b"a"[..]));
        for name in
            ["../secret.txt", "/etc/hostname", "\\\\server\\share\\a.png", "C:\\a.png", "img", "none.png"]
        {
            assert_eq!(folder.get(name), None, "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
