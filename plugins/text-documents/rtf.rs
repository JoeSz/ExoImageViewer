// Rich text (RTF) as HTML: paragraphs, bold, italic, underlined, size and colour of letters, and simple tables.

use crate::escape;

/// Deeper groups are no document.
const DEEPEST: usize = 500;

#[derive(Clone, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    underlined: bool,
    /// In half points.
    size: i32,
    color: usize,
    /// Inside a group that is not text of the document (fonts, pictures ...).
    hidden: bool,
    /// Bytes that stand for one letter after `\u`.
    skip: i32,
}

struct Writer {
    out: String,
    line: String,
    cells: Vec<String>,
    colors: Vec<String>,
}

impl Writer {
    fn letters(&mut self, text: &str, look: &Look) {
        if look.hidden || text.is_empty() {
            return;
        }
        let mut css = String::new();
        if look.size != 24 {
            css.push_str(&format!("font-size:{}pt;", f64::from(look.size.clamp(8, 144)) / 2.0));
        }
        if let Some(color) = self.colors.get(look.color).filter(|color| !color.is_empty()) {
            css.push_str(&format!("color:{color};"));
        }
        let (mut before, mut after) = (String::new(), String::new());
        let mut around = |on: bool, tag: &str| {
            if on {
                before.push_str(&format!("<{tag}>"));
                after.insert_str(0, &format!("</{tag}>"));
            }
        };
        around(look.bold, "b");
        around(look.italic, "i");
        around(look.underlined, "u");
        if css.is_empty() {
            self.line.push_str(&format!("{before}{}{after}", escape(text)));
        } else {
            self.line.push_str(&format!("<span style=\"{css}\">{before}{}{after}</span>", escape(text)));
        }
    }

    fn paragraph(&mut self) {
        let line = std::mem::take(&mut self.line);
        self.out.push_str(&format!("<p>{}</p>", if line.is_empty() { "<br>" } else { &line }));
    }
}

pub fn to_html(data: &[u8]) -> String {
    let mut look =
        Look { bold: false, italic: false, underlined: false, size: 24, color: 0, hidden: false, skip: 1 };
    let mut before: Vec<Look> = Vec::new();
    let mut writer =
        Writer { out: String::new(), line: String::new(), cells: Vec::new(), colors: vec![String::new()] };
    let mut encoding = encoding_rs::WINDOWS_1252;
    // Bytes of the old alphabet, and letters that are left out after a `\u`.
    let mut bytes: Vec<u8> = Vec::new();
    let mut left_out = 0;
    let mut color: Option<[u8; 3]> = None;
    let mut in_colors = false;
    let mut at = 0;
    let mut high: Option<u16> = None;
    while at < data.len() {
        let byte = data[at];
        at += 1;
        if byte != b'\\' && !matches!(byte, b'{' | b'}' | b'\r' | b'\n') {
            if in_colors && byte == b';' {
                let color = color.take().map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"));
                // (The first, empty one is already there.)
                if color.is_some() || writer.colors.len() > 1 {
                    writer.colors.push(color.unwrap_or_default());
                }
            } else if left_out > 0 {
                left_out -= 1;
            } else {
                bytes.push(byte);
            }
            continue;
        }
        if byte == b'\\' && data.get(at) == Some(&b'\'') {
            let code = data.get(at + 1..at + 3).and_then(|code| std::str::from_utf8(code).ok());
            at = (at + 3).min(data.len());
            if left_out > 0 {
                left_out -= 1;
            } else if let Some(byte) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
                bytes.push(byte);
            }
            continue;
        }
        // Everything else ends a run of letters.
        if !bytes.is_empty() {
            let text = encoding.decode_without_bom_handling(&bytes).0.into_owned();
            writer.letters(&text, &look);
            bytes.clear();
        }
        match byte {
            b'{' => {
                if before.len() > DEEPEST {
                    break;
                }
                before.push(look.clone());
                left_out = 0;
            }
            b'}' => {
                if let Some(old) = before.pop() {
                    look = old;
                }
                in_colors = false;
                left_out = 0;
            }
            b'\\' => {
                let Some(&next) = data.get(at) else { break };
                if !next.is_ascii_alphabetic() {
                    at += 1;
                    match next {
                        b'\\' | b'{' | b'}' => bytes.push(next),
                        b'~' => writer.letters("\u{a0}", &look),
                        b'_' => writer.letters("\u{2011}", &look),
                        b'\n' | b'\r' if !look.hidden => writer.paragraph(),
                        // A group for programs that know it: not text.
                        b'*' => look.hidden = true,
                        _ => {}
                    }
                    continue;
                }
                let start = at;
                while data.get(at).is_some_and(u8::is_ascii_alphabetic) {
                    at += 1;
                }
                let word = std::str::from_utf8(&data[start..at]).unwrap_or_default();
                let number = at;
                if data.get(at) == Some(&b'-') {
                    at += 1;
                }
                while data.get(at).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                }
                let value: Option<i32> =
                    std::str::from_utf8(&data[number..at]).ok().and_then(|n| n.parse().ok());
                if data.get(at) == Some(&b' ') {
                    at += 1;
                }
                let on = value != Some(0);
                match word {
                    "fonttbl" | "stylesheet" | "info" | "pict" | "object" | "header" | "footer"
                    | "headerl" | "headerr" | "headerf" | "footerl" | "footerr" | "footerf" | "footnote"
                    | "themedata" | "listtable" | "listoverridetable" | "generator" | "datastore"
                    | "fldinst" | "xmlnstbl" | "nonshppict" => {
                        look.hidden = true;
                    }
                    "colortbl" => (look.hidden, in_colors) = (true, true),
                    "red" | "green" | "blue" if in_colors => {
                        let place =
                            ["red", "green", "blue"].iter().position(|name| *name == word).unwrap_or(0);
                        color.get_or_insert([0; 3])[place] = value.unwrap_or(0).clamp(0, 255) as u8;
                    }
                    "ansicpg" => {
                        encoding = match value {
                            Some(1250) => encoding_rs::WINDOWS_1250,
                            Some(1251) => encoding_rs::WINDOWS_1251,
                            Some(1253) => encoding_rs::WINDOWS_1253,
                            Some(1254) => encoding_rs::WINDOWS_1254,
                            Some(65001) => encoding_rs::UTF_8,
                            _ => encoding_rs::WINDOWS_1252,
                        };
                    }
                    "b" => look.bold = on,
                    "i" => look.italic = on,
                    "ul" => look.underlined = on,
                    "ulnone" => look.underlined = false,
                    "fs" => look.size = value.unwrap_or(24),
                    "cf" => look.color = value.unwrap_or(0).max(0) as usize,
                    "plain" => {
                        let (hidden, skip) = (look.hidden, look.skip);
                        look = Look {
                            bold: false,
                            italic: false,
                            underlined: false,
                            size: 24,
                            color: 0,
                            hidden,
                            skip,
                        };
                    }
                    "uc" => look.skip = value.unwrap_or(1).clamp(0, 8),
                    "u" => {
                        // (Written as a signed number of 16 bits; two of them for a rare letter.)
                        let unit = value.unwrap_or(0) as u16;
                        let units = match high.take() {
                            Some(high) => vec![high, unit],
                            None if (0xD800..0xDC00).contains(&unit) => {
                                high = Some(unit);
                                Vec::new()
                            }
                            None => vec![unit],
                        };
                        writer.letters(&String::from_utf16_lossy(&units), &look);
                        left_out = look.skip;
                    }
                    _ if look.hidden => {}
                    "par" | "sect" | "page" => writer.paragraph(),
                    "line" => writer.line.push_str("<br>"),
                    "tab" => writer.line.push_str("\u{a0}\u{a0}\u{a0} "),
                    "emdash" => writer.letters("—", &look),
                    "endash" => writer.letters("–", &look),
                    "lquote" => writer.letters("‘", &look),
                    "rquote" => writer.letters("’", &look),
                    "ldblquote" => writer.letters("“", &look),
                    "rdblquote" => writer.letters("”", &look),
                    "bullet" => writer.letters("•", &look),
                    "cell" => {
                        let cell = std::mem::take(&mut writer.line);
                        writer.cells.push(format!("<td>{cell}</td>"));
                    }
                    "row" => {
                        let row = std::mem::take(&mut writer.cells).concat();
                        // Rows that follow each other are one table.
                        match writer.out.strip_suffix("</table>") {
                            Some(table) => writer.out.truncate(table.len()),
                            None => writer.out.push_str("<table>"),
                        }
                        writer.out.push_str(&format!("<tr>{row}</tr></table>"));
                    }
                    "bin" => at = at.saturating_add(value.unwrap_or(0).max(0) as usize).min(data.len()),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if !bytes.is_empty() {
        let text = encoding.decode_without_bom_handling(&bytes).0.into_owned();
        writer.letters(&text, &look);
    }
    if !writer.line.is_empty() {
        writer.paragraph();
    }
    writer.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_looks() {
        let rtf = br"{\rtf1\ansi\ansicpg1250{\fonttbl{\f0 Arial;}}{\colortbl;\red255\green0\blue0;}{\*\generator X;}
\f0 \'e1rv\'edz \b f\'e9l\b0  {\i d\u337 ?lt} \cf1 red\cf0\par
\uc1\u-10179 ?\u-8704 ? <x> \{y\}\par}";
        let html = to_html(rtf);
        assert_eq!(
            html,
            "<p>árvíz <b>fél</b> <i>d</i><i>ő</i><i>lt</i> <span style=\"color:#ff0000;\">red</span></p><p>😀 &lt;x&gt; {y}</p>"
        );
    }

    #[test]
    fn rows_become_a_table() {
        let html = to_html(br"{\rtf1 \trowd a\cell b\cell\row \trowd c\cell d\cell\row after\par}");
        assert_eq!(
            html,
            "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table><p>after</p>"
        );
    }

    #[test]
    fn a_cut_off_file_does_no_harm() {
        let rtf = br"{\rtf1{\pict\bin5 xxxxx}\u1234 ?a\'e1\b}";
        for end in 0..rtf.len() {
            let _ = to_html(&rtf[..end]);
        }
        assert_eq!(to_html(&b"{".repeat(100_000)), "");
        assert_eq!(to_html(br"{\rtf1 \bin99999999999 x"), "<p>x</p>");
    }
}
