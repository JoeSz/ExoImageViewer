// Videos (round 4, task 49): which files they are, where the mpv library of the system is, and the talk with the program
// that plays them (src/video_helper.rs, the same file as the viewer in a process of its own).
//
// mpv is not part of the program, also not of the AppImage. Without it videos are left out when paging.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{PoisonError, RwLock};

use crate::shared_memory::SharedMemory;

/// (Not "ts": in most folders that is a program text.)
pub const EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "asf", "flv", "f4v", "mpg", "mpeg", "m2v", "m2ts",
    "mts", "vob", "3gp", "3g2", "ogv", "ogm", "divx", "mxf",
];

/// By the name only.
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

// ---------------------------------------------------------------------------------------------------------------
// mpv

#[cfg(target_os = "linux")]
const LIBRARY: &str = "libmpv.so.2";
#[cfg(windows)]
const LIBRARY: &str = "libmpv-2.dll";
#[cfg(not(any(target_os = "linux", windows)))]
const LIBRARY: &str = "libmpv.2.dylib";

/// None: not looked for yet.
static FOUND: RwLock<Option<Option<PathBuf>>> = RwLock::new(None);

/// The mpv library, if the system has it.
pub fn library() -> Option<PathBuf> {
    if let Some(found) = FOUND.read().unwrap_or_else(PoisonError::into_inner).as_ref() {
        return found.clone();
    }
    look_again()
}

pub fn is_available() -> bool {
    library().is_some()
}

/// Looks for it anew (it may have been installed meanwhile).
pub fn look_again() -> Option<PathBuf> {
    let found = find();
    *FOUND.write().unwrap_or_else(PoisonError::into_inner) = Some(found.clone());
    found
}

fn find() -> Option<PathBuf> {
    // For a copy somewhere else (and for trials); an empty value: as if there was none.
    if let Some(own) = std::env::var_os("EXOIMAGEVIEWER_MPV") {
        return Some(PathBuf::from(own)).filter(|path| path.is_file());
    }
    folders()
        .into_iter()
        .map(|folder| folder.join(LIBRARY))
        .find(|path| path.is_file())
        .or_else(known_to_loader)
}

/// Where the user can put the library by hand (Windows, macOS): beside the program and beside the settings.
fn folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if !cfg!(target_os = "linux") {
        folders.extend(std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_path_buf())));
        folders.extend(own_folder());
    }
    if cfg!(windows) {
        let programs = ["ProgramFiles", "LOCALAPPDATA"].into_iter().filter_map(std::env::var_os);
        for programs in programs.map(PathBuf::from) {
            folders.extend(["mpv", "MPV Player", "Programs\\mpv"].map(|name| programs.join(name)));
        }
        folders.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    } else if cfg!(target_os = "macos") {
        folders.extend(["/opt/homebrew/lib", "/usr/local/lib", "/opt/local/lib"].map(PathBuf::from));
    } else {
        folders.extend(std::env::var_os("LD_LIBRARY_PATH").iter().flat_map(std::env::split_paths));
        folders.extend(["/usr/lib", "/usr/lib64", "/usr/local/lib", "/usr/local/lib64"].map(PathBuf::from));
        let debian = format!("/usr/lib/{}-linux-gnu", std::env::consts::ARCH);
        folders.push(debian.into());
    }
    folders.retain(|folder| folder.is_absolute());
    folders
}

/// The folder beside the settings file where a library put there by hand is found.
pub fn own_folder() -> Option<PathBuf> {
    Some(crate::settings::Settings::path().parent()?.join("mpv"))
}

/// Linux: the system's list of all libraries, for one in an unusual folder.
#[cfg(target_os = "linux")]
fn known_to_loader() -> Option<PathBuf> {
    in_loader_list(&std::fs::read("/etc/ld.so.cache").ok()?).filter(|path| path.is_file())
}

#[cfg(not(target_os = "linux"))]
fn known_to_loader() -> Option<PathBuf> {
    None
}

/// The list holds the full names, each with a 0 at its end.
#[cfg(target_os = "linux")]
fn in_loader_list(list: &[u8]) -> Option<PathBuf> {
    let ending = format!("/{LIBRARY}");
    list.split(|byte| *byte == 0)
        .filter(|name| name.starts_with(b"/") && name.ends_with(ending.as_bytes()))
        .find_map(|name| std::str::from_utf8(name).ok())
        .map(PathBuf::from)
}

/// "mpv v0.42.0", or why it cannot be used. Takes a moment: not on the thread of the window.
pub fn version() -> Result<String, String> {
    let library = library().ok_or("mpv")?;
    let mut child =
        command(&library, "version").stdin(Stdio::null()).spawn().map_err(|err| err.to_string())?;
    let mut line = String::new();
    let read = child.stdout.take().map(|out| BufReader::new(out).read_line(&mut line));
    let _ = child.wait();
    match (read, split(line.trim_end_matches('\n')).as_slice()) {
        (Some(Ok(_)), [kind, version]) if kind == "version" => Ok(version.clone()),
        (_, [kind, err]) if kind == "error" => Err(err.clone()),
        _ => Err("mpv".into()),
    }
}

fn command(library: &Path, task: &str) -> Command {
    let mut command = Command::new(crate::integrate::running_file());
    command.arg("--video-helper").arg(library).arg(task).stdout(Stdio::piped()).stderr(Stdio::null());
    command
}

/// The longer side of the picture is `side` pixels; from a tenth of the video, because the start is often black.
pub fn small_picture(path: &Path, side: u32) -> Option<image::RgbaImage> {
    let library = library()?;
    let path = std::path::absolute(path).ok()?;
    let mut child =
        command(&library, "still").arg(side.to_string()).arg(path).stdin(Stdio::null()).spawn().ok()?;
    let picture = child.stdout.take().and_then(|out| {
        let mut out = BufReader::new(out);
        let mut line = String::new();
        out.read_line(&mut line).ok()?;
        let fields = split(line.trim_end_matches('\n'));
        let [kind, width, height] = fields.as_slice() else { return None };
        let (width, height) = (width.parse::<u32>().ok()?, height.parse::<u32>().ok()?);
        if kind != "picture" || width > side || height > side {
            return None;
        }
        let mut pixels = vec![0; width as usize * height as usize * 4];
        out.read_exact(&mut pixels).ok()?;
        pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
        image::RgbaImage::from_raw(width, height, pixels)
    });
    // (It ends by itself after a few seconds at the latest.)
    let _ = child.wait();
    picture
}

// ---------------------------------------------------------------------------------------------------------------
// Playing

/// What the player says.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The file is open; everything after this belongs to it.
    Opened(PathBuf),
    /// The first picture after opening or jumping.
    Shown,
    /// A property of mpv.
    Is(String, String),
    /// The player has come to the memory with this number: older ones are not needed any more.
    Ready(u64),
    /// A picture is in this half of the memory with this number.
    Frame { memory: u64, slot: usize },
    /// The answer to `grab`.
    Grabbed(bool),
    /// The file cannot be played (None: the player itself has a problem), and why.
    Failed(Option<PathBuf>, String),
    /// The player has ended (it should not, while it is needed).
    Gone,
}

/// The fields of a line, see src/video_helper.rs.
pub fn split(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        let c = match c {
            '\t' => {
                fields.push(String::new());
                continue;
            }
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some(other) => other,
                None => break,
            },
            c => c,
        };
        if let Some(field) = fields.last_mut() {
            field.push(c);
        }
    }
    fields
}

fn parse(line: &str) -> Option<Event> {
    let fields = split(line);
    let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
    Some(match fields.as_slice() {
        ["opened", path] => Event::Opened(PathBuf::from(path)),
        ["shown"] => Event::Shown,
        ["is", name, value] => Event::Is(name.to_string(), value.to_string()),
        ["frame", memory, slot] => {
            Event::Frame { memory: memory.parse().ok()?, slot: slot.parse().ok().filter(|slot| *slot < 2)? }
        }
        ["ready", memory] => Event::Ready(memory.parse().ok()?),
        ["grabbed", done] => Event::Grabbed(*done == "1"),
        ["failed", path, err] => Event::Failed(Some(PathBuf::from(path)), err.to_string()),
        ["error", err] => Event::Failed(None, err.to_string()),
        _ => return None,
    })
}

pub fn escaped(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    for byte in field {
        match byte {
            b'\\' => out.extend(b"\\\\"),
            b'\t' => out.extend(b"\\t"),
            b'\n' => out.extend(b"\\n"),
            byte => out.push(*byte),
        }
    }
    out
}

#[cfg(unix)]
pub fn bytes_of(path: &Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
}

#[cfg(not(unix))]
pub fn bytes_of(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

pub type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

/// Two pictures of this size, in the order they are drawn.
struct Target {
    memory: SharedMemory,
    number: u64,
    size: (u32, u32),
}

/// The running program.
pub struct Player {
    child: Option<Child>,
    input: Option<ChildStdin>,
    target: Option<Target>,
    /// Sizes of a moment ago, which the player may still be about to open.
    older: Vec<Target>,
    /// Counts the memories.
    count: u64,
    grab: Option<(SharedMemory, (u32, u32))>,
}

impl Player {
    /// `report` is called on a thread of its own.
    pub fn start(report: impl Fn(Event) + Send + 'static) -> Result<Player, String> {
        let library = library().ok_or("mpv")?;
        let mut child =
            command(&library, "play").stdin(Stdio::piped()).spawn().map_err(|err| err.to_string())?;
        let (input, output) = (child.stdin.take(), child.stdout.take().ok_or("mpv")?);
        std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                let mut line = Vec::new();
                while output.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                    if let Some(event) = parse(String::from_utf8_lossy(&line).trim_end_matches('\n')) {
                        report(event);
                    }
                    line.clear();
                }
                report(Event::Gone);
            })
            .map_err(|err| err.to_string())?;
        Ok(Player { child: Some(child), input, target: None, older: Vec::new(), count: 0, grab: None })
    }

    /// (If it cannot be told anything it is gone, and `Event::Gone` says so.)
    fn tell(&mut self, fields: &[&[u8]]) {
        let mut line = fields.iter().map(|field| escaped(field)).collect::<Vec<_>>().join(&b'\t');
        line.push(b'\n');
        if let Some(input) = &mut self.input {
            let _ = input.write_all(&line).and_then(|()| input.flush());
        }
    }

    pub fn open(&mut self, path: &Path) {
        // The player forgets where to draw with every file: also a video of the same size needs a new memory.
        self.older.extend(self.target.take());
        self.grab = None;
        self.tell(&[b"open", &bytes_of(path)]);
    }

    /// No video any more; the program stays ready for the next one.
    pub fn close(&mut self) {
        self.older.extend(self.target.take());
        self.grab = None;
        self.tell(&[b"close"]);
    }

    /// A property of mpv.
    pub fn set(&mut self, name: &str, value: &str) {
        self.tell(&[b"set", name.as_bytes(), value.as_bytes()]);
    }

    /// A command of mpv.
    pub fn run(&mut self, words: &[&str]) {
        let words = std::iter::once("do").chain(words.iter().copied());
        self.tell(&words.map(str::as_bytes).collect::<Vec<_>>());
    }

    /// From now on the pictures are made in this size.
    pub fn draw_in(&mut self, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 || self.target.as_ref().is_some_and(|target| target.size == size) {
            return;
        }
        let Ok(memory) = SharedMemory::create(bytes(size) * 2) else { return };
        self.count += 1;
        let numbers = [self.count, size.0.into(), size.1.into()].map(|number| number.to_string());
        let [number, width, height] = numbers.each_ref().map(String::as_bytes);
        self.tell(&[b"picture", memory.name().as_bytes(), number, width, height]);
        self.older.extend(self.target.replace(Target { memory, number: self.count, size }));
    }

    /// After `Event::Ready`.
    pub fn ready(&mut self, number: u64) {
        self.older.retain(|target| target.number >= number);
    }

    /// The picture that `Event::Frame` told of; the player can use its place again afterwards.
    pub fn take(&mut self, memory: u64, slot: usize) -> Option<Pixels> {
        let target = self.target.as_ref().filter(|target| target.number == memory)?;
        let mut pixels = Pixels::new(target.size.0, target.size.1);
        let length = bytes(target.size);
        // SAFETY: the player draws there again only after "taken".
        copy_opaque(unsafe { target.memory.bytes(slot * length, length) }, pixels.make_mut_bytes());
        self.tell(&[b"taken", memory.to_string().as_bytes(), slot.to_string().as_bytes()]);
        Some(pixels)
    }

    /// Asks for the picture of now in this size; the answer is `Event::Grabbed`. False: one is already on its way.
    pub fn grab(&mut self, size: (u32, u32)) -> bool {
        if self.grab.is_some() || size.0 == 0 || size.1 == 0 {
            return false;
        }
        let Ok(memory) = SharedMemory::create(bytes(size)) else { return false };
        let (width, height) = (size.0.to_string(), size.1.to_string());
        self.tell(&[b"grab", memory.name().as_bytes(), width.as_bytes(), height.as_bytes()]);
        self.grab = Some((memory, size));
        true
    }

    /// After `Event::Grabbed`.
    pub fn grabbed(&mut self, done: bool) -> Option<image::RgbaImage> {
        let (memory, size) = self.grab.take()?;
        if !done {
            return None;
        }
        let mut pixels = vec![0; bytes(size)];
        // SAFETY: the player has finished with it.
        copy_opaque(unsafe { memory.bytes(0, bytes(size)) }, &mut pixels);
        image::RgbaImage::from_raw(size.0, size.1, pixels)
    }

    /// So that nobody has the file open any more (at most two seconds).
    pub fn end_and_wait(mut self) {
        self.input = None;
        for _ in 0..100 {
            if self.child.as_mut().is_none_or(|child| !matches!(child.try_wait(), Ok(None))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // It ends when nobody can tell it anything any more. Waited for in a thread: closing the sound device takes a moment.
        self.input = None;
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || child.wait());
        }
    }
}

fn bytes(size: (u32, u32)) -> usize {
    size.0 as usize * size.1 as usize * 4
}

/// The fourth byte of mpv's pixels means nothing; here it is the opacity.
fn copy_opaque(from: &[u8], to: &mut [u8]) {
    for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
        *to = [from[0], from[1], from[2], 255];
    }
}

/// Seconds as "1:23" or "1:02:03".
pub fn clock(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The silent tour of a video: so many pictures in this time. A shorter one simply plays.
pub const TOUR_PICTURES: u32 = 10;
pub const TOUR_SECONDS: f64 = 10.0;

/// The place of a picture of the tour, spread evenly; None: this video plays as it is.
pub fn tour_place(duration: f64, picture: u32) -> Option<f64> {
    (duration > TOUR_SECONDS).then(|| duration * (f64::from(picture) + 0.5) / f64::from(TOUR_PICTURES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_videos() {
        assert!(is_video(Path::new("/a/Film.MP4")) && is_video(Path::new("b.mkv")));
        assert!(!is_video(Path::new("a.ts")) && !is_video(Path::new("mp4")) && !is_video(Path::new("a.jpg")));
    }

    #[test]
    fn lines_go_both_ways() {
        assert_eq!(escaped(b"a\tb\n"), b"a\\tb\\n");
        assert_eq!(split(&String::from_utf8(escaped("a\tb\n\\c".as_bytes())).unwrap()), ["a\tb\n\\c"]);
        assert_eq!(parse("frame\t3\t1"), Some(Event::Frame { memory: 3, slot: 1 }));
        assert_eq!(parse("frame\t3\t2"), None);
        assert_eq!(parse("is\tduration\t1.5"), Some(Event::Is("duration".into(), "1.5".into())));
        assert_eq!(parse("something else"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_list_of_the_loader() {
        let list = b"glibc-ld.so.cache1.1\0libmpv.so.2\0/opt/x/libmpv.so.2\0/usr/lib/libz.so\0";
        assert_eq!(in_loader_list(list), Some(PathBuf::from("/opt/x/libmpv.so.2")));
        assert_eq!(in_loader_list(b"libmpv.so.2\0/usr/lib/libmpv.so.1\0"), None);
    }

    #[test]
    fn the_tour_takes_ten_seconds() {
        assert_eq!(tour_place(9.0, 0), None);
        assert!(tour_place(28.0, 0).is_some());
        assert_eq!((tour_place(300.0, 0), tour_place(300.0, 9)), (Some(15.0), Some(285.0)));
        assert_eq!(
            (clock(83.9), clock(3723.0), clock(-1.0)),
            ("1:23".into(), "1:02:03".into(), "0:00".into())
        );
    }

    #[test]
    fn pixels_become_opaque() {
        let mut to = [0; 8];
        copy_opaque(&[1, 2, 3, 0, 4, 5, 6, 77], &mut to);
        assert_eq!(to, [1, 2, 3, 255, 4, 5, 6, 255]);
    }
}
