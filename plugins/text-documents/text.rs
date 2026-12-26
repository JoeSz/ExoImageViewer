// Plain text: every page has a fixed number of lines and columns, so a long file opens at once and only the page that is
// looked at is laid out.

use std::cell::RefCell;
use std::sync::Arc;

use document_host::{Document, Info, Pixels, Refusal, Tile};

use crate::escape;
use crate::layout::{Files, Laid, NoFiles, Part, Shape, Sheet};

/// Letters in a line at least and at most.
const COLUMNS: (usize, usize) = (80, 160);
/// A text with longer lines than that has one line for each paragraph: these are broken here.
const PARAGRAPH: usize = 100;
/// Longer files are shown up to here.
const MOST_LINES: usize = 200_000;
const FONT: f32 = 13.0;
/// Of a letter in a monospaced font, in parts of its height (a little more than most of them have).
const LETTER: f32 = 0.605;
const LINE: f32 = 18.0;
const EDGE: f32 = 36.0;

/// A line on a page: a part of the text, and the number of its line (None: it goes on from the one before).
#[derive(Debug, Clone, PartialEq)]
struct Row {
    from: usize,
    to: usize,
    number: Option<usize>,
}

pub struct Text {
    text: String,
    rows: Vec<Row>,
    per_page: usize,
    sheet: Sheet,
    /// Letters of the largest line number.
    digits: usize,
    kind: Kind,
    info: Info,
    /// The page that was drawn last.
    laid: RefCell<Option<(usize, Laid)>>,
}

/// UTF-8 and UTF-16, otherwise the old Windows alphabets: that of Central Europe if the text has its letters.
pub fn decoded(data: &[u8]) -> String {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(data) {
        return encoding.decode(data).0.into_owned();
    }
    match std::str::from_utf8(data) {
        Ok(text) => return text.to_string(),
        // Cut off inside of a letter.
        Err(err) if err.error_len().is_none() => {
            return String::from_utf8_lossy(&data[..err.valid_up_to()]).into()
        }
        Err(_) => {}
    }
    // "ő" and "ű", small and large; in the Western alphabet these bytes are hardly ever used letters.
    let count = |bytes: &[u8]| data.iter().filter(|byte| bytes.contains(byte)).count();
    let central = count(&[0xF5, 0xFB, 0xD5, 0xDB]) > count(&[0xE3, 0xEA, 0xE8]);
    let encoding = if central { encoding_rs::WINDOWS_1250 } else { encoding_rs::WINDOWS_1252 };
    encoding.decode(data).0.into_owned()
}

impl Text {
    pub fn new(text: String, ending: &str) -> Result<Text, Refusal> {
        // A program or a picture with the ending of a text.
        let start = &text.as_bytes()[..text.len().min(4096)];
        if start.iter().filter(|byte| **byte == 0).count() > start.len() / 100 {
            return Err(Refusal::Damaged);
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
        let longest = text.lines().take(MOST_LINES).map(|line| line.chars().count()).max().unwrap_or(0);
        let columns = if longest > COLUMNS.1 { PARAGRAPH } else { longest.max(COLUMNS.0) };
        let mut rows = Vec::new();
        let mut start = 0;
        for (number, line) in text.split('\n').take(MOST_LINES).enumerate() {
            broken(line, columns, |from, to| {
                rows.push(Row {
                    from: start + from,
                    to: start + to,
                    number: (from == 0).then_some(number + 1),
                });
            });
            start += line.len() + 1;
        }
        // (The end of the last line begins no new one.)
        if rows.len() > 1 && text.ends_with('\n') && start > text.len() {
            rows.pop();
        }
        let digits = rows.iter().rev().find_map(|row| row.number).unwrap_or(1).to_string().len();
        let w = (columns + digits + 3) as f32 * FONT * LETTER + 2.0 * EDGE;
        let sheet = Sheet { w: w.ceil(), h: (w * 1.414).ceil(), margin: EDGE };
        let per_page = ((sheet.h - 2.0 * EDGE) / LINE) as usize;
        let count = rows.len().div_ceil(per_page).max(1);
        let pages = vec![(f64::from(sheet.w) * 0.75, f64::from(sheet.h) * 0.75); count];
        let info = Info { pages, ..Info::default() };
        let kind = Kind::of(ending);
        Ok(Text { text, rows, per_page, sheet, digits, kind, info, laid: RefCell::default() })
    }

    fn rows_of(&self, page: usize) -> &[Row] {
        let from = (page * self.per_page).min(self.rows.len());
        &self.rows[from..(from + self.per_page).min(self.rows.len())]
    }

    fn html(&self, page: usize) -> String {
        let mut lines = String::new();
        for row in self.rows_of(page) {
            let number = row.number.map(|number| number.to_string()).unwrap_or_default();
            let line = self.kind.coloured(&self.text[row.from..row.to]);
            // (A line without a letter would have no height.)
            lines.push_str(&format!("<div><i>{number:>0$}</i>  {line} </div>", self.digits));
        }
        format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>html{{background:#fff}}body{{margin:0}}\
             div{{font:{FONT}px/{LINE}px monospace;height:{LINE}px;white-space:pre;color:#1a1a1a}}i{{font-style:normal;color:#aaa}}\
             .c{{color:#6a8759}}.s{{color:#a5402d}}.k{{color:#1f5fa8}}.n{{color:#7a3e9d}}</style></head><body>{lines}</body></html>"
        )
    }
}

/// The parts of a line that fit into the columns: broken at a space if there is one in the last third.
fn broken(line: &str, columns: usize, mut part: impl FnMut(usize, usize)) {
    let mut from = 0;
    loop {
        let rest = &line[from..];
        let Some((end, _)) = rest.char_indices().nth(columns) else { return part(from, line.len()) };
        let space = rest[..end].rfind(' ').map(|place| place + 1).filter(|place| *place > end * 2 / 3);
        let end = space.unwrap_or(end);
        part(from, from + end);
        from += end;
    }
}

/// How the parts of a line are coloured: only by what is seen in the line itself.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Markup,
    Json,
    /// `name = value`, `name: value`, `# comment`, `[part]`
    Settings,
}

impl Kind {
    fn of(ending: &str) -> Kind {
        match ending {
            "xml" => Kind::Markup,
            "json" => Kind::Json,
            "ini" | "conf" | "cfg" | "toml" | "yaml" | "yml" => Kind::Settings,
            _ => Kind::Plain,
        }
    }

    fn coloured(self, line: &str) -> String {
        let mark = |class: char, text: &str| format!("<span class={class}>{}</span>", escape(text));
        match self {
            Kind::Plain => escape(line),
            Kind::Markup => {
                let mut out = String::new();
                let mut rest = line;
                while let Some(start) = rest.find('<') {
                    out.push_str(&escape(&rest[..start]));
                    let comment = rest[start..].starts_with("<!--");
                    let end = if comment {
                        rest[start..].find("-->").map(|end| end + 3)
                    } else {
                        rest[start..].find('>').map(|end| end + 1)
                    };
                    let end = start + end.unwrap_or(rest.len() - start);
                    out.push_str(&if comment {
                        mark('c', &rest[start..end])
                    } else {
                        tag(&rest[start..end], mark)
                    });
                    rest = &rest[end..];
                }
                out + &escape(rest)
            }
            Kind::Json => strings(line, mark, true),
            Kind::Settings => {
                let trimmed = line.trim_start();
                if trimmed.starts_with(['#', ';']) {
                    return mark('c', line);
                }
                if trimmed.starts_with('[') {
                    return mark('k', line);
                }
                match line.find(['=', ':']) {
                    Some(place) => {
                        format!("{}{}", mark('k', &line[..place]), strings(&line[place..], mark, false))
                    }
                    None => strings(line, mark, false),
                }
            }
        }
    }
}

/// `<name attribute="value">`
fn tag(text: &str, mark: impl Fn(char, &str) -> String) -> String {
    let mut out = String::new();
    for (place, part) in text.split('"').enumerate() {
        if place % 2 == 1 {
            out.push_str(&mark(
                's',
                &format!("\"{part}{}", if text.matches('"').count() > place { "\"" } else { "" }),
            ));
        } else if !part.is_empty() {
            out.push_str(&mark('k', part));
        }
    }
    out
}

/// Texts in quotes; in JSON the names before a colon are others, and numbers have a colour, too.
fn strings(line: &str, mark: impl Fn(char, &str) -> String, json: bool) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('"') {
        out.push_str(&plain(&rest[..start], &mark, json));
        let mut end = rest.len();
        let mut skip = false;
        for (place, c) in rest[start + 1..].char_indices() {
            if skip {
                skip = false;
            } else if c == '\\' {
                skip = true;
            } else if c == '"' {
                end = start + place + 2;
                break;
            }
        }
        let name = json && rest[end..].trim_start().starts_with(':');
        out.push_str(&mark(if name { 'k' } else { 's' }, &rest[start..end]));
        rest = &rest[end..];
    }
    out + &plain(rest, &mark, json)
}

fn plain(text: &str, mark: &impl Fn(char, &str) -> String, json: bool) -> String {
    let value = text.trim_matches(|c: char| c.is_whitespace() || ",:[]{}".contains(c));
    if json && !value.is_empty() && !value.contains([',', ' ']) {
        let start = text.find(value).unwrap_or(0);
        return format!(
            "{}{}{}",
            escape(&text[..start]),
            mark('n', value),
            escape(&text[start + value.len()..])
        );
    }
    escape(text)
}

impl Document for Text {
    fn info(&self) -> &Info {
        &self.info
    }

    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Pixels)) {
        let files: Arc<dyn Files> = Arc::new(NoFiles);
        while let Some(tile) = next() {
            let piece = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut laid = self.laid.borrow_mut();
                if laid.as_ref().is_none_or(|(page, _)| *page != tile.page) {
                    let part = Part {
                        html: self.html(tile.page),
                        base: String::new(),
                        sheet: self.sheet,
                        shape: Shape::One,
                    };
                    *laid = Some((tile.page, Laid::new(&part, &files)));
                }
                laid.as_mut().and_then(|(_, laid)| laid.draw(0, tile))
            }));
            done(tile, piece.ok().flatten());
        }
    }

    fn text(&self, page: usize) -> Option<String> {
        let mut text = String::new();
        for (place, row) in self.rows_of(page).iter().enumerate() {
            if place > 0 && row.number.is_some() {
                text.push('\n');
            }
            text.push_str(&self.text[row.from..row.to]);
        }
        (!text.trim().is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_numbered_and_broken() {
        let long = "word ".repeat(60);
        let text = Text::new(format!("one\r\n\r\n{long}\nlast\n"), "txt").unwrap();
        let numbers: Vec<Option<usize>> = text.rows.iter().map(|row| row.number).collect();
        assert_eq!(numbers, [Some(1), Some(2), Some(3), None, None, Some(4)]);
        assert_eq!(text.info.pages.len(), 1);
        // Nothing is lost, and the broken line is one again.
        assert_eq!(text.text(0).unwrap(), format!("one\n\n{long}\nlast"));
        assert!(text.html(0).contains("<i>4</i>  last"));
    }

    #[test]
    fn a_long_file_has_many_pages() {
        let text = Text::new((1..=1000).map(|n| format!("line {n}\n")).collect(), "log").unwrap();
        let pages = text.info.pages.len();
        assert_eq!(pages, 1000usize.div_ceil(text.per_page));
        let all: Vec<String> = (0..pages).map(|page| text.text(page).unwrap()).collect();
        assert_eq!(all.join("\n").lines().count(), 1000);
        assert_eq!(text.text(pages), None);
        assert!(Text::new("\0\0\0\u{1}abc".into(), "txt").is_err(), "no text at all");
        assert_eq!(Text::new(String::new(), "txt").unwrap().info.pages.len(), 1);
    }

    #[test]
    fn old_alphabets() {
        assert_eq!(decoded("árvíztűrő".as_bytes()), "árvíztűrő");
        assert_eq!(decoded(b"\xE1rv\xEDzt\xFBr\xF5"), "árvíztűrő");
        assert_eq!(decoded(b"M\xFCller stra\xDFe caf\xE9"), "Müller straße café");
        assert_eq!(decoded(b"\xFF\xFEa\0\x51\x01"), "aő");
        assert_eq!(decoded(&"aő".as_bytes()[..2]), "a");
    }

    #[test]
    fn colours() {
        let xml = Kind::Markup.coloured("a <b c=\"d\">e</b> <!-- f > g -->h");
        assert_eq!(
            xml,
            "a <span class=k>&lt;b c=</span><span class=s>&quot;d&quot;</span><span class=k>&gt;</span>e\
             <span class=k>&lt;/b&gt;</span> <span class=c>&lt;!-- f &gt; g --&gt;</span>h"
        );
        assert_eq!(
            Kind::Json.coloured(r#""a": "b\"c", "d": 12}"#),
            "<span class=k>&quot;a&quot;</span>: <span class=s>&quot;b\\&quot;c&quot;</span>, \
             <span class=k>&quot;d&quot;</span>: <span class=n>12</span>}"
        );
        assert_eq!(Kind::Settings.coloured("# x = 1"), "<span class=c># x = 1</span>");
        assert_eq!(Kind::Settings.coloured("a = 5"), "<span class=k>a </span>= 5");
        // An open quote or tag at the end of a line does no harm.
        for kind in [Kind::Markup, Kind::Json, Kind::Settings] {
            for line in ["<a b=\"c", "\"abc\\", "\"", "<", "ő\"ű"] {
                assert!(!kind.coloured(line).is_empty());
            }
        }
    }
}
