//! Skins: a folder, or a zip file, with `skin.toml` (colours) and `icons` (one SVG file per icon), see docs/skins.md.
//! Nothing of the viewer is used here, so that the sister programs can take this file as it is (it needs serde, toml and
//! flate2).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Deserializer};

/// The version of the format that this program knows.
pub const API: i64 = 1;
/// Larger files are no icons (and no `skin.toml` in a zip).
const LARGEST_ICON: u64 = 1024 * 1024;
/// Larger zip files are no skins.
const LARGEST_ZIP: u64 = 64 * 1024 * 1024;

/// A colour, written `#rrggbb`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub const fn from_u32(value: u32) -> Rgb {
        Rgb([(value >> 16) as u8, (value >> 8) as u8, value as u8])
    }

    pub fn to_u32(self) -> u32 {
        let [r, g, b] = self.0.map(u32::from);
        r << 16 | g << 8 | b
    }

    fn parse(text: &str) -> Option<Rgb> {
        let digits = text.trim().strip_prefix('#')?;
        // (from_str_radix would also take a sign.)
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok().map(Rgb::from_u32)
    }

    /// `part` of the other colour, 0 to 1.
    pub fn mix(self, other: Rgb, part: f32) -> Rgb {
        let mut mixed = [0; 3];
        for (to, (a, b)) in mixed.iter_mut().zip(self.0.into_iter().zip(other.0)) {
            *to = (f32::from(a) + (f32::from(b) - f32::from(a)) * part).round() as u8;
        }
        Rgb(mixed)
    }

    /// Relative luminance (WCAG), 0 black to 1 white.
    fn luminance(self) -> f32 {
        let [r, g, b] = self.0.map(|c| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// How well one can be read on the other (WCAG): 1 not at all, 21 black on white.
    pub fn contrast(self, other: Rgb) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Black or white, whichever can be read better on this colour.
    pub fn ink(self) -> Rgb {
        let (black, white) = (Rgb([0; 3]), Rgb([255; 3]));
        if self.contrast(white) >= self.contrast(black) {
            white
        } else {
            black
        }
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Rgb, D::Error> {
        let text = String::deserialize(from)?;
        Rgb::parse(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("\"{text}\" is no colour like #1a2b3c")))
    }
}

/// The colours of a skin; None: as without a skin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub window: Option<Rgb>,
    pub text: Option<Rgb>,
    pub field: Option<Rgb>,
    pub button: Option<Rgb>,
    pub accent: Option<Rgb>,
    pub border: Option<Rgb>,
    pub canvas: Option<Rgb>,
}

impl Colors {
    /// Every second row of a list, and other surfaces between field and window.
    pub fn alternate(&self) -> Option<Rgb> {
        Some(self.field?.mix(self.window?, 0.5))
    }

    /// The accent as the colour of a text: it goes towards the colour of the texts until it can be read.
    pub fn accent_ink(&self) -> Option<Rgb> {
        let accent = self.accent?;
        let below: Vec<Rgb> = [self.window, self.button].into_iter().flatten().collect();
        let ink = self.text.or(below.first().map(|color| color.ink()))?;
        let steps = (0..=10).map(|step| accent.mix(ink, step as f32 / 10.0));
        steps.into_iter().find(|color| below.iter().all(|other| color.contrast(*other) >= 4.5)).or(Some(ink))
    }

    /// The colours of a palette of Qt that differ: number of the role (QPalette::ColorRole), colour.
    pub fn qt_roles(&self) -> Vec<(u32, Rgb)> {
        let mut roles = Vec::new();
        let mut set = |color: Option<Rgb>, numbers: &[u32]| {
            roles.extend(color.iter().flat_map(|color| numbers.iter().map(move |role| (*role, *color))));
        };
        // Window; the small explanations.
        set(self.window, &[10, 18]);
        // WindowText, Text, ButtonText, ToolTipText.
        set(self.text, &[0, 6, 8, 19]);
        set(self.field, &[9]);
        set(self.alternate(), &[16]);
        // Button, and the edges that a style draws from it: Light, Dark.
        set(self.button, &[1]);
        set(self.button.map(|c| c.mix(Rgb([255; 3]), 0.12)), &[2]);
        set(self.button.map(|c| c.mix(Rgb([0; 3]), 0.45)), &[4]);
        // Midlight (the border of Slint), Mid.
        set(self.border, &[3, 5]);
        // Highlight, Link, Accent (Qt 6.6 and newer); HighlightedText.
        set(self.accent, &[12, 14, 21]);
        set(self.accent.map(Rgb::ink), &[13]);
        // PlaceholderText.
        set(self.text.zip(self.field).map(|(text, field)| text.mix(field, 0.4)), &[20]);
        roles
    }

    /// The text of things that cannot be used.
    pub fn disabled(&self) -> Option<Rgb> {
        Some(self.text?.mix(self.window?, 0.55))
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct IconRules {
    one_color: bool,
}

#[derive(Deserialize)]
struct Description {
    name: String,
    #[serde(default)]
    names: BTreeMap<String, String>,
    light: Option<Colors>,
    dark: Option<Colors>,
    #[serde(default)]
    icons: IconRules,
}

/// Why a folder cannot be used as a skin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Made for a newer version of the program.
    TooNew,
    /// What is wrong in `skin.toml`, in English.
    Wrong(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skin {
    name: String,
    names: BTreeMap<String, String>,
    light: Option<Colors>,
    dark: Option<Colors>,
    one_color: bool,
    files: Files,
}

/// A folder with a `skin.toml`, or a zip file. `id`: its name (without `.zip`), that is also what the settings keep.
pub struct Found {
    pub id: String,
    pub skin: Result<Skin, Problem>,
}

/// All skins in these folders by name; of two with the same name the one of the earlier folder.
pub fn find(folders: &[PathBuf]) -> Vec<Found> {
    let mut found = BTreeMap::new();
    for folder in folders {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            for id in [Some(name.as_str()), without_zip(&name)].into_iter().flatten() {
                if !found.contains_key(id) {
                    if let Some(place) = place_in(folder, id) {
                        found.insert(id.to_string(), read(&place));
                    }
                }
            }
        }
    }
    found.into_iter().map(|(id, skin)| Found { id, skin }).collect()
}

/// The skin with this name; None: there is none, or it cannot be used.
pub fn open(folders: &[PathBuf], id: &str) -> Option<Skin> {
    // Only a name, no path.
    if id.is_empty() || Path::new(id).file_name() != Some(id.as_ref()) {
        return None;
    }
    read(&folders.iter().find_map(|folder| place_in(folder, id))?).ok()
}

fn without_zip(name: &str) -> Option<&str> {
    let at = name.len().checked_sub(4).filter(|at| *at > 0)?;
    name.get(at..)?.eq_ignore_ascii_case(".zip").then(|| &name[..at])
}

/// Where the skin `id` is in this folder. A folder comes before a zip file: so a skin can be unpacked and changed.
fn place_in(folder: &Path, id: &str) -> Option<PathBuf> {
    let own = folder.join(id);
    if own.join("skin.toml").is_file() {
        return Some(own);
    }
    [".zip", ".ZIP"].iter().map(|end| folder.join(format!("{id}{end}"))).find(|file| file.is_file())
}

/// `place`: the folder of the skin, or its zip file.
pub fn read(place: &Path) -> Result<Skin, Problem> {
    let damaged = |err: std::io::Error| Problem::Wrong(err.to_string());
    let (files, text) = if place.is_dir() {
        let text = std::fs::read_to_string(place.join("skin.toml")).map_err(damaged)?;
        (Files::Folder(place.to_path_buf()), text)
    } else {
        if std::fs::metadata(place).map_err(damaged)?.len() > LARGEST_ZIP {
            return Err(Problem::Wrong("the zip file is too large".to_string()));
        }
        let zip = Zip::new(std::fs::read(place).map_err(damaged)?)
            .map_err(|why| Problem::Wrong(why.to_string()))?;
        let text = zip.file("skin.toml").and_then(|bytes| String::from_utf8(bytes).ok());
        let text =
            text.ok_or_else(|| Problem::Wrong("skin.toml in the zip file cannot be read".to_string()))?;
        (Files::Zip(Arc::new(zip)), text)
    };
    let wrong = |err: toml::de::Error| Problem::Wrong(err.message().to_string());
    // The version first: what comes after it may look different some day.
    let table: toml::Table = toml::from_str(&text).map_err(wrong)?;
    match table.get("api").and_then(toml::Value::as_integer) {
        Some(API) => {}
        Some(api) if api > API => return Err(Problem::TooNew),
        _ => return Err(Problem::Wrong(format!("api = {API} is missing"))),
    }
    let description: Description = toml::from_str(&text).map_err(wrong)?;
    if description.name.trim().is_empty() {
        return Err(Problem::Wrong("the name is empty".to_string()));
    }
    Ok(Skin {
        name: description.name,
        names: description.names,
        light: description.light,
        dark: description.dark,
        one_color: description.icons.one_color,
        files,
    })
}

impl Skin {
    /// `language`: "hu", "de" …
    pub fn name(&self, language: &str) -> &str {
        self.names.get(language).filter(|name| !name.trim().is_empty()).unwrap_or(&self.name)
    }

    /// Some: it is always dark (or always light), whatever the setting says.
    pub fn always_dark(&self) -> Option<bool> {
        match (&self.light, &self.dark) {
            (None, Some(_)) => Some(true),
            (Some(_), None) => Some(false),
            _ => None,
        }
    }

    pub fn colors(&self, dark: bool) -> Colors {
        let (first, second) = if dark { (&self.dark, &self.light) } else { (&self.light, &self.dark) };
        first.as_ref().or(second.as_ref()).cloned().unwrap_or_default()
    }

    /// The SVG of an icon. `names`: what its file may be called, the best name first; `NAME-symbolic.svg` counts, too, as in
    /// the icon sets of GNOME. `ink`: the colour for skins whose icons have only one.
    /// None: it is not in the skin, or it cannot be one.
    pub fn icon(&self, names: &[&str], ink: Rgb) -> Option<Vec<u8>> {
        let mut files =
            ["", "-symbolic"].iter().flat_map(|end| names.iter().map(move |name| format!("{name}{end}.svg")));
        files.find_map(|file| self.icon_in(&file, ink))
    }

    fn icon_in(&self, file: &str, ink: Rgb) -> Option<Vec<u8>> {
        let bytes = match &self.files {
            Files::Folder(folder) => {
                let path = folder.join("icons").join(file);
                let about = std::fs::metadata(&path).ok()?;
                if !about.is_file() || about.len() > LARGEST_ICON {
                    return None;
                }
                std::fs::read(&path).ok()?
            }
            Files::Zip(zip) => zip.file(&format!("icons/{file}"))?,
        };
        if self.one_color {
            in_one_color(std::str::from_utf8(&bytes).ok()?, ink).map(String::into_bytes)
        } else {
            Some(bytes)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Files {
    Folder(PathBuf),
    Zip(Arc<Zip>),
}

/// A zip file in memory. Each file in it is only unpacked when it is needed, and nothing is written to the disk.
#[derive(Debug, PartialEq, Eq)]
struct Zip {
    bytes: Vec<u8>,
    /// By name, from the folder that has the `skin.toml`.
    files: BTreeMap<String, Packed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Packed {
    /// Where the head before the content is.
    at: usize,
    packing: u16,
    packed: usize,
    size: u32,
    sum: u32,
}

fn two(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn four(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl Zip {
    fn new(bytes: Vec<u8>) -> Result<Zip, &'static str> {
        const DAMAGED: &str = "the zip file is damaged";
        // The list of all files is at the end: after it 22 bytes, and a text of up to 65535 bytes.
        let from = bytes.len().saturating_sub(22 + 0xFFFF);
        let end = bytes[from..].windows(4).rposition(|four| four == b"PK\x05\x06").ok_or(DAMAGED)?;
        let end = bytes.get(from + end..from + end + 22).ok_or(DAMAGED)?;
        let mut rest = bytes.get(four(end, 16) as usize..).ok_or(DAMAGED)?;
        let mut files = BTreeMap::new();
        for _ in 0..two(end, 10) {
            let entry = rest.get(..46).filter(|entry| entry.starts_with(b"PK\x01\x02")).ok_or(DAMAGED)?;
            let name = 46..46 + two(entry, 28);
            let next = name.end + two(entry, 30) + two(entry, 32);
            // (Some programs on Windows write the paths their own way.)
            let name = String::from_utf8_lossy(rest.get(name).ok_or(DAMAGED)?).replace('\\', "/");
            let packed = Packed {
                at: four(entry, 42) as usize,
                packing: two(entry, 10) as u16,
                packed: four(entry, 20) as usize,
                size: four(entry, 24),
                sum: four(entry, 16),
            };
            // With a password: as if it were not there.
            if two(entry, 8) & 1 == 0 && !name.ends_with('/') {
                files.insert(name, packed);
            }
            rest = rest.get(next..).ok_or(DAMAGED)?;
        }
        // Many pack the folder, not what is in it.
        let is_one =
            |name: &&String| name.strip_suffix("/skin.toml").is_some_and(|folder| !folder.contains('/'));
        if !files.contains_key("skin.toml") {
            let mut tops = files.keys().filter(is_one).filter(|name| !name.starts_with("__MACOSX/"));
            let top = match (tops.next(), tops.next()) {
                (Some(one), None) => one.trim_end_matches("skin.toml").to_string(),
                (Some(_), Some(_)) => return Err("there is more than one skin in the zip file"),
                _ => return Err("there is no skin.toml in the zip file"),
            };
            let inside =
                files.iter().filter_map(|(name, file)| Some((name.strip_prefix(&top)?.to_string(), *file)));
            files = inside.collect();
        }
        Ok(Zip { bytes, files })
    }

    /// None: there is none, or it is damaged or too large.
    fn file(&self, name: &str) -> Option<Vec<u8>> {
        let file = self.files.get(name).filter(|file| u64::from(file.size) <= LARGEST_ICON)?;
        // Before the content there is a second head, with a name and more of any length.
        let head = self.bytes.get(file.at..)?.get(..30).filter(|head| head.starts_with(b"PK\x03\x04"))?;
        let from = file.at + 30 + two(head, 26) + two(head, 28);
        let packed = self.bytes.get(from..)?.get(..file.packed)?;
        // (Never more than it should be.)
        let most = u64::from(file.size) + 1;
        let mut content = Vec::new();
        match file.packing {
            0 => packed.take(most).read_to_end(&mut content),
            8 => flate2::read::DeflateDecoder::new(packed).take(most).read_to_end(&mut content),
            _ => return None,
        }
        .ok()?;
        let mut sum = flate2::Crc::new();
        sum.update(&content);
        (content.len() == file.size as usize && sum.sum() == file.sum).then_some(content)
    }
}

/// The same drawing with every visible part in this colour: a filter around all of it. So it does not matter how the
/// colours are written in the file (attributes, style sheets, gradients).
fn in_one_color(svg: &str, ink: Rgb) -> Option<String> {
    let start = after_root_tag(svg)?;
    let end = svg.rfind("</")?;
    if end < start {
        return None;
    }
    let color = format!("#{:06x}", ink.to_u32());
    Some(format!(
        "{}<filter id=\"exo-ink\" filterUnits=\"userSpaceOnUse\" x=\"-100%\" y=\"-100%\" width=\"300%\" height=\"300%\" \
         color-interpolation-filters=\"sRGB\"><feFlood flood-color=\"{color}\"/><feComposite operator=\"in\" \
         in2=\"SourceAlpha\"/></filter><g filter=\"url(#exo-ink)\">{}</g>{}",
        &svg[..start],
        &svg[start..end],
        &svg[end..]
    ))
}

/// The place behind `<svg …>`; None: there is no such tag, or it has no content.
fn after_root_tag(svg: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        at += svg[at..].find('<')?;
        let rest = &svg[at..];
        if rest.starts_with("<!--") {
            at += rest.find("-->")? + 3;
        } else if rest.starts_with("<svg") {
            break;
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            // (A DOCTYPE with rules of its own in it has brackets around them.)
            let bracket = rest.find('[').filter(|b| rest.find('>').is_some_and(|end| *b < end));
            let from = bracket.and_then(|b| Some(b + rest[b..].find(']')?)).unwrap_or(0);
            at += from + rest[from..].find('>')? + 1;
        } else {
            return None;
        }
    }
    let mut quote = None;
    for (place, byte) in svg.bytes().enumerate().skip(at) {
        match (quote, byte) {
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            (None, b'>') if svg.as_bytes()[place - 1] == b'/' => return None,
            (None, b'>') => return Some(place + 1),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for each test, gone afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("exo-skin-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }

        fn skin(&self, id: &str, toml: &str) -> PathBuf {
            let folder = self.0.join(id);
            std::fs::create_dir_all(folder.join("icons")).unwrap();
            std::fs::write(folder.join("skin.toml"), toml).unwrap();
            folder
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const NIGHT: &str = "api = 1\nname = \"Midnight\"\nnames = { hu = \"Éjkék\", de = \" \" }\nlater = 5\n\
                         [dark]\nwindow = \"#141a26\"\ntext = \"#E6EBF5\"\nglow = \"#ffffff\"\n";

    #[test]
    fn a_skin_is_read() {
        let folder = Folder::new("read");
        let skin = read(&folder.skin("night", NIGHT)).unwrap();
        assert_eq!((skin.name("hu"), skin.name("de"), skin.name("en")), ("Éjkék", "Midnight", "Midnight"));
        assert_eq!(skin.always_dark(), Some(true));
        let colors = skin.colors(true);
        assert_eq!((colors.window, colors.text), (Some(Rgb([20, 26, 38])), Some(Rgb([230, 235, 245]))));
        assert_eq!((colors.field, colors.alternate(), &colors), (None, None, &skin.colors(false)));

        let both = read(&folder.skin("both", "api = 1\nname = \"B\"\n[light]\n[dark]\n")).unwrap();
        let icons =
            read(&folder.skin("icons", "api = 1\nname = \"I\"\n[icons]\none-color = true\n")).unwrap();
        assert_eq!((both.always_dark(), icons.always_dark()), (None, None));
        assert!(icons.one_color && !both.one_color);
        assert_eq!(icons.colors(true), Colors::default());
    }

    #[test]
    fn what_cannot_be_used_says_why() {
        let folder = Folder::new("wrong");
        let problem = |toml: &str| read(&folder.skin("x", toml)).unwrap_err();
        assert_eq!(problem("api = 2\nname = 7\n"), Problem::TooNew);
        for toml in
            ["", "name = \"X\"", "api = 1", "api = 1\nname = \" \"", "api = 0\nname = \"X\"", "api = "]
        {
            assert!(matches!(problem(toml), Problem::Wrong(_)), "{toml}");
        }
        for color in ["red", "#12345", "#+12345", "#1234567", "#ééé"] {
            let text = format!("api = 1\nname = \"X\"\n[dark]\ntext = \"{color}\"\n");
            let Problem::Wrong(why) = problem(&text) else { panic!("{color}") };
            assert!(why.contains(color), "{why}");
        }
    }

    #[test]
    fn the_first_folder_counts() {
        let (own, program) = (Folder::new("own"), Folder::new("program"));
        own.skin("a", "api = 1\nname = \"Mine\"");
        program.skin("a", "api = 1\nname = \"Theirs\"");
        program.skin("b", "nothing");
        std::fs::create_dir(program.0.join("no-skin")).unwrap();
        let found = find(&[own.0.clone(), PathBuf::from("/not/there"), program.0.clone()]);
        let ids: Vec<&str> = found.iter().map(|found| found.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(found[0].skin.as_ref().unwrap().name("en"), "Mine");
        assert!(found[1].skin.is_err());
        let folders = [own.0.clone(), program.0.clone()];
        assert_eq!(open(&folders, "a").unwrap().name("en"), "Mine");
        for no in ["", "b", "c", "..", "../a", "/a", "a/"] {
            assert_eq!(open(&folders, no), None, "{no}");
        }
    }

    #[test]
    fn icons_come_from_the_folder() {
        let folder = Folder::new("icons-of");
        let place = folder.skin("x", "api = 1\nname = \"X\"");
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0h9\"/></svg>";
        std::fs::write(place.join("icons/zoom-in.svg"), svg).unwrap();
        std::fs::write(place.join("icons/huge.svg"), vec![b' '; LARGEST_ICON as usize + 1]).unwrap();
        std::fs::create_dir(place.join("icons/folder.svg")).unwrap();
        let ink = Rgb([1, 2, 3]);
        let mut skin = read(&place).unwrap();
        assert_eq!(skin.icon(&["zoom-in"], ink).as_deref(), Some(svg.as_bytes()));
        // Another name, and the best name first.
        std::fs::write(place.join("icons/edit-find-symbolic.svg"), "2").unwrap();
        assert_eq!(skin.icon(&["magnifier", "edit-find"], ink).as_deref(), Some(b"2".as_slice()));
        assert_eq!(skin.icon(&["edit-find", "zoom-in"], ink).as_deref(), Some(svg.as_bytes()));
        for name in ["zoom-out", "huge", "folder"] {
            assert_eq!(skin.icon(&[name], ink), None, "{name}");
        }
        skin.one_color = true;
        let one = String::from_utf8(skin.icon(&["zoom-in"], ink).unwrap()).unwrap();
        assert!(one.contains("flood-color=\"#010203\""), "{one}");
        assert!(one.ends_with("<path d=\"M0 0h9\"/></g></svg>"), "{one}");
    }

    /// As the programs that make zip files do it: packed, a head of its own before each file, a list at the end.
    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let (mut zip, mut list) = (Vec::new(), Vec::new());
        for (name, content) in files {
            let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
            packer.write_all(content.as_bytes()).unwrap();
            let (packed, mut sum) = (packer.finish().unwrap(), flate2::Crc::new());
            sum.update(content.as_bytes());
            let sizes = [sum.sum(), packed.len() as u32, content.len() as u32].map(u32::to_le_bytes).concat();
            let (at, length) = ((zip.len() as u32).to_le_bytes(), (name.len() as u16).to_le_bytes());
            let kind = [20, 0, 0, 0, 8, 0];
            zip.extend([b"PK\x03\x04".as_slice(), &kind, &[0; 4], &sizes, &length, &[4, 0]].concat());
            zip.extend([name.as_bytes(), b"more", &packed].concat());
            list.extend([b"PK\x01\x02\x14\0".as_slice(), &kind, &[0; 4], &sizes, &length].concat());
            list.extend([[0; 12].as_slice(), &at, name.as_bytes()].concat());
        }
        let count = (files.len() as u16).to_le_bytes();
        let place = [list.len() as u32, zip.len() as u32].map(u32::to_le_bytes).concat();
        zip.extend(
            [&list, b"PK\x05\x06\0\0\0\0".as_slice(), &count, &count, &place, &[2, 0], b"hi"].concat(),
        );
        zip
    }

    #[test]
    fn a_skin_in_one_file() {
        let folder = Folder::new("zip");
        let svg = "<svg>long long long long long long long long</svg>";
        let (toml, ink) = ("api = 1\nname = \"Zipped\"", Rgb([0; 3]));
        let write = |name: &str, bytes: &[u8]| std::fs::write(folder.0.join(name), bytes).unwrap();
        // As it is, inside a folder (also with what a Mac adds), and written on Windows.
        write("flat.zip", &zip(&[("icons/", ""), ("skin.toml", toml), ("icons/zoom-in.svg", svg)]));
        write(
            "deep.ZIP",
            &zip(&[
                ("__MACOSX/skin.toml", "?"),
                ("My Skin/skin.toml", toml),
                ("My Skin/icons/zoom-in.svg", svg),
            ]),
        );
        write("windows.zip", &zip(&[("skin.toml", toml), ("icons\\zoom-in.svg", svg)]));
        let folders = [folder.0.clone()];
        for id in ["flat", "deep", "windows"] {
            let skin = open(&folders, id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(skin.name("en"), "Zipped", "{id}");
            assert_eq!(skin.icon(&["magnifier", "zoom-in"], ink).as_deref(), Some(svg.as_bytes()), "{id}");
            assert_eq!(skin.icon(&["zoom-out"], ink), None);
        }

        // The folder of the same name comes first.
        folder.skin("flat", "api = 1\nname = \"Unpacked\"");
        write("notes.txt", b"no skin");
        let found = find(&folders);
        let ids: Vec<&str> = found.iter().map(|found| found.id.as_str()).collect();
        assert_eq!(ids, ["deep", "flat", "windows"]);
        assert_eq!(found[1].skin.as_ref().unwrap().name("en"), "Unpacked");
    }

    #[test]
    fn a_wrong_zip_does_no_harm() {
        let folder = Folder::new("wrong-zip");
        let file = folder.0.join("x.zip");
        let toml = "api = 1\nname = \"X\"";
        let problem = |bytes: &[u8]| {
            std::fs::write(&file, bytes).unwrap();
            read(&file).map(|skin| skin.name("en").to_string())
        };
        let good = zip(&[("skin.toml", toml), ("icons/a.svg", "<svg>abc</svg>")]);
        assert_eq!(problem(&good), Ok("X".to_string()));
        for bytes in [
            Vec::new(),
            b"no zip file at all".to_vec(),
            zip(&[]),
            zip(&[("readme.txt", "x")]),
            zip(&[("a/b/skin.toml", toml)]),
            zip(&[("a/skin.toml", toml), ("b/skin.toml", toml)]),
            zip(&[("skin.toml", &format!("{toml}{}", " ".repeat(LARGEST_ICON as usize)))]),
        ] {
            assert!(matches!(problem(&bytes), Err(Problem::Wrong(_))));
        }
        // Cut off anywhere, or with one wrong byte: a reason or the skin, never a crash and never a wrong picture.
        for at in 0..good.len() {
            let _ = problem(&good[..at]);
            let mut bytes = good.clone();
            bytes[at] ^= 0xFF;
            std::fs::write(&file, &bytes).unwrap();
            if let Ok(skin) = read(&file) {
                let icon = skin.icon(&["a"], Rgb([0; 3]));
                assert!(icon.is_none_or(|icon| icon == b"<svg>abc</svg>"), "{at}");
            }
        }
    }

    #[test]
    fn the_root_tag_is_found() {
        let head = "<?xml version=\"1.0\"?>\n<!-- <svg> -->\n<!DOCTYPE svg [ <!ENTITY a \"b\"> ]>\n<svg a=\"x>y\" b='\">'>";
        assert_eq!(after_root_tag(&format!("{head}<g/></svg>")), Some(head.len()));
        for no in ["", "text", "<html></html>", "<svg/>", "<svg a=\"", "<!-- <svg>"] {
            assert_eq!(after_root_tag(no), None, "{no}");
        }
        assert_eq!(in_one_color("</a><svg>", Rgb([0; 3])), None);
    }

    #[test]
    fn colours_for_qt() {
        assert_eq!(Rgb([0x4c, 0x8d, 0xff]).ink(), Rgb([0; 3]));
        assert_eq!(Rgb([0x8a, 0x3b, 0x12]).ink(), Rgb([255; 3]));
        assert!(Colors::default().qt_roles().is_empty());
        let given = |value| Some(Rgb::from_u32(value));
        let colors = Colors {
            window: given(0x101010),
            text: given(0xf0f0f0),
            field: given(0x000000),
            ..Colors::default()
        };
        let roles: BTreeMap<u32, Rgb> = colors.qt_roles().into_iter().collect();
        assert_eq!((roles[&10], roles[&0], roles[&9]), (Rgb([16; 3]), Rgb([240; 3]), Rgb([0; 3])));
        assert_eq!(roles[&16], Rgb([8; 3]));
        // Nothing about buttons, borders and what is chosen.
        assert!([1, 3, 5, 12, 13, 14, 21].iter().all(|role| !roles.contains_key(role)));
        assert_eq!(colors.disabled().unwrap().to_u32() >> 16, 0x75);

        // A pale accent gets darker as a text, one that can be read stays.
        let pale = Colors {
            window: given(0xeaf2f8),
            text: given(0x24323d),
            accent: given(0x8cc6e8),
            ..Colors::default()
        };
        let ink = pale.accent_ink().unwrap();
        assert!(ink.contrast(Rgb::from_u32(0xeaf2f8)) >= 4.5 && ink != Rgb::from_u32(0x24323d), "{ink:?}");
        let clear = Colors { accent: given(0x0033cc), window: given(0xffffff), ..Colors::default() };
        assert_eq!((clear.accent_ink(), Colors::default().accent_ink()), (given(0x0033cc), None));
    }
}
