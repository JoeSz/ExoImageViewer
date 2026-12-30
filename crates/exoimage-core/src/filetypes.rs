// The file types the viewer knows, by their endings: which are switched off (settings), and which endings the user has added
// to a type. What a file really is, its content says; the ending decides whether it is looked at when paging through a folder.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{PoisonError, RwLock};

/// The tabs of the settings, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Raw,
    Video,
    /// Shown page by page, by a plugin.
    Document,
}

pub struct FileType {
    pub kind: Kind,
    pub name: &'static str,
    /// In lower case, the usual one first.
    pub endings: &'static [&'static str],
    /// Left out of a folder until the user switches it on: such files lie everywhere beside others.
    pub quiet: bool,
}

const fn of(kind: Kind, name: &'static str, endings: &'static [&'static str]) -> FileType {
    FileType { kind, name, endings, quiet: false }
}

const fn quiet(name: &'static str, endings: &'static [&'static str]) -> FileType {
    FileType { kind: Kind::Document, name, endings, quiet: true }
}

pub const FILE_TYPES: &[FileType] = &[
    of(Kind::Image, "JPEG", &["jpg", "jpeg", "jpe", "jfif", "jif", "pjpeg", "pjp"]),
    of(Kind::Image, "PNG", &["png", "apng"]),
    of(Kind::Image, "WebP", &["webp"]),
    of(Kind::Image, "GIF", &["gif"]),
    of(Kind::Image, "BMP", &["bmp", "dib"]),
    of(Kind::Image, "TIFF", &["tif", "tiff"]),
    of(Kind::Image, "ICO", &["ico"]),
    of(Kind::Image, "JPEG XL", &["jxl"]),
    of(Kind::Image, "HEIC", &["heic", "heif", "hif"]),
    of(Kind::Image, "AVIF", &["avif"]),
    of(Kind::Image, "SVG", &["svg", "svgz"]),
    of(Kind::Image, "Photoshop", &["psd", "psb"]),
    of(Kind::Image, "Krita", &["kra"]),
    of(Kind::Image, "OpenRaster", &["ora"]),
    of(Kind::Image, "GIMP", &["xcf"]),
    of(Kind::Image, "TGA", &["tga"]),
    of(Kind::Image, "QOI", &["qoi"]),
    of(Kind::Image, "PNM", &["pnm", "pbm", "pgm", "ppm", "pam"]),
    of(Kind::Image, "DDS", &["dds"]),
    of(Kind::Image, "OpenEXR", &["exr"]),
    of(Kind::Image, "Radiance HDR", &["hdr"]),
    of(Kind::Raw, "Canon RAW", &["cr2", "cr3"]),
    of(Kind::Raw, "Nikon RAW", &["nef"]),
    of(Kind::Raw, "Sony RAW", &["arw"]),
    of(Kind::Raw, "Fujifilm RAW", &["raf"]),
    of(Kind::Raw, "Olympus RAW", &["orf"]),
    of(Kind::Raw, "Panasonic RAW", &["rw2"]),
    of(Kind::Raw, "DNG", &["dng"]),
    of(Kind::Video, "MP4", &["mp4", "m4v"]),
    of(Kind::Video, "Matroska", &["mkv"]),
    of(Kind::Video, "WebM", &["webm"]),
    of(Kind::Video, "QuickTime", &["mov"]),
    of(Kind::Video, "AVI", &["avi", "divx"]),
    of(Kind::Video, "Windows Media", &["wmv", "asf"]),
    of(Kind::Video, "MPEG", &["mpg", "mpeg", "m2v", "vob"]),
    // (Not "ts": in most folders that is a program text.)
    of(Kind::Video, "AVCHD", &["mts", "m2ts"]),
    of(Kind::Video, "3GP", &["3gp", "3g2"]),
    of(Kind::Video, "Ogg", &["ogv", "ogm"]),
    of(Kind::Video, "Flash", &["flv", "f4v"]),
    of(Kind::Video, "MXF", &["mxf"]),
    of(Kind::Document, "PDF", &["pdf"]),
    of(Kind::Document, "DjVu", &["djvu", "djv"]),
    of(Kind::Document, "Word", &["docx", "doc"]),
    of(Kind::Document, "Excel", &["xlsx", "xls"]),
    of(Kind::Document, "PowerPoint", &["pptx", "ppt"]),
    of(Kind::Document, "OpenDocument", &["odt", "ods", "odp"]),
    of(Kind::Document, "RTF", &["rtf"]),
    of(Kind::Document, "EPUB", &["epub"]),
    of(Kind::Document, "FictionBook", &["fb2"]),
    of(Kind::Document, "Mobipocket", &["mobi", "azw"]),
    quiet("HTML", &["html", "htm", "xhtml"]),
    quiet("Markdown", &["md", "markdown"]),
    quiet("CSV", &["csv", "tsv"]),
    quiet("TXT", &["txt", "log"]),
    quiet("XML", &["xml"]),
    quiet("JSON", &["json"]),
    quiet("INI", &["ini", "conf", "cfg"]),
    quiet("YAML", &["yaml", "yml"]),
    quiet("TOML", &["toml"]),
];

/// What the settings say, both in lower case.
struct Chosen {
    /// The endings that are left out of a folder.
    off: Vec<String>,
    /// An ending of the user, and its type.
    more: Vec<(String, &'static FileType)>,
}

/// (Filled by `choose` at the start.)
static CHOSEN: RwLock<Chosen> = RwLock::new(Chosen { off: Vec::new(), more: Vec::new() });

/// The endings in a text ("jps, .MPO"), in lower case, each only once.
fn endings_in(text: &str) -> Vec<String> {
    let mut endings: Vec<String> = Vec::new();
    for ending in text.split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()) {
        let ending = ending.to_lowercase();
        if !endings.contains(&ending) {
            endings.push(ending);
        }
    }
    endings
}

/// The type that brings this ending itself.
fn built_in(ending: &str) -> Option<&'static FileType> {
    FILE_TYPES.iter().find(|of| of.endings.contains(&ending))
}

/// Endings in the text that belong to a type already ("png (PNG)").
pub fn known_ones(text: &str) -> Vec<String> {
    let known = |ending: &String| built_in(ending).map(|of| format!("{ending} ({})", of.name));
    endings_in(text).iter().filter_map(known).collect()
}

/// What is typed for a type, cleaned: only endings that no type has by itself.
pub fn cleaned(text: &str) -> String {
    endings_in(text).into_iter().filter(|ending| built_in(ending).is_none()).collect::<Vec<_>>().join(" ")
}

impl FileType {
    /// Paged through, as the settings say: `off` and `on` hold endings; `on` counts only for those that are left out usually.
    pub fn is_on(&self, off: &[String], on: &[String]) -> bool {
        let has =
            |list: &[String]| self.endings.iter().any(|ending| list.iter().any(|other| other == ending));
        if self.quiet {
            has(on)
        } else {
            !has(off)
        }
    }
}

/// Takes the settings over. `off`, `on`: endings, see `FileType::is_on`; `more`: for the name of a type the endings that the
/// user has added.
pub fn choose(off: &[String], on: &[String], more: &BTreeMap<String, String>) {
    let mut added: Vec<(String, &'static FileType)> = Vec::new();
    for of in FILE_TYPES {
        for ending in more.get(of.name).map(|text| endings_in(text)).unwrap_or_default() {
            // (The same one for two types: the first gets it.)
            if built_in(&ending).is_none() && !added.iter().any(|(known, _)| *known == ending) {
                added.push((ending, of));
            }
        }
    }
    let mut off: Vec<String> = off.iter().map(|ending| ending.to_lowercase()).collect();
    let quiet = FILE_TYPES.iter().filter(|of| of.quiet && !of.is_on(&[], on));
    off.extend(quiet.flat_map(|of| of.endings).map(|ending| ending.to_string()));
    // An added ending goes with its type.
    let gone = |of: &FileType| of.endings.iter().all(|ending| off.iter().any(|off| off == ending));
    let more_off: Vec<String> =
        added.iter().filter(|(_, of)| gone(of)).map(|(ending, _)| ending.clone()).collect();
    off.extend(more_off);
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = Chosen { off, more: added };
}

fn with_chosen<R>(look: impl FnOnce(&Chosen) -> R) -> R {
    look(&CHOSEN.read().unwrap_or_else(PoisonError::into_inner))
}

fn ending_of(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_lowercase())
}

/// The type of a file by its name.
pub fn type_of(path: &Path) -> Option<&'static FileType> {
    let ending = ending_of(path)?;
    built_in(&ending).or_else(|| {
        with_chosen(|chosen| chosen.more.iter().find(|(known, _)| *known == ending).map(|(_, of)| *of))
    })
}

pub fn kind_of(path: &Path) -> Option<Kind> {
    type_of(path).map(|of| of.kind)
}

/// The ending in lower case; for one that the user has added, the usual one of its type ("photo.jps": "jpg").
pub fn usual_ending(path: &Path) -> Option<String> {
    let ending = ending_of(path)?;
    match type_of(path) {
        Some(of) if !of.endings.contains(&ending.as_str()) => Some(of.endings[0].to_string()),
        _ => Some(ending),
    }
}

/// Left out when paging through a folder.
pub fn is_switched_off(path: &Path) -> bool {
    ending_of(path).is_some_and(|ending| with_chosen(|chosen| chosen.off.contains(&ending)))
}

/// All endings of these kinds, with those of the user.
pub fn endings(kinds: &[Kind]) -> Vec<String> {
    let own = FILE_TYPES.iter().filter(|of| kinds.contains(&of.kind));
    let mut all: Vec<String> = own.flat_map(|of| of.endings).map(|ending| ending.to_string()).collect();
    with_chosen(|chosen| {
        all.extend(
            chosen.more.iter().filter(|(_, of)| kinds.contains(&of.kind)).map(|(ending, _)| ending.clone()),
        );
    });
    all
}

/// (The settings are for the whole program: tests that change them wait for each other, and put them back.)
#[cfg(any(test, feature = "fixtures"))]
pub fn while_chosen<R>(off: &[&str], more: &[(&str, &str)], work: impl FnOnce() -> R) -> R {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let off: Vec<String> = off.iter().map(|ending| ending.to_string()).collect();
    let more = more.iter().map(|(name, text)| (name.to_string(), text.to_string())).collect();
    choose(&off, &[], &more);
    let result = work();
    choose(&[], &[], &BTreeMap::new());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ending_belongs_to_one_type() {
        let mut all: Vec<&str> = FILE_TYPES.iter().flat_map(|of| of.endings).copied().collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        assert!(all.iter().all(|ending| *ending == ending.to_lowercase()));
    }

    #[test]
    fn endings_of_the_user_belong_to_their_type() {
        assert_eq!(cleaned(" .JPS, mpo;jps png "), "jps mpo");
        assert_eq!(known_ones("jps PNG cr2"), ["png (PNG)", "cr2 (Canon RAW)"]);
        let (photo, film) = (Path::new("a/Photo.JPS"), Path::new("a/film.ts"));
        assert_eq!((kind_of(photo), usual_ending(photo).as_deref()), (None, Some("jps")));
        // ("jps" twice: the first type gets it; "png" stays a PNG; an unknown name does nothing.)
        let more = [("JPEG", "jps png"), ("PNG", "jps"), ("MPEG", "ts"), ("Nonsense", "xyz")];
        while_chosen(&["mpg", "mpeg", "m2v", "vob", "qoi"], &more, || {
            assert_eq!((kind_of(photo), usual_ending(photo).as_deref()), (Some(Kind::Image), Some("jpg")));
            assert_eq!(kind_of(film), Some(Kind::Video));
            assert_eq!(type_of(Path::new("a.png")).unwrap().name, "PNG");
            assert_eq!(kind_of(Path::new("a.xyz")), None);
            // It goes with its type.
            assert!(is_switched_off(film) && is_switched_off(Path::new("a.QOI")) && !is_switched_off(photo));
            assert!(endings(&[Kind::Image]).contains(&"jps".to_string()));
            assert!(!endings(&[Kind::Image]).contains(&"ts".to_string()));
        });
        assert_eq!(kind_of(photo), None);
    }

    #[test]
    fn plain_text_is_left_out_until_it_is_switched_on() {
        while_chosen(&["docx"], &[("TXT", "nfo")], || {
            for (name, off) in
                [("a.txt", true), ("a.nfo", true), ("a.docx", true), ("a.doc", false), ("a.pdf", false)]
            {
                assert_eq!(is_switched_off(Path::new(name)), off, "{name}");
            }
            assert_eq!(kind_of(Path::new("a.TXT")), Some(Kind::Document), "but it can be opened");
        });
        let text = type_of(Path::new("a.txt")).unwrap();
        assert!(text.is_on(&[], &["log".into()]) && !text.is_on(&[], &["xml".into()]));
    }
}
