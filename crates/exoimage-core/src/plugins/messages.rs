// What the viewer (or ExoImageBrowser) and a plugin that is a program say to each other: one JSON object in each line, its kind in the
// field "type" (docs/plugins.md). The plugins include this file with `#[path]`, so both sides mean the same and they do not need this
// whole crate. Unknown kinds and unknown fields are left out by both.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// `api` in the plugin.toml of a program. 1 were lines with tabs.
pub const API: u32 = 2;

/// A line with its end.
pub fn pack(message: &impl Serialize) -> Vec<u8> {
    let mut line = serde_json::to_vec(message).unwrap_or_default();
    line.push(b'\n');
    line
}

/// None: no message, or one that this version does not know.
pub fn unpack<T: DeserializeOwned>(line: &[u8]) -> Option<T> {
    serde_json::from_slice(line).ok()
}

/// A plugin says something. (The viewer itself does not use it.)
#[allow(dead_code)]
pub fn say(message: &impl Serialize) {
    let mut out = std::io::stdout().lock();
    if out.write_all(&pack(message)).and_then(|()| out.flush()).is_err() {
        // The viewer is gone.
        std::process::exit(0);
    }
}

/// For whoever writes a plugin: a line that is no message at all (a library that prints something) disturbs nothing, but is told.
pub fn note_if_strange(line: &[u8]) {
    let text = String::from_utf8_lossy(line);
    let text = text.trim();
    if !text.is_empty() && unpack::<serde_json::Map<String, serde_json::Value>>(line).is_none() {
        eprintln!("plugin, not a message: {}", text.chars().take(200).collect::<String>());
    }
}

/// The name of a file. On Linux it can be bytes that are no text: then they are there, too, as a list of numbers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileName {
    #[serde(default)]
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path_bytes: Option<Vec<u8>>,
}

impl From<&Path> for FileName {
    fn from(path: &Path) -> Self {
        let path_bytes = path.to_str().is_none().then(|| bytes_of(path));
        FileName { path: path.to_string_lossy().into_owned(), path_bytes }
    }
}

impl From<FileName> for PathBuf {
    fn from(name: FileName) -> Self {
        #[cfg(unix)]
        if let Some(bytes) = name.path_bytes {
            return <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes).into();
        }
        name.path.into()
    }
}

#[cfg(unix)]
pub fn bytes_of(path: &Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
}

#[cfg(not(unix))]
pub fn bytes_of(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

// ---------------------------------------------------------------------------------------------------------------
// Actions

/// The pixels of a picture in memory that both see.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    pub memory: String,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
}

/// The viewer to a program with actions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ActionOrder {
    Run {
        action: String,
        /// None: the action gets only the name of the file.
        #[serde(flatten)]
        picture: Option<Shared>,
        #[serde(flatten)]
        file: FileName,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        settings: BTreeMap<String, String>,
    },
    /// The answer to `Image`.
    Memory { name: String },
    /// The result is not wanted any more.
    Cancel,
}

/// And back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ActionNews {
    /// From 0 to 1.
    Progress {
        value: f32,
    },
    /// Asks for memory for the result.
    Image {
        width: u32,
        height: u32,
        channels: u32,
    },
    /// The same for 16 bits: two bytes per colour, the lower one first. (Only from a plugin that reads files.)
    DeepImage {
        width: u32,
        height: u32,
        channels: u32,
    },
    /// The colour profile of the image, as Base64. (Only from a plugin that reads files.)
    Profile {
        data: String,
    },
    /// A result for the user to read.
    Text {
        text: String,
    },
    /// A result for the viewer itself.
    Data {
        data: serde_json::Value,
    },
    /// "graphics" or "processor", and why it was not the graphics card.
    Used {
        device: String,
        #[serde(default)]
        reason: String,
    },
    Failed {
        #[serde(default)]
        reason: String,
        /// So much memory would have to be free.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gigabytes: Option<f64>,
    },
    Cancelled,
    Done,
}

// ---------------------------------------------------------------------------------------------------------------
// Videos

/// The viewer to the player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum PlayerOrder {
    Open {
        #[serde(flatten)]
        file: FileName,
    },
    Close,
    Set {
        property: String,
        value: String,
    },
    Do {
        command: Vec<String>,
    },
    /// Draws into this memory from now on: two pictures, one after the other.
    Picture {
        memory: String,
        number: u64,
        width: usize,
        height: usize,
    },
    /// The picture at this place of the memory with this number was shown.
    Taken {
        number: u64,
        place: usize,
    },
    Grab {
        memory: String,
        width: usize,
        height: usize,
    },
}

/// And back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum PlayerNews {
    Opened {
        #[serde(flatten)]
        file: FileName,
    },
    Failed {
        #[serde(flatten)]
        file: FileName,
        reason: String,
    },
    Shown,
    Is {
        property: String,
        value: String,
    },
    Ready {
        number: u64,
    },
    Frame {
        number: u64,
        place: usize,
    },
    Grabbed {
        done: bool,
    },
    Error {
        reason: String,
    },
    /// Only after the start with "version".
    Version {
        text: String,
    },
    /// Only after the start with "still": the pixels follow this line.
    Picture {
        width: u32,
        height: u32,
    },
}

// ---------------------------------------------------------------------------------------------------------------
// Documents

/// The viewer to a program that shows documents. `id`: the number of an open file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum DocumentOrder {
    Open {
        id: u64,
        #[serde(flatten)]
        file: FileName,
        #[serde(default)]
        password: String,
    },
    /// The piece at `x`, `y` of a page that is so large.
    Draw {
        id: u64,
        memory: String,
        length: usize,
        page: usize,
        page_width: u32,
        page_height: u32,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    Text {
        id: u64,
        page: usize,
    },
    Close {
        id: u64,
    },
}

/// And back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum DocumentNews {
    Opened {
        id: u64,
        #[serde(default)]
        title: String,
        #[serde(default)]
        author: String,
        /// Width and height of every page in points.
        pages: Vec<[f64; 2]>,
    },
    Refused {
        id: u64,
        reason: String,
        #[serde(default)]
        detail: String,
    },
    Drawn {
        id: u64,
        done: bool,
    },
    /// None: the page has no text of its own.
    Text {
        id: u64,
        text: Option<String>,
    },
}

impl DocumentNews {
    pub fn id(&self) -> u64 {
        match self {
            DocumentNews::Opened { id, .. }
            | DocumentNews::Refused { id, .. }
            | DocumentNews::Drawn { id, .. }
            | DocumentNews::Text { id, .. } => *id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(message: &impl Serialize) -> String {
        String::from_utf8(pack(message)).unwrap()
    }

    /// What docs/plugins.md shows to others: it has to stay like this.
    #[test]
    fn the_lines_look_as_described() {
        let picture = Some(Shared { memory: "/m".into(), width: 8, height: 6, channels: 3 });
        let file = FileName::from(Path::new("/a/\"b\"\t\n.jpg"));
        let settings = BTreeMap::from([("device".to_string(), "processor".to_string())]);
        let run = ActionOrder::Run { action: "x".into(), picture, file, settings };
        let line = concat!(
            r#"{"type":"run","action":"x","memory":"/m","width":8,"height":6,"channels":3,"#,
            r#""path":"/a/\"b\"\t\n.jpg","settings":{"device":"processor"}}"#,
            "\n"
        );
        assert_eq!(text(&run), line);
        assert_eq!(unpack(line.as_bytes()), Some(run));
        assert_eq!(text(&ActionOrder::Cancel), "{\"type\":\"cancel\"}\n");
        let failed = ActionNews::Failed { reason: "why".into(), gigabytes: None };
        assert_eq!(text(&failed), "{\"type\":\"failed\",\"reason\":\"why\"}\n");
        let opened =
            DocumentNews::Opened { id: 7, title: "".into(), author: "".into(), pages: vec![[595.5, 842.0]] };
        assert_eq!(
            text(&opened),
            "{\"type\":\"opened\",\"id\":7,\"title\":\"\",\"author\":\"\",\"pages\":[[595.5,842.0]]}\n"
        );
        let read = |line: &str| unpack::<PlayerNews>(line.as_bytes());
        assert_eq!(
            read(r#"{"type":"frame","number":3,"place":1}"#),
            Some(PlayerNews::Frame { number: 3, place: 1 })
        );
    }

    #[test]
    fn what_is_missing_or_unknown() {
        let read = |line: &str| unpack::<ActionOrder>(line.as_bytes());
        // Only the name of a file; a field of a later version; the end of a line of Windows.
        let run = read("{\"later\":[1],\"type\":\"run\",\"action\":\"x\",\"path\":\"a\"}\r\n");
        let Some(ActionOrder::Run { picture: None, file, settings, .. }) = run else { panic!("{run:?}") };
        assert!(settings.is_empty() && PathBuf::from(file) == Path::new("a"));
        for line in
            ["", "Loading…", "7", "run\tx", r#"{"type":"later"}"#, r#"{"type":"memory"}"#, r#"{"type":"#]
        {
            assert_eq!(read(line), None, "{line}");
        }
        let whole = |line: &str| unpack::<ActionNews>(line.as_bytes());
        assert_eq!(whole(r#"{"type":"progress","value":1}"#), Some(ActionNews::Progress { value: 1.0 }));
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_no_text() {
        let name: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(b"/a/\xe9.jpg".to_vec());
        let path = PathBuf::from(name);
        let order = PlayerOrder::Open { file: path.as_path().into() };
        let line = text(&order);
        assert!(line.contains("\"path_bytes\":[47,97,47,233,46,106,112,103]"), "{line}");
        let Some(PlayerOrder::Open { file }) = unpack(line.as_bytes()) else { panic!("{line}") };
        assert_eq!(PathBuf::from(file), path);
    }
}
