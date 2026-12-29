// The video player: a plugin of the kind "program" with a [player] part (docs/plugins.md). The viewer (src/video.rs) starts
// it with a task and the place of the mpv library; it loads that and lets it draw into memory that both programs see.
//
// A program of its own, because mpv brings many other libraries: they cannot disturb the viewer (an AppImage has its own
// versions of some), a damaged video cannot take the viewer with it, and its memory is given back at the end.
//
// What the viewer says (stdin) and hears (stdout): crates/exoimage-core/src/plugins/messages.rs.

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;

use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString, OsString};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use messages::{bytes_of, say, unpack, FileName, PlayerNews, PlayerOrder};
use shared_memory::SharedMemory;

/// A still picture has to be there after this time.
const STILL_LIMIT: Duration = Duration::from_secs(12);
/// The place is told this often while a video plays.
const TELL_PLACE: Duration = Duration::from_millis(100);

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let result = match (args.first().and_then(|task| task.to_str()), args.as_slice()) {
        (Some("play"), [_, library]) => play(library),
        (Some("still"), [_, library, side, file]) => still(library, side, file),
        (Some("version"), [_, library]) => version(library),
        _ => Err("This is a plugin of ExoImageViewer: the viewer starts it.".into()),
    };
    if let Err(err) = result {
        say(&PlayerNews::Error { reason: err });
        std::process::exit(1);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The library (mpv/client.h, mpv/render.h)

type Handle = *mut c_void;

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct EventProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct EventEndFile {
    reason: c_int,
    error: c_int,
}

const FORMAT_STRING: c_int = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;
const EVENT_NONE: c_int = 0;
const EVENT_SHUTDOWN: c_int = 1;
const EVENT_START_FILE: c_int = 6;
const EVENT_END_FILE: c_int = 7;
const EVENT_PLAYBACK_RESTART: c_int = 21;
const EVENT_PROPERTY_CHANGE: c_int = 22;
const END_FILE_ERROR: c_int = 4;
const RENDER_API_TYPE: c_int = 1;
const RENDER_BLOCK_FOR_TARGET_TIME: c_int = 12;
const RENDER_SW_SIZE: c_int = 17;
const RENDER_SW_FORMAT: c_int = 18;
const RENDER_SW_STRIDE: c_int = 19;
const RENDER_SW_POINTER: c_int = 20;
const RENDER_UPDATE_FRAME: u64 = 1;

struct Library {
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    terminate: unsafe extern "C" fn(Handle),
    set_option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    set_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int, *mut c_void) -> c_int,
    get_property: unsafe extern "C" fn(Handle, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    command: unsafe extern "C" fn(Handle, u64, *const *const c_char) -> c_int,
    observe: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    wait_event: unsafe extern "C" fn(Handle, f64) -> *mut Event,
    on_event: unsafe extern "C" fn(Handle, unsafe extern "C" fn(*mut c_void), *mut c_void),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    render_create: unsafe extern "C" fn(*mut Handle, Handle, *mut RenderParam) -> c_int,
    render_on_update: unsafe extern "C" fn(Handle, unsafe extern "C" fn(*mut c_void), *mut c_void),
    render_update: unsafe extern "C" fn(Handle) -> u64,
    render: unsafe extern "C" fn(Handle, *mut RenderParam) -> c_int,
    render_free: unsafe extern "C" fn(Handle),
}

impl Library {
    fn load(name: &OsString) -> Result<Library, String> {
        // SAFETY: the library of mpv, which stays loaded until the end; the functions have the types of its header files.
        unsafe {
            let library = libloading::Library::new(name).map_err(|err| err.to_string())?;
            let library: &'static libloading::Library = Box::leak(Box::new(library));
            macro_rules! find {
                ($name:literal) => {
                    *library.get(concat!($name, "\0").as_bytes()).map_err(|err| err.to_string())?
                };
            }
            Ok(Library {
                create: find!("mpv_create"),
                initialize: find!("mpv_initialize"),
                terminate: find!("mpv_terminate_destroy"),
                set_option: find!("mpv_set_option_string"),
                set_property: find!("mpv_set_property_async"),
                get_property: find!("mpv_get_property_string"),
                free: find!("mpv_free"),
                command: find!("mpv_command_async"),
                observe: find!("mpv_observe_property"),
                wait_event: find!("mpv_wait_event"),
                on_event: find!("mpv_set_wakeup_callback"),
                error_string: find!("mpv_error_string"),
                render_create: find!("mpv_render_context_create"),
                render_on_update: find!("mpv_render_context_set_update_callback"),
                render_update: find!("mpv_render_context_update"),
                render: find!("mpv_render_context_render"),
                render_free: find!("mpv_render_context_free"),
            })
        }
    }

    fn error(&self, code: c_int) -> String {
        // SAFETY: a text that is part of the library.
        unsafe { CStr::from_ptr((self.error_string)(code)).to_string_lossy().into_owned() }
    }
}

enum Message {
    /// From the viewer.
    Line(Vec<u8>),
    /// The viewer is gone.
    End,
    /// mpv has a new picture.
    Picture,
    /// mpv has news.
    Events,
}

unsafe extern "C" fn picture_ready(sender: *mut c_void) {
    // SAFETY: the sender given in `Mpv::start`, which is never freed.
    let _ = unsafe { &*sender.cast::<Sender<Message>>() }.send(Message::Picture);
}

unsafe extern "C" fn events_ready(sender: *mut c_void) {
    // SAFETY: as above.
    let _ = unsafe { &*sender.cast::<Sender<Message>>() }.send(Message::Events);
}

/// What mpv tells.
enum News {
    Text(String, String),
    Number(String, f64),
    /// This property has no value any more.
    Lost(String),
    /// mpv begins with a file.
    Started,
    /// The first picture after opening or jumping is there.
    Shown,
    Failed(String),
    Over,
}

struct Mpv {
    library: Library,
    handle: Handle,
    render: Handle,
}

fn c_string(bytes: impl Into<Vec<u8>>) -> CString {
    // (A 0 inside is only possible in something that is not a file name anyway.)
    CString::new(bytes).unwrap_or_default()
}

/// Told to the viewer whenever they change.
const TEXTS: [&str; 4] = ["path", "video-codec", "audio-codec-name", "track-list"];
const NUMBERS: [&str; 5] = ["time-pos", "duration", "dwidth", "dheight", "container-fps"];
const FLAGS: [&str; 2] = ["pause", "eof-reached"];

impl Mpv {
    fn start(library: Library, sender: &Sender<Message>, own: &[(&str, &str)]) -> Result<Mpv, String> {
        let common = [
            ("config", "no"),
            ("terminal", "no"),
            ("vo", "libmpv"),
            // The picture is needed in the memory, whoever unpacks it.
            ("hwdec", "auto-copy"),
            // Only what is in the file: no other files, no internet.
            ("ytdl", "no"),
            ("load-scripts", "no"),
            ("access-references", "no"),
            ("audio-file-auto", "no"),
            ("cover-art-auto", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            // Without a sound device mpv would jump to the end.
            ("audio-fallback-to-null", "yes"),
            // The pictures are shown at once when they are drawn.
            ("video-timing-offset", "0"),
        ];
        // SAFETY: as described in the header files; the texts live during the calls, the senders for ever.
        unsafe {
            let handle = (library.create)();
            if handle.is_null() {
                return Err("mpv does not start".into());
            }
            for (name, value) in common.iter().chain(own) {
                // (An older mpv does not know every one of them.)
                (library.set_option)(handle, c_string(*name).as_ptr(), c_string(*value).as_ptr());
            }
            let check = |code: c_int| if code < 0 { Err(library.error(code)) } else { Ok(()) };
            check((library.initialize)(handle))?;
            let mut render: Handle = std::ptr::null_mut();
            let mut params = [
                RenderParam { kind: RENDER_API_TYPE, data: c"sw".as_ptr() as *mut c_void },
                RenderParam { kind: 0, data: std::ptr::null_mut() },
            ];
            check((library.render_create)(&mut render, handle, params.as_mut_ptr()))?;
            for (names, format) in
                [(&TEXTS[..], FORMAT_STRING), (&NUMBERS[..], FORMAT_DOUBLE), (&FLAGS[..], FORMAT_FLAG)]
            {
                for name in names {
                    (library.observe)(handle, 0, c_string(*name).as_ptr(), format);
                }
            }
            let sender = Box::into_raw(Box::new(sender.clone())).cast::<c_void>();
            (library.on_event)(handle, events_ready, sender);
            (library.render_on_update)(render, picture_ready, sender);
            Ok(Mpv { library, handle, render })
        }
    }

    // Everything here only asks mpv and does not wait for it: it may itself wait for the drawing, which is done by the
    // same thread.

    fn set(&self, name: &str, value: &[u8]) {
        let value = c_string(value);
        let mut text = value.as_ptr();
        // SAFETY: mpv copies the text before it returns.
        unsafe {
            let data = std::ptr::from_mut(&mut text).cast();
            (self.library.set_property)(self.handle, 0, c_string(name).as_ptr(), FORMAT_STRING, data);
        }
    }

    fn command(&self, words: &[&[u8]]) {
        let words: Vec<CString> = words.iter().map(|word| c_string(*word)).collect();
        let list: Vec<*const c_char> =
            words.iter().map(|word| word.as_ptr()).chain([std::ptr::null()]).collect();
        // SAFETY: a list that ends with null; mpv copies the texts.
        unsafe { (self.library.command)(self.handle, 0, list.as_ptr()) };
    }

    fn news(&self) -> Vec<News> {
        let mut news = Vec::new();
        // SAFETY: an event is valid until the next call; the types of its data are those of the header file.
        unsafe {
            loop {
                let event = &*(self.library.wait_event)(self.handle, 0.0);
                match event.id {
                    EVENT_NONE => return news,
                    EVENT_SHUTDOWN => {
                        news.push(News::Over);
                        return news;
                    }
                    EVENT_START_FILE => news.push(News::Started),
                    EVENT_PLAYBACK_RESTART => news.push(News::Shown),
                    EVENT_END_FILE => {
                        let end = &*event.data.cast::<EventEndFile>();
                        if end.reason == END_FILE_ERROR {
                            news.push(News::Failed(self.library.error(end.error)));
                        }
                    }
                    EVENT_PROPERTY_CHANGE => {
                        let property = &*event.data.cast::<EventProperty>();
                        let name = CStr::from_ptr(property.name).to_string_lossy().into_owned();
                        match property.format {
                            FORMAT_STRING => {
                                let text = CStr::from_ptr(*property.data.cast::<*const c_char>());
                                news.push(News::Text(name, text.to_string_lossy().into_owned()));
                            }
                            FORMAT_DOUBLE => news.push(News::Number(name, *property.data.cast::<f64>())),
                            FORMAT_INT => {
                                news.push(News::Number(name, *property.data.cast::<i64>() as f64));
                            }
                            FORMAT_FLAG => {
                                news.push(News::Number(name, f64::from(*property.data.cast::<c_int>())));
                            }
                            _ => news.push(News::Lost(name)),
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn has_new_picture(&self) -> bool {
        // SAFETY: the render context lives as long as `self`.
        unsafe { (self.library.render_update)(self.render) & RENDER_UPDATE_FRAME != 0 }
    }

    /// The picture of now into `target`, four bytes for each pixel (the fourth one means nothing).
    fn draw(&self, target: &mut [u8], width: usize, height: usize) -> bool {
        let mut stride = width * 4;
        if width == 0 || height == 0 || target.len() < stride * height {
            return false;
        }
        let mut size = [width as c_int, height as c_int];
        let mut wait: c_int = 0;
        let param = |kind, data: *mut c_void| RenderParam { kind, data };
        let mut params = [
            param(RENDER_SW_SIZE, std::ptr::from_mut(&mut size).cast()),
            param(RENDER_SW_FORMAT, c"rgb0".as_ptr() as *mut c_void),
            param(RENDER_SW_STRIDE, std::ptr::from_mut(&mut stride).cast()),
            param(RENDER_SW_POINTER, target.as_mut_ptr().cast()),
            param(RENDER_BLOCK_FOR_TARGET_TIME, std::ptr::from_mut(&mut wait).cast()),
            param(0, std::ptr::null_mut()),
        ];
        // SAFETY: the target is large enough (checked above), everything lives during the call.
        unsafe { (self.library.render)(self.render, params.as_mut_ptr()) >= 0 }
    }

    /// (Not `Drop`: at the end of the process there is nothing to win by it but the sound device closed in peace.)
    fn end(self) {
        // SAFETY: first the drawing, then the player, as the header file says; neither is used again.
        unsafe {
            (self.library.render_free)(self.render);
            (self.library.terminate)(self.handle);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The tasks

fn version(library: &OsString) -> Result<(), String> {
    let library = Library::load(library)?;
    // SAFETY: as in `Mpv::start`; the text is given back to mpv.
    unsafe {
        let handle = (library.create)();
        if handle.is_null() || (library.initialize)(handle) < 0 {
            return Err("mpv does not start".into());
        }
        let text = (library.get_property)(handle, c"mpv-version".as_ptr());
        if text.is_null() {
            return Err("mpv does not tell its version".into());
        }
        say(&PlayerNews::Version { text: CStr::from_ptr(text).to_string_lossy().into_owned() });
        (library.free)(text.cast());
        (library.terminate)(handle);
    }
    Ok(())
}

/// The largest size with the shape of the video inside `most`, also larger than the video.
fn fit((width, height): (f64, f64), most: (f64, f64)) -> (usize, usize) {
    let scale = (most.0 / width).min(most.1 / height);
    let whole = |side: f64| (side * scale).round().max(1.0) as usize;
    (whole(width), whole(height))
}

/// One small picture: a line with its size, and then its pixels.
fn still(library: &OsString, side: &OsString, file: &OsString) -> Result<(), String> {
    let side: f64 = side.to_str().and_then(|side| side.parse().ok()).ok_or("wrong size")?;
    let (sender, messages) = channel();
    // The start of a video is often black. Two threads: there may be many videos in a folder.
    let own = [
        ("start", "10%"),
        ("pause", "yes"),
        ("aid", "no"),
        ("sid", "no"),
        ("hr-seek", "no"),
        ("hwdec", "no"),
        ("vd-lavc-threads", "2"),
        ("vd-lavc-fast", "yes"),
    ];
    let mpv = Mpv::start(Library::load(library)?, &sender, &own)?;
    mpv.command(&[b"loadfile", &bytes_of(Path::new(file))]);
    let end = Instant::now() + STILL_LIMIT;
    let mut size = (0.0, 0.0);
    let mut shown = false;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match messages.recv_timeout(left).map_err(|_| "no picture")? {
            Message::Events => {
                for news in mpv.news() {
                    match news {
                        News::Number(name, value) if name == "dwidth" => size.0 = value,
                        News::Number(name, value) if name == "dheight" => size.1 = value,
                        News::Shown => shown = true,
                        News::Failed(err) => return Err(err),
                        News::Over => return Err("no picture".into()),
                        _ => {}
                    }
                }
            }
            Message::Picture => {
                mpv.has_new_picture();
            }
            Message::Line(_) | Message::End => {}
        }
        if shown && size.0 >= 1.0 && size.1 >= 1.0 {
            break;
        }
    }
    let (width, height) = fit(size, (side, side));
    let mut pixels = vec![0; width * height * 4];
    if !mpv.draw(&mut pixels, width, height) {
        return Err("no picture".into());
    }
    say(&PlayerNews::Picture { width: width as u32, height: height as u32 });
    let mut out = std::io::stdout().lock();
    out.write_all(&pixels).and_then(|()| out.flush()).map_err(|err| err.to_string())
    // (The end of the process cleans up faster than mpv does.)
}

/// The memory for the pictures: two of them, so one can be shown while the next one is drawn.
struct Target {
    memory: SharedMemory,
    /// Told with every picture: the viewer may already have another one.
    number: u64,
    width: usize,
    height: usize,
    taken: [bool; 2],
}

struct Playing {
    mpv: Mpv,
    target: Option<Target>,
    /// The file that is wanted, as mpv got it; its news count only when mpv has come to it.
    file: Vec<u8>,
    name: FileName,
    started: bool,
    opened: bool,
    /// Its first picture is there.
    shown: bool,
    /// Something new is to be drawn.
    pending: bool,
    told: Instant,
    paused: bool,
    /// What mpv said last, by name: it tells only changes, and two videos in a row may have the same size.
    known: BTreeMap<String, String>,
}

fn play(library: &OsString) -> Result<(), String> {
    let (sender, messages) = channel();
    // Without sound and at a tenth of it, until the user plays it: the start is often black.
    // The nearest full picture is enough for that: an exact place can mean unpacking everything before it.
    let own = [("pause", "yes"), ("aid", "no"), ("start", "10%"), ("hr-seek", "no")];
    let mpv = Mpv::start(Library::load(library)?, &sender, &own)?;
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        loop {
            let mut line = Vec::new();
            match input.read_until(b'\n', &mut line) {
                Ok(n) if n > 0 => {
                    if sender.send(Message::Line(line)).is_err() {
                        return;
                    }
                }
                _ => {
                    let _ = sender.send(Message::End);
                    return;
                }
            }
        }
    });
    let mut playing = Playing {
        mpv,
        target: None,
        file: Vec::new(),
        name: FileName::default(),
        started: false,
        opened: false,
        shown: false,
        pending: false,
        told: Instant::now(),
        paused: true,
        known: BTreeMap::new(),
    };
    playing.run(&messages);
    playing.mpv.end();
    Ok(())
}

impl Playing {
    fn run(&mut self, messages: &Receiver<Message>) {
        loop {
            let message = match messages.recv_timeout(Duration::from_secs(60)) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            match message {
                Message::End => return,
                Message::Line(line) => {
                    if let Some(order) = unpack(&line) {
                        self.told(order);
                    }
                }
                Message::Picture => self.pending |= self.mpv.has_new_picture(),
                Message::Events => {
                    if !self.heard(self.mpv.news()) {
                        return;
                    }
                }
            }
            self.draw();
        }
    }

    fn told(&mut self, order: PlayerOrder) {
        match order {
            PlayerOrder::Open { file } => {
                self.name = file.clone();
                self.file = bytes_of(&PathBuf::from(file));
                self.forget();
                self.mpv.command(&[b"loadfile", &self.file]);
            }
            PlayerOrder::Close => {
                self.file.clear();
                self.forget();
                self.mpv.command(&[b"stop"]);
            }
            PlayerOrder::Set { property, value } => self.mpv.set(&property, value.as_bytes()),
            PlayerOrder::Do { command } if !command.is_empty() => {
                self.mpv.command(&command.iter().map(String::as_bytes).collect::<Vec<_>>());
            }
            PlayerOrder::Do { .. } => {}
            PlayerOrder::Picture { memory, number, width, height } => {
                match SharedMemory::open(&memory, width * height * 4 * 2) {
                    Ok(memory) => {
                        say(&PlayerNews::Ready { number });
                        self.target = Some(Target { memory, number, width, height, taken: [false; 2] });
                        self.pending = true;
                    }
                    Err(err) => say(&PlayerNews::Error { reason: err.to_string() }),
                }
            }
            PlayerOrder::Taken { number, place } => {
                if let Some(target) = self.target.as_mut().filter(|target| target.number == number) {
                    target.taken[place.min(1)] = false;
                }
            }
            // The picture of now in its own size.
            PlayerOrder::Grab { memory, width, height } => {
                let done = SharedMemory::open(&memory, width * height * 4)
                    // SAFETY: the viewer waits for the answer.
                    .is_ok_and(|memory| {
                        self.mpv.draw(unsafe { memory.bytes_mut(0, width * height * 4) }, width, height)
                    });
                say(&PlayerNews::Grabbed { done });
            }
        }
    }

    /// Another file, or none.
    fn forget(&mut self) {
        (self.started, self.opened, self.shown, self.pending) = (false, false, false, false);
        self.target = None;
    }

    /// All news of one moment; false: mpv has ended.
    fn heard(&mut self, all: Vec<News>) -> bool {
        let (mut changed, mut shown) = (Vec::new(), false);
        for news in all {
            match news {
                News::Over => return false,
                News::Started => self.started = true,
                News::Shown => shown = true,
                News::Failed(err) => {
                    if self.started {
                        say(&PlayerNews::Failed { file: self.name.clone(), reason: err });
                    }
                }
                News::Text(name, value) => {
                    self.known.insert(name.clone(), value);
                    changed.push(name);
                }
                News::Number(name, value) => {
                    if name == "pause" {
                        self.paused = value != 0.0;
                    }
                    self.known.insert(name.clone(), value.to_string());
                    changed.push(name);
                }
                News::Lost(name) => {
                    self.known.remove(&name);
                }
            }
        }
        // (Compared as text: mpv gives it as it got it.)
        let file = String::from_utf8_lossy(&self.file);
        let just_opened = !self.opened
            && self.started
            && !file.is_empty()
            && self.known.get("path").is_some_and(|path| *path == file);
        if just_opened {
            self.opened = true;
            say(&PlayerNews::Opened { file: self.name.clone() });
        }
        if !self.opened {
            return true;
        }
        for (name, value) in &self.known {
            // With the first picture everything once more, for what is as it was in the file before.
            if !changed.contains(name) && !(shown && !self.shown) {
                continue;
            }
            if name == "time-pos" && !shown {
                if !self.paused && self.told.elapsed() < TELL_PLACE {
                    continue;
                }
                self.told = Instant::now();
            }
            if name != "path" {
                say(&PlayerNews::Is { property: name.clone(), value: value.clone() });
            }
        }
        if shown {
            (self.shown, self.pending) = (true, true);
            say(&PlayerNews::Shown);
        }
        true
    }

    fn draw(&mut self) {
        if !self.pending || !self.shown {
            return;
        }
        let Some(target) = &mut self.target else { return };
        let Some(slot) = target.taken.iter().position(|taken| !taken) else { return };
        let length = target.width * target.height * 4;
        // SAFETY: the viewer has given this one back.
        let pixels = unsafe { target.memory.bytes_mut(slot * length, length) };
        if self.mpv.draw(pixels, target.width, target.height) {
            target.taken[slot] = true;
            self.pending = false;
            say(&PlayerNews::Frame { number: target.number, place: slot });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_keeps_its_shape() {
        assert_eq!(fit((1920.0, 1080.0), (960.0, 960.0)), (960, 540));
        assert_eq!(fit((100.0, 200.0), (1000.0, 1000.0)), (500, 1000));
        assert_eq!(fit((4000.0, 1.0), (100.0, 100.0)), (100, 1));
    }
}
