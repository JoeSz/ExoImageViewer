// Text files, web pages, office files and e-books: a plugin of the kind "program" with a [document] part. The talk with the
// viewer is in ../document-host.
//
// Nearly everything becomes HTML and is laid out and drawn by one engine (book.rs, layout.rs); plain text has a way of its own
// (text.rs), because only the page that is looked at is laid out there.
//
// Safety: no scripts and no macros run, and nothing is loaded from a network: a page gets only what lies inside its file, or
// (a web page) in its own folder.

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod archive;
mod book;
mod layout;
mod mobi;
mod office;
mod rtf;
mod text;
mod xml;

use std::path::Path;

use book::{Book, Folder};
use document_host::{Document, Refusal};
use layout::{Part, Shape, Sheet};

/// Larger files are not read into the memory.
const MAX_FILE: u64 = 512 << 20;

/// Of a longer text (a log) only the beginning is shown.
const LONGEST_TEXT: usize = 64 << 20;

/// The look of what brings none of its own.
const LOOK: &str = "html{background:#fff}body{margin:0;font-family:sans-serif;font-size:15px;line-height:1.4;color:#111}\
table{border-collapse:collapse;margin:12px 0}td,th{border:1px solid #999;padding:4px 10px;text-align:left;vertical-align:top}\
th{background:#e8eef8}td p,th p,li p{margin:0}img{max-width:100%}h1,h2,h3{line-height:1.25}\
pre,code{font-family:monospace;font-size:13px}pre{background:#f4f4f4;padding:8px;white-space:pre-wrap}\
blockquote{margin:12px 0;padding-left:14px;border-left:3px solid #ccc;color:#444}";

fn main() {
    document_host::serve(open);
}

/// A whole page of HTML around this content.
fn page(content: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>{LOOK}</style></head><body>{content}</body></html>"
    )
}

/// `<`, `>`, `&` and quotes as they are written in HTML.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn open(path: &Path, _password: &str) -> Result<Box<dyn Document>, Refusal> {
    let io = |err: std::io::Error| Refusal::Io(err.to_string());
    if std::fs::metadata(path).map_err(io)?.len() > MAX_FILE {
        return Err(Refusal::TooLarge);
    }
    let data = std::fs::read(path).map_err(io)?;
    let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    // By the content where that says it, whatever the name is.
    let book = if data.starts_with(b"PK\x03\x04") {
        if let Some(book) = archive::open(&data)? {
            book
        } else {
            office::open(data)?
        }
    } else if data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        office::open(data)?
    } else if data.starts_with(b"{\\rtf") {
        Book::new(vec![Part::flow(page(&rtf::to_html(&data)))])?
    } else if mobi::is_mobi(&data) {
        mobi::open(&data)?
    } else {
        let text = text::decoded(&data[..data.len().min(LONGEST_TEXT)]);
        let start =
            text.trim_start().get(..300.min(text.trim_start().len())).unwrap_or_default().to_lowercase();
        match ending.as_str() {
            "fb2" => archive::fiction_book(&text)?,
            "html" | "htm" | "xhtml" => {
                let sheet = Sheet { w: 1000.0, h: 1414.0, margin: 0.0 };
                let part = Part { html: text, base: String::new(), sheet, shape: Shape::Flow };
                Book::with_files(vec![part], Box::new(Folder::of(path)))?
            }
            "md" | "markdown" => {
                let options = pulldown_cmark::Options::ENABLE_TABLES
                    | pulldown_cmark::Options::ENABLE_STRIKETHROUGH
                    | pulldown_cmark::Options::ENABLE_TASKLISTS;
                let mut html = String::new();
                pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new_ext(&text, options));
                Book::with_files(vec![Part::flow(page(&html))], Box::new(Folder::of(path)))?
            }
            "csv" | "tsv" => office::table(&text)?,
            _ if start.contains("<fictionbook") => archive::fiction_book(&text)?,
            _ => return Ok(Box::new(text::Text::new(text, &ending)?)),
        }
    };
    Ok(Box::new(book))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn page_of(document: &dyn Document, page: usize, width: u32) -> (u32, u32, Vec<u8>) {
        let (w, h) = document.info().pages[page];
        let height = (f64::from(width) * h / w).round() as u32;
        let tile =
            document_host::Tile { page, page_w: width, page_h: height, x: 0, y: 0, w: width, h: height };
        let (mut wanted, mut pixels) = (Some(tile), None);
        document.draw(&mut || wanted.take(), &mut |_, drawn| pixels = drawn);
        (width, height, pixels.unwrap())
    }

    #[test]
    fn every_kind_of_file_is_known_by_its_content() {
        let dir = std::env::temp_dir().join(format!("exoimageviewer-test-texts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, content, text) in [
            ("a.txt", "ő\nb", "ő\nb"),
            ("a.md", "# One\n\n- two", "One\ntwo"),
            ("a.html", "<p>One</p><script>document.write('x')</script>", "One"),
            ("a.csv", "a;b\n1;2", "a\nb\n1\n2"),
            ("a.xml", "<?xml version=\"1.0\"?><a>1</a>", "<?xml version=\"1.0\"?><a>1</a>"),
            ("a.doc", "{\\rtf1 rich \\b text}", "rich text"),
            ("b.xml", "<FictionBook><body><section><p>story</p></section></body></FictionBook>", "story"),
            ("empty.txt", "", ""),
        ] {
            let file = dir.join(name);
            std::fs::write(&file, content).unwrap();
            let document = open(&file, "").unwrap_or_else(|why| panic!("{name}: {why:?}"));
            assert_eq!(document.text(0).unwrap_or_default(), text, "{name}");
            let (w, h, pixels) = page_of(&*document, 0, 200);
            assert_eq!(pixels.len(), (w * h * 4) as usize);
            assert_eq!(
                pixels.chunks(4).any(|pixel| pixel[0] < 200),
                !text.is_empty(),
                "{name}: something is seen"
            );
        }
        // The lines between the cells of a table are there on every page of a sheet.
        let sheet = office::table(&"a;b\n".repeat(100)).unwrap();
        for page in 0..2 {
            let (w, _, pixels) = page_of(&sheet, page, 794);
            let across = |y: u32| (0..w).filter(|x| pixels[((y * w + x) * 4) as usize] < 200).count();
            let lines = (60..700).filter(|y| across(*y) > 60).count();
            assert!(lines > 15, "page {page}: {lines}");
        }
        for (name, content) in
            [("a.docx", "PK\x03\x04 nothing"), ("a.odt", "PK\x03\x04"), ("a.txt", "\0\0\0\0")]
        {
            std::fs::write(dir.join(name), content).unwrap();
            assert_eq!(open(&dir.join(name), "").err(), Some(Refusal::Damaged), "{name}");
        }
        assert!(matches!(open(&dir.join("none.txt"), ""), Err(Refusal::Io(_))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `SAMPLES=folder PICTURES=folder cargo test --release -p text-documents -- --ignored --nocapture`: how long each file
    /// takes, and its first two pages as pictures (PPM).
    #[test]
    #[ignore = "measures the files of a folder"]
    fn time_of_the_samples() {
        let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap());
        let mut files: Vec<_> =
            std::fs::read_dir(folder("SAMPLES")).unwrap().map(|file| file.unwrap().path()).collect();
        files.sort();
        for file in files {
            let start = Instant::now();
            let document = match open(&file, "") {
                Ok(document) => document,
                Err(why) => {
                    println!("{:<16} {why:?}", file.file_name().unwrap().to_string_lossy());
                    continue;
                }
            };
            let opened = start.elapsed();
            let pages = document.info().pages.len();
            for page in 0..pages.min(2) {
                let (w, h, pixels) = page_of(&*document, page, 900);
                if page == 0 {
                    let name = file.file_name().unwrap().to_string_lossy();
                    println!(
                        "{name:<16} {pages:>5} pages, open {opened:>8.1?}, first page {:>8.1?}",
                        start.elapsed()
                    );
                }
                let mut picture = format!("P6 {w} {h} 255\n").into_bytes();
                picture.extend(pixels.chunks(4).flat_map(|pixel| &pixel[..3]));
                let name = format!("{}-{page}.ppm", file.file_name().unwrap().to_string_lossy());
                std::fs::write(folder("PICTURES").join(name), picture).unwrap();
            }
        }
    }
}
