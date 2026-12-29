// Plugins (round 4, task 44): a folder with a `plugin.toml` in one of the `plugins` folders. Two kinds: a program of its
// own, which gets the picture in memory that both see, and a library that is loaded into this program and gets the
// address of the pixels. For those who write one: docs/plugins.md. The window's part is app/plugins.rs.

use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use image::DynamicImage;
use serde::Deserialize;

use crate::messages::{note_if_strange, pack, unpack, ActionNews, ActionOrder, Shared};
use crate::models::Model;
use crate::shared_memory::SharedMemory;
use crate::view::{mixed, Selection, Shape};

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
    /// The image, see-through where the user has painted over it (src/app/clear.rs).
    Marked,
}

/// For the text of the menu only: what really comes back decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    #[default]
    Image,
    Text,
    /// Something for the viewer itself: the action is not in the menu.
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

/// `[player]`: the program shows files that the viewer cannot open itself (videos); the talk with it: src/video.rs.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PlayerPart {
    /// Endings of file names in lower case.
    pub types: Vec<String>,
    pub library: Option<Needed>,
}

/// `[document]`: the program shows files page by page (PDF ...); the talk with it: src/documents.rs.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DocumentPart {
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
}

/// The plugin for videos.
pub const VIDEOS: &str = "video-player";
/// The one for enlarging and the like with small models.
pub const IMAGE_AI: &str = "image-ai";
/// The one for PDF and DjVu.
pub const DOCUMENTS: &str = "pdf-djvu";
/// The one for text files, office files and books; it is loaded down on request (src/downloads.rs).
pub const TEXTS: &str = "text-documents";
/// The one that writes texts about a picture with a language model (src/assistant.rs).
pub const ASSISTANT: &str = "ai-assistant";
/// The one that changes a painted part of the picture with a model that draws (src/image_editor.rs).
pub const IMAGE_EDIT: &str = "ai-image-edit";
/// The one for services in the internet: it does the work of the two before for models there (src/app/cloud.rs).
pub const CLOUD: &str = "cloud-services";
/// The one that encrypts files and hides them in pictures (src/app/secret.rs).
pub const SECRET: &str = "secret-files";
/// Those of this project: on until the user switches them off. All others are off until they are switched on.
const OWN: [&str; 8] = [VIDEOS, IMAGE_AI, DOCUMENTS, TEXTS, ASSISTANT, IMAGE_EDIT, CLOUD, SECRET];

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

/// The one where the user puts plugins: beside the settings.
pub fn own_folder() -> Option<PathBuf> {
    own_folder_of("plugins")
}

/// The same for `kind`: "plugins" or "skins".
pub fn own_folder_of(kind: &str) -> Option<PathBuf> {
    Some(crate::settings::Settings::path().parent()?.join(kind))
}

/// Beside the program (for the AppImage: beside the file and inside it; in the app of macOS: with its other files).
fn program_folders(kind: &str) -> Vec<PathBuf> {
    let (program, running) = (crate::integrate::program_file(), crate::integrate::running_file());
    let beside = |file: &Path| Some(file.parent()?.join(kind));
    let mut folders: Vec<PathBuf> = [beside(&program), beside(&running)].into_iter().flatten().collect();
    if cfg!(target_os = "macos") {
        folders.extend(
            running.parent().and_then(Path::parent).map(|contents| contents.join("Resources").join(kind)),
        );
    }
    folders
}

/// The user's own one first. `kind`: "plugins" or "skins".
pub fn folders(kind: &str) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in own_folder_of(kind).into_iter().chain(program_folders(kind)) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// Everything that is there, by name.
pub fn all() -> Vec<Found> {
    all_in(&folders("plugins"), &program_folders("plugins"))
}

fn came_with_the_program(id: &str, folder: &Path, program: &[PathBuf]) -> bool {
    OWN.contains(&id) && program.iter().any(|own| folder.parent() == Some(own))
}

fn all_in(folders: &[PathBuf], program: &[PathBuf]) -> Vec<Found> {
    let mut found = BTreeMap::new();
    for entry in folders.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten() {
        let folder = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        if folder.join("plugin.toml").is_file() && !found.contains_key(&id) {
            found.insert(id.clone(), (came_with_the_program(&id, &folder, program), read(&folder)));
        }
    }
    found
        .into_iter()
        .map(|(id, (own, plugin))| Found { id, own, plugin })
        // (Not loaded yet: the settings offer it, see src/downloads.rs.)
        .filter(|found| !(found.own && crate::downloads::is_one(&found.id) && found.plugin.is_err()))
        .collect()
}

/// Only the files of those that are switched on are read.
pub fn switched_on(switched: &Switched) -> Vec<Plugin> {
    switched_on_in(switched, &folders("plugins"), &program_folders("plugins"))
}

fn switched_on_in(switched: &Switched, folders: &[PathBuf], program: &[PathBuf]) -> Vec<Plugin> {
    let mut ids: Vec<&str> = switched.on.iter().map(String::as_str).collect();
    ids.extend(OWN.iter().filter(|own| !switched.on.iter().any(|id| id == *own)));
    let find = |id: &str| {
        // (The settings are a text file: only a plain name.)
        let plain = matches!(Path::new(id).components().collect::<Vec<_>>()[..], [Component::Normal(_)]);
        let folder = folders.iter().map(|f| f.join(id)).find(|f| plain && f.join("plugin.toml").is_file())?;
        is_on(id, came_with_the_program(id, &folder, program), switched).then(|| read(&folder).ok()).flatten()
    };
    ids.into_iter().filter_map(find).collect()
}

pub fn read(folder: &Path) -> Result<Plugin, String> {
    let text = std::fs::read_to_string(folder.join("plugin.toml")).map_err(|err| err.to_string())?;
    let mut plugin: Plugin = toml::from_str(&text).map_err(|err| err.message().to_string())?;
    plugin.id = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    plugin.folder = folder.to_path_buf();
    let wanted = match plugin.kind {
        Kind::Program => crate::messages::API,
        Kind::Library => LIBRARY_API,
    };
    if plugin.api < wanted {
        return Err(OLDER.into());
    }
    if plugin.api > wanted {
        return Err(format!("api = {} (this program: {wanted})", plugin.api));
    }
    let shows_files = plugin.player.is_some() || plugin.document.is_some();
    if plugin.actions.is_empty() && !shows_files {
        return Err("no [[action]]".into());
    }
    if shows_files && plugin.kind != Kind::Program {
        return Err("[player], [document]: type = \"program\"".into());
    }
    plugin.models.iter().try_for_each(Model::check)?;
    plugin.path().map(|_| plugin)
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
        let loaded = crate::downloads::folders_of(&self.folder, &self.id);
        let loaded =
            loaded.iter().filter(|_| crate::downloads::is_one(&self.id)).flat_map(|folder| in_folder(folder));
        in_folder(&self.folder)
            .into_iter()
            .chain(loaded)
            .find(|path| path.is_file())
            .ok_or_else(|| format!("{}: not found", full.display()))
    }
}

/// What an action gets.
pub struct Job {
    pub action: String,
    /// None: only the name of the file.
    pub image: Option<Arc<DynamicImage>>,
    /// Only this part of the image.
    pub part: Option<Selection>,
    /// "" for a picture that is not saved yet.
    pub path: PathBuf,
    /// What the user has set for this plugin: name and value.
    pub set: Vec<(&'static str, String)>,
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Image(DynamicImage),
    Text(String),
    /// For the viewer itself, not for the user.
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
        Kind::Program => run_program(plugin, &path, job, progress),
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

fn pixels<'a>(image: &'a DynamicImage, part: Option<Selection>) -> Option<Pixels<'a>> {
    let channels = u32::from(image.color().channel_count());
    let stride = image.width() as usize * channels as usize;
    let all = image.as_bytes();
    let whole = Selection { x: 0, y: 0, w: image.width(), h: image.height() };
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

/// The image with this part of it changed, but only inside of the form.
pub fn put_back(image: &DynamicImage, part: Selection, shape: &Shape, new: &DynamicImage) -> DynamicImage {
    let mut whole = if image.color().has_alpha() || new.color().has_alpha() {
        DynamicImage::ImageRgba8(image.to_rgba8())
    } else {
        DynamicImage::ImageRgb8(image.to_rgb8())
    };
    use image::{GenericImage, GenericImageView};
    if shape.is_rectangle() {
        image::imageops::replace(&mut whole, new, i64::from(part.x), i64::from(part.y));
        return whole;
    }
    let place = (0.0, 0.0, f64::from(part.w), f64::from(part.h));
    let mask = shape.mask(place, (0, 0, part.w as usize, part.h as usize));
    for ((x, y, new), inside) in new.to_rgba8().enumerate_pixels().zip(mask) {
        let (x, y) = (part.x + x, part.y + y);
        let old = whole.get_pixel(x, y).0;
        whole.put_pixel(x, y, image::Rgba([0, 1, 2, 3].map(|c| mixed(old[c], new.0[c], inside))));
    }
    whole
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

/// Programs with `keep_running` between two actions.
static KEPT: Mutex<BTreeMap<String, Running>> = Mutex::new(BTreeMap::new());

fn kept() -> MutexGuard<'static, BTreeMap<String, Running>> {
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

fn run_program(plugin: &Plugin, path: &Path, job: &Job, progress: &Progress) -> Result<Answer, Problem> {
    let earlier = kept().remove(&plugin.id).and_then(|mut running| {
        let alive = matches!(running.child.try_wait(), Ok(None));
        alive.then_some(running)
    });
    let mut running = match earlier {
        Some(running) => running,
        None => start(path, &plugin.folder)?,
    };
    let answer = talk(&mut running, job, progress);
    if plugin.keep_running && answer.is_ok() {
        running.idle_since = Instant::now();
        kept().insert(plugin.id.clone(), running);
        std::thread::spawn(|| {
            std::thread::sleep(REST + Duration::from_secs(1));
            kept().retain(|_, running| running.idle_since.elapsed() < REST);
        });
    }
    answer
}

fn talk(running: &mut Running, job: &Job, progress: &Progress) -> Result<Answer, Problem> {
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

    let mut result: Option<(SharedMemory, u32, u32, u32)> = None;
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
            Some(ActionNews::Image { width, height, channels }) => {
                // Twice: at the end it is copied into the memory of the image.
                let length = room_for(width, height, channels, 2)?;
                let memory = SharedMemory::create(length).map_err(said)?;
                let name = memory.name().to_string();
                running.input.write_all(&pack(&ActionOrder::Memory { name })).map_err(said)?;
                result = Some((memory, width, height, channels));
            }
            Some(ActionNews::Used { device, reason }) => {
                let used = Used { graphics: device == "graphics", why: reason };
                *progress.used.lock().unwrap_or_else(PoisonError::into_inner) = Some(used);
            }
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
                Some(other) if other["type"] == "image" => return Err(Problem::Said(other.to_string())),
                // What only one plugin says, or a later version.
                Some(other) if other["type"].is_string() => {
                    progress.other.iter().for_each(|tell| tell(&other))
                }
                _ => note_if_strange(&line),
            },
        }
    }
    drop(given);
    if let Some((memory, width, height, channels)) = result {
        let length = width as usize * height as usize * channels as usize;
        // SAFETY: with "done" the program has said that it does not write any more.
        let bytes = unsafe { memory.bytes(0, length) }.to_vec();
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
    let (action, file) =
        (text(job.action.clone().into_bytes())?, text(crate::messages::bytes_of(&job.path))?);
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
pub(crate) mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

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
        let found = all_in(&[dir.clone(), dir.join("missing")], &[]);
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
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/video-player/plugin.toml");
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
        let folders = [user.clone(), program.clone()];
        let on = |on: &[&str], off: &[&str]| {
            let switched = Switched { on: names(on), off: names(off) };
            let found = switched_on_in(&switched, &folders, std::slice::from_ref(&program));
            let all = all_in(&folders, std::slice::from_ref(&program));
            let listed: Vec<_> = all.iter().filter(|f| f.is_on(&switched)).map(|f| f.id.clone()).collect();
            let mut ids: Vec<_> = found.iter().map(|plugin| plugin.id.clone()).collect();
            ids.sort();
            assert_eq!(ids, listed, "the settings show the same");
            ids
        };
        assert_eq!(on(&[], &[]), [VIDEOS]);
        assert_eq!(on(&["example"], &[VIDEOS]), ["example"]);
        assert_eq!(on(&["../program/example", VIDEOS], &["example"]), [VIDEOS]);
        let player = all_in(&folders, &[]).pop().unwrap().plugin.unwrap().player.unwrap();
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
        let part = pixels(&image, Some(Selection { x: 2, y: 1, w: 3, h: 2 })).unwrap();
        assert_eq!((part.width, part.height, part.stride, part.channels), (3, 2, 15, 3));
        assert_eq!((&part.bytes[..3], part.bytes.len()), (&[2, 1, 9][..], 15 + 9));
        assert!(pixels(&image, Some(Selection { x: 3, y: 0, w: 3, h: 1 })).is_none());
        assert!(plain(&image).is_none(), "no copy");
        assert_eq!(room_for(10, 10, 4, 1), Ok(400));
        assert!(room_for(0, 10, 4, 1).is_err() && room_for(10, 10, 2, 1).is_err());
    }

    /// The two examples of the folder `plugins`, run as a user would; the library is built as its first lines say.
    #[test]
    fn the_examples_work() {
        let dir = temp_dir("plugins-run");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins");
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
        let found = all_in(&[dir], &[]);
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
                let part = Selection { x: 10, y: 5, w: 20, h: 10 };
                let Ok(Answer::Image(result)) = run(plugin, &job("negative", Some(part)), &progress) else {
                    panic!("no picture from {}", plugin.id);
                };
                let result = result.to_rgb8();
                assert_eq!(result.dimensions(), (20, 10), "{}", plugin.id);
                assert_eq!(result.get_pixel(3, 2).0, [255 - 13, 255 - 7, 55], "{}", plugin.id);
                assert_eq!(*last.lock().unwrap(), 1.0);
            }
            assert_eq!(kept().contains_key(&plugin.id), plugin.kind == Kind::Program);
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

    /// The description of the plugin for images, and the plugin itself if the models are on this computer (the folder in
    /// EXOIMAGEVIEWER_MODELS).
    /// A server that speaks as Ollama does, for one picture.
    fn small_ollama() -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let (mut asked, mut block) = (Vec::new(), [0; 65536]);
                loop {
                    let count = stream.read(&mut block).unwrap_or(0);
                    asked.extend_from_slice(&block[..count]);
                    let text = String::from_utf8_lossy(&asked);
                    if count == 0 || text.starts_with("GET") || text.ends_with('}') {
                        break;
                    }
                }
                let asked = String::from_utf8_lossy(&asked);
                let said = |title: &str| {
                    let notes = serde_json::json!({ "title": title, "description": "a\nb", "tags": ["x"] });
                    serde_json::json!({ "message": { "content": notes.to_string() }, "done": true })
                        .to_string()
                };
                let answer = if asked.starts_with("GET") {
                    r#"{"models":[{"name":"eyes","capabilities":["vision"]},{"name":"words","capabilities":[]}]}"#.into()
                } else if asked.contains("\"images\"") {
                    said("Red")
                } else {
                    said("Piros")
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                );
                let _ = stream.write_all((head + &answer).as_bytes());
            }
        });
        url
    }

    /// A plugin of this project as it was built together with the tests. (Only a build of the whole workspace has all of them.)
    /// `test`: a folder for each test, they run at the same time.
    pub fn built(id: &str, test: &str) -> Option<Plugin> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(id).join("plugin.toml");
        let folder = plugin_in(
            &temp_dir(&format!("plugins-{test}-{id}")).join(id),
            &std::fs::read_to_string(source).unwrap(),
        );
        let name = format!("{id}{}", std::env::consts::EXE_SUFFIX);
        let tests = std::env::current_exe().unwrap();
        let built = tests.ancestors().skip(1).map(|dir| dir.join(&name)).find(|file| file.is_file())?;
        std::fs::copy(built, folder.join(&name)).unwrap();
        Some(read(&folder).unwrap())
    }

    /// The one for the internet does the same work with the same code.
    #[test]
    fn both_plugins_describe_and_translate() {
        for id in [ASSISTANT, CLOUD] {
            built(id, "describe").iter().for_each(describes_and_translates);
        }
    }

    fn describes_and_translates(plugin: &Plugin) {
        let ask = |server: &str| {
            let chosen = crate::assistant::AssistantSettings {
                server: server.into(),
                model: "eyes".into(),
                translator: "words".into(),
                // (All of it is allowed: what a plugin cannot do is its own limit.)
                reach: "internet".into(),
                ..Default::default()
            };
            let job = Job {
                action: "describe".into(),
                image: Some(Arc::new(DynamicImage::ImageRgb8(image::RgbImage::new(50, 40)))),
                part: None,
                path: PathBuf::new(),
                set: chosen.told("hu"),
            };
            let steps = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&steps);
            let progress = Progress {
                report: Box::new(|_| ()),
                cancelled: Arc::default(),
                used: Mutex::default(),
                other: Some(Box::new(move |said| {
                    let kind = said["type"].as_str().unwrap();
                    if kind != "piece" {
                        seen.lock().unwrap().push(format!("{kind} {}", said[kind].as_str().unwrap_or("")));
                    }
                })),
            };
            let answer = run(plugin, &job, &progress);
            let steps = steps.lock().unwrap().clone();
            (answer, steps)
        };
        let (answer, steps) = ask(&small_ollama());
        let Ok(Answer::Data(json)) = answer else { panic!("{answer:?}") };
        let written = crate::assistant::Written::read(&json.to_string()).unwrap();
        assert_eq!((written.title.as_str(), written.description.as_str()), ("Piros", "a\nb"));
        let names: Vec<_> =
            steps.iter().filter(|step| !step.starts_with("notes")).map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "step picture",
                "place here",
                "step load",
                "step describe",
                "place here",
                "step load",
                "step translate"
            ]
        );
        // Nobody there.
        assert!(
            matches!(ask("http://127.0.0.1:9").0, Err(Problem::Said(why)) if why.starts_with("no answer: "))
        );
        // The one that comes with the program never goes into the internet, the other one never without encryption. (An address for
        // documentation.)
        assert!(
            matches!(ask("http://203.0.113.7").0, Err(Problem::Said(why)) if why.starts_with("not allowed: "))
        );
        if plugin.id == ASSISTANT {
            assert!(
                matches!(ask("https://203.0.113.7").0, Err(Problem::Said(why)) if why == "not allowed: outside of this computer")
            );
        }
    }

    #[test]
    fn what_the_plugin_for_the_internet_is_asked() {
        let Some(plugin) = built(CLOUD, "asked") else { return };
        let ask = |action: &str, set: &[(&'static str, &str)]| {
            let set = set.iter().map(|(name, value)| (*name, value.to_string())).collect();
            let job = Job { action: action.into(), image: None, part: None, path: PathBuf::new(), set };
            let progress = Progress {
                report: Box::new(|_| ()),
                cancelled: Arc::default(),
                used: Mutex::default(),
                other: None,
            };
            run(&plugin, &job, &progress)
        };
        // Not allowed: it looks for no service. The order says for whom it works.
        for of in ["assistant", "editor"] {
            assert_eq!(ask("servers", &[("of", of)]).unwrap(), Answer::Data(serde_json::json!([])));
        }
        let wish = ask("change", &[("of", "editor")]);
        assert!(matches!(wish, Err(Problem::Said(why)) if why == "no wish"));
        assert!(matches!(ask("change", &[]), Err(Problem::Said(why)) if why == "unknown action"));
    }

    #[test]
    fn the_plugin_for_images() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/image-ai/plugin.toml");
        let folder =
            plugin_in(&temp_dir("plugins-ai").join(IMAGE_AI), &std::fs::read_to_string(source).unwrap());
        let name = format!("image-ai{}", std::env::consts::EXE_SUFFIX);
        // (Built together with the program of the tests, in a folder above it.)
        let tests = std::env::current_exe().unwrap();
        let built = tests.ancestors().skip(1).map(|dir| dir.join(&name)).find(|file| file.is_file());
        match &built {
            Some(built) => std::fs::copy(built, folder.join(&name)).map(|_| ()).unwrap(),
            None => std::fs::write(folder.join(&name), "x").unwrap(),
        }
        let plugin = read(&folder).unwrap();
        assert_eq!(in_language(&plugin.names, &plugin.name, "hu"), "AI-képjavító");
        assert_eq!(in_language(&plugin.names, &plugin.name, "en"), "AI image tools");
        for action in &plugin.actions {
            assert!(!plugin.is_ready(action, &folder), "nothing is loaded yet");
            assert!(action.needs.iter().all(|id| plugin.models.iter().any(|model| model.id == *id)));
        }
        let Some(models) = std::env::var_os("EXOIMAGEVIEWER_MODELS").filter(|_| built.is_some()) else {
            return;
        };
        let models = Path::new(&models).join(IMAGE_AI);
        let image = image::RgbaImage::from_fn(90, 60, |x, y| {
            image::Rgba([x as u8 * 2, y as u8 * 4, 90, 255 - x as u8])
        });
        let small = Arc::new(DynamicImage::ImageRgba8(image));
        for (action, factor) in [("upscale-fast-2", 2), ("upscale-fast-4", 4)] {
            let ready = plugin.actions.iter().find(|a| a.id == action).unwrap();
            assert!(plugin.is_ready(ready, &models));
            let last = Arc::new(Mutex::new(0.0));
            let seen = Arc::clone(&last);
            let report = Box::new(move |part| *seen.lock().unwrap() = part);
            let progress =
                Progress { report, cancelled: Arc::default(), used: Mutex::default(), other: None };
            let set = vec![("models", models.display().to_string()), ("device", "processor".into())];
            let job = Job {
                action: action.into(),
                image: Some(Arc::clone(&small)),
                part: None,
                path: PathBuf::new(),
                set,
            };
            let Ok(Answer::Image(large)) = run(&plugin, &job, &progress) else { panic!("{action}") };
            assert_eq!((large.width(), large.height()), (90 * factor, 60 * factor));
            // Still the same picture, only larger.
            let (large, small) = (large.to_rgba8(), small.to_rgba8());
            for (x, y) in [(5, 5), (45, 30), (84, 55)] {
                let (a, b) = (small.get_pixel(x, y).0, large.get_pixel(x * factor, y * factor).0);
                assert!((0..4).all(|c| a[c].abs_diff(b[c]) < 14), "{action} {x},{y}: {a:?} {b:?}");
            }
            assert_eq!(*last.lock().unwrap(), 1.0);
            let used = progress.used.lock().unwrap().clone();
            assert_eq!(used, Some(Used { graphics: false, why: String::new() }));
        }
        // A page that is flat already stays as it is, up to its own edges (white, with a dark desk around it).
        let page = image::RgbImage::from_fn(600, 800, |x, y| {
            let inside = (60..540).contains(&x) && (70..730).contains(&y);
            let line = inside && y % 40 < 6 && (110..490).contains(&x) && (120..690).contains(&y);
            image::Rgb(if line {
                [30; 3]
            } else if inside {
                [240; 3]
            } else {
                [90, 60, 40]
            })
        });
        let job = Job {
            action: "flatten-page".into(),
            image: Some(Arc::new(DynamicImage::ImageRgb8(page))),
            part: None,
            path: PathBuf::new(),
            set: vec![("models", models.display().to_string()), ("device", "processor".into())],
        };
        let progress = Progress {
            report: Box::new(|_| ()),
            cancelled: Arc::default(),
            used: Mutex::default(),
            other: None,
        };
        let Ok(Answer::Image(flat)) = run(&plugin, &job, &progress) else { panic!("flatten-page") };
        let flat = flat.to_rgb8();
        assert!(
            (400..560).contains(&flat.width()) && (560..760).contains(&flat.height()),
            "{:?}",
            flat.dimensions()
        );
        let light = flat.pixels().filter(|pixel| pixel[0] > 200).count() as f32
            / (flat.width() * flat.height()) as f32;
        assert!(light > 0.75, "{light}: the desk is gone");
        // A red disc on green: the disc stays.
        let disc = image::RgbImage::from_fn(500, 400, |x, y| {
            let inside = (x as f32 - 250.0).hypot(y as f32 - 200.0) < 110.0;
            image::Rgb(if inside { [200, 30, 20 + (x / 4) as u8] } else { [60, 150 + (y / 8) as u8, 70] })
        });
        let job = Job {
            action: "remove-background".into(),
            image: Some(Arc::new(DynamicImage::ImageRgb8(disc))),
            part: None,
            path: PathBuf::new(),
            set: vec![("models", models.display().to_string()), ("device", "processor".into())],
        };
        let progress = Progress {
            report: Box::new(|_| {}),
            cancelled: Arc::default(),
            used: Mutex::default(),
            other: None,
        };
        match run(&plugin, &job, &progress) {
            Ok(Answer::Image(cut)) => {
                let cut = cut.to_rgba8();
                assert_eq!((cut.dimensions(), cut.get_pixel(10, 10)[3]), ((500, 400), 0));
                assert_eq!(cut.get_pixel(250, 200).0, [200, 30, 82, 255]);
            }
            // (Other work on this computer needs the memory just now.)
            Err(Problem::Memory(_)) => {}
            other => panic!("{:?}", other.err()),
        }
        // A box on a field that gets brighter from top to bottom; it is marked, and goes.
        let field = |y: u32| image::Rgba([60, 90 + (y / 4) as u8, 120, 255]);
        let boxed = image::RgbaImage::from_fn(700, 600, |x, y| {
            let inside = (300..380).contains(&x) && (250..330).contains(&y);
            if inside {
                image::Rgba([250, 20, 20, 0])
            } else {
                field(y)
            }
        });
        let job = Job { action: "remove-object".into(), image: Some(Arc::new(boxed.into())), ..job };
        let Ok(Answer::Image(empty)) = run(&plugin, &job, &progress) else { panic!("remove-object") };
        let empty = empty.to_rgba8();
        assert_eq!(empty.dimensions(), (700, 600));
        for (x, y, pixel) in empty.enumerate_pixels() {
            let (right, near) = (field(y), (280..400).contains(&x) && (230..350).contains(&y));
            let away = if near { 14 } else { 0 };
            assert!((0..4).all(|c| pixel[c].abs_diff(right[c]) <= away), "{x},{y}: {pixel:?}");
        }
        // Dots on an even field: gently half of them goes, strongly nearly all.
        let dots = image::RgbImage::from_fn(230, 100, |x, y| {
            // (Any three bytes of this number are as good as a die; their mean is noise like that of a camera.)
            let mixed =
                (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)).wrapping_mul(1_274_126_177);
            let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(2_246_822_519);
            let dot = mixed.to_le_bytes()[..3].iter().map(|byte| i32::from(*byte)).sum::<i32>() / 6 - 64;
            image::Rgb([90, 120, 150].map(|value| (value + dot) as u8))
        });
        let away = |image: &image::RgbImage| {
            image.pixels().map(|pixel| f64::from(pixel[1].abs_diff(120))).sum::<f64>() / 23_000.0
        };
        let before = away(&dots);
        let dots = Arc::new(DynamicImage::ImageRgb8(dots));
        for (action, most) in [("remove-noise-half", 0.62), ("remove-noise", 0.25)] {
            let set = job.set.clone();
            let job = Job {
                action: action.into(),
                image: Some(Arc::clone(&dots)),
                part: None,
                path: "".into(),
                set,
            };
            let Ok(Answer::Image(clean)) = run(&plugin, &job, &progress) else { panic!("{action}") };
            let left = away(&clean.to_rgb8()) / before;
            assert!(left < most, "{action}: {left}");
        }
        // Two drawn faces: the eyes of both, each with the room in which the pupil can be.
        let faces = image::load_from_memory(include_bytes!("../plugins/image-ai/faces.jpg")).unwrap();
        let set = job.set.clone();
        let job = Job {
            action: "find-eyes".into(),
            image: Some(Arc::new(faces)),
            part: None,
            path: "".into(),
            set,
        };
        let Ok(Answer::Data(eyes)) = run(&plugin, &job, &progress) else { panic!("find-eyes") };
        let number = |eye: &serde_json::Value, name: &str| eye[name].as_i64().unwrap() as i32;
        let eyes = eyes.as_array().unwrap().iter();
        let eyes: Vec<Vec<i32>> =
            eyes.map(|eye| ["x", "y", "reach"].map(|name| number(eye, name)).to_vec()).collect();
        assert_eq!(eyes.len(), 4, "{eyes:?}");
        for (x, y) in [(121, 135), (159, 135), (316, 149), (346, 149)] {
            let near = |eye: &Vec<i32>| {
                (eye[0] - x).abs() < 6 && (eye[1] - y).abs() < 6 && (8..20).contains(&eye[2])
            };
            assert!(eyes.iter().any(near), "{x} {y}: {eyes:?}");
        }
        end_kept(|id| id != IMAGE_AI);
    }
}
