// MOBI, the older books of the Kindle: a database whose records are one long HTML text, packed in pieces, and its pictures.
// Newer files (AZW3) usually have such a text in them, too. Locked books cannot be opened.

use std::collections::HashMap;

use document_host::Refusal;

use crate::book::Book;
use crate::layout::{Files, Part};

/// The text of a book is not larger.
const LARGEST: usize = 64 << 20;

pub fn is_mobi(data: &[u8]) -> bool {
    data.get(60..68) == Some(b"BOOKMOBI")
}

fn number(data: &[u8], at: usize, bytes: usize) -> Option<usize> {
    Some(data.get(at..at.checked_add(bytes)?)?.iter().fold(0, |value, byte| value << 8 | usize::from(*byte)))
}

/// The pictures by their numbers ("recindex:00001").
struct Pictures(HashMap<String, Vec<u8>>);

impl Files for Pictures {
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        self.0.get(name).cloned()
    }
}

pub fn open(data: &[u8]) -> Result<Book, Refusal> {
    let count = number(data, 76, 2).ok_or(Refusal::Damaged)?;
    let starts: Vec<usize> = (0..count).map_while(|index| number(data, 78 + index * 8, 4)).collect();
    let record = |index: usize| {
        let from = *starts.get(index)?;
        data.get(from..starts.get(index + 1).copied().unwrap_or(data.len()))
    };
    let head = record(0).ok_or(Refusal::Damaged)?;
    let field = |at, bytes| number(head, at, bytes);
    let (packing, pieces) = (field(0, 2).ok_or(Refusal::Damaged)?, field(8, 2).ok_or(Refusal::Damaged)?);
    if field(12, 2) != Some(0) {
        return Err(Refusal::Encryption);
    }
    // (17480: the packing of a few large dictionaries, which nobody looks at here.)
    if !matches!(packing, 1 | 2) || field(16, 4) != Some(0x4D4F_4249) {
        return Err(Refusal::Damaged);
    }
    let long = field(20, 4).unwrap_or(0);
    // What is appended to each piece: entries with their length at the end, and the rest of a letter.
    let extra = if long >= 0xE4 { field(0xF2, 2).unwrap_or(0) } else { 0 };
    let mut text = Vec::new();
    for index in 1..=pieces {
        let Some(piece) = record(index) else { break };
        let piece = without_extra(piece, extra);
        if packing == 2 {
            unpack(piece, &mut text);
        } else {
            text.extend_from_slice(piece);
        }
        if text.len() > LARGEST {
            return Err(Refusal::TooLarge);
        }
    }
    let text = if field(28, 4) == Some(65001) {
        String::from_utf8_lossy(&text).into_owned()
    } else {
        encoding_rs::WINDOWS_1252.decode(&text).0.into_owned()
    };
    if text.trim().is_empty() {
        return Err(Refusal::Damaged);
    }
    let first = field(108, 4).unwrap_or(0);
    let is_picture = |data: &[u8]| {
        data.starts_with(&[0xFF, 0xD8])
            || data.starts_with(b"\x89PNG")
            || data.starts_with(b"GIF8")
            || data.starts_with(b"BM")
    };
    let pictures = (first..count)
        .filter(|_| first > 0)
        .filter_map(|index| Some((index, record(index).filter(|data| is_picture(data))?)))
        .map(|(index, data)| (format!("picture-{}", index - first + 1), data.to_vec()))
        .collect();
    let title = field(84, 4).zip(field(88, 4)).and_then(|(at, length)| head.get(at..at.checked_add(length)?));
    let title = title.map(|title| String::from_utf8_lossy(title).into_owned()).unwrap_or_default();
    Ok(Book::with_files(chapters(&text), Box::new(Pictures(pictures)))?.named(title, String::new()))
}

/// The text is cut where the book begins a new page.
fn chapters(text: &str) -> Vec<Part> {
    let text = with_pictures(text);
    let look = "<style>body{font-family:serif;font-size:17px;line-height:1.5;margin:0}img{max-width:100%;max-height:1000px}</style>";
    let mut parts: Vec<Part> = Vec::new();
    for chapter in text.split("<mbp:pagebreak") {
        // (The rest of the mark itself: " />" and an end that some have.)
        let chapter =
            if parts.is_empty() { chapter } else { chapter.split_once('>').map_or("", |(_, rest)| rest) };
        let bare = chapter.trim_start_matches("</mbp:pagebreak>").trim();
        if !bare.is_empty() {
            parts.push(Part::flow(format!("<!DOCTYPE html><meta charset=\"utf-8\">{look}{bare}")));
        }
    }
    parts
}

/// `<img recindex="00003">` gets the name of its picture.
fn with_pictures(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(place) = rest.find("recindex=") {
        out.push_str(&rest[..place]);
        rest = &rest[place + 9..];
        let digits: String =
            rest.chars().skip_while(|c| matches!(c, '"' | '\'')).take_while(char::is_ascii_digit).collect();
        let quotes = rest.len() - rest.trim_start_matches(['"', '\'']).len();
        rest = &rest[quotes + digits.len()..];
        rest = rest.trim_start_matches(['"', '\'']);
        out.push_str(&format!("src=\"picture-{}\"", digits.parse::<usize>().unwrap_or(0)));
    }
    out + rest
}

fn without_extra(mut piece: &[u8], extra: usize) -> &[u8] {
    for _ in 0..(extra >> 1).count_ones() {
        // The length: seven bits in each byte, read from the end; it counts itself.
        let mut length = 0;
        for (place, byte) in piece.iter().rev().take(4).enumerate() {
            length |= usize::from(byte & 0x7F) << (7 * place);
            if byte & 0x80 != 0 {
                break;
            }
        }
        piece = &piece[..piece.len().saturating_sub(length)];
    }
    if extra & 1 != 0 {
        let more = piece.last().map_or(0, |byte| usize::from(byte & 3) + 1);
        piece = &piece[..piece.len().saturating_sub(more)];
    }
    piece
}

/// The packing of the old Palm books.
fn unpack(piece: &[u8], out: &mut Vec<u8>) {
    let mut at = 0;
    while let Some(&byte) = piece.get(at) {
        at += 1;
        match byte {
            0 | 0x09..=0x7F => out.push(byte),
            1..=8 => {
                let end = (at + usize::from(byte)).min(piece.len());
                out.extend_from_slice(&piece[at..end]);
                at = end;
            }
            0x80..=0xBF => {
                let Some(&next) = piece.get(at) else { return };
                at += 1;
                let pair = usize::from(byte) << 8 | usize::from(next);
                let (back, length) = ((pair >> 3) & 0x7FF, (pair & 7) + 3);
                if back == 0 || back > out.len() {
                    continue;
                }
                for _ in 0..length {
                    out.push(out[out.len() - back]);
                }
            }
            0xC0.. => out.extend([b' ', byte ^ 0x80]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document_host::Document;

    fn file(pieces: &[&[u8]], packing: u16, locked: bool) -> Vec<u8> {
        let mut head = vec![0; 300];
        head[..2].copy_from_slice(&packing.to_be_bytes());
        head[8..10].copy_from_slice(&(pieces.len() as u16).to_be_bytes());
        head[13] = u8::from(locked);
        head[16..20].copy_from_slice(b"MOBI");
        head[20..24].copy_from_slice(&232u32.to_be_bytes());
        head[28..32].copy_from_slice(&65001u32.to_be_bytes());
        head[84..88].copy_from_slice(&290u32.to_be_bytes());
        head[88..92].copy_from_slice(&5u32.to_be_bytes());
        head[290..295].copy_from_slice(b"A Lak");
        let mut data = vec![0; 60];
        data.extend(b"BOOKMOBI");
        data.resize(76, 0);
        data.extend((pieces.len() as u16 + 1).to_be_bytes());
        let mut at = data.len() + (pieces.len() + 1) * 8;
        for record in std::iter::once(&head[..]).chain(pieces.iter().copied()) {
            data.extend((at as u32).to_be_bytes());
            data.extend([0; 4]);
            at += record.len();
        }
        data.extend(&head);
        pieces.iter().for_each(|piece| data.extend(*piece));
        data
    }

    #[test]
    fn a_book_is_read_and_cut_into_its_chapters() {
        let data = file(
            &["<html><body><p>Első</p><mbp:pag".as_bytes(), b"ebreak/><p>Two</p></body></html>"],
            1,
            false,
        );
        assert!(is_mobi(&data));
        let book = open(&data).unwrap();
        assert_eq!((book.text(0).as_deref(), book.text(1).as_deref()), (Some("Első"), Some("Two")));
        assert_eq!(book.info().title, "A Lak");
        assert_eq!(open(&file(&[b"<p>x</p>"], 1, true)).err(), Some(Refusal::Encryption));
        for end in 0..data.len() {
            let _ = open(&data[..end]).is_ok();
        }
    }

    #[test]
    fn pieces_are_unpacked() {
        let mut out = Vec::new();
        // "abcabcabc" as three letters and a copy of six from three back, a space before "x", two bytes as they are.
        unpack(&[b'a', b'b', b'c', 0x80, 3 << 3 | 3, b'x' ^ 0x80, 2, 0xC5, 0x91], &mut out);
        assert_eq!(String::from_utf8(out).unwrap(), "abcabcabc xő");
        assert_eq!(without_extra(&[1, 2, 3, 9, 0x82], 2), [1, 2, 3]);
        assert_eq!(without_extra(&[1, 2, 3, 0], 1), [1, 2, 3]);
    }

    #[test]
    fn pictures_get_their_names() {
        assert_eq!(with_pictures("<img recindex=\"00012\" a> ő"), "<img src=\"picture-12\" a> ő");
        assert_eq!(with_pictures("<img recindex="), "<img src=\"picture-0\"");
    }
}
