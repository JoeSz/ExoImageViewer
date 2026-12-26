// Word, Excel and PowerPoint files, also the old ones, as HTML with `office_oxide`; and tables from CSV.

use std::io::Cursor;

use document_host::Refusal;
use office_oxide::ir_render::{HtmlOptions, ImageEmbed};
use office_oxide::{Document, DocumentFormat};

use crate::book::Book;
use crate::layout::{Part, Shape, Sheet, A4};
use crate::{escape, page};

/// Between the sheets of a workbook and the slides of a presentation.
const BETWEEN: &str = "\n<hr />\n";
/// Longer and wider tables are shown up to here.
const MOST_ROWS: usize = 20_000;
const MOST_COLUMNS: usize = 256;
/// Letters in a column at least and at most; longer texts are broken.
const COLUMN: (usize, usize) = (3, 60);
/// The width of a letter in pixels (a little more than most of them have), of the edges of a cell, and the height of a line.
const LETTER: f32 = 8.6;
const CELL_EDGES: f32 = 21.0;
const LINE: f32 = 21.0;
/// 10 × 7.5 inches would be the old size; nearly all are 16:9 today.
const SLIDE: Sheet = Sheet { w: 1280.0, h: 720.0, margin: 60.0 };

/// By the names of the parts inside: the ending of the file does not matter.
fn format_of(data: &[u8]) -> Result<DocumentFormat, Refusal> {
    let has = |name: &[u8]| data.windows(name.len()).any(|part| part == name);
    // (The names in the old files are written in UTF-16.)
    let old = |name: &str| has(&name.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
    if data.starts_with(b"PK") {
        let kinds: [(&[u8], _); 3] = [
            (b"word/", DocumentFormat::Docx),
            (b"xl/", DocumentFormat::Xlsx),
            (b"ppt/", DocumentFormat::Pptx),
        ];
        // (The first one that comes: a text may have a table in it.)
        let place = |name: &[u8]| data.windows(name.len()).position(|part| part == name);
        let first = kinds.into_iter().filter_map(|(name, kind)| Some((place(name)?, kind)));
        return first.min_by_key(|(place, _)| *place).map(|(_, kind)| kind).ok_or(Refusal::Damaged);
    }
    if old("EncryptedPackage") {
        Err(Refusal::Encryption)
    } else if old("PowerPoint Document") {
        Ok(DocumentFormat::Ppt)
    } else if old("WordDocument") {
        Ok(DocumentFormat::Doc)
    } else if old("Workbook") || old("Book") {
        Ok(DocumentFormat::Xls)
    } else {
        Err(Refusal::Damaged)
    }
}

pub fn open(data: Vec<u8>) -> Result<Book, Refusal> {
    let format = format_of(&data)?;
    let document = Document::from_reader(Cursor::new(data), format).map_err(|_| Refusal::Damaged)?;
    let html = document.to_html_with(HtmlOptions { image_embed: ImageEmbed::Base64 });
    match document.format() {
        DocumentFormat::Pptx | DocumentFormat::Ppt => Book::new(slides(&html)),
        DocumentFormat::Xlsx | DocumentFormat::Xls => {
            Book::new(html.split(BETWEEN).flat_map(sheet).collect())
        }
        _ => Book::new(vec![Part::flow(page(&html))]),
    }
}

/// One page for each slide, with large letters.
fn slides(html: &str) -> Vec<Part> {
    html.split(BETWEEN)
        .map(|slide| {
            let letters = slide.chars().count();
            // (Without the layout of the slide: smaller letters for more text, so that it fits.)
            let size = if letters < 500 { 30 } else if letters < 1000 { 24 } else if letters < 2000 { 18 } else { 13 };
            let look = format!("<style>body{{font-size:{size}px}}h1,h2{{margin:0 0 20px;color:#1f3864}}img{{max-height:420px}}</style>");
            Part { html: page(&format!("{look}{slide}")), base: String::new(), sheet: SLIDE, shape: Shape::One }
        })
        .collect()
}

/// A cell of a table: its beginning up to the content (`<td colspan="2">`), its content, and how many columns it has.
struct Cell<'a> {
    start: &'a str,
    content: &'a str,
    columns: usize,
}

/// The cells of a row (`<tr>...`), without what is beside them.
fn cells(row: &str) -> Vec<Cell<'_>> {
    let mut cells = Vec::new();
    let mut rest = row;
    while let Some(start) = [rest.find("<td"), rest.find("<th")].into_iter().flatten().min() {
        rest = &rest[start..];
        let Some(open) = rest.find('>') else { break };
        let end = [rest.find("</td"), rest.find("</th")].into_iter().flatten().min().unwrap_or(rest.len());
        let start = &rest[..=open];
        let columns =
            start.split_once("colspan=\"").and_then(|(_, more)| more.split('"').next()?.parse().ok());
        cells.push(Cell {
            start,
            content: rest.get(open + 1..end).unwrap_or_default(),
            columns: columns.unwrap_or(1),
        });
        rest = &rest[end.max(open + 1)..];
    }
    cells
}

/// The letters of the longest line, and how many lines there are when none is longer than a column can be.
fn measured(content: &str) -> (usize, usize) {
    let (mut longest, mut lines, mut letters, mut name) = (0, 0, 0, None::<String>);
    let mut line_ends = |letters: &mut usize| {
        longest = longest.max(*letters);
        // (Broken between words: a line is not quite full.)
        lines += letters.div_ceil(COLUMN.1 * 5 / 6);
        *letters = 0;
    };
    for c in content.chars() {
        match (&mut name, c) {
            (None, '<') => name = Some(String::new()),
            (Some(tag), '>') => {
                if tag.starts_with("br") || tag.starts_with("/p") || tag.starts_with("/li") {
                    line_ends(&mut letters);
                }
                name = None;
            }
            (Some(tag), c) => tag.push(c),
            (None, _) => letters += 1,
        }
    }
    line_ends(&mut letters);
    (longest, lines.max(1))
}

/// A sheet: every page is a table of its own, so that only the one that is looked at is laid out. For that all have columns of
/// the same width, and the first row is repeated if it is a heading.
pub fn sheet(html: &str) -> Vec<Part> {
    let part =
        |content: String, sheet, shape| Part { html: page(&content), base: String::new(), sheet, shape };
    let usual = Sheet { margin: 40.0, ..A4 };
    let table = html.find("<table").and_then(|start| Some((start, start + html[start..].rfind("</table>")?)));
    let Some((start, end)) = table else { return vec![part(html.to_string(), usual, Shape::Flow)] };
    let (title, after) = (&html[..start], &html[end + "</table>".len()..]);
    let mut rows: Vec<Vec<Cell>> =
        html[start..end].split("<tr").skip(1).take(MOST_ROWS + 1).map(cells).collect();
    let cut = rows.len() > MOST_ROWS;
    rows.truncate(MOST_ROWS);

    let mut letters: Vec<usize> = Vec::new();
    for row in &rows {
        let mut column = 0;
        for cell in row {
            if cell.columns == 1 && column < MOST_COLUMNS {
                letters.resize(letters.len().max(column + 1), COLUMN.0);
                letters[column] = letters[column].max(measured(cell.content).0.min(COLUMN.1));
            }
            column += cell.columns;
        }
    }
    let width = |letters: usize| letters as f32 * LETTER;
    let all: f32 = letters.iter().map(|letters| width(*letters) + CELL_EDGES).sum();
    let sheet = Sheet { w: (all + 2.0 * usual.margin + 1.0).max(usual.w).ceil(), ..usual };
    // A row without height holds the columns open. (At the end: the engine takes the lines of the table from its first row.)
    let holder: String = letters
        .iter()
        .map(|letters| format!("<td><div style=\"width:{}px\"></div></td>", width(*letters)))
        .collect();
    let holder = format!("<tr class=\"columns\">{holder}</tr>");
    let look =
        "<style>.columns td{height:0;padding-top:0;padding-bottom:0;border-top:0;border-bottom:0}</style>";
    let written = |row: &[Cell]| {
        let mut out = String::from("<tr>");
        let mut column = 0;
        for cell in row.iter().take(MOST_COLUMNS) {
            let widest = letters.get(column).copied().unwrap_or(COLUMN.0);
            out.push_str(cell.start);
            if cell.columns == 1 {
                out.push_str(&format!("<div style=\"max-width:{}px\">{}</div>", width(widest), cell.content));
            } else {
                out.push_str(cell.content);
            }
            out.push_str(if cell.start.starts_with("<th") { "</th>" } else { "</td>" });
            column += cell.columns;
        }
        out + "</tr>"
    };
    let height = |row: &[Cell]| {
        let lines = row.iter().filter(|cell| cell.columns == 1).map(|cell| measured(cell.content).1).max();
        lines.unwrap_or(1) as f32 * LINE + 10.0
    };
    let heading = rows.first().filter(|row| row.iter().any(|cell| cell.start.starts_with("<th")));
    let heading = heading.map(|row| (written(row), height(row)));
    let first = usize::from(heading.is_some());
    let (repeated, used) = heading.unwrap_or_default();

    let room = sheet.h - 2.0 * sheet.margin;
    let mut parts = Vec::new();
    let mut content = String::new();
    let mut left = room - used - if title.trim().is_empty() { 0.0 } else { 70.0 };
    let mut before = title;
    let mut finish = |content: &mut String, end: &str| {
        let html = format!("{look}{before}<table>{repeated}{content}{holder}</table>{end}");
        parts.push(part(html, sheet, Shape::One));
        content.clear();
        before = "";
    };
    for row in &rows[first..] {
        let height = height(row);
        if height > left && !content.is_empty() {
            finish(&mut content, "");
            left = room - used;
        }
        content.push_str(&written(row));
        left -= height;
    }
    let note = format!("<p>… ({MOST_ROWS})</p>");
    finish(&mut content, if cut { &note } else { "" });
    // Pictures and notes of the sheet.
    if !after.trim().is_empty() {
        parts.push(part(after.to_string(), usual, Shape::Flow));
    }
    parts
}

/// CSV and TSV: separated by what the first lines have most of.
pub fn table(text: &str) -> Result<Book, Refusal> {
    let start: String = text.lines().take(10).collect();
    let separator =
        [',', ';', '\t', '|'].into_iter().max_by_key(|c| start.matches(*c).count()).unwrap_or(',');
    let mut html = String::from("<table>");
    for (number, row) in rows(text, separator).into_iter().enumerate() {
        let cell = if number == 0 { "th" } else { "td" };
        let cells: String = row.iter().map(|text| format!("<{cell}>{}</{cell}>", escape(text))).collect();
        html.push_str(&format!("<tr>{cells}</tr>"));
    }
    html.push_str("</table>");
    Book::new(sheet(&html))
}

/// The cells of a table; one in quotes may have separators, line ends and double quotes in it.
fn rows(text: &str, separator: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if quoted => cell.push(c),
            c if c == separator => row.push(std::mem::take(&mut cell)),
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                if rows.len() > MOST_ROWS {
                    return rows;
                }
            }
            '\r' => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use document_host::Document;

    #[test]
    fn cells_of_a_table() {
        let cells = |row: &[&str]| row.iter().map(|cell| cell.to_string()).collect::<Vec<_>>();
        assert_eq!(
            rows("a;\"b;c\"\r\n\"say \"\"hi\"\"\n!\";d\n", ';'),
            [cells(&["a", "b;c"]), cells(&["say \"hi\"\n!", "d"])]
        );
        assert_eq!(rows("a,b\n1,", ','), [cells(&["a", "b"]), cells(&["1", ""])]);
        let book = table("name;price\nőszi <b>;3,5\n").unwrap();
        assert_eq!(
            book.text(0).unwrap().split_whitespace().collect::<Vec<_>>(),
            ["name", "price", "őszi", "<b>", "3,5"]
        );
    }

    #[test]
    fn a_wide_table_gets_a_wide_page() {
        let row = |n: usize| (0..60).map(|c| format!("value {n} {c}")).collect::<Vec<_>>().join(",") + "\n";
        let book = table(&(0..30).map(row).collect::<String>()).unwrap();
        assert!(book.info().pages[0].0 > 2000.0, "{:?}", book.info().pages[0]);
        assert_eq!(table("a,b\n").unwrap().info().pages[0].0, 595.5);
    }

    #[test]
    fn a_long_table_has_its_heading_on_every_page_and_loses_nothing() {
        let long = "many words in one cell ".repeat(20);
        let line = |n: usize| format!("{n};{}\n", if n.is_multiple_of(7) { long.trim() } else { "short" });
        let book = table(&("Number;Text\n".to_string() + &(1..=300).map(line).collect::<String>())).unwrap();
        let mut numbers = Vec::new();
        for page in 0..book.info().pages.len() {
            let text = book.text(page).unwrap();
            assert!(text.starts_with("Number\nText\n1") || text.starts_with("Number\nText\n"), "{text}");
            numbers.extend(text.lines().filter_map(|line| line.trim().parse::<usize>().ok()));
            // The last row is above the end of the page.
            assert!(book.lowest(page) <= A4.h - 80.0, "page {page}: {}", book.lowest(page));
        }
        assert_eq!(numbers, (1..=300).collect::<Vec<_>>());
    }

    #[test]
    fn the_parts_of_a_sheet() {
        let html = "<h2>One</h2><table><tr><th>A</th><th colspan=\"2\">B</th></tr><tr><td>1</td></tr></table><p>note</p>";
        let row = cells("<tr><th>A</th><th colspan=\"2\">B</th></tr>");
        assert_eq!(
            row.iter().map(|cell| (cell.content, cell.columns)).collect::<Vec<_>>(),
            [("A", 1), ("B", 2)]
        );
        assert_eq!((sheet(html).len(), sheet("<p>empty</p>").len()), (2, 1));
        assert_eq!(
            (measured("a<br>bcd"), measured("<p>x</p><p>y</p>"), measured("")),
            ((3, 2), (1, 2), (0, 1))
        );
        assert!(cells("<td").is_empty() && cells("<td>x").len() == 1);
        let many = format!("<table>{}</table>", "<tr><td>x</td></tr>".repeat(MOST_ROWS + 5));
        assert!(sheet(&many).last().unwrap().html.contains("</table><p>…"));
        assert_eq!(slides("a\n<hr />\nb").len(), 2);
    }
}
