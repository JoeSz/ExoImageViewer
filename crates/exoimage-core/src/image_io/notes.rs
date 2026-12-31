// What people write about a photo: title, description, tags, rating, author, copyright. Programs keep them in
// different places (XMP, IPTC, EXIF, and KDE beside the file in extended attributes), so they are read from all of
// them and written to all of them. The pixels are not touched and nothing else in the file is changed.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use exif::{Context, Exif, In, Tag, Value};
use img_parts::jpeg::{markers, Jpeg, JpegSegment};
use img_parts::png::{Png, PngChunk};
use img_parts::riff::{RiffChunk, RiffContent};
use img_parts::webp::{WebP, CHUNK_XMP};
use img_parts::{Bytes, ImageEXIF};

use super::exif_write::{
    Field, Tiff, TAG_ARTIST, TAG_COPYRIGHT, TAG_DESCRIPTION, TAG_IPTC, TAG_PHOTOSHOP, TAG_RATING,
    TAG_RATING_PERCENT, TAG_XMP, TAG_XP_AUTHOR, TAG_XP_KEYWORDS, TAG_XP_TITLE,
};
use super::iptc::{self, Iptc};
use super::meta_edit::{MetaError, MPF_HEAD, XMP_HEAD};
use super::xmp::{self, Value as X};
use super::{read_exif, special_format, write_atomic, SaveError};

/// What is read is small; the limit is for files made to fill the memory.
const LARGEST: u64 = 16 << 20;
const PHOTOSHOP_HEAD: &[u8] = b"Photoshop 3.0\0";
const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";
const PNG_XMP: &str = "XML:com.adobe.xmp";
/// Tags written by a program that looks at pictures stand below this one.
const AI: &str = "AI/";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notes {
    pub title: String,
    pub description: String,
    /// Other texts in the file (the comment fields of cameras, Windows and old programs); only shown.
    pub comment: String,
    /// "dog", "Places/Hungary/Budapest", "AI/dog".
    pub tags: Vec<String>,
    /// 0 (none) to 5.
    pub rating: u8,
    pub artist: String,
    pub copyright: String,
}

/// What changes; None: stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotesEdit {
    pub title: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    pub rating: Option<u8>,
    pub artist: Option<String>,
    pub copyright: Option<String>,
}

impl NotesEdit {
    pub fn between(old: &Notes, new: &Notes) -> NotesEdit {
        fn other<T: Clone + PartialEq>(old: &T, new: &T) -> Option<T> {
            (old != new).then(|| new.clone())
        }
        NotesEdit {
            title: other(&old.title, &new.title),
            description: other(&old.description, &new.description),
            tags: other(&old.tags, &new.tags),
            rating: other(&old.rating, &new.rating),
            artist: other(&old.artist, &new.artist),
            copyright: other(&old.copyright, &new.copyright),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == NotesEdit::default()
    }

    /// Nothing is written, only taken away.
    fn only_removes(&self) -> bool {
        let texts = [&self.title, &self.description, &self.artist, &self.copyright];
        texts.into_iter().flatten().all(String::is_empty)
            && self.tags.as_ref().is_none_or(Vec::is_empty)
            && self.rating.unwrap_or(0) == 0
    }
}

pub fn is_ai_tag(tag: &str) -> bool {
    tag.starts_with(AI)
}

/// "dog" for "AI/dog" and "Animals/dog": for the fields that know no levels.
fn leaf(tag: &str) -> &str {
    tag.rsplit('/').next().unwrap_or(tag)
}

/// As shown: only what a program has found goes without its first level.
pub fn shown_tag(tag: &str) -> &str {
    tag.strip_prefix(AI).unwrap_or(tag)
}

/// A typed tag without what the fields cannot hold (a comma parts the tags of KDE, a semicolon those of Windows).
pub fn clean_tag(typed: &str) -> String {
    let levels = typed.split(['/', '|']).map(|level| {
        let level = level.replace([',', ';'], " ").replace(char::is_control, " ");
        level.split_whitespace().collect::<Vec<_>>().join(" ")
    });
    levels.filter(|level| !level.is_empty()).collect::<Vec<_>>().join("/")
}

/// Where the notes of a file can be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Into the file (and beside it for KDE).
    File,
    /// Only beside the file, as KDE does.
    Beside,
    Nowhere,
}

pub fn place(path: &Path) -> Place {
    let beside = if cfg!(target_os = "linux") { Place::Beside } else { Place::Nowhere };
    let mut head = Vec::new();
    let read = super::opened::open(path).and_then(|file| file.take(16).read_to_end(&mut head));
    let ordinary = read.is_ok() && matches!(special_format(path), Ok(None));
    if ordinary && kind(&head, path).is_some() {
        Place::File
    } else {
        beside
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Jpeg,
    Png,
    Webp,
    Tiff,
}

fn kind(head: &[u8], path: &Path) -> Option<Kind> {
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Kind::Jpeg)
    } else if head.starts_with(PNG_START) {
        Some(Kind::Png)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Some(Kind::Webp)
    } else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        // The raw files of many cameras begin the same way; those are never changed.
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        matches!(ending.as_str(), "tif" | "tiff").then_some(Kind::Tiff)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

/// The blocks of a file that hold notes, besides EXIF.
#[derive(Debug, Default, PartialEq)]
struct Blocks {
    xmp: Option<Vec<u8>>,
    iptc: Option<Vec<u8>>,
    /// PNG: name and text ("Title", "Description" ...).
    texts: Vec<(String, String)>,
    comments: Vec<String>,
}

/// Reads only the parts in question, not the picture.
fn blocks(path: &Path) -> Option<Blocks> {
    let mut file = BufReader::new(super::opened::open(path).ok()?);
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    let mut blocks = Blocks::default();
    // (What was found before a damaged place is still shown.)
    let _ = match &head {
        [0xFF, 0xD8, 0xFF, ..] => jpeg_blocks(&mut file, &mut blocks),
        [0x89, b'P', b'N', b'G', ..] => png_blocks(&mut file, &mut blocks),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => webp_blocks(&mut file, &mut blocks),
        // Also most of the raw files.
        [b'I', b'I', b'*', 0, ..] | [b'M', b'M', 0, b'*', ..] => tiff_blocks(&mut file, &mut blocks),
        _ if layered::psd::is_psd(&head) => super::layers::notes(path).map(|notes| {
            (blocks.xmp, blocks.iptc) = (notes.xmp, notes.iptc);
        }),
        _ if super::heic::kind(&head).is_some() => {
            (blocks.xmp, blocks.iptc) = super::heic::notes(path);
            Some(())
        }
        _ => None,
    };
    Some(blocks)
}

fn part(file: &mut impl Read, len: u64) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let read = file.take(len.min(LARGEST)).read_to_end(&mut data).ok()?;
    (read as u64 == len).then_some(data)
}

fn jpeg_blocks(file: &mut BufReader<impl Read + Seek>, blocks: &mut Blocks) -> Option<()> {
    file.seek(SeekFrom::Start(2)).ok()?;
    let mut photoshop = Vec::new();
    let mut head = [0; 4];
    while file.read_exact(&mut head).is_ok() && head[0] == 0xFF && head[1] != markers::SOS {
        let len = u64::from(u16::from_be_bytes([head[2], head[3]]).checked_sub(2)?);
        if !matches!(head[1], markers::APP1 | markers::APP13 | markers::COM) {
            file.seek_relative(len as i64).ok()?;
            continue;
        }
        let data = part(file, len)?;
        if head[1] == markers::COM {
            let text = match String::from_utf8(data) {
                Ok(text) => text,
                // Old programs: one byte per letter.
                Err(err) => err.into_bytes().into_iter().map(char::from).collect(),
            };
            let text = text.trim_matches(['\0', ' ', '\r', '\n']).to_string();
            if !text.is_empty() && blocks.comments.len() < 20 {
                blocks.comments.push(text);
            }
        } else if let Some(text) = data.strip_prefix(XMP_HEAD) {
            blocks.xmp.get_or_insert_with(|| text.to_vec());
        } else if let Some(more) = data.strip_prefix(PHOTOSHOP_HEAD) {
            photoshop.extend_from_slice(more);
        }
    }
    blocks.iptc = iptc::in_photoshop(&photoshop);
    Some(())
}

fn png_blocks(file: &mut BufReader<impl Read + Seek>, blocks: &mut Blocks) -> Option<()> {
    file.seek(SeekFrom::Start(8)).ok()?;
    let mut head = [0; 8];
    while file.read_exact(&mut head).is_ok() {
        let len = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let kind = [head[4], head[5], head[6], head[7]];
        if matches!(&kind, b"tEXt" | b"zTXt" | b"iTXt") && len <= LARGEST {
            let data = part(file, len)?;
            match png_text(&kind, &data) {
                Some((name, text)) if name == PNG_XMP => {
                    blocks.xmp.get_or_insert(text.into_bytes());
                }
                Some(text) if blocks.texts.len() < 100 => blocks.texts.push(text),
                _ => {}
            }
            file.seek_relative(4).ok()?;
        } else {
            // (The checksum is 4 bytes.)
            file.seek_relative(len as i64 + 4).ok()?;
        }
    }
    Some(())
}

/// Name and text of a text block.
fn png_text(kind: &[u8; 4], contents: &[u8]) -> Option<(String, String)> {
    let end = contents.iter().position(|b| *b == 0)?;
    let (name, rest) = (&contents[..end], &contents[end + 1..]);
    let name: String = name.iter().copied().map(char::from).collect();
    let unpacked = |data: &[u8]| {
        let mut text = Vec::new();
        flate2::read::ZlibDecoder::new(data).take(LARGEST).read_to_end(&mut text).ok().map(|_| text)
    };
    let text = match kind {
        b"iTXt" => {
            // compressed?, method, language 0, translated name 0, text
            let after = rest.get(2..)?;
            let language = after.iter().position(|b| *b == 0)?;
            let translated = after[language + 1..].iter().position(|b| *b == 0)?;
            let text = &after[language + 1 + translated + 1..];
            let text = if rest[0] == 0 { text.to_vec() } else { unpacked(text)? };
            String::from_utf8(text).ok()?
        }
        b"zTXt" => unpacked(rest.get(1..)?)?.into_iter().map(char::from).collect(),
        _ => match std::str::from_utf8(rest) {
            // (Against the standard, but many programs do it.)
            Ok(text) => text.to_string(),
            Err(_) => rest.iter().copied().map(char::from).collect(),
        },
    };
    Some((name, text))
}

fn webp_blocks(file: &mut BufReader<impl Read + Seek>, blocks: &mut Blocks) -> Option<()> {
    let mut head = [0; 8];
    while file.read_exact(&mut head).is_ok() {
        let len = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
        if head.starts_with(&CHUNK_XMP) {
            blocks.xmp = part(file, len);
            return Some(());
        }
        file.seek_relative((len + len % 2) as i64).ok()?;
    }
    Some(())
}

/// The fields of the first list that hold a whole block.
fn tiff_blocks(file: &mut BufReader<impl Read + Seek>, blocks: &mut Blocks) -> Option<()> {
    file.seek(SeekFrom::Start(0)).ok()?;
    let start = part(file, 8)?;
    let big = start[0] == b'M';
    let number = |bytes: &[u8]| {
        let digits = bytes.iter().map(|b| u64::from(*b));
        let add = |sum, digit| sum << 8 | digit;
        if big {
            digits.fold(0, add)
        } else {
            digits.rev().fold(0, add)
        }
    };
    file.seek(SeekFrom::Start(number(&start[4..8]))).ok()?;
    let count = number(&part(file, 2)?);
    let list = part(file, count * 12)?;
    for entry in list.as_chunks::<12>().0 {
        let tag = number(&entry[..2]) as u16;
        if !matches!(tag, TAG_XMP | TAG_IPTC | TAG_PHOTOSHOP) {
            continue;
        }
        let size = if number(&entry[2..4]) == 4 { 4 } else { 1 };
        let (len, at) = (number(&entry[4..8]) * size, number(&entry[8..12]));
        if len <= 4 || len > LARGEST {
            continue;
        }
        file.seek(SeekFrom::Start(at)).ok()?;
        let Some(data) = part(file, len) else { continue };
        match tag {
            TAG_XMP => blocks.xmp = Some(data),
            TAG_IPTC => blocks.iptc = Some(data),
            _ => blocks.iptc = blocks.iptc.take().or_else(|| iptc::in_photoshop(&data)),
        }
    }
    Some(())
}

/// Everything written about a picture. Empty for a file without any of it, or one that cannot be read.
pub fn read_notes(path: &Path) -> Notes {
    let blocks = blocks(path).unwrap_or_default();
    let exif = read_exif(path);
    let xmp = blocks.xmp.as_deref().and_then(xmp::text).and_then(|t| roxmltree::Document::parse(t).ok());
    let iptc = blocks.iptc.as_deref().and_then(Iptc::parse).unwrap_or_default();
    let from_xmp = |property| xmp.as_ref().map(|doc| xmp::values(doc, property)).unwrap_or_default();
    let from_exif = |tag: u16| exif.as_ref().and_then(|exif| exif_text(exif, Tag(Context::Tiff, tag)));
    let from_png = |name: &str| blocks.texts.iter().find(|(n, _)| n == name).map(|(_, text)| text.clone());
    let first = |all: Vec<Option<String>>| {
        let mut texts = all.into_iter().flatten().map(|text| text.trim().replace("\r\n", "\n"));
        texts.find(|text| !text.is_empty()).unwrap_or_default()
    };
    let joined = |texts: Vec<String>| (!texts.is_empty()).then(|| texts.join("; "));

    let description = first(vec![
        from_xmp(&xmp::DESCRIPTION).into_iter().next(),
        iptc.texts(iptc::CAPTION).into_iter().next(),
        from_exif(TAG_DESCRIPTION),
        from_png("Description"),
        beside::text(path, beside::COMMENT),
    ]);
    let mut comments =
        vec![exif.as_ref().and_then(user_comment), from_exif(TAG_XP_COMMENT), from_png("Comment")];
    // (Windows' "Subject".)
    comments.push(from_exif(TAG_XP_SUBJECT));
    comments.extend(blocks.comments.iter().cloned().map(Some));
    let mut comment: Vec<String> = Vec::new();
    for text in comments.into_iter().flatten().map(|text| text.trim().to_string()) {
        if !text.is_empty() && text != description && !comment.contains(&text) {
            comment.push(text);
        }
    }

    let split = |text: Option<String>, sep: char| -> Vec<String> {
        text.iter().flat_map(|text| text.split(sep)).map(|tag| tag.trim().to_string()).collect()
    };
    let mut leveled = from_xmp(&xmp::TAGS_LIST);
    leveled.extend(from_xmp(&xmp::HIERARCHICAL).into_iter().map(|tag| tag.replace('|', "/")));
    // KDE gets the tags found by a program as plain words, so a plain one there does not say whose it is.
    let kde_tags = split(beside::text(path, beside::TAGS), ',');
    let (kde_leveled, kde_flat): (Vec<_>, Vec<_>) =
        kde_tags.into_iter().partition(|tag| leveled.is_empty() || tag.contains('/'));
    leveled.extend(kde_leveled);
    let mut flat = from_xmp(&xmp::SUBJECT);
    flat.extend(kde_flat);
    flat.extend(iptc.texts(iptc::KEYWORDS));
    flat.extend(split(from_exif(TAG_XP_KEYWORDS), ';'));

    let stars = |text: Option<String>| text.and_then(|text| text.trim().parse::<f64>().ok());
    let kde = stars(beside::text(path, beside::RATING)).map(|half| (half / 2.0).ceil());
    let ratings = [
        stars(from_xmp(&xmp::RATING).into_iter().next()),
        exif.as_ref().and_then(|exif| {
            let field = exif.get_field(Tag(Context::Tiff, TAG_RATING), In::PRIMARY)?;
            field.value.get_uint(0).map(f64::from)
        }),
        kde,
    ];
    Notes {
        title: first(vec![
            from_xmp(&xmp::TITLE).into_iter().next(),
            iptc.texts(iptc::TITLE).into_iter().next(),
            from_exif(TAG_XP_TITLE),
            from_png("Title"),
        ]),
        description,
        comment: comment.join("\n"),
        tags: merged(leveled, flat),
        rating: ratings
            .into_iter()
            .flatten()
            .find(|stars| *stars >= 1.0)
            .map_or(0, |stars| stars.min(5.0) as u8),
        artist: first(vec![
            from_exif(TAG_ARTIST),
            joined(from_xmp(&xmp::CREATOR)),
            joined(iptc.texts(iptc::AUTHOR)),
            from_exif(TAG_XP_AUTHOR),
            from_png("Author"),
        ]),
        copyright: first(vec![
            from_exif(TAG_COPYRIGHT),
            from_xmp(&xmp::RIGHTS).into_iter().next(),
            iptc.texts(iptc::COPYRIGHT).into_iter().next(),
            from_png("Copyright"),
        ]),
    }
}

/// Title and description in a second language.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Translation {
    /// "en"
    pub language: String,
    pub title: String,
    pub description: String,
}

/// What programs that look at pictures (photo-describe, phones) write into them besides `Notes`; only shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub translations: Vec<Translation>,
    /// "Siófok, Somogy, Magyarország"
    pub place: String,
    pub screenshot: bool,
    /// One picture of a series; true: the best of them.
    pub series: Option<bool>,
}

pub fn read_seen(path: &Path) -> Seen {
    let blocks = blocks(path).unwrap_or_default();
    let xmp = blocks.xmp.as_deref().and_then(xmp::text).and_then(|t| roxmltree::Document::parse(t).ok());
    let iptc = blocks.iptc.as_deref().and_then(Iptc::parse).unwrap_or_default();
    let value = |property| xmp.as_ref().and_then(|doc| xmp::values(doc, property).into_iter().next());
    let other = |property| xmp.as_ref().map(|doc| xmp::translations(doc, property)).unwrap_or_default();

    let mut translations: Vec<Translation> = Vec::new();
    let mut add = |language: String, set: &dyn Fn(&mut Translation)| {
        match translations.iter_mut().find(|known| known.language == language) {
            Some(known) => set(known),
            None => {
                let mut new = Translation { language, ..Translation::default() };
                set(&mut new);
                translations.push(new);
            }
        };
    };
    for (language, text) in other(&xmp::TITLE) {
        add(language, &|one| one.title.clone_from(&text));
    }
    for (language, text) in other(&xmp::DESCRIPTION) {
        add(language, &|one| one.description.clone_from(&text));
    }

    let mut place: Vec<String> = xmp::PLACE.iter().filter_map(value).collect();
    if place.is_empty() {
        place = iptc::PLACE.iter().filter_map(|id| iptc.texts(*id).into_iter().next()).collect();
    }
    // ("Berlin, Berlin, Germany")
    place.dedup();
    let best = value(&xmp::SERIES_BEST).is_some_and(|best| best == "1" || best.eq_ignore_ascii_case("true"));
    Seen {
        translations,
        place: place.join(", "),
        screenshot: value(&xmp::SOURCE).is_some_and(|source| source.ends_with("/screenCapture")),
        series: value(&xmp::SERIES).map(|_| best),
    }
}

/// Every tag once. A plain "dog" from a field without levels is the same as "AI/dog" or "Animals/dog"; one from a
/// field that knows levels was given by the user.
fn merged(leveled: Vec<String>, flat: Vec<String>) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    for tag in leveled {
        let tag = tag.trim_matches('/').to_string();
        if !tag.is_empty() && !tags.iter().any(|t| same(t, &tag)) {
            tags.push(tag);
        }
    }
    let own: Vec<String> = tags.iter().filter(|tag| !tag.contains('/')).cloned().collect();
    tags.retain(|tag| !(is_ai_tag(tag) && own.iter().any(|own| same(own, shown_tag(tag)))));
    for tag in flat {
        if !tag.is_empty() && !tags.iter().any(|t| same(leaf(t), &tag) || same(t, &tag)) {
            tags.push(tag);
        }
    }
    tags
}

fn exif_text(exif: &Exif, tag: Tag) -> Option<String> {
    match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Ascii(parts) => {
            let texts = parts.iter().map(|part| String::from_utf8_lossy(part).trim_matches('\0').to_string());
            Some(texts.collect::<Vec<_>>().join(" "))
        }
        // Windows' own fields.
        Value::Byte(bytes) => Some(utf16le(bytes)),
        _ => None,
    }
}

/// UserComment: 8 bytes saying the character set, then the text.
fn user_comment(exif: &Exif) -> Option<String> {
    let Value::Undefined(bytes, _) = &exif.get_field(Tag::UserComment, In::PRIMARY)?.value else {
        return None;
    };
    let (charset, text) = bytes.split_at_checked(8)?;
    let text =
        if charset.starts_with(b"UNICODE") { utf16le(text) } else { String::from_utf8_lossy(text).into() };
    Some(text.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
}

fn utf16le(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    String::from_utf16_lossy(&units).trim_matches('\0').to_string()
}

// ---------------------------------------------------------------------------------------------------------------
// Writing

/// Writes the changes into the file and beside it. The file keeps its date: the picture is the same.
pub fn write_notes(path: &Path, edit: &NotesEdit) -> Result<(), SaveError> {
    match place(path) {
        Place::File => {
            let data = super::opened::read(path)?;
            let kind = kind(&data, path).ok_or(MetaError::Unsupported)?;
            let new = edited(&data, kind, edit)?;
            let modified = std::fs::metadata(path).and_then(|meta| meta.modified());
            write_atomic(path, &new)?;
            // Not essential, both of them.
            if let Ok(modified) = modified {
                let _ = File::options().write(true).open(path).and_then(|file| file.set_modified(modified));
            }
            let _ = beside::write(path, edit);
            Ok(())
        }
        Place::Beside => Ok(beside::write(path, edit)?),
        Place::Nowhere => Err(MetaError::Unsupported.into()),
    }
}

fn edited(data: &[u8], kind: Kind, edit: &NotesEdit) -> Result<Vec<u8>, MetaError> {
    let change = |old: &Old| -> Result<New, MetaError> {
        Ok(New {
            exif: Some(new_exif(old.exif.as_deref(), edit)?),
            xmp: new_xmp(old.xmp.as_deref(), edit)?,
            iptc: new_iptc(old.iptc.as_deref(), edit)?,
        })
    };
    // A PNG file may say the same in a plain text block, which would be out of date.
    let stale: Vec<&str> = [
        ("Title", edit.title.is_some()),
        ("Description", edit.description.is_some()),
        ("Author", edit.artist.is_some()),
        ("Copyright", edit.copyright.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, changed)| changed.then_some(name))
    .collect();
    match kind {
        Kind::Jpeg => in_jpeg(data, change),
        Kind::Png => in_png(data, &stale, change),
        Kind::Webp => in_webp(data, change),
        Kind::Tiff => in_tiff(data, Some(edit), change),
    }
}

/// Windows' own comment, and its "Subject".
const TAG_XP_COMMENT: u16 = 0x9C9C;
const TAG_XP_SUBJECT: u16 = 0x9C9F;

/// The blocks as they are in the file.
struct Old {
    exif: Option<Vec<u8>>,
    xmp: Option<Vec<u8>>,
    iptc: Option<Vec<u8>>,
}

/// The new blocks; None: the old one stays.
#[derive(Default)]
struct New {
    /// (Not for TIFF files: they have the fields in the file itself.)
    exif: Option<Option<Vec<u8>>>,
    xmp: Option<String>,
    iptc: Option<Vec<u8>>,
}

fn new_exif(old: Option<&[u8]>, edit: &NotesEdit) -> Result<Option<Vec<u8>>, MetaError> {
    if old.is_none() && edit.only_removes() {
        return Ok(None);
    }
    let mut tiff = match old {
        Some(old) => Tiff::parse(old).ok_or(MetaError::Damaged)?,
        None => Tiff::empty(),
    };
    let fields = exif_fields(&tiff, edit);
    tiff.set_all(fields).ok_or(MetaError::Damaged)?;
    Ok(Some(tiff.into_data()))
}

fn exif_fields(tiff: &Tiff, edit: &NotesEdit) -> Vec<Field> {
    let mut fields = Vec::new();
    if let Some(title) = &edit.title {
        fields.push(Tiff::windows_text(TAG_XP_TITLE, title));
    }
    if let Some(description) = &edit.description {
        fields.push(Tiff::text(TAG_DESCRIPTION, description));
    }
    if let Some(tags) = &edit.tags {
        let tags: Vec<&str> = leaves(tags);
        fields.push(Tiff::windows_text(TAG_XP_KEYWORDS, &tags.join(";")));
    }
    if let Some(rating) = edit.rating {
        let percent = [0, 1, 25, 50, 75, 99][usize::from(rating.min(5))];
        fields.push(tiff.number(TAG_RATING, u16::from(rating.min(5))));
        fields.push(tiff.number(TAG_RATING_PERCENT, percent));
    }
    if let Some(artist) = &edit.artist {
        fields.push(Tiff::text(TAG_ARTIST, artist));
        // Windows shows this one instead, if it is there.
        fields.push(Tiff::windows_text(TAG_XP_AUTHOR, ""));
    }
    if let Some(copyright) = &edit.copyright {
        fields.push(Tiff::text(TAG_COPYRIGHT, copyright));
    }
    fields
}

/// The tags for fields without levels, every word once.
fn leaves(tags: &[String]) -> Vec<&str> {
    let mut leaves: Vec<&str> = Vec::new();
    for leaf in tags.iter().map(|tag| leaf(tag)) {
        if !leaves.contains(&leaf) {
            leaves.push(leaf);
        }
    }
    leaves
}

fn owned(texts: Vec<&str>) -> Vec<String> {
    texts.into_iter().map(String::from).collect()
}

/// Several authors in one field: "Anna; Béla".
fn authors(artist: &str) -> Vec<String> {
    artist.split(';').map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect()
}

fn new_xmp(old: Option<&[u8]>, edit: &NotesEdit) -> Result<Option<String>, MetaError> {
    if old.is_none() && edit.only_removes() {
        return Ok(None);
    }
    let mut changes = Vec::new();
    if let Some(title) = &edit.title {
        changes.push((&xmp::TITLE, X::Text(title.clone())));
    }
    if let Some(description) = &edit.description {
        changes.push((&xmp::DESCRIPTION, X::Text(description.clone())));
    }
    if let Some(tags) = &edit.tags {
        changes.push((&xmp::SUBJECT, X::Bag(owned(leaves(tags)))));
        let lightroom = tags.iter().map(|tag| tag.replace('/', "|")).collect();
        changes.push((&xmp::HIERARCHICAL, X::Bag(lightroom)));
        changes.push((&xmp::TAGS_LIST, X::Seq(tags.clone())));
    }
    if let Some(rating) = edit.rating {
        let stars = if rating == 0 { X::Nothing } else { X::Plain(rating.min(5).to_string()) };
        changes.push((&xmp::RATING, stars));
        changes.push((&xmp::WINDOWS_RATING, X::Nothing));
    }
    if let Some(artist) = &edit.artist {
        changes.push((&xmp::CREATOR, X::Seq(authors(artist))));
    }
    if let Some(copyright) = &edit.copyright {
        changes.push((&xmp::RIGHTS, X::Text(copyright.clone())));
    }
    let empty = xmp::empty();
    let old = match old {
        Some(old) => xmp::text(old).ok_or(MetaError::Damaged)?,
        None => &empty,
    };
    let new = xmp::with(old, &changes).ok_or(MetaError::Damaged)?;
    Ok(Some(xmp::packed(&new)))
}

fn new_iptc(old: Option<&[u8]>, edit: &NotesEdit) -> Result<Option<Vec<u8>>, MetaError> {
    let mut changes = Vec::new();
    let text = |text: &String| vec![text.clone()];
    changes.extend(edit.title.as_ref().map(|t| (iptc::TITLE, text(t))));
    changes.extend(edit.description.as_ref().map(|t| (iptc::CAPTION, text(t))));
    changes.extend(edit.tags.as_ref().map(|tags| (iptc::KEYWORDS, owned(leaves(tags)))));
    changes.extend(edit.artist.as_ref().map(|t| (iptc::AUTHOR, authors(t))));
    changes.extend(edit.copyright.as_ref().map(|t| (iptc::COPYRIGHT, text(t))));
    let nothing = changes.iter().all(|(_, values)| values.iter().all(String::is_empty));
    if changes.is_empty() || (old.is_none() && nothing) {
        return Ok(None);
    }
    let mut iptc = Iptc::parse(old.unwrap_or_default()).ok_or(MetaError::Damaged)?;
    for (id, values) in changes {
        iptc.set(id, &values);
    }
    Ok(Some(iptc.into_data()))
}

/// What changing single camera fields does to a file (src/image_io/details.rs).
pub(super) struct FieldChange<'a> {
    pub fields: &'a mut dyn FnMut(&mut Tiff) -> Result<(), MetaError>,
    /// The properties of the XMP text (name space, name) that go.
    pub stale: &'a dyn Fn(&str, &str) -> bool,
    /// The dates of the IPTC block go.
    pub dates: bool,
    /// All other comments go: the EXIF block has the new one.
    pub comments: bool,
}

pub(super) fn change_fields(data: &[u8], path: &Path, change: FieldChange) -> Result<Vec<u8>, MetaError> {
    let FieldChange { fields, stale, dates, comments } = change;
    let mut in_exif = |tiff: &mut Tiff| -> Result<(), MetaError> {
        fields(tiff)?;
        if comments {
            let gone = [TAG_XP_COMMENT, TAG_XP_SUBJECT].map(|tag| Tiff::windows_text(tag, ""));
            tiff.set_all(gone.into()).ok_or(MetaError::Damaged)?;
        }
        Ok(())
    };
    let kind = kind(data, path).ok_or(MetaError::Unsupported)?;
    if matches!(kind, Kind::Tiff) {
        let mut tiff = Tiff::parse(data).ok_or(MetaError::Damaged)?;
        in_exif(&mut tiff)?;
        return in_tiff(&tiff.into_data(), None, |old| other_blocks(old, stale, dates));
    }
    // (Asked once per file, but the readers below want something that could be asked again.)
    let in_exif = std::cell::RefCell::new(in_exif);
    let change = |old: &Old| -> Result<New, MetaError> {
        let mut tiff = match &old.exif {
            Some(old) => Tiff::parse(old).ok_or(MetaError::Damaged)?,
            None => Tiff::empty(),
        };
        (in_exif.borrow_mut())(&mut tiff)?;
        Ok(New { exif: Some(Some(tiff.into_data())), ..other_blocks(old, stale, dates)? })
    };
    match kind {
        Kind::Jpeg => {
            let new = in_jpeg(data, change)?;
            if !comments {
                return Ok(new);
            }
            let mut jpeg = Jpeg::from_bytes(Bytes::from(new)).map_err(|_| MetaError::Damaged)?;
            jpeg.segments_mut().retain(|segment| segment.marker() != markers::COM);
            Ok(jpeg.encoder().bytes().to_vec())
        }
        Kind::Png => in_png(data, if comments { &["Comment"] } else { &[] }, change),
        Kind::Webp => in_webp(data, change),
        Kind::Tiff => Err(MetaError::Unsupported),
    }
}

/// XMP and IPTC without what the changed fields say now.
fn other_blocks(old: &Old, stale: &dyn Fn(&str, &str) -> bool, dates: bool) -> Result<New, MetaError> {
    let xmp = old.xmp.as_deref().and_then(xmp::text).and_then(|text| {
        let new = xmp::without(text, stale)?;
        (new != text).then(|| xmp::packed(&new))
    });
    let iptc = old.iptc.as_deref().filter(|_| dates).and_then(Iptc::parse).map(|mut iptc| {
        iptc::DATES.iter().for_each(|id| iptc.set(*id, &[]));
        iptc.into_data()
    });
    Ok(New { exif: None, xmp, iptc })
}

type Change<'a> = &'a dyn Fn(&Old) -> Result<New, MetaError>;

fn in_jpeg(data: &[u8], change: impl Fn(&Old) -> Result<New, MetaError>) -> Result<Vec<u8>, MetaError> {
    jpeg_with(data, &change)
}

fn jpeg_with(data: &[u8], change: Change) -> Result<Vec<u8>, MetaError> {
    let mut jpeg = Jpeg::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    let is_xmp = |s: &JpegSegment| s.marker() == markers::APP1 && s.contents().starts_with(XMP_HEAD);
    let is_photoshop =
        |s: &JpegSegment| s.marker() == markers::APP13 && s.contents().starts_with(PHOTOSHOP_HEAD);
    let old_xmp = jpeg.segments().iter().find(|s| is_xmp(s));
    let mut photoshop = Vec::new();
    for segment in jpeg.segments().iter().filter(|s| is_photoshop(s)) {
        photoshop.extend_from_slice(&segment.contents()[PHOTOSHOP_HEAD.len()..]);
    }
    let old = Old {
        exif: jpeg.exif().map(|exif| exif.to_vec()),
        xmp: old_xmp.map(|s| s.contents()[XMP_HEAD.len()..].to_vec()),
        iptc: iptc::in_photoshop(&photoshop),
    };
    let new = change(&old)?;

    let lengths = |jpeg: &Jpeg| {
        let mpf = jpeg.segments().iter().position(|s| s.contents().starts_with(MPF_HEAD))?;
        let len = |segments: &[JpegSegment]| segments.iter().map(|s| s.len() as i64).sum::<i64>();
        Some((mpf, len(jpeg.segments()), len(&jpeg.segments()[mpf + 1..])))
    };
    let before = lengths(&jpeg);
    // Behind the first blocks (JFIF, EXIF, XMP), where programs look for them.
    let front = |jpeg: &Jpeg| {
        let first = |s: &JpegSegment| matches!(s.marker(), markers::APP0 | markers::APP1);
        jpeg.segments().iter().position(|s| !first(s)).unwrap_or(jpeg.segments().len())
    };
    if let Some(xmp) = new.xmp {
        let contents = [XMP_HEAD, xmp.as_bytes()].concat();
        if contents.len() > JPEG_BLOCK {
            return Err(MetaError::TooLarge);
        }
        let segment = JpegSegment::new_with_contents(markers::APP1, contents.into());
        match jpeg.segments().iter().position(is_xmp) {
            Some(at) => jpeg.segments_mut()[at] = segment,
            None => {
                let at = front(&jpeg);
                jpeg.segments_mut().insert(at, segment);
            }
        }
    }
    if let Some(iptc) = new.iptc {
        let block = iptc::put_in_photoshop(&photoshop, &iptc).ok_or(MetaError::Damaged)?;
        let at = jpeg.segments().iter().position(is_photoshop).unwrap_or_else(|| front(&jpeg));
        jpeg.segments_mut().retain(|s| !is_photoshop(s));
        // A long block goes into several parts.
        let parts = block.chunks(JPEG_BLOCK - PHOTOSHOP_HEAD.len()).map(|part| {
            JpegSegment::new_with_contents(markers::APP13, [PHOTOSHOP_HEAD, part].concat().into())
        });
        jpeg.segments_mut().splice(at..at, parts);
    }
    if let (Some((_, all, behind)), Some((mpf, new_all, new_behind))) = (before, lengths(&jpeg)) {
        let segment = &jpeg.segments()[mpf];
        // The positions of the other pictures (HDR, 3D) are counted from their list.
        if let Some(mut list) = Tiff::parse(&segment.contents()[MPF_HEAD.len()..]) {
            list.move_pictures(new_all - all, new_behind - behind);
            let contents = [MPF_HEAD, &list.into_data()].concat();
            let segment = JpegSegment::new_with_contents(segment.marker(), contents.into());
            jpeg.segments_mut()[mpf] = segment;
        }
    }
    if let Some(exif) = new.exif {
        let wanted = exif.is_some();
        // (This one looks after the positions itself.)
        jpeg.set_exif(exif.map(Bytes::from));
        if wanted && jpeg.exif().is_none() {
            return Err(MetaError::TooLarge);
        }
    }
    Ok(jpeg.encoder().bytes().to_vec())
}

/// What fits into one block of a JPEG file.
const JPEG_BLOCK: usize = 65_533;

fn in_png(
    data: &[u8],
    stale: &[&str],
    change: impl Fn(&Old) -> Result<New, MetaError>,
) -> Result<Vec<u8>, MetaError> {
    let mut png = Png::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    let is_text = |chunk: &PngChunk| matches!(&chunk.kind(), b"tEXt" | b"zTXt" | b"iTXt");
    let named = |chunk: &PngChunk, name: &str| {
        is_text(chunk)
            && chunk.contents().strip_prefix(name.as_bytes()).is_some_and(|rest| rest.starts_with(b"\0"))
    };
    let at = png.chunks().iter().position(|chunk| named(chunk, PNG_XMP));
    let old_xmp = match at.map(|at| &png.chunks()[at]) {
        // Unreadable: not written over.
        Some(chunk) => {
            Some(png_text(&chunk.kind(), chunk.contents()).ok_or(MetaError::Damaged)?.1.into_bytes())
        }
        None => None,
    };
    let new = change(&Old { exif: png.exif().map(|exif| exif.to_vec()), xmp: old_xmp, iptc: None })?;
    if let Some(xmp) = new.xmp {
        // "name 0, not compressed, 0, (language) 0, (translated name) 0, text"
        let contents = [PNG_XMP.as_bytes(), b"\0\0\0\0\0", xmp.as_bytes()].concat();
        let chunk = PngChunk::new(*b"iTXt", contents.into());
        match at {
            Some(at) => png.chunks_mut()[at] = chunk,
            // Behind the header.
            None => png.chunks_mut().insert(1, chunk),
        }
    }
    png.chunks_mut().retain(|chunk| !stale.iter().any(|name| named(chunk, name)));
    if let Some(exif) = new.exif {
        png.set_exif(exif.map(Bytes::from));
    }
    Ok(png.encoder().bytes().to_vec())
}

fn in_webp(data: &[u8], change: impl Fn(&Old) -> Result<New, MetaError>) -> Result<Vec<u8>, MetaError> {
    let mut webp = WebP::from_bytes(Bytes::copy_from_slice(data)).map_err(|_| MetaError::Damaged)?;
    let exif = webp.exif();
    if exif.is_none() && webp.has_chunk(img_parts::webp::CHUNK_EXIF) {
        return Err(MetaError::Damaged);
    }
    let xmp = webp.chunk_by_id(CHUNK_XMP).and_then(|chunk| chunk.content().data()).map(|xmp| xmp.to_vec());
    let new = change(&Old { exif: exif.as_ref().map(|exif| exif.to_vec()), xmp, iptc: None })?;
    if let Some(xmp) = new.xmp {
        webp.remove_chunks_by_id(CHUNK_XMP);
        webp.chunks_mut().push(RiffChunk::new(CHUNK_XMP, RiffContent::Data(xmp.into_bytes().into())));
    }
    // Also notes in the header which blocks there are, so it is called in every case.
    webp.set_exif(new.exif.map_or(exif, |exif| exif.map(Bytes::from)));
    Ok(webp.encoder().bytes().to_vec())
}

fn in_tiff(
    data: &[u8],
    edit: Option<&NotesEdit>,
    change: impl Fn(&Old) -> Result<New, MetaError>,
) -> Result<Vec<u8>, MetaError> {
    let mut tiff = Tiff::parse(data).ok_or(MetaError::Damaged)?;
    let mut block = |tag| tiff.value_ranges(tag).first().map(|range| tiff.bytes_mut(range.clone()).to_vec());
    let photoshop = block(TAG_PHOTOSHOP);
    let iptc = block(TAG_IPTC).or_else(|| iptc::in_photoshop(photoshop.as_deref()?));
    // (The EXIF fields are in the file itself.)
    let new = change(&Old { exif: None, xmp: block(TAG_XMP), iptc })?;
    // All in one go and the XMP text, which changes every time, at the end: so its old place is free again.
    let mut fields = edit.map(|edit| exif_fields(&tiff, edit)).unwrap_or_default();
    if let Some(iptc) = new.iptc {
        if let Some(photoshop) = photoshop {
            let block = iptc::put_in_photoshop(&photoshop, &iptc).ok_or(MetaError::Damaged)?;
            fields.push(Tiff::bytes(TAG_PHOTOSHOP, block));
        }
        fields.push(Tiff::bytes(TAG_IPTC, iptc));
    }
    fields.extend(new.xmp.map(|xmp| Tiff::bytes(TAG_XMP, xmp.into_bytes())));
    tiff.set_all(fields).ok_or(MetaError::Damaged)?;
    Ok(tiff.into_data())
}

// ---------------------------------------------------------------------------------------------------------------
// Saving a changed picture

/// XMP and IPTC of a file, for the changed picture that is saved from it.
pub(super) fn carried(path: &Path) -> (Option<String>, Option<Vec<u8>>) {
    let blocks = blocks(path).unwrap_or_default();
    let xmp =
        blocks.xmp.as_deref().and_then(xmp::text).and_then(|xmp| xmp::without(xmp, tells_about_the_file));
    (xmp.map(|xmp| xmp::packed(&xmp)), blocks.iptc.filter(|iptc| Iptc::parse(iptc).is_some()))
}

/// What is no longer right for the new file: how the pixels are stored, small previews, further pictures and videos
/// behind the image (HDR, motion photos), parts of the text in other blocks.
fn tells_about_the_file(space: &str, name: &str) -> bool {
    matches!(
        space,
        "http://ns.adobe.com/tiff/1.0/"
            | "http://ns.adobe.com/xmp/note/"
            | "http://ns.adobe.com/hdr-gain-map/1.0/"
            | "http://ns.apple.com/HDRGainMap/1.0/"
    ) || space.starts_with("http://ns.google.com/photos/")
        || (space == "http://ns.adobe.com/xap/1.0/" && name == "Thumbnails")
        || (space == "http://ns.adobe.com/exif/1.0/" && name.starts_with("Pixel"))
}

/// Puts them into a newly made file. None: this format does not hold them, or they do not fit.
pub(super) fn carry(encoded: &[u8], xmp: Option<&str>, iptc: Option<&[u8]>) -> Option<Vec<u8>> {
    if xmp.is_none() && iptc.is_none() {
        return None;
    }
    let change = |_: &Old| Ok(New { exif: None, xmp: xmp.map(String::from), iptc: iptc.map(<[u8]>::to_vec) });
    // (The name decides only between TIFF and raw files.)
    match kind(encoded, Path::new("x.tif"))? {
        Kind::Jpeg => in_jpeg(encoded, change),
        Kind::Png => in_png(encoded, &[], change),
        Kind::Webp => in_webp(encoded, change),
        Kind::Tiff => in_tiff(encoded, None, change),
    }
    .ok()
}

// ---------------------------------------------------------------------------------------------------------------
// KDE: extended attributes beside the file

mod beside {
    use super::{is_ai_tag, leaf, NotesEdit};
    use std::path::Path;

    pub const TAGS: &str = "user.xdg.tags";
    pub const COMMENT: &str = "user.xdg.comment";
    /// Half stars, 0 to 10.
    pub const RATING: &str = "user.baloo.rating";

    #[cfg(target_os = "linux")]
    pub fn text(path: &Path, name: &str) -> Option<String> {
        String::from_utf8(xattr::get_deref(path, name).ok()??).ok()
    }

    #[cfg(target_os = "linux")]
    pub fn write(path: &Path, edit: &NotesEdit) -> std::io::Result<()> {
        let set = |name: &str, value: String| {
            if !value.is_empty() {
                xattr::set_deref(path, name, value.as_bytes())
            } else if xattr::get_deref(path, name)?.is_some() {
                xattr::remove_deref(path, name)
            } else {
                Ok(())
            }
        };
        if let Some(tags) = &edit.tags {
            // Dolphin knows levels; what a program has found is a plain word there.
            let tags = tags.iter().map(|tag| if is_ai_tag(tag) { leaf(tag) } else { tag }.replace(',', " "));
            set(TAGS, tags.collect::<Vec<_>>().join(","))?;
        }
        if let Some(description) = &edit.description {
            set(COMMENT, description.clone())?;
        }
        if let Some(rating) = edit.rating {
            set(RATING, if rating == 0 { String::new() } else { (rating.min(5) * 2).to_string() })?;
        }
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    pub fn text(_: &Path, _: &str) -> Option<String> {
        None
    }

    #[cfg(not(target_os = "linux"))]
    pub fn write(_: &Path, _: &NotesEdit) -> std::io::Result<()> {
        // (Used on Linux only.)
        let _ = (is_ai_tag, leaf);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::{embed_metadata, load_image, read_metadata};
    use crate::test_fixtures::camera_file;
    use crate::test_fixtures::temp_dir;
    use image::ImageFormat;

    fn notes() -> Notes {
        Notes {
            title: "Őszi séta".into(),
            description: "Első sor & <más>\nmásodik sor".into(),
            comment: String::new(),
            tags: ["kutya", "AI/erdő", "Helyek/Magyarország/Őrség"].map(String::from).to_vec(),
            rating: 4,
            artist: "Joe; Anna".into(),
            copyright: "© 2026 Joe".into(),
        }
    }

    fn pixels(path: &Path) -> Vec<u8> {
        load_image(path).unwrap().image.to_rgba8().into_raw()
    }

    fn change(path: &Path, new: &Notes) {
        write_notes(path, &NotesEdit::between(&read_notes(path), new)).unwrap();
        assert_eq!(&read_notes(path), new, "{path:?}");
    }

    #[test]
    fn what_photo_describe_writes_is_read() {
        let dir = temp_dir("seen");
        let path = dir.join("a.jpg");
        std::fs::write(&path, camera_file(ImageFormat::Jpeg, 1)).unwrap();
        assert_eq!(read_seen(&path), Seen::default());
        let space = |name: &str, space: &str| format!(" xmlns:{name}=\"{space}\"");
        let spaces = [
            space("dc", "http://purl.org/dc/elements/1.1/"),
            space("photoshop", "http://ns.adobe.com/photoshop/1.0/"),
            space("Iptc4xmpExt", "http://iptc.org/std/Iptc4xmpExt/2008-02-29/"),
            space("GCamera", "http://ns.google.com/photos/1.0/camera/"),
        ];
        let texts = |name: &str, [main, other]: [&str; 2]| {
            format!(
                "<dc:{name}><rdf:Alt><rdf:li xml:lang=\"x-default\">{main}</rdf:li><rdf:li xml:lang=\"hu\">{main}</rdf:li>\
                 <rdf:li xml:lang=\"en\">{other}</rdf:li></rdf:Alt></dc:{name}>"
            )
        };
        let fields = format!(
            "{}{}<photoshop:City>Siófok</photoshop:City><photoshop:State>Somogy</photoshop:State>\
             <photoshop:Country>Magyarország</photoshop:Country><GCamera:BurstID>000012</GCamera:BurstID>\
             <GCamera:BurstPrimary>1</GCamera:BurstPrimary><Iptc4xmpExt:DigitalSourceType>\
             http://cv.iptc.org/newscodes/digitalsourcetype/screenCapture</Iptc4xmpExt:DigitalSourceType>",
            texts("title", ["Kutya", "Dog"]),
            texts("description", ["Egy kutya fut.", "A dog runs."]),
        );
        let new = xmp::empty().replace(
            "<rdf:Description rdf:about=\"\">",
            &format!("<rdf:Description rdf:about=\"\"{}>{fields}", spaces.concat()),
        );
        let mut jpeg = Jpeg::from_bytes(std::fs::read(&path).unwrap().into()).unwrap();
        let block = [XMP_HEAD, new.as_bytes()].concat();
        jpeg.segments_mut().insert(0, JpegSegment::new_with_contents(markers::APP1, block.into()));
        std::fs::write(&path, jpeg.encoder().bytes()).unwrap();
        let seen = Seen {
            translations: vec![Translation {
                language: "en".into(),
                title: "Dog".into(),
                description: "A dog runs.".into(),
            }],
            place: "Siófok, Somogy, Magyarország".into(),
            screenshot: true,
            series: Some(true),
        };
        assert_eq!(read_seen(&path), seen);
        assert_eq!(read_notes(&path).description, "Egy kutya fut.");
        // The other language stays when the description is changed.
        let edit = NotesEdit { description: Some("Más".into()), ..NotesEdit::default() };
        write_notes(&path, &edit).unwrap();
        assert_eq!(read_seen(&path), seen);
    }

    #[test]
    fn written_and_read_in_every_format() {
        let dir = temp_dir("notes");
        let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        for (name, format) in [
            ("a.jpg", ImageFormat::Jpeg),
            ("a.png", ImageFormat::Png),
            ("a.webp", ImageFormat::WebP),
            ("a.tif", ImageFormat::Tiff),
        ] {
            let path = dir.join(name);
            if format == ImageFormat::Tiff {
                image::DynamicImage::ImageRgb8(crate::test_fixtures::red_corner_image(64, 48))
                    .save(&path)
                    .unwrap();
            } else {
                std::fs::write(&path, camera_file(format, 6)).unwrap();
            }
            File::options().write(true).open(&path).unwrap().set_modified(long_ago).unwrap();
            let before = pixels(&path);
            let camera = read_metadata(&path);
            assert_eq!(place(&path), Place::File);
            change(&path, &notes());
            assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), long_ago);
            // One thing changes, the rest stays.
            let size = std::fs::metadata(&path).unwrap().len();
            for rating in [1, 5, 2, 3, 4] {
                change(&path, &Notes { rating, ..notes() });
            }
            let after = std::fs::metadata(&path).unwrap().len();
            assert!(after < size + 150, "{name} grows: {size} {after}");
            // Everything gone.
            change(&path, &Notes::default());
            assert_eq!(pixels(&path), before, "{name}");
            if let Some(exif) = read_exif(&path).filter(|_| camera.exif.is_some()) {
                assert_eq!(exif_text(&exif, Tag::Make).as_deref(), Some("ExoCam"), "{name}");
                assert!(exif.get_field(Tag::MakerNote, In::PRIMARY).is_some());
            }
            assert_eq!(read_metadata(&path).icc, camera.icc);
        }
    }

    #[test]
    fn every_place_says_the_same() {
        let dir = temp_dir("notes-places");
        let path = dir.join("a.jpg");
        std::fs::write(&path, camera_file(ImageFormat::Jpeg, 1)).unwrap();
        change(&path, &notes());
        let exif = read_exif(&path).unwrap();
        let text = |tag| exif_text(&exif, Tag(Context::Tiff, tag));
        assert_eq!(text(TAG_DESCRIPTION).unwrap(), notes().description);
        assert_eq!(text(TAG_XP_TITLE).unwrap(), notes().title);
        assert_eq!(text(TAG_XP_KEYWORDS).unwrap(), "kutya;erdő;Őrség");
        assert_eq!(text(TAG_XP_AUTHOR), None);
        let blocks = blocks(&path).unwrap();
        let iptc = Iptc::parse(&blocks.iptc.unwrap()).unwrap();
        assert_eq!(iptc.texts(iptc::KEYWORDS), ["kutya", "erdő", "Őrség"]);
        assert_eq!(iptc.texts(iptc::AUTHOR), ["Joe", "Anna"]);
        let xmp = blocks.xmp.unwrap();
        let doc = roxmltree::Document::parse(xmp::text(&xmp).unwrap()).unwrap();
        assert_eq!(xmp::values(&doc, &xmp::HIERARCHICAL), ["kutya", "AI|erdő", "Helyek|Magyarország|Őrség"]);
        assert_eq!(xmp::values(&doc, &xmp::SUBJECT), ["kutya", "erdő", "Őrség"]);
    }

    #[test]
    fn tags_of_several_programs() {
        let texts = |tags: &[&str]| tags.iter().map(|tag| tag.to_string()).collect::<Vec<_>>();
        let leveled = texts(&["AI/kutya", "AI/erdő", "Erdő", "ai/x", "AI/kutya"]);
        assert_eq!(merged(leveled, texts(&["Kutya", "erdő", "fa", ""])), ["AI/kutya", "Erdő", "ai/x", "fa"]);
        assert_eq!(clean_tag(" a,  b;c / | d\n"), "a b c/d");
        assert_eq!((shown_tag("AI/kutya"), shown_tag("Helyek/Bécs")), ("kutya", "Helyek/Bécs"));
    }

    /// The list of pictures behind the image (HDR, 3D): two entries, the second at `at` from the list.
    fn picture_list(length: u32, at: u32) -> Vec<u8> {
        let mut list =
            [MPF_HEAD, b"II*\0\x08\0\0\0\x01\0\x02\xB0\x07\0\x20\0\0\0\x1A\0\0\0\0\0\0\0"].concat();
        for number in [0x0003_0000, length, 0, 0, 0, 7, at, 0] {
            list.extend_from_slice(&number.to_le_bytes());
        }
        list
    }

    #[test]
    fn further_pictures_are_still_found() {
        let dir = temp_dir("notes-mpf");
        let path = dir.join("a.jpg");
        let mut jpeg = Jpeg::from_bytes(camera_file(ImageFormat::Jpeg, 1).into()).unwrap();
        let photoshop = [PHOTOSHOP_HEAD, b"8BIM\x03\xED\0\0\0\0\0\x03abc\0"].concat();
        // Photoshop's block behind the list: it grows, so the picture moves away from the list.
        for (at, (marker, contents)) in
            [(markers::APP2, picture_list(0, 0)), (markers::APP13, photoshop)].into_iter().enumerate()
        {
            jpeg.segments_mut().insert(2 + at, JpegSegment::new_with_contents(marker, contents.into()));
        }
        let mut data = jpeg.encoder().bytes().to_vec();
        let list_at = |data: &[u8]| data.windows(4).position(|w| w == MPF_HEAD).unwrap() + 4;
        let (length, start) = (data.len() as u32, list_at(&data));
        let old = picture_list(0, 0);
        data[start - 4..start - 4 + old.len()].copy_from_slice(&picture_list(length, length - start as u32));
        data.extend_from_slice(b"\xFF\xD8SECOND");
        std::fs::write(&path, &data).unwrap();
        change(&path, &notes());
        let data = std::fs::read(&path).unwrap();
        let start = list_at(&data);
        let number =
            |at: usize| u32::from_le_bytes(data[start + at..start + at + 4].try_into().unwrap()) as usize;
        assert!(data[start + number(0x1A + 16 + 8)..].starts_with(b"\xFF\xD8SECOND"));
        assert!(data[number(0x1A + 4)..].starts_with(b"\xFF\xD8SECOND"));
        assert!(data.windows(3).any(|w| w == b"abc"));
    }

    #[test]
    fn a_saved_copy_keeps_them() {
        let dir = temp_dir("notes-copy");
        let path = dir.join("a.jpg");
        std::fs::write(&path, camera_file(ImageFormat::Jpeg, 6)).unwrap();
        change(&path, &notes());
        // How the pixels were stored is not true for the copy.
        let xmp = xmp::empty().replace(
            "rdf:about=\"\"",
            "rdf:about=\"\" xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" tiff:Orientation=\"6\"",
        );
        let xmp = new_xmp(Some(xmp.as_bytes()), &NotesEdit::between(&Notes::default(), &notes())).unwrap();
        let data =
            in_jpeg(&std::fs::read(&path).unwrap(), |_| Ok(New { xmp: xmp.clone(), ..New::default() }))
                .unwrap();
        std::fs::write(&path, data).unwrap();
        let meta = read_metadata(&path);
        assert!(meta.iptc.is_some() && !meta.xmp.as_ref().unwrap().contains("Orientation"));
        for (name, format) in [
            ("b.jpg", ImageFormat::Jpeg),
            ("b.png", ImageFormat::Png),
            ("b.webp", ImageFormat::WebP),
            ("b.tif", ImageFormat::Tiff),
        ] {
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(9, 5).write_to(&mut out, format).unwrap();
            let copy = dir.join(name);
            std::fs::write(&copy, embed_metadata(out.into_inner(), &meta)).unwrap();
            assert_eq!(read_notes(&copy), notes(), "{name}");
            assert_eq!(load_image(&copy).unwrap().image.width(), 9);
        }
    }

    #[test]
    fn damaged_and_foreign_files() {
        let dir = temp_dir("notes-bad");
        let edit = NotesEdit { rating: Some(3), ..NotesEdit::default() };
        // XMP that cannot be read is not written over.
        let path = dir.join("a.png");
        let mut png = Png::from_bytes(camera_file(ImageFormat::Png, 1).into()).unwrap();
        png.chunks_mut()
            .insert(1, PngChunk::new(*b"iTXt", [PNG_XMP.as_bytes(), b"\0\0\0\0\0<broken"].concat().into()));
        let data = png.encoder().bytes().to_vec();
        std::fs::write(&path, &data).unwrap();
        assert!(matches!(write_notes(&path, &edit), Err(SaveError::Notes(MetaError::Damaged))));
        assert_eq!(std::fs::read(&path).unwrap(), data);
        // A raw file is a TIFF file by its beginning.
        let raw = dir.join("a.nef");
        std::fs::write(&raw, b"II*\0\x08\0\0\0\0\0\0\0\0\0 and the picture").unwrap();
        assert_ne!(place(&raw), Place::File);
        let _ = write_notes(&raw, &edit);
        assert!(std::fs::read(&raw).unwrap().ends_with(b"the picture"));
        assert_eq!(read_notes(&dir.join("gone.jpg")), Notes::default());
    }

    #[test]
    fn texts_of_a_png_and_an_old_jpeg() {
        let dir = temp_dir("notes-texts");
        let path = dir.join("a.png");
        let mut png = Png::from_bytes(camera_file(ImageFormat::Png, 1).into()).unwrap();
        for text in [&b"Title\0Old title"[..], b"Software\0x", b"Comment\0f\xFCr"] {
            png.chunks_mut().insert(1, PngChunk::new(*b"tEXt", text.to_vec().into()));
        }
        std::fs::write(&path, png.encoder().bytes()).unwrap();
        let old = read_notes(&path);
        assert_eq!((old.title.as_str(), old.comment.as_str()), ("Old title", "für"));
        change(&path, &Notes { title: String::new(), ..old });
        let jpeg = dir.join("a.jpg");
        let mut parts = Jpeg::from_bytes(camera_file(ImageFormat::Jpeg, 1).into()).unwrap();
        for text in [&b"f\xFCr"[..], "Szia ő\0".as_bytes()] {
            parts
                .segments_mut()
                .insert(1, JpegSegment::new_with_contents(markers::COM, text.to_vec().into()));
        }
        std::fs::write(&jpeg, parts.encoder().bytes()).unwrap();
        assert_eq!(read_notes(&jpeg).comment, "Szia ő\nfür");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn beside_the_file() {
        let dir = temp_dir("notes-kde");
        let path = dir.join("a.bmp");
        std::fs::write(&path, b"BM no real picture").unwrap();
        if xattr::set(&path, "user.xdg.tags", b"kutya,Helyek/B\xC3\xA9cs").is_err() {
            return;
        }
        assert_eq!(place(&path), Place::Beside);
        assert_eq!(read_notes(&path).tags, ["kutya", "Helyek/Bécs"]);
        let new = Notes {
            description: "Szöveg".into(),
            tags: vec!["AI/erdő".into(), "a/b".into()],
            rating: 3,
            ..Notes::default()
        };
        write_notes(&path, &NotesEdit::between(&read_notes(&path), &new)).unwrap();
        assert_eq!(xattr::get(&path, "user.xdg.tags").unwrap().unwrap(), "erdő,a/b".as_bytes());
        assert_eq!(xattr::get(&path, "user.baloo.rating").unwrap().unwrap(), b"6");
        assert_eq!(read_notes(&path).description, "Szöveg");
        write_notes(&path, &NotesEdit::between(&read_notes(&path), &Notes::default())).unwrap();
        assert_eq!(read_notes(&path), Notes::default());
        // And with a picture that holds them itself.
        let photo = dir.join("a.jpg");
        std::fs::write(&photo, camera_file(ImageFormat::Jpeg, 1)).unwrap();
        change(&photo, &notes());
        assert_eq!(xattr::get(&photo, "user.baloo.rating").unwrap().unwrap(), b"8");
    }

    #[test]
    fn text_decoders() {
        let units = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        assert_eq!(utf16le(&[units("Cím ő"), vec![0, 0]].concat()), "Cím ő");
        let comment = |bytes: Vec<u8>| {
            let field = exif::Field {
                tag: Tag::UserComment,
                ifd_num: In::PRIMARY,
                value: Value::Undefined(bytes, 0),
            };
            let mut writer = exif::experimental::Writer::new();
            writer.push_field(&field);
            let mut out = std::io::Cursor::new(Vec::new());
            writer.write(&mut out, true).unwrap();
            user_comment(&exif::Reader::new().read_raw(out.into_inner()).unwrap()).unwrap()
        };
        assert_eq!(comment(b"ASCII\0\0\0Hello\0".to_vec()), "Hello");
        assert_eq!(comment([b"UNICODE\0".to_vec(), units("Szia é")].concat()), "Szia é");
        assert_eq!(comment(vec![0; 12]), "");
    }
}
