// Plugins: a folder with a `plugin.toml` in one of the `plugins` folders. Two kinds: a program of its own, which gets the picture in
// memory that both see, and a library that is loaded into this program and gets the address of the pixels. For those who write one:
// docs/plugins.md of ExoImageViewer. The same for both programs; what differs is in `Host`, and the windows are their own matter.

pub mod messages;
pub mod models;
pub mod shared_memory;

use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use base64::prelude::{Engine, BASE64_STANDARD};
use image::DynamicImage;
use serde::Deserialize;

use messages::{note_if_strange, pack, unpack, ActionNews, ActionOrder, Shared};
use models::Model;
use shared_memory::SharedMemory;

/// Of the plugin.toml of a library, and its functions. (Of a program: `messages::API`.)
const LIBRARY_API: u32 = 1;
/// Why a program cannot be used that still speaks as with api = 1 (the window has a text for it).
pub const OLDER: &str = "older";
/// A program with `keep_running` that has had nothing to do for so long is ended.
const REST: Duration = Duration::from_secs(300);
/// After "cancel" a program has this time to stop by itself.
const LAST_WORDS: Duration = Duration::from_secs(5);
/// No picture is larger on a side.
const LARGEST_SIDE: u32 = 65_535;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Program,
    Library,
}

/// What an action works with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Input {
    #[default]
    Image,
    /// Only the selected part; without a selection the whole image.
    Selection,
    /// Only the name of the file.
    Path,
    /// The image, see-through where the user has painted over it (src/app/clear.rs of the viewer).
    Marked,
}

/// For the text of the menu only: what really comes back decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    #[default]
    Image,
    Text,
    /// Something for the program itself: the action is not in the menu.
    Data,
    None,
}

/// Texts by language ("de", "hu").
pub type Names = BTreeMap<String, String>;

/// The one for this language, else the usual one.
pub fn in_language<'a>(names: &'a Names, usual: &'a str, language: &str) -> &'a str {
    names.get(language).map_or(usual, String::as_str)
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// The label in other languages.
    #[serde(default)]
    pub labels: Names,
    /// The models without which it cannot be done.
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub input: Input,
    #[serde(default)]
    pub output: Output,
}

/// `[player]`: the plugin shows files that the viewer cannot open itself (videos); the talk with it: src/video.rs there.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PlayerPart {
    /// Endings of file names in lower case.
    pub types: Vec<String>,
    pub library: Option<Needed>,
}

/// `[document]`: the plugin shows files page by page (PDF ...); the talk with it: src/documents.rs of the viewer.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DocumentPart {
    /// Endings of file names in lower case.
    pub types: Vec<String>,
}

/// `[pictures]`: the plugin reads the pictures of files that the program cannot read itself; see `read_picture`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PicturesPart {
    /// Endings of file names in lower case.
    pub types: Vec<String>,
}

/// A library of the system without which a plugin does nothing: the viewer looks for it and tells the plugin the place.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Needed {
    pub name: String,
    #[serde(default)]
    pub linux: String,
    #[serde(default)]
    pub windows: String,
    #[serde(default)]
    pub macos: String,
}

impl Needed {
    pub fn file(&self) -> &str {
        if cfg!(windows) {
            &self.windows
        } else if cfg!(target_os = "macos") {
            &self.macos
        } else {
            &self.linux
        }
    }
}

/// `plugin.toml`
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Plugin {
    pub api: u32,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub version: String,
    /// Without the ending of the system.
    pub file: String,
    #[serde(default)]
    pub keep_running: bool,
    #[serde(default, rename = "action")]
    pub actions: Vec<Action>,
    pub player: Option<PlayerPart>,
    pub document: Option<DocumentPart>,
    pub pictures: Option<PicturesPart>,
    /// The name in other languages.
    #[serde(default)]
    pub names: Names,
    #[serde(default, rename = "model")]
    pub models: Vec<Model>,
    /// The name of the folder; the settings hold it for those that are switched on.
    #[serde(skip)]
    pub id: String,
    #[serde(skip)]
    pub folder: PathBuf,
    /// Its program may also lie in one of these (`Host::elsewhere`).
    #[serde(skip)]
    pub elsewhere: Vec<PathBuf>,
    /// `Host::kept`
    #[serde(skip)]
    pub kept: usize,
}

/// What differs between the programs that have plugins.
#[derive(Clone, Default)]
pub struct Host {
    /// All folders with plugins, the one of the user first: if a plugin is in two of them, the first counts.
    pub folders: Vec<PathBuf>,
    /// Those of `folders` that came with the program.
    pub program: Vec<PathBuf>,
    /// The names of its own plugins: on until the user switches them off, if they lie in a folder of the program. All others are off
    /// until they are switched on.
    pub own: &'static [&'static str],
    /// Further folders in which the program of a plugin may lie; it gets the folder of the plugin and its name.
    pub elsewhere: Option<fn(&Path, &str) -> Vec<PathBuf>>,
    /// So many programs of one plugin with `keep_running` stay for the next actions, at least one. (Any number of actions can run at
    /// the same time, each in a program of its own.)
    pub kept: usize,
}

/// What the user has switched, by the names of the folders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Switched {
    pub on: Vec<String>,
    /// Only of those that come with the program.
    pub off: Vec<String>,
}

/// A folder that is there, and what is wrong with it if it cannot be used.
pub struct Found {
    pub id: String,
    /// It came with the program.
    pub own: bool,
    pub plugin: Result<Plugin, String>,
}

impl Found {
    pub fn is_on(&self, switched: &Switched) -> bool {
        is_on(&self.id, self.own, switched)
    }
}

fn is_on(id: &str, own: bool, switched: &Switched) -> bool {
    let has = |list: &[String]| list.iter().any(|other| other == id);
    if own {
        !has(&switched.off)
    } else {
        has(&switched.on)
    }
}

impl Host {
    fn came_with_the_program(&self, id: &str, folder: &Path) -> bool {
        self.own.contains(&id) && self.program.iter().any(|own| folder.parent() == Some(own))
    }

    /// Everything that is there, by name.
    pub fn all(&self) -> Vec<Found> {
        let mut found = BTreeMap::new();
        for entry in
            self.folders.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten()
        {
            let folder = entry.path();
            let id = entry.file_name().to_string_lossy().into_owned();
            if folder.join("plugin.toml").is_file() && !found.contains_key(&id) {
                found.insert(id.clone(), (self.came_with_the_program(&id, &folder), self.read(&folder)));
            }
        }
        found.into_iter().map(|(id, (own, plugin))| Found { id, own, plugin }).collect()
    }

    /// Only the files of those that are switched on are read.
    pub fn switched_on(&self, switched: &Switched) -> Vec<Plugin> {
        let mut ids: Vec<&str> = switched.on.iter().map(String::as_str).collect();
        ids.extend(self.own.iter().filter(|own| !switched.on.iter().any(|id| id == *own)));
        let find = |id: &str| {
            // (The settings are a text file: only a plain name.)
            let plain = matches!(Path::new(id).components().collect::<Vec<_>>()[..], [Component::Normal(_)]);
            let mut folders = self.folders.iter().map(|folder| folder.join(id));
            let folder = folders.find(|folder| plain && folder.join("plugin.toml").is_file())?;
            let on = is_on(id, self.came_with_the_program(id, &folder), switched);
            on.then(|| self.read(&folder).ok()).flatten()
        };
        ids.into_iter().filter_map(find).collect()
    }

    /// The plugin in this folder, or what is wrong with it.
    pub fn read(&self, folder: &Path) -> Result<Plugin, String> {
        let text = std::fs::read_to_string(folder.join("plugin.toml")).map_err(|err| err.to_string())?;
        let mut plugin: Plugin = toml::from_str(&text).map_err(|err| err.message().to_string())?;
        plugin.id = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        plugin.folder = folder.to_path_buf();
        plugin.elsewhere = self.elsewhere.map(|more| more(folder, &plugin.id)).unwrap_or_default();
        plugin.kept = self.kept;
        let wanted = match plugin.kind {
            Kind::Program => messages::API,
            Kind::Library => LIBRARY_API,
        };
        if plugin.api < wanted {
            return Err(OLDER.into());
        }
        if plugin.api > wanted {
            return Err(format!("api = {} (this program: {wanted})", plugin.api));
        }
        let shows_files = plugin.player.is_some() || plugin.document.is_some() || plugin.pictures.is_some();
        if plugin.actions.is_empty() && !shows_files {
            return Err("no [[action]]".into());
        }
        if shows_files && plugin.kind != Kind::Program {
            return Err("[player], [document], [pictures]: type = \"program\"".into());
        }
        plugin.models.iter().try_for_each(Model::check)?;
        plugin.path().map(|_| plugin)
    }
}

impl Plugin {
    /// There is an engine for this kind of computer (or none is needed).
    pub fn models_offered(&self) -> bool {
        self.models.iter().filter(|model| model.engine).all(Model::is_offered)
    }

    /// The models that this action needs are in the folder.
    pub fn is_ready(&self, action: &Action, folder: &Path) -> bool {
        let there = |id: &String| self.models.iter().any(|model| model.id == *id && model.is_there(folder));
        action.needs.iter().all(there)
            && self.models.iter().filter(|model| model.engine).all(|model| model.is_there(folder))
    }

    /// The program or library; it has to be inside the folder.
    pub fn path(&self) -> Result<PathBuf, String> {
        let file = Path::new(&self.file);
        if self.file.is_empty() || !file.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(format!("file = \"{}\"", self.file));
        }
        let ending = match self.kind {
            Kind::Program => std::env::consts::EXE_SUFFIX,
            Kind::Library => std::env::consts::DLL_SUFFIX,
        };
        let in_folder = |folder: &Path| {
            let plain = folder.join(file);
            let mut full = plain.clone().into_os_string();
            full.push(ending);
            // (With the name as it stands: a script on Linux, for example.)
            [PathBuf::from(full), plain]
        };
        let full = in_folder(&self.folder)[0].clone();
        in_folder(&self.folder)
            .into_iter()
            .chain(self.elsewhere.iter().flat_map(|folder| in_folder(folder)))
            .find(|path| path.is_file())
            .ok_or_else(|| format!("{}: not found", full.display()))
    }
}

/// A part of an image, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// What an action gets.
pub struct Job {
    pub action: String,
    /// None: only the name of the file.
    pub image: Option<Arc<DynamicImage>>,
    /// Only this part of the image.
    pub part: Option<Area>,
    /// "" for a picture that is not saved yet.
    pub path: PathBuf,
    /// What the user has set for this plugin: name and value.
    pub set: Vec<(&'static str, String)>,
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Image(DynamicImage),
    Text(String),
    /// For the program itself, not for the user.
    Data(serde_json::Value),
    Nothing,
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    Cancelled,
    /// A picture of this size does not fit into the memory.
    TooLarge(u32, u32),
    /// The plugin needs so much free memory, in gigabytes.
    Memory(String),
    /// The plugin ended without an answer.
    Ended,
    /// What the plugin or the system said.
    Said(String),
}

/// How far it is (0 to 1), and whether the user wants it to stop.
pub struct Progress {
    pub report: Box<dyn Fn(f32) + Send + Sync>,
    pub cancelled: Arc<AtomicBool>,
    /// What the plugin says about how it was done.
    pub used: Mutex<Option<Used>>,
    /// Gets what a plugin says beyond the messages that all know.
    pub other: Option<Other>,
}

pub type Other = Box<dyn Fn(&serde_json::Value) + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
pub struct Used {
    pub graphics: bool,
    /// Why not the graphics card.
    pub why: String,
}

/// Runs an action and waits for its end: not on the thread of the window.
pub fn run(plugin: &Plugin, job: &Job, progress: &Progress) -> Result<Answer, Problem> {
    let path = plugin.path().map_err(Problem::Said)?;
    match plugin.kind {
        Kind::Program => run_program(plugin, &path, job, progress, &mut None),
        Kind::Library => run_library(&path, job, progress),
    }
}

/// The pixels of the image (or of its part) as they lie in the memory: 3 or 4 bytes each, rows of `stride` bytes.
struct Pixels<'a> {
    bytes: &'a [u8],
    width: u32,
    height: u32,
    stride: usize,
    channels: u32,
}

/// Other kinds of pictures (grey, 16 bits) are turned into one of these two; that is the only copy.
fn plain(image: &DynamicImage) -> Option<DynamicImage> {
    match image {
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_) => None,
        other if other.color().has_alpha() => Some(DynamicImage::ImageRgba8(other.to_rgba8())),
        other => Some(DynamicImage::ImageRgb8(other.to_rgb8())),
    }
}

fn pixels<'a>(image: &'a DynamicImage, part: Option<Area>) -> Option<Pixels<'a>> {
    let channels = u32::from(image.color().channel_count());
    let stride = image.width() as usize * channels as usize;
    let all = image.as_bytes();
    let whole = Area { x: 0, y: 0, w: image.width(), h: image.height() };
    let part = part.unwrap_or(whole);
    let inside = |from: u32, length: u32, side: u32| {
        length > 0 && from.checked_add(length).is_some_and(|end| end <= side)
    };
    if !inside(part.x, part.w, image.width()) || !inside(part.y, part.h, image.height()) {
        return None;
    }
    let start = part.y as usize * stride + part.x as usize * channels as usize;
    let length = (part.h as usize - 1) * stride + part.w as usize * channels as usize;
    Some(Pixels { bytes: all.get(start..start + length)?, width: part.w, height: part.h, stride, channels })
}

/// The bytes of a result, if the size makes sense and there is room for it `copies` times.
fn room_for(width: u32, height: u32, channels: u32, copies: u64) -> Result<usize, Problem> {
    if !(1..=LARGEST_SIDE).contains(&width)
        || !(1..=LARGEST_SIDE).contains(&height)
        || !(3..=4).contains(&channels)
    {
        return Err(Problem::Said(format!("{width} x {height} x {channels}")));
    }
    let bytes = u64::from(width) * u64::from(height) * u64::from(channels);
    let enough = crate::memory::free().is_none_or(|free| bytes * copies + crate::memory::RESERVE / 2 <= free);
    match usize::try_from(bytes) {
        Ok(bytes) if enough => Ok(bytes),
        _ => Err(Problem::TooLarge(width, height)),
    }
}

fn picture(width: u32, height: u32, channels: u32, bytes: Vec<u8>) -> Option<DynamicImage> {
    if channels == 3 {
        image::RgbImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgb8)
    } else {
        image::RgbaImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgba8)
    }
}

fn deep_picture(width: u32, height: u32, channels: u32, values: Vec<u16>) -> Option<DynamicImage> {
    if channels == 3 {
        image::ImageBuffer::from_raw(width, height, values).map(DynamicImage::ImageRgb16)
    } else {
        image::ImageBuffer::from_raw(width, height, values).map(DynamicImage::ImageRgba16)
    }
}

/// The picture of a file and its colour profile, from a plugin with a `[pictures]` part. A content that is only in the memory stays
/// there: the plugin gets a shared piece of it.
pub fn read_picture(
    plugin: &Plugin,
    file: crate::image_io::LayeredFile,
) -> Result<(DynamicImage, Option<Vec<u8>>), Problem> {
    use crate::image_io::LayeredFile;
    let (mut path, mut set, mut given) = (PathBuf::new(), Vec::new(), None);
    match file {
        LayeredFile::Path(of) => path = std::path::absolute(of).unwrap_or_else(|_| of.to_path_buf()),
        LayeredFile::Data(data) => {
            let memory = SharedMemory::create(data.len()).map_err(|err| Problem::Said(err.to_string()))?;
            // SAFETY: the plugin does not know of the memory yet.
            unsafe { memory.bytes_mut(0, data.len()) }.copy_from_slice(data);
            set = vec![("content", memory.name().to_string()), ("length", data.len().to_string())];
            given = Some(memory);
        }
    }
    let progress =
        Progress { report: Box::new(|_| ()), cancelled: Arc::default(), used: Mutex::default(), other: None };
    let job = Job { action: "picture".into(), image: None, part: None, path, set };
    let program = plugin.path().map_err(Problem::Said)?;
    let mut profile = None;
    let answer = run_program(plugin, &program, &job, &progress, &mut profile)?;
    drop(given);
    match answer {
        Answer::Image(image) => Ok((image, profile)),
        _ => Err(Problem::Ended),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// A program

struct Running {
    child: Child,
    input: ChildStdin,
    lines: Receiver<Vec<u8>>,
    idle_since: Instant,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Programs with `keep_running` between two actions, by the name of the plugin.
static KEPT: Mutex<BTreeMap<String, Vec<Running>>> = Mutex::new(BTreeMap::new());

fn kept() -> MutexGuard<'static, BTreeMap<String, Vec<Running>>> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Switched off, or the end of this program.
pub fn end_kept(stay: impl Fn(&str) -> bool) {
    kept().retain(|id, _| stay(id));
}

/// To start the program of a plugin.
pub fn command(path: &Path, folder: &Path) -> Command {
    #[cfg(unix)]
    {
        // Copied from another system or synchronized, it may have lost the mark of a program.
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).map_or(0o755, |meta| meta.permissions().mode());
        if mode & 0o111 == 0 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o755));
        }
    }
    let mut command = Command::new(path);
    command.current_dir(folder);
    #[cfg(windows)]
    {
        // No black window for a console program.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}

/// Starts it. A file that was just written (a plugin that was loaded down) can be "busy" on Linux: another thread that starts a
/// program at the same moment holds it open until that one runs. This passes after some milliseconds.
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    let begun = Instant::now();
    loop {
        match command.spawn() {
            Err(err)
                if err.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && begun.elapsed() < Duration::from_secs(3) =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

fn start(path: &Path, folder: &Path) -> Result<Running, Problem> {
    let mut command = command(path, folder);
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let said = |err: std::io::Error| Problem::Said(format!("{}: {err}", path.display()));
    let mut child = spawn(&mut command).map_err(said)?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(Problem::Ended);
    };
    let (sender, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    Ok(Running { child, input, lines, idle_since: Instant::now() })
}

/// `icc`: here goes the colour profile of the picture if the program tells one.
fn run_program(
    plugin: &Plugin,
    path: &Path,
    job: &Job,
    progress: &Progress,
    icc: &mut Option<Vec<u8>>,
) -> Result<Answer, Problem> {
    let earlier = kept().get_mut(&plugin.id).and_then(|programs| {
        programs.retain_mut(|running| matches!(running.child.try_wait(), Ok(None)));
        programs.pop()
    });
    let mut running = match earlier {
        Some(running) => running,
        None => start(path, &plugin.folder)?,
    };
    let answer = talk(&mut running, job, progress, icc);
    if plugin.keep_running && answer.is_ok() {
        running.idle_since = Instant::now();
        let mut kept_now = kept();
        let programs = kept_now.entry(plugin.id.clone()).or_default();
        // (The oldest one goes if there are too many.)
        programs.push(running);
        let too_many = programs.len().saturating_sub(plugin.kept.max(1));
        programs.drain(..too_many);
        drop(kept_now);
        std::thread::spawn(|| {
            std::thread::sleep(REST + Duration::from_secs(1));
            kept().retain(|_, programs| {
                programs.retain(|running| running.idle_since.elapsed() < REST);
                !programs.is_empty()
            });
        });
    }
    answer
}

fn talk(
    running: &mut Running,
    job: &Job,
    progress: &Progress,
    icc: &mut Option<Vec<u8>>,
) -> Result<Answer, Problem> {
    let said = |err: std::io::Error| Problem::Said(err.to_string());
    // The picture, copied once into memory that the program sees; it goes with the end of this function.
    let mut given = None;
    let mut shared = None;
    if let Some(image) = &job.image {
        let other = plain(image);
        let source = pixels(other.as_ref().unwrap_or(image), job.part).ok_or(Problem::Ended)?;
        let length = room_for(source.width, source.height, source.channels, 1)?;
        let memory = SharedMemory::create(length).map_err(said)?;
        let row = source.width as usize * source.channels as usize;
        // SAFETY: the program does not know of the memory yet.
        let target = unsafe { memory.bytes_mut(0, length) };
        for (to, from) in target.chunks_exact_mut(row).zip(source.bytes.chunks(source.stride)) {
            to.copy_from_slice(&from[..row]);
        }
        shared = Some(Shared {
            memory: memory.name().to_string(),
            width: source.width,
            height: source.height,
            channels: source.channels,
        });
        given = Some(memory);
    }
    let run = ActionOrder::Run {
        action: job.action.clone(),
        picture: shared,
        file: job.path.as_path().into(),
        settings: job.set.iter().map(|(name, value)| (name.to_string(), value.clone())).collect(),
    };
    running.input.write_all(&pack(&run)).map_err(said)?;

    let mut result: Option<(SharedMemory, u32, u32, u32, bool)> = None;
    let mut answer = None;
    let mut stop_at: Option<Instant> = None;
    loop {
        if stop_at.is_none() && progress.cancelled.load(Ordering::Relaxed) {
            let _ = running.input.write_all(&pack(&ActionOrder::Cancel));
            stop_at = Some(Instant::now() + LAST_WORDS);
        }
        if stop_at.is_some_and(|time| Instant::now() > time) {
            // (Dropping it ends it.)
            return Err(Problem::Cancelled);
        }
        let line = match running.lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(if stop_at.is_some() { Problem::Cancelled } else { Problem::Ended });
            }
        };
        match unpack(&line) {
            Some(ActionNews::Progress { value }) => (progress.report)(value.clamp(0.0, 1.0)),
            Some(
                ref news @ (ActionNews::Image { width, height, channels }
                | ActionNews::DeepImage { width, height, channels }),
            ) => {
                // Twice: at the end it is copied into the memory of the image.
                let deep = matches!(news, ActionNews::DeepImage { .. });
                let length = room_for(width, height, channels, if deep { 4 } else { 2 })?;
                let length = if deep { length * 2 } else { length };
                let memory = SharedMemory::create(length).map_err(said)?;
                let name = memory.name().to_string();
                running.input.write_all(&pack(&ActionOrder::Memory { name })).map_err(said)?;
                result = Some((memory, width, height, channels, deep));
            }
            Some(ActionNews::Used { device, reason }) => {
                let used = Used { graphics: device == "graphics", why: reason };
                *progress.used.lock().unwrap_or_else(PoisonError::into_inner) = Some(used);
            }
            Some(ActionNews::Profile { data }) => *icc = BASE64_STANDARD.decode(data).ok(),
            Some(ActionNews::Text { text }) => answer = Some(Answer::Text(text)),
            Some(ActionNews::Data { data }) => answer = Some(Answer::Data(data)),
            Some(ActionNews::Failed { gigabytes: Some(gigabytes), .. }) => {
                return Err(Problem::Memory(format!("{gigabytes:.1}")));
            }
            Some(ActionNews::Failed { reason, .. }) => return Err(Problem::Said(reason)),
            Some(ActionNews::Cancelled) => return Err(Problem::Cancelled),
            Some(ActionNews::Done) => break,
            None => match unpack::<serde_json::Value>(&line) {
                // It waits for the memory, but this is no size.
                Some(other) if other["type"] == "image" || other["type"] == "deep-image" => {
                    return Err(Problem::Said(other.to_string()))
                }
                // What only one plugin says, or a later version.
                Some(other) if other["type"].is_string() => {
                    progress.other.iter().for_each(|tell| tell(&other))
                }
                _ => note_if_strange(&line),
            },
        }
    }
    drop(given);
    if let Some((memory, width, height, channels, deep)) = result {
        let length = width as usize * height as usize * channels as usize * if deep { 2 } else { 1 };
        // SAFETY: with "done" the program has said that it does not write any more.
        let bytes = unsafe { memory.bytes(0, length) };
        if deep {
            let values = bytes.as_chunks::<2>().0.iter().map(|two| u16::from_le_bytes(*two)).collect();
            return deep_picture(width, height, channels, values).map(Answer::Image).ok_or(Problem::Ended);
        }
        let bytes = bytes.to_vec();
        return picture(width, height, channels, bytes).map(Answer::Image).ok_or(Problem::Ended);
    }
    Ok(answer.unwrap_or(Answer::Nothing))
}

// ---------------------------------------------------------------------------------------------------------------
// A library. The same structures stand in docs/exoimageviewer_plugin.h: never change them, only add at the end.

#[repr(C)]
struct ExoImage {
    size: u32,
    width: u32,
    height: u32,
    channels: u32,
    stride: u64,
    pixels: *const u8,
    path: *const c_char,
}

#[repr(C)]
struct ExoHost {
    size: u32,
    context: *mut c_void,
    new_image: extern "C" fn(*mut c_void, u32, u32, u32) -> *mut u8,
    set_text: extern "C" fn(*mut c_void, *const c_char),
    progress: extern "C" fn(*mut c_void, f32) -> i32,
    fail: extern "C" fn(*mut c_void, *const c_char),
}

/// Behind `context`. The library may call from several threads.
struct Context<'a> {
    progress: &'a Progress,
    result: Mutex<Given>,
}

#[derive(Default)]
struct Given {
    image: Option<(u32, u32, u32, Vec<u8>)>,
    text: Option<String>,
    problem: Option<Problem>,
}

impl Context<'_> {
    fn result(&self) -> MutexGuard<'_, Given> {
        self.result.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// # Safety
/// `context` is the one of this run.
unsafe fn context<'a>(context: *mut c_void) -> &'a Context<'a> {
    // SAFETY: the library gives back what it got, during the run.
    unsafe { &*context.cast::<Context<'a>>() }
}

/// # Safety
/// `text` is null or a text of C.
unsafe fn text_of(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: not null, and by the agreement with a 0 at its end.
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

/// Room for the result, or null.
extern "C" fn new_image(place: *mut c_void, width: u32, height: u32, channels: u32) -> *mut u8 {
    // SAFETY: see `context`.
    let context = unsafe { context(place) };
    let mut result = context.result();
    match room_for(width, height, channels, 1) {
        Ok(length) => {
            let mut bytes = vec![0; length];
            let address = bytes.as_mut_ptr();
            result.image = Some((width, height, channels, bytes));
            address
        }
        Err(problem) => {
            result.problem = Some(problem);
            std::ptr::null_mut()
        }
    }
}

extern "C" fn set_text(place: *mut c_void, text: *const c_char) {
    // SAFETY: see the two functions.
    let (context, text) = unsafe { (context(place), text_of(text)) };
    context.result().text = Some(text);
}

/// 1: the user wants it to stop.
extern "C" fn progress(place: *mut c_void, part: f32) -> i32 {
    // SAFETY: see `context`.
    let context = unsafe { context(place) };
    (context.progress.report)(if part.is_finite() { part.clamp(0.0, 1.0) } else { 0.0 });
    i32::from(context.progress.cancelled.load(Ordering::Relaxed))
}

extern "C" fn fail(place: *mut c_void, why: *const c_char) {
    // SAFETY: see the two functions.
    let (context, why) = unsafe { (context(place), text_of(why)) };
    context.result().problem = Some(Problem::Said(why));
}

/// Loaded libraries stay: unloading one that has started threads of its own would end this program.
static LOADED: Mutex<BTreeMap<PathBuf, &'static libloading::Library>> = Mutex::new(BTreeMap::new());

fn load(path: &Path) -> Result<&'static libloading::Library, Problem> {
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(library) = loaded.get(path) {
        return Ok(library);
    }
    // SAFETY: foreign code runs here; the user has switched it on, with that warning beside the switch.
    let library = unsafe { libloading::Library::new(path) }.map_err(|err| Problem::Said(err.to_string()))?;
    let library: &'static libloading::Library = Box::leak(Box::new(library));
    loaded.insert(path.to_path_buf(), library);
    Ok(library)
}

fn run_library(path: &Path, job: &Job, progress_of_run: &Progress) -> Result<Answer, Problem> {
    type Api = unsafe extern "C" fn() -> u32;
    type Run = unsafe extern "C" fn(*const c_char, *const ExoImage, *const ExoHost) -> i32;
    let library = load(path)?;
    let said = |err: libloading::Error| Problem::Said(err.to_string());
    // SAFETY: the two functions as they stand in the header file.
    let (api, run) = unsafe {
        let api: libloading::Symbol<Api> = library.get(b"exoimageviewer_plugin_api\0").map_err(said)?;
        let run: libloading::Symbol<Run> = library.get(b"exoimageviewer_plugin_run\0").map_err(said)?;
        (*api, *run)
    };
    // SAFETY: takes nothing and only gives a number back.
    let version = unsafe { api() };
    if version != LIBRARY_API {
        return Err(Problem::Said(format!("api = {version} (this program: {LIBRARY_API})")));
    }
    let other = job.image.as_deref().and_then(plain);
    let source = match &job.image {
        Some(image) => Some(pixels(other.as_ref().unwrap_or(image), job.part).ok_or(Problem::Ended)?),
        None => None,
    };
    let text = |bytes: Vec<u8>| CString::new(bytes).map_err(|err| Problem::Said(err.to_string()));
    let (action, file) = (text(job.action.clone().into_bytes())?, text(messages::bytes_of(&job.path))?);
    let image = ExoImage {
        size: std::mem::size_of::<ExoImage>() as u32,
        width: source.as_ref().map_or(0, |s| s.width),
        height: source.as_ref().map_or(0, |s| s.height),
        channels: source.as_ref().map_or(0, |s| s.channels),
        stride: source.as_ref().map_or(0, |s| s.stride as u64),
        pixels: source.as_ref().map_or(std::ptr::null(), |s| s.bytes.as_ptr()),
        path: file.as_ptr(),
    };
    let context = Context { progress: progress_of_run, result: Mutex::default() };
    let host = ExoHost {
        size: std::mem::size_of::<ExoHost>() as u32,
        context: std::ptr::from_ref(&context).cast_mut().cast(),
        new_image,
        set_text,
        progress,
        fail,
    };
    // SAFETY: everything it gets lives until it returns.
    let code = unsafe { run(action.as_ptr(), &image, &host) };
    let result = std::mem::take(&mut *context.result());
    if progress_of_run.cancelled.load(Ordering::Relaxed) {
        return Err(Problem::Cancelled);
    }
    if let Some(problem) = result.problem {
        return Err(problem);
    }
    if code != 0 {
        return Err(Problem::Said(format!("code {code}")));
    }
    if let Some((width, height, channels, bytes)) = result.image {
        return picture(width, height, channels, bytes).map(Answer::Image).ok_or(Problem::Ended);
    }
    Ok(result.text.map_or(Answer::Nothing, Answer::Text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    const VIDEOS: &str = "video-player";
    const PROGRAM: &str = r#"
api = 2
type = "program"
name = "Example"
file = "example"
[[action]]
id = "mirror"
label = "Mirror"
"#;

    fn plugin_in(folder: &Path, toml: &str) -> PathBuf {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("plugin.toml"), toml).unwrap();
        folder.to_path_buf()
    }

    #[test]
    fn a_folder_with_its_description_is_a_plugin() {
        let dir = temp_dir("plugins-found");
        let good = plugin_in(&dir.join("good"), PROGRAM);
        std::fs::write(good.join(format!("example{}", std::env::consts::EXE_SUFFIX)), "x").unwrap();
        plugin_in(&dir.join("without-file"), PROGRAM);
        plugin_in(&dir.join("later"), &PROGRAM.replace("api = 2", "api = 3"));
        plugin_in(&dir.join("older"), &PROGRAM.replace("api = 2", "api = 1"));
        plugin_in(&dir.join("outside"), &PROGRAM.replace("\"example\"", "\"../good/example\""));
        std::fs::create_dir_all(dir.join("something-else")).unwrap();
        let found = Host { folders: vec![dir.clone(), dir.join("missing")], ..Host::default() }.all();
        let names: Vec<_> = found.iter().map(|f| (f.id.as_str(), f.plugin.is_ok())).collect();
        assert_eq!(
            names,
            [("good", true), ("later", false), ("older", false), ("outside", false), ("without-file", false)]
        );
        assert_eq!(found[2].plugin, Err(OLDER.into()));
        let plugin = found[0].plugin.as_ref().unwrap();
        assert_eq!((plugin.kind, plugin.keep_running, plugin.id.as_str()), (Kind::Program, false, "good"));
        assert_eq!((plugin.actions[0].input, plugin.actions[0].output), (Input::Image, Output::Image));
    }

    /// A program that somebody still holds open for writing is started as soon as that ends.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_that_was_just_written() {
        let program = temp_dir("plugins-busy").join("true");
        std::fs::copy("/bin/true", &program).unwrap();
        let open = std::fs::OpenOptions::new().append(true).open(&program).unwrap();
        assert!(Command::new(&program).spawn().is_err(), "busy");
        let waits = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(open);
        });
        assert!(spawn(&mut Command::new(&program)).unwrap().wait().unwrap().success());
        waits.join().unwrap();
        assert!(spawn(&mut Command::new(program.with_file_name("missing"))).is_err());
    }

    /// The one that comes with the program is on until it is switched off, another one is off until it is switched on.
    #[test]
    fn who_is_switched_on() {
        let dir = temp_dir("plugins-on");
        let (user, program) = (dir.join("user"), dir.join("program"));
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/video-player/plugin.toml");
        let videos = std::fs::read_to_string(source).unwrap();
        // (The other one that comes with the program is not in this folder.)
        for (folder, id, toml) in
            [(&program, VIDEOS, videos.as_str()), (&program, "example", PROGRAM), (&user, "example", PROGRAM)]
        {
            let folder = plugin_in(&folder.join(id), toml);
            for name in ["example", "video-player"] {
                std::fs::write(folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)), "x").unwrap();
            }
        }
        let names = |list: &[&str]| list.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let host = Host {
            folders: vec![user.clone(), program.clone()],
            program: vec![program.clone()],
            own: &[VIDEOS, "not-there"],
            ..Host::default()
        };
        let on = |on: &[&str], off: &[&str]| {
            let switched = Switched { on: names(on), off: names(off) };
            let (found, all) = (host.switched_on(&switched), host.all());
            let listed: Vec<_> = all.iter().filter(|f| f.is_on(&switched)).map(|f| f.id.clone()).collect();
            let mut ids: Vec<_> = found.iter().map(|plugin| plugin.id.clone()).collect();
            ids.sort();
            assert_eq!(ids, listed, "the settings show the same");
            ids
        };
        assert_eq!(on(&[], &[]), [VIDEOS]);
        assert_eq!(on(&["example"], &[VIDEOS]), ["example"]);
        assert_eq!(on(&["../program/example", VIDEOS], &["example"]), [VIDEOS]);
        let player = host.all().pop().unwrap().plugin.unwrap().player.unwrap();
        assert!(player.types.iter().any(|ending| ending == "mkv"));
        assert_eq!(player.library.map(|library| library.name), Some("mpv".into()));
        // One with the same name that the user put there is a foreign one.
        plugin_in(&user.join(VIDEOS), &videos);
        std::fs::write(user.join(VIDEOS).join(format!("video-player{}", std::env::consts::EXE_SUFFIX)), "x")
            .unwrap();
        assert_eq!(on(&[], &[]), Vec::<String>::new());
        assert_eq!(on(&[VIDEOS], &[]), [VIDEOS]);
    }

    #[test]
    fn a_part_keeps_the_rows_of_the_image() {
        let image =
            DynamicImage::ImageRgb8(image::RgbImage::from_fn(5, 4, |x, y| image::Rgb([x as u8, y as u8, 9])));
        let part = pixels(&image, Some(Area { x: 2, y: 1, w: 3, h: 2 })).unwrap();
        assert_eq!((part.width, part.height, part.stride, part.channels), (3, 2, 15, 3));
        assert_eq!((&part.bytes[..3], part.bytes.len()), (&[2, 1, 9][..], 15 + 9));
        assert!(pixels(&image, Some(Area { x: 3, y: 0, w: 3, h: 1 })).is_none());
        assert!(plain(&image).is_none(), "no copy");
        assert_eq!(room_for(10, 10, 4, 1), Ok(400));
        assert!(room_for(0, 10, 4, 1).is_err() && room_for(10, 10, 2, 1).is_err());
    }

    /// The two examples of the folder `plugins`, run as a user would; the library is built as its first lines say.
    #[test]
    fn the_examples_work() {
        let dir = temp_dir("plugins-run");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        for name in ["example-program", "example-library"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            std::fs::copy(source.join(name).join("plugin.toml"), dir.join(name).join("plugin.toml")).unwrap();
        }
        let built = Command::new(&rustc)
            .args(["--edition", "2021", "-O", "--crate-type", "cdylib", "-o"])
            .arg(dir.join(format!("example-library/example-library{}", std::env::consts::DLL_SUFFIX)))
            .arg(source.join("example-library/main.rs"))
            .status()
            .unwrap();
        assert!(built.success());
        let name = format!("example-program{}", std::env::consts::EXE_SUFFIX);
        let tests = std::env::current_exe().unwrap();
        let built = tests.ancestors().skip(1).map(|dir| dir.join(&name)).find(|file| file.is_file());
        let built = built.expect("first: cargo build --workspace --bins");
        std::fs::copy(built, dir.join("example-program").join(&name)).unwrap();
        let host = Host { folders: vec![dir], kept: 2, ..Host::default() };
        let found = host.all();
        assert_eq!(found.len(), 2);
        let image = Arc::new(DynamicImage::ImageRgb8(image::RgbImage::from_fn(40, 30, |x, y| {
            image::Rgb([x as u8, y as u8, 200])
        })));
        for plugin in found.iter().map(|f| f.plugin.as_ref().unwrap()) {
            let cancelled = Arc::new(AtomicBool::new(false));
            let last = Arc::new(Mutex::new(0.0));
            let seen = Arc::clone(&last);
            let report = Box::new(move |part| *seen.lock().unwrap() = part);
            let progress =
                Progress { report, cancelled: Arc::clone(&cancelled), used: Mutex::default(), other: None };
            let job = |action: &str, part| Job {
                action: action.into(),
                image: Some(Arc::clone(&image)),
                part,
                path: "/a\tb/photo.jpg".into(),
                set: vec![("unknown", "x".into())],
            };
            // Twice: the second time the program is still there.
            for _ in 0..2 {
                let part = Area { x: 10, y: 5, w: 20, h: 10 };
                let Ok(Answer::Image(result)) = run(plugin, &job("negative", Some(part)), &progress) else {
                    panic!("no picture from {}", plugin.id);
                };
                let result = result.to_rgb8();
                assert_eq!(result.dimensions(), (20, 10), "{}", plugin.id);
                assert_eq!(result.get_pixel(3, 2).0, [255 - 13, 255 - 7, 55], "{}", plugin.id);
                assert_eq!(*last.lock().unwrap(), 1.0);
            }
            assert_eq!(kept().get(&plugin.id).map(Vec::len), (plugin.kind == Kind::Program).then_some(1));
            // Several at the same time, each with its own answer; two programs stay.
            std::thread::scope(|scope| {
                for _ in 0..3 {
                    scope.spawn(|| {
                        let progress = Progress {
                            report: Box::new(|_| ()),
                            cancelled: Arc::default(),
                            used: Mutex::default(),
                            other: None,
                        };
                        let text = run(plugin, &job("describe", None), &progress);
                        assert_eq!(
                            text,
                            Ok(Answer::Text("40 x 30\n/a\tb/photo.jpg".into())),
                            "{}",
                            plugin.id
                        );
                    });
                }
            });
            assert!(kept().get(&plugin.id).map_or(0, Vec::len) <= 2);
            let text = run(plugin, &job("describe", None), &progress);
            assert_eq!(text, Ok(Answer::Text("40 x 30\n/a\tb/photo.jpg".into())), "{}", plugin.id);
            let unknown = run(plugin, &job("something", None), &progress);
            assert_eq!(unknown, Err(Problem::Said("unknown action".into())), "{}", plugin.id);
            // The slow one would take ten seconds.
            let started = Instant::now();
            let stop = Arc::clone(&cancelled);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                stop.store(true, Ordering::Relaxed);
            });
            assert_eq!(run(plugin, &job("slow", None), &progress), Err(Problem::Cancelled), "{}", plugin.id);
            assert!(started.elapsed() < Duration::from_secs(4), "{}", plugin.id);
        }
        end_kept(|_| false);
        assert!(kept().is_empty());
    }
}
