// Documents that are archives with XML in them: EPUB books and OpenDocument files (LibreOffice); and FictionBook, XML alone.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::{Mutex, PoisonError};

use document_host::Refusal;
use zip::ZipArchive;

use crate::book::Book;
use crate::layout::{Files, Part, Shape, Sheet, A4};
use crate::xml::{self, Child, Node};
use crate::{escape, page};

/// One file in an archive; larger ones are not unpacked.
const LARGEST: u64 = 128 << 20;
/// Columns and rows of a spreadsheet that are repeated without content up to the end are not wanted.
const MOST_REPEATED: usize = 60;
const MOST_ROWS: usize = 20_001;

type Archive = ZipArchive<Cursor<Vec<u8>>>;

/// The files of the archive, for the pictures of a page.
struct Packed(Mutex<Archive>);

fn unpacked(archive: &mut Archive, name: &str) -> Option<Vec<u8>> {
    let file = archive.by_name(name).ok()?;
    let mut data = Vec::new();
    file.take(LARGEST).read_to_end(&mut data).ok()?;
    Some(data)
}

impl Files for Packed {
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        unpacked(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner), name)
    }
}

/// None: another kind of archive (the newer office files).
pub fn open(data: &[u8]) -> Result<Option<Book>, Refusal> {
    let Ok(mut archive) = ZipArchive::new(Cursor::new(data.to_vec())) else { return Err(Refusal::Damaged) };
    if archive.by_name("META-INF/container.xml").is_ok() {
        return epub(archive).map(Some);
    }
    if archive.by_name("content.xml").is_ok() {
        return open_document(archive).map(Some);
    }
    Ok(None)
}

fn read_xml(archive: &mut Archive, name: &str) -> Option<Node> {
    xml::read(&crate::text::decoded(&unpacked(archive, name)?))
}

/// "text/a.html" beside "x/content.opf": "x/text/a.html".
fn joined(folder: &str, name: &str) -> String {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

fn folder_of(name: &str) -> &str {
    name.rfind('/').map_or("", |end| &name[..=end])
}

fn epub(mut archive: Archive) -> Result<Book, Refusal> {
    let container = read_xml(&mut archive, "META-INF/container.xml").ok_or(Refusal::Damaged)?;
    let root = container
        .find("rootfile")
        .and_then(|file| file.get("full-path"))
        .ok_or(Refusal::Damaged)?
        .to_string();
    let package = read_xml(&mut archive, &root).ok_or(Refusal::Damaged)?;
    // Copy protection: the chapters are there, but nobody can read them.
    if let Some(encryption) = read_xml(&mut archive, "META-INF/encryption.xml") {
        let mut locked = Vec::new();
        encryption.all("CipherReference", &mut locked);
        // (Only fonts are often scrambled without a lock.)
        if locked.iter().any(|file| file.get("URI").is_some_and(|name| name.contains("htm"))) {
            return Err(Refusal::Encryption);
        }
    }
    let (mut items, mut spine) = (Vec::new(), Vec::new());
    package.all("item", &mut items);
    package.all("itemref", &mut spine);
    let files: HashMap<&str, &str> =
        items.iter().filter_map(|item| Some((item.get("id")?, item.get("href")?))).collect();
    let folder = folder_of(&root).to_string();
    let mut parts = Vec::new();
    for item in spine {
        let Some(href) = item.get("idref").and_then(|id| files.get(id)) else { continue };
        let name = joined(&folder, &href.replace("%20", " "));
        let Some(data) = unpacked(&mut archive, &name) else { continue };
        // Our look comes first: the book's own one counts more.
        let chapter = crate::text::decoded(&data);
        let look = "<style>body{font-family:serif;font-size:17px;line-height:1.5;margin:0}img{max-width:100%;max-height:1000px}</style>";
        let html = match chapter.find("<head>") {
            Some(place) => format!("{}{look}{}", &chapter[..place + 6], &chapter[place + 6..]),
            None => format!("{look}{chapter}"),
        };
        parts.push(Part { html, base: folder_of(&name).to_string(), sheet: A4, shape: Shape::Flow });
    }
    if parts.is_empty() {
        return Err(Refusal::Damaged);
    }
    let said = |name: &str| package.find(name).map(|node| node.text().trim().to_string()).unwrap_or_default();
    let (title, author) = (said("title"), said("creator"));
    Ok(Book::with_files(parts, Box::new(Packed(Mutex::new(archive))))?.named(title, author))
}

// ---------------------------------------------------------------------------------------------------------------
// OpenDocument: text, tables and presentations of LibreOffice

fn open_document(mut archive: Archive) -> Result<Book, Refusal> {
    let content = read_xml(&mut archive, "content.xml").ok_or(Refusal::Encryption)?;
    let styles = read_xml(&mut archive, "styles.xml");
    let looks = Looks::of([Some(&content), styles.as_ref()].into_iter().flatten());
    let body = content.nodes().find(|node| node.name == "body").and_then(|body| body.nodes().next());
    let body = body.ok_or(Refusal::Damaged)?;
    let meta = read_xml(&mut archive, "meta.xml");
    let said =
        |name: &str| meta.as_ref().and_then(|meta| meta.find(name)).map(Node::text).unwrap_or_default();
    let (title, author) = (said("title"), said("creator"));
    let html = |node: &Node| {
        let mut out = String::new();
        looks.children(node, &mut out);
        out
    };
    let part =
        |content: String, sheet, shape| Part { html: page(&content), base: String::new(), sheet, shape };
    let parts = match body.name.as_str() {
        "spreadsheet" => body
            .nodes()
            .filter(|node| node.name == "table")
            .flat_map(|table| {
                let mut out = format!("<h2>{}</h2>", escape(table.get("name").unwrap_or_default()));
                looks.node(table, &mut out);
                crate::office::sheet(&out)
            })
            .collect(),
        "presentation" => body
            .nodes()
            .filter(|node| node.name == "page")
            .map(|slide| {
                let look = "<style>body{font-size:26px}img{max-height:480px}</style>";
                part(
                    format!("{look}{}", html(slide)),
                    Sheet { w: 1280.0, h: 720.0, margin: 60.0 },
                    Shape::One,
                )
            })
            .collect(),
        _ => vec![part(html(body), A4, Shape::Flow)],
    };
    Ok(Book::with_files(parts, Box::new(Packed(Mutex::new(archive))))?.named(title, author))
}

/// The styles of a document as CSS, by their names.
struct Looks(HashMap<String, String>);

impl Looks {
    fn of<'a>(documents: impl Iterator<Item = &'a Node>) -> Looks {
        let mut looks = HashMap::new();
        for document in documents {
            let mut styles = Vec::new();
            document.all("style", &mut styles);
            for style in styles {
                let Some(name) = style.get("name") else { continue };
                let mut css = String::new();
                for part in style.nodes() {
                    // (Their names are those of CSS already.)
                    for name in
                        ["font-weight", "font-style", "color", "font-size", "text-align", "background-color"]
                    {
                        let safe = |value: &&str| {
                            value.chars().all(|c| c.is_ascii_alphanumeric() || "#.%-".contains(c))
                        };
                        if let Some(value) = part.get(name).filter(safe) {
                            let value = if value == "end" { "right" } else { value };
                            css.push_str(&format!("{name}:{value};"));
                        }
                    }
                    if part.get("text-underline-style").is_some_and(|style| style != "none") {
                        css.push_str("text-decoration:underline;");
                    }
                }
                if !css.is_empty() {
                    looks.entry(name.to_string()).or_insert(css);
                }
            }
        }
        Looks(looks)
    }

    fn style(&self, node: &Node) -> String {
        match node.get("style-name").and_then(|name| self.0.get(name)) {
            Some(css) => format!(" style=\"{css}\""),
            None => String::new(),
        }
    }

    fn children(&self, node: &Node, out: &mut String) {
        for child in &node.children {
            match child {
                Child::Node(node) => self.node(node, out),
                // (Only inside paragraphs; elsewhere it is the layout of the file.)
                Child::Text(text) if ["p", "h", "span", "a"].contains(&node.name.as_str()) => {
                    out.push_str(&escape(text))
                }
                Child::Text(_) => {}
            }
        }
    }

    fn around(&self, tag: &str, node: &Node, out: &mut String) {
        out.push_str(&format!("<{tag}{}>", self.style(node)));
        self.children(node, out);
        out.push_str(&format!("</{tag}>"));
    }

    fn node(&self, node: &Node, out: &mut String) {
        match node.name.as_str() {
            "h" => {
                let level = node.get("outline-level").and_then(|level| level.parse().ok()).unwrap_or(1);
                self.around(&format!("h{}", u8::clamp(level, 1, 6)), node, out);
            }
            "p" => self.around("p", node, out),
            "span" => self.around("span", node, out),
            "a" => self.around("u", node, out),
            "list" => self.around("ul", node, out),
            "list-item" | "list-header" => self.around("li", node, out),
            "s" => out
                .push_str(&"\u{a0}".repeat(node.get("c").and_then(|c| c.parse().ok()).unwrap_or(1).min(200))),
            "tab" => out.push_str("\u{a0}\u{a0}\u{a0} "),
            "line-break" => out.push_str("<br>"),
            "image" => {
                if let Some(name) = node.get("href") {
                    out.push_str(&format!("<img src=\"{}\">", escape(name)));
                }
            }
            "table" => self.table(node, out),
            // What is not seen in the text.
            "annotation"
            | "tracked-changes"
            | "sequence-decls"
            | "forms"
            | "notes"
            | "note-citation"
            | "settings"
            | "variable-decls"
            | "user-field-decls"
            | "calculation-settings"
            | "desc"
            | "title" => {}
            _ => self.children(node, out),
        }
    }

    fn table(&self, table: &Node, out: &mut String) {
        let mut rows = Vec::new();
        table.all("table-row", &mut rows);
        out.push_str("<table>");
        let mut empty = 0;
        for row in rows.iter().take(MOST_ROWS) {
            let mut cells = String::new();
            let mut waiting = 0;
            for cell in row.nodes().filter(|cell| cell.name.ends_with("table-cell")) {
                let repeated: usize =
                    cell.get("number-columns-repeated").and_then(|count| count.parse().ok()).unwrap_or(1);
                let mut content = String::new();
                self.children(cell, &mut content);
                if content.is_empty() {
                    // (Up to the end of the sheet: only if something follows.)
                    waiting += repeated;
                    continue;
                }
                cells.push_str(&"<td></td>".repeat(waiting.min(MOST_REPEATED)));
                waiting = 0;
                let span = |name: &str, html: &str| match cell.get(name) {
                    Some(count) if count != "1" && count.parse::<u16>().is_ok() => {
                        format!(" {html}=\"{count}\"")
                    }
                    _ => String::new(),
                };
                let spans =
                    span("number-columns-spanned", "colspan") + &span("number-rows-spanned", "rowspan");
                let cell = format!("<td{spans}{}>{content}</td>", self.style(cell));
                cells.push_str(&cell.repeat(repeated.min(MOST_REPEATED)));
            }
            if cells.is_empty() {
                empty += 1;
                continue;
            }
            out.push_str(&"<tr><td>\u{a0}</td></tr>".repeat(std::mem::take(&mut empty).min(3)));
            out.push_str(&format!("<tr>{cells}</tr>"));
        }
        out.push_str("</table>");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// FictionBook

pub fn fiction_book(text: &str) -> Result<Book, Refusal> {
    let root = xml::read(text).filter(|root| root.name == "FictionBook").ok_or(Refusal::Damaged)?;
    let mut pictures = Vec::new();
    root.all("binary", &mut pictures);
    let pictures: HashMap<&str, String> = pictures
        .iter()
        .filter_map(|picture| {
            let kind =
                picture.get("content-type").filter(|kind| kind.starts_with("image/")).unwrap_or("image/jpeg");
            let data = picture.text().replace(char::is_whitespace, "");
            Some((picture.get("id")?, format!("data:{kind};base64,{data}")))
        })
        .collect();
    let mut parts = Vec::new();
    let look =
        "<style>body{font-family:serif;font-size:17px;line-height:1.5}h1,h2,h3{text-align:center}</style>";
    if let Some(cover) = root.find("coverpage") {
        let mut out = look.to_string();
        fiction(cover, 1, &pictures, &mut out);
        parts.push(Part::flow(page(&out)));
    }
    for body in root.nodes().filter(|node| node.name == "body") {
        // A chapter begins on a new page.
        let mut before = look.to_string();
        for node in body.nodes() {
            if node.name == "section" {
                fiction(node, 1, &pictures, &mut before);
                parts.push(Part::flow(page(&std::mem::replace(&mut before, look.to_string()))));
            } else {
                fiction_node(node, 1, &pictures, &mut before);
            }
        }
        if before.len() > look.len() {
            parts.push(Part::flow(page(&before)));
        }
    }
    let info = root.find("title-info");
    let said = |name: &str| info.and_then(|info| info.find(name)).map(Node::text).unwrap_or_default();
    let words = |text: String| text.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(Book::new(parts)?.named(words(said("book-title")), words(said("author"))))
}

fn fiction(node: &Node, level: usize, pictures: &HashMap<&str, String>, out: &mut String) {
    for child in &node.children {
        match child {
            Child::Node(node) => fiction_node(node, level, pictures, out),
            Child::Text(text) => out.push_str(&escape(text)),
        }
    }
}

fn fiction_node(node: &Node, level: usize, pictures: &HashMap<&str, String>, out: &mut String) {
    let heading = format!("h{}", level.min(4));
    let tag = match node.name.as_str() {
        "section" => return fiction(node, level + 1, pictures, out),
        "title" => heading.as_str(),
        "subtitle" => "h4",
        "p" | "v" | "text-author" => "p",
        "emphasis" => "em",
        "strong" | "sub" | "sup" | "code" | "table" | "tr" | "td" | "th" => node.name.as_str(),
        "epigraph" | "cite" | "poem" => "blockquote",
        "stanza" => "div",
        "empty-line" => return out.push_str("<br>"),
        "image" => {
            let name = node.get("href").unwrap_or_default().trim_start_matches('#');
            if let Some(picture) = pictures.get(name) {
                out.push_str(&format!(
                    "<p style=\"text-align:center\"><img src=\"{}\"></p>",
                    escape(picture)
                ));
            }
            return;
        }
        _ => return fiction(node, level, pictures, out),
    };
    // (Paragraphs in a title: only lines.)
    if node.name == "title" {
        let lines: Vec<String> = node
            .nodes()
            .map(|line| {
                let mut out = String::new();
                fiction(line, level, pictures, &mut out);
                out
            })
            .collect();
        return out.push_str(&format!("<{tag}>{}</{tag}>", lines.join("<br>")));
    }
    out.push_str(&format!("<{tag}>"));
    fiction(node, level, pictures, out);
    out.push_str(&format!("</{tag}>"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use document_host::Document;
    use std::io::Write;

    fn packed(files: &[(&str, &str)]) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            archive.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    fn text(book: &Book) -> Vec<String> {
        (0..book.info().pages.len()).map(|page| book.text(page).unwrap_or_default()).collect()
    }

    #[test]
    fn chapters_of_a_book_come_in_their_order() {
        let files = [
            ("META-INF/container.xml", "<container><rootfiles><rootfile full-path=\"x/c.opf\"/></rootfiles></container>"),
            (
                "x/c.opf",
                "<package xmlns:dc=\"d\"><metadata><dc:title>Őszi túra</dc:title><dc:creator>Joe</dc:creator></metadata>\
                 <manifest><item id=\"a\" href=\"text/a%20b.html\"/><item id=\"b\" href=\"text/b.html\"/></manifest>\
                 <spine><itemref idref=\"b\"/><itemref idref=\"a\"/><itemref idref=\"none\"/></spine></package>",
            ),
            ("x/text/a b.html", "<html><head></head><body><p>Second</p></body></html>"),
            ("x/text/b.html", "<html><body><p>First</p></body></html>"),
        ];
        let book = open(&packed(&files)).unwrap().unwrap();
        assert_eq!(text(&book), ["First", "Second"]);
        assert_eq!((book.info().title.as_str(), book.info().author.as_str()), ("Őszi túra", "Joe"));
        let mut locked = files.to_vec();
        locked.push(("META-INF/encryption.xml", "<e><CipherReference URI=\"x/text/b.html\"/></e>"));
        assert_eq!(open(&packed(&locked)).err(), Some(Refusal::Encryption));
        assert!(open(&packed(&[("word/document.xml", "<a/>")])).unwrap().is_none());
        assert!(open(b"PK\x03\x04 nothing").is_err());
        assert_eq!(joined("x/y/", "../img/./a.png"), "x/img/a.png");
    }

    #[test]
    fn open_document_text_and_tables() {
        let content = |body: &str| {
            format!(
                "<office:document-content xmlns:office=\"o\"><office:automatic-styles><style:style style:name=\"P1\">\
                 <style:text-properties fo:font-weight=\"bold\" fo:color=\"#ff0000\" fo:font-size=\"1;x\"/></style:style>\
                 </office:automatic-styles><office:body>{body}</office:body></office:document-content>"
            )
        };
        let writer = content(
            "<office:text><text:h text:outline-level=\"2\">Cím</text:h><text:p text:style-name=\"P1\">a<text:s text:c=\"2\"/>b\
             <text:line-break/>c</text:p><text:list><text:list-item><text:p>one</text:p></text:list-item></text:list></office:text>",
        );
        let book = open(&packed(&[("content.xml", &writer)])).unwrap().unwrap();
        let page = text(&book).join("\n");
        assert!(page.starts_with("Cím\n") && page.contains("b") && page.ends_with("one"), "{page:?}");
        let tree = xml::read(&writer).unwrap();
        let looks = Looks::of([&tree].into_iter());
        assert_eq!(looks.0["P1"], "font-weight:bold;color:#ff0000;", "what could end the style is left out");
        let sheet = "<table:table table:name=\"Kiadás\"><table:table-row><table:table-cell table:number-columns-repeated=\"2\"/>\
             <table:table-cell><text:p>x</text:p></table:table-cell><table:table-cell table:number-columns-repeated=\"16000\"/>\
             </table:table-row><table:table-row table:number-rows-repeated=\"1000000\"><table:table-cell/></table:table-row></table:table>";
        let mut out = String::new();
        looks.node(xml::read(&format!("<a>{sheet}</a>")).unwrap().find("table").unwrap(), &mut out);
        assert_eq!(out, "<table><tr><td></td><td></td><td><p>x</p></td></tr></table>");
    }

    #[test]
    fn a_fiction_book() {
        let book = fiction_book(
            "<FictionBook><description><title-info><author><first-name>Anna</first-name> <last-name>Kiss</last-name></author>\
             <book-title>A tó</book-title></title-info></description><body><title><p>A tó</p></title><section><title><p>Egy</p></title>\
             <p>Szöveg <emphasis>dőlt</emphasis></p></section><section><p>Kettő</p></section></body></FictionBook>",
        )
        .unwrap();
        assert_eq!(text(&book), ["A tó\nEgy\nSzöveg dőlt", "Kettő"]);
        assert_eq!((book.info().title.as_str(), book.info().author.as_str()), ("A tó", "Anna Kiss"));
        assert!(fiction_book("<html/>").is_err());
    }
}
