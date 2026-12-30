// The user guide. Its source is docs/guide/<language>.md (GitHub shows these as they are); they are built into the
// program. "Help > User guide" turns the one of the current language into a web page and opens it, without a network.
// `exoimageviewer --write-guide docs/guide` writes the web pages that are part of the project.

use std::io;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Alignment, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

struct Language {
    code: &'static str,
    name: &'static str,
    text: &'static str,
}

const LANGUAGES: [Language; 3] = [
    Language { code: "en", name: "English", text: include_str!("../docs/guide/en.md") },
    Language { code: "hu", name: "Magyar", text: include_str!("../docs/guide/hu.md") },
    Language { code: "de", name: "Deutsch", text: include_str!("../docs/guide/de.md") },
];

const STYLE: &str = include_str!("../docs/guide/guide.css");

macro_rules! pictures {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_bytes!(concat!("../docs/guide/pictures/", $name)) as &[u8])),*]
    };
}

const PICTURES: &[(&str, &[u8])] = &pictures![
    "main-en.webp",
    "main-hu.webp",
    "main-de.webp",
    "window-en.webp",
    "window-hu.webp",
    "window-de.webp",
    "compare-en.webp",
    "compare-hu.webp",
    "compare-de.webp",
    "draw-en.webp",
    "draw-hu.webp",
    "draw-de.webp",
    "focus-en.webp",
    "focus-hu.webp",
    "focus-de.webp",
    "adjust-en.webp",
    "adjust-hu.webp",
    "adjust-de.webp",
    "notes-en.webp",
    "notes-hu.webp",
    "notes-de.webp",
    "document-en.webp",
    "document-hu.webp",
    "document-de.webp",
    "animation-en.webp",
    "animation-hu.webp",
    "animation-de.webp",
    "change-en.webp",
    "change-hu.webp",
    "change-de.webp",
    "sealed-en.webp",
    "sealed-hu.webp",
    "sealed-de.webp",
    "hide-en.webp",
    "hide-hu.webp",
    "hide-de.webp",
    "print-en.webp",
    "print-hu.webp",
    "print-de.webp",
    "batch-en.webp",
    "batch-hu.webp",
    "batch-de.webp",
    "screenshot-en.webp",
    "screenshot-hu.webp",
    "screenshot-de.webp",
    "general-en.webp",
    "general-hu.webp",
    "general-de.webp",
    "toolbar-en.webp",
    "toolbar-hu.webp",
    "toolbar-de.webp",
    "plugins-en.webp",
    "plugins-hu.webp",
    "plugins-de.webp",
    "skins-en.webp",
    "skins-hu.webp",
    "skins-de.webp",
    "hex-en.webp",
    "hex-hu.webp",
    "hex-de.webp",
];

/// Writes all languages into `folder`.
pub fn write(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder.join("pictures"))?;
    for (name, data) in PICTURES {
        std::fs::write(folder.join("pictures").join(name), data)?;
    }
    std::fs::write(folder.join("guide.css"), STYLE)?;
    for language in &LANGUAGES {
        std::fs::write(folder.join(format!("{}.html", language.code)), page(language))?;
    }
    Ok(())
}

/// The web page in the language of the program, written anew: it always belongs to this version.
pub fn prepare(language: &str) -> io::Result<PathBuf> {
    let dirs = directories::BaseDirs::new().ok_or_else(|| io::Error::other("no home folder"))?;
    let folder = dirs.cache_dir().join("exoimageviewer").join("guide");
    write(&folder)?;
    let code = LANGUAGES.iter().find(|l| language.starts_with(l.code)).map_or("en", |l| l.code);
    Ok(folder.join(format!("{code}.html")))
}

fn page(language: &Language) -> String {
    let options = Options::ENABLE_TABLES;
    let events: Vec<Event> = Parser::new_ext(language.text, options).collect();
    let (body, headings) = render(&events);
    let title = headings.first().map(|h| h.text.clone()).unwrap_or_default();
    let menu: String = headings
        .iter()
        .filter(|h| h.level == HeadingLevel::H2)
        .map(|h| format!("<li><a href=\"#{}\">{}</a></li>\n", h.id, escape(&h.text)))
        .collect();
    let others: String = LANGUAGES
        .iter()
        .map(|l| match l.code == language.code {
            true => format!("<strong>{}</strong>\n", l.name),
            false => format!("<a href=\"{}.html\" lang=\"{}\">{}</a>\n", l.code, l.code, l.name),
        })
        .collect();
    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n\
         <link rel=\"stylesheet\" href=\"guide.css\">\n</head>\n<body>\n\
         <nav>\n<p class=\"languages\">{others}</p>\n<ul>\n{menu}</ul>\n</nav>\n<main>\n{body}</main>\n</body>\n</html>\n",
        language.code,
        escape(&title),
    )
}

struct Heading {
    level: HeadingLevel,
    id: String,
    text: String,
}

/// The same ids as GitHub gives, so links inside the text work in both places.
fn heading_id(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The text up to the end of the block that starts before `events`.
fn plain_text(events: &[Event], end: impl Fn(&TagEnd) -> bool) -> String {
    let inside = events.iter().take_while(|event| !matches!(event, Event::End(tag) if end(tag)));
    inside
        .filter_map(|event| match event {
            Event::Text(text) | Event::Code(text) => Some(CowStr::as_ref(text)),
            _ => None,
        })
        .collect()
}

/// Only what the guide uses: headings, paragraphs, lists, tables, code, pictures, links. HTML in the text is shown as text.
fn render(events: &[Event]) -> (String, Vec<Heading>) {
    let mut out = String::new();
    let mut headings = Vec::new();
    let mut alignments: Vec<Alignment> = Vec::new();
    let mut in_head = false;
    let mut in_picture = false;
    for (index, event) in events.iter().enumerate() {
        let rest = &events[index + 1..];
        match event {
            Event::End(TagEnd::Image) => in_picture = false,
            _ if in_picture => {}
            Event::Start(tag) => match tag {
                Tag::Paragraph => out.push_str("<p>"),
                Tag::Heading { level, .. } => {
                    let text = plain_text(rest, |end| matches!(end, TagEnd::Heading(_)));
                    let id = heading_id(&text);
                    out.push_str(&format!("<{level} id=\"{id}\">"));
                    headings.push(Heading { level: *level, id, text });
                }
                Tag::BlockQuote(_) => out.push_str("<blockquote>\n"),
                Tag::CodeBlock(_) => out.push_str("<pre><code>"),
                Tag::List(None) => out.push_str("<ul>\n"),
                Tag::List(Some(_)) => out.push_str("<ol>\n"),
                Tag::Item => out.push_str("<li>"),
                Tag::Table(columns) => {
                    alignments.clone_from(columns);
                    out.push_str("<div class=\"table\"><table>\n");
                }
                Tag::TableHead => {
                    in_head = true;
                    out.push_str("<thead><tr>");
                }
                Tag::TableRow => out.push_str("<tr>"),
                Tag::TableCell => out.push_str(if in_head { "<th>" } else { "<td>" }),
                Tag::Emphasis => out.push_str("<em>"),
                Tag::Strong => out.push_str("<strong>"),
                Tag::Link { dest_url, .. } => {
                    // Between the languages: the web page, not the source.
                    let address = match dest_url.strip_suffix(".md") {
                        Some(name) if !dest_url.contains('/') => format!("{name}.html"),
                        _ => dest_url.to_string(),
                    };
                    out.push_str(&format!("<a href=\"{}\">", escape(&address)));
                }
                Tag::Image { dest_url, .. } => {
                    let text = plain_text(rest, |end| matches!(end, TagEnd::Image));
                    out.push_str(&format!("<img src=\"{}\" alt=\"{}\">", escape(dest_url), escape(&text)));
                    in_picture = true;
                }
                _ => {}
            },
            Event::End(tag) => out.push_str(&match tag {
                TagEnd::Paragraph => "</p>\n".to_string(),
                TagEnd::Heading(level) => format!("</{level}>\n"),
                TagEnd::BlockQuote(_) => "</blockquote>\n".into(),
                TagEnd::CodeBlock => "</code></pre>\n".into(),
                TagEnd::List(false) => "</ul>\n".into(),
                TagEnd::List(true) => "</ol>\n".into(),
                TagEnd::Item => "</li>\n".into(),
                TagEnd::Table => "</tbody></table></div>\n".into(),
                TagEnd::TableHead => {
                    in_head = false;
                    "</tr></thead>\n<tbody>\n".into()
                }
                TagEnd::TableRow => "</tr>\n".into(),
                TagEnd::TableCell => if in_head { "</th>" } else { "</td>" }.into(),
                TagEnd::Emphasis => "</em>".into(),
                TagEnd::Strong => "</strong>".into(),
                TagEnd::Link => "</a>".into(),
                _ => String::new(),
            }),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => out.push_str(&escape(text)),
            Event::Code(text) => out.push_str(&format!("<code>{}</code>", escape(text))),
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out.push_str("<br>\n"),
            Event::Rule => out.push_str("<hr>\n"),
            _ => {}
        }
    }
    (out, headings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_becomes_a_page() {
        let text =
            "# A & B\n\nSee [there](#keys-and-mouse), [German](de.md) or `<x>`.\n\n## Keys and mouse\n\n\
                    | Key | What |\n|---|---|\n| **F1** | help |\n\n![A \"picture\"](pictures/a.webp)\n";
        let html = page(&Language {
            code: "en",
            name: "English",
            text: Box::leak(text.to_string().into_boxed_str()),
        });
        for part in [
            "<title>A &amp; B</title>",
            "<a href=\"#keys-and-mouse\">there</a>",
            "<a href=\"de.html\">German</a>",
            "<code>&lt;x&gt;</code>",
            "<h2 id=\"keys-and-mouse\">Keys and mouse</h2>",
            "<th>Key</th><th>What</th></tr></thead>",
            "<td><strong>F1</strong></td><td>help</td></tr>",
            "<img src=\"pictures/a.webp\" alt=\"A &quot;picture&quot;\">",
        ] {
            assert!(html.contains(part), "{part} is missing in\n{html}");
        }
    }

    /// Every link and picture is there, the languages have the same sections, and the web pages in the project are
    /// made from the present text (otherwise: `exoimageviewer --write-guide docs/guide`).
    #[test]
    fn guide_is_complete() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/guide");
        let mut sections = Vec::new();
        for language in &LANGUAGES {
            let events: Vec<Event> = Parser::new_ext(language.text, Options::ENABLE_TABLES).collect();
            let (_, headings) = render(&events);
            for event in &events {
                match event {
                    Event::Start(Tag::Image { dest_url, .. }) => {
                        let name = dest_url.strip_prefix("pictures/").unwrap();
                        assert!(PICTURES.iter().any(|(n, _)| *n == name), "{}: {name}", language.code);
                    }
                    Event::Start(Tag::Link { dest_url, .. }) if dest_url.starts_with('#') => {
                        let there = headings.iter().any(|h| h.id == dest_url[1..]);
                        assert!(there, "{}: {dest_url}", language.code);
                    }
                    Event::Html(html) | Event::InlineHtml(html) => panic!("{}: {html}", language.code),
                    _ => {}
                }
            }
            sections.push(headings.iter().map(|h| h.level).collect::<Vec<_>>());
            let written = std::fs::read_to_string(folder.join(format!("{}.html", language.code)));
            assert!(written.unwrap_or_default() == page(language), "{}.html is old", language.code);
        }
        assert!(sections.windows(2).all(|pair| pair[0] == pair[1]), "{sections:?}");
    }

    /// The pages that are only on GitHub: every file and every heading that they point to is there, and there are three languages.
    #[test]
    fn the_other_pages_lead_somewhere() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |file: &Path| {
            std::fs::read_to_string(file).unwrap_or_else(|err| panic!("{}: {err}", file.display()))
        };
        let pages = ["README{}.md", "docs/plugins{}.md", "docs/skins{}.md", "docs/developer/{}.md"];
        for page in pages {
            let names = match page.contains("/{}") {
                true => ["en", "hu", "de"],
                false => ["", ".hu", ".de"],
            };
            let sections = names.map(|name| {
                let file = project.join(page.replace("{}", name));
                let text = read(&file);
                for event in Parser::new_ext(&text, Options::ENABLE_TABLES) {
                    let (Event::Start(Tag::Link { dest_url, .. })
                    | Event::Start(Tag::Image { dest_url, .. })) = event
                    else {
                        continue;
                    };
                    if dest_url.contains("://") {
                        continue;
                    }
                    let (place, heading) = dest_url.split_once('#').unwrap_or((&dest_url, ""));
                    let there =
                        if place.is_empty() { file.clone() } else { file.parent().unwrap().join(place) };
                    assert!(there.exists(), "{}: {dest_url}", file.display());
                    if !heading.is_empty() {
                        let text = read(&there);
                        let events: Vec<Event> = Parser::new_ext(&text, Options::ENABLE_TABLES).collect();
                        let found = render(&events).1.iter().any(|h| h.id == heading);
                        assert!(found, "{}: {dest_url}", file.display());
                    }
                }
                let events: Vec<Event> = Parser::new_ext(&text, Options::ENABLE_TABLES).collect();
                render(&events).1.iter().map(|h| h.level).collect::<Vec<_>>()
            });
            assert!(sections.windows(2).all(|pair| pair[0] == pair[1]), "{page}: {sections:?}");
        }
    }
}
