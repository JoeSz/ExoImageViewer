// HTML laid out and drawn: where the pages of a long document end, and any piece of a page.

use std::sync::{Arc, Mutex, PoisonError};

use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{BaseDocument, DocumentConfig, FontContext, Node};
use blitz_html::HtmlDocument;
use blitz_paint::paint_scene;
use blitz_traits::net::{NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use document_host::{Pixels, Tile};

/// The size of a page in CSS pixels (96 per inch), and the white edge around its text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sheet {
    pub w: f32,
    pub h: f32,
    pub margin: f32,
}

pub const A4: Sheet = Sheet { w: 794.0, h: 1123.0, margin: 56.0 };

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// As many pages as it needs.
    Flow,
    /// One page, whatever is in it.
    One,
}

/// A part of a document: a chapter, a slide, the sheets of a workbook ...
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub html: String,
    /// The folder of its file inside the document ("text/"), for the pictures in it.
    pub base: String,
    pub sheet: Sheet,
    pub shape: Shape,
}

impl Part {
    pub fn flow(html: String) -> Part {
        Part { html, base: String::new(), sheet: A4, shape: Shape::Flow }
    }
}

/// Gives the files that belong to a document, by their names from its beginning ("images/a.png"). Nothing else is loaded.
pub trait Files: Send + Sync {
    fn get(&self, name: &str) -> Option<Vec<u8>>;
}

pub struct NoFiles;

impl Files for NoFiles {
    fn get(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
}

/// The address that stands for the inside of a document: it is never looked for in a network.
const INSIDE: &str = "http://document.invalid/";

struct Inside(Arc<dyn Files>);

impl NetProvider for Inside {
    fn fetch(&self, _: usize, request: Request, handler: Box<dyn NetHandler>) {
        use base64::Engine;
        let url = request.url.as_str();
        let data = if let Some(data) = url.strip_prefix("data:") {
            data.split_once(',').and_then(|(kind, data)| {
                let plain = data.replace(|c: char| c.is_ascii_whitespace(), "");
                let base64 = kind.ends_with(";base64");
                base64.then(|| base64::engine::general_purpose::STANDARD.decode(plain).ok()).flatten()
            })
        } else {
            url.strip_prefix(INSIDE).and_then(|name| self.0.get(&unescaped(name)))
        };
        match data {
            Some(data) => handler.bytes(url.to_string(), data.into()),
            None => handler.error(url.to_string(), "not in the document".into()),
        }
    }
}

/// "a%20b.png#x" → "a b.png"
fn unescaped(name: &str) -> String {
    let name = name.split(['#', '?']).next().unwrap_or_default().as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < name.len() {
        let code = name.get(at + 1..at + 3).and_then(|code| std::str::from_utf8(code).ok());
        match code.and_then(|code| u8::from_str_radix(code, 16).ok()).filter(|_| name[at] == b'%') {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(name[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The fonts of the system are looked for only once.
fn fonts() -> FontContext {
    static FONTS: Mutex<Option<FontContext>> = Mutex::new(None);
    FONTS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(FontContext::default).clone()
}

fn laid_out(part: &Part, width: f32, files: &Arc<dyn Files>) -> BaseDocument {
    let view = Viewport::new(width.ceil() as u32, part.sheet.h as u32, 1.0, ColorScheme::Light);
    let config = DocumentConfig {
        viewport: Some(view),
        base_url: Some(format!("{INSIDE}{}", part.base)),
        net_provider: Some(Arc::new(Inside(Arc::clone(files)))),
        font_ctx: Some(fonts()),
        ..DocumentConfig::default()
    };
    let mut document = HtmlDocument::from_html(&part.html, config).into_inner();
    document.resolve_at_time_origin();
    // (The pictures have come meanwhile.)
    document.resolve_at_time_origin();
    document
}

/// A line of text, a picture or a row of a table: it is not cut by the end of a page. From the top of the part, in CSS pixels.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    top: f32,
    bottom: f32,
    text: String,
    /// The last line of its paragraph.
    last: bool,
}

/// A part that is ready to be drawn.
pub struct Laid {
    document: BaseDocument,
    pub sheet: Sheet,
    /// From and to where each page goes.
    pub pages: Vec<(f32, f32)>,
    rows: Vec<Row>,
}

impl Laid {
    pub fn new(part: &Part, files: &Arc<dyn Files>) -> Laid {
        let sheet = part.sheet;
        let document = laid_out(part, sheet.w - 2.0 * sheet.margin, files);
        let mut rows = Vec::new();
        if let Some(root) = document.try_root_element() {
            rows_of(&document, root, &mut rows);
        }
        let height = document.try_root_element().map_or(0.0, |root| root.final_layout().size.height);
        let room = sheet.h - 2.0 * sheet.margin;
        let pages = match part.shape {
            Shape::One => vec![(0.0, room)],
            Shape::Flow => pages_of(&rows, height, room),
        };
        Laid { document, sheet, pages, rows }
    }

    /// The pixels of a piece of this page (counted in the part).
    pub fn draw(&mut self, page: usize, tile: Tile) -> Pixels {
        let (from, to) = *self.pages.get(page)?;
        let scale = f64::from(tile.page_w) / f64::from(self.sheet.w);
        let margin = f64::from(self.sheet.margin) * scale;
        let (from, to) = (f64::from(from) * scale, f64::from(to) * scale);
        // Where the content begins in the piece, and which place of the content that is.
        let split = |start: u32| {
            let inside = f64::from(start) - margin;
            if inside < 0.0 {
                ((-inside).round() as u32, 0.0)
            } else {
                (0, inside)
            }
        };
        let ((left, x), (top, y)) = (split(tile.x), split(tile.y));
        let mut pixels = vec![255; tile.w as usize * tile.h as usize * 4];
        // The rows of the piece that show the page; the rest is its edge.
        let end = (margin + (to - from) - f64::from(tile.y)).ceil().clamp(0.0, f64::from(tile.h)) as u32;
        if left >= tile.w || top >= end {
            return Some(pixels);
        }
        self.document.set_viewport_scroll(blitz_dom::Point { x: x / scale, y: (from + y) / scale });
        let (w, h) = (tile.w - left, end - top);
        let document = &mut self.document;
        let drawn = render_to_buffer::<VelloCpuImageRenderer, _>(
            |scene| paint_scene(scene, document, scale, w, h, 0, 0),
            w,
            h,
        );
        let row = tile.w as usize * 4;
        for (place, line) in drawn.chunks_exact(w as usize * 4).enumerate() {
            let start = (top as usize + place) * row + left as usize * 4;
            for (to, from) in pixels[start..start + line.len()]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(line.as_chunks::<4>().0)
            {
                // Over white. (The colours are not multiplied with the alpha.)
                let alpha = u32::from(from[3]);
                for k in 0..3 {
                    to[k] = ((u32::from(from[k]) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
        Some(pixels)
    }

    /// Where the lowest line ends.
    #[cfg(test)]
    pub fn lowest(&self) -> f32 {
        self.rows.iter().map(|row| row.bottom).fold(0.0, f32::max)
    }

    pub fn text(&self, page: usize) -> String {
        let Some((from, to)) = self.pages.get(page).copied() else { return String::new() };
        let mut text = String::new();
        for row in self.rows.iter().filter(|row| row.top >= from - 0.5 && row.top < to - 0.5) {
            text.push_str(row.text.trim());
            text.push_str(if row.text.is_empty() {
                ""
            } else if row.last {
                "\n"
            } else {
                " "
            });
        }
        text.trim().to_string()
    }
}

/// All lines and pictures below this node.
fn rows_of(document: &BaseDocument, node: &Node, rows: &mut Vec<Row>) {
    if let Some(element) = node.element_data() {
        let layout = node.final_layout();
        let place = node.absolute_position(0.0, 0.0);
        if let Some(inline) = &element.inline_layout_data {
            let top = place.y + layout.padding.top + layout.border.top;
            let first = rows.len();
            for line in inline.layout.lines() {
                let metrics = line.metrics();
                rows.push(Row {
                    top: top + metrics.block_min_coord,
                    bottom: top + metrics.block_max_coord,
                    text: inline.text.get(line.text_range()).unwrap_or_default().to_string(),
                    last: false,
                });
            }
            if let Some(last) = rows[first..].last_mut() {
                last.last = true;
            }
        } else if matches!(&*element.name.local, "img" | "tr") && layout.size.height > 1.0 {
            let (top, bottom) = (place.y, place.y + layout.size.height);
            rows.push(Row { top, bottom, text: String::new(), last: true });
        }
    }
    for child in &node.children {
        if let Some(child) = document.get_node(*child) {
            rows_of(document, child, rows);
        }
    }
}

/// Cuts `height` into pages of at most `room`, between the rows. A row higher than a page is cut.
fn pages_of(rows: &[Row], height: f32, room: f32) -> Vec<(f32, f32)> {
    let mut spans: Vec<(f32, f32)> =
        rows.iter().filter(|row| row.bottom - row.top < room).map(|row| (row.top, row.bottom)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut pages = Vec::new();
    let mut from = 0.0;
    while height - from > room {
        let mut end = from + room;
        // The rows that would be cut go to the next page; so may rows beside them (the cells of a table).
        let first = spans.partition_point(|(top, _)| *top < from);
        let last = spans.partition_point(|(top, _)| *top < end);
        loop {
            let cut = |(top, bottom): &&(f32, f32)| *top < end - 0.5 && *bottom > end + 0.5;
            let Some((top, _)) = spans[first..last].iter().filter(cut).min_by(|a, b| a.0.total_cmp(&b.0))
            else {
                break;
            };
            if *top <= from + 1.0 {
                end = from + room;
                break;
            }
            end = *top;
        }
        pages.push((from, end));
        from = end;
    }
    pages.push((from, height.max(from + 1.0)));
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(top: f32, bottom: f32) -> Row {
        Row { top, bottom, text: String::new(), last: true }
    }

    #[test]
    fn pages_end_between_the_lines() {
        let rows: Vec<Row> = (0..30).map(|n| row(n as f32 * 10.0, n as f32 * 10.0 + 9.0)).collect();
        assert_eq!(pages_of(&rows, 300.0, 105.0), [(0.0, 100.0), (100.0, 200.0), (200.0, 300.0)]);
        // Two cells beside each other, their lines at other heights: the page ends above both.
        let cells = [row(0.0, 40.0), row(85.0, 98.0), row(92.0, 104.0), row(105.0, 120.0)];
        assert_eq!(pages_of(&cells, 120.0, 100.0), [(0.0, 85.0), (85.0, 120.0)]);
        // Higher than a page: cut, but it goes on.
        assert_eq!(pages_of(&[row(0.0, 250.0)], 250.0, 100.0).len(), 3);
        assert_eq!(pages_of(&[], 0.0, 100.0), [(0.0, 1.0)]);
    }

    #[test]
    fn names_in_addresses() {
        assert_eq!(unescaped("a%20b%C5%91.png#x"), "a bő.png");
        assert_eq!(unescaped("100%.png"), "100%.png");
    }
}
