// Encrypted pictures ("photo.jpg.age", the format of age): they are shown like the others. The plugin "secret-files" decrypts them into
// memory that this program has made, and from there the picture is read: the decrypted file never lies on a disk. The passwords are
// only in the memory, too, until the program ends or the user wants them forgotten. The question for one: src/app/sealed.rs.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use serde::Serialize;

use crate::image_io::{self, load_data, load_image, About, LoadError, LoadedImage, Metadata, Notes, Origin};
use crate::messages::FileName;
use crate::plugins::{Answer, Job, Plugin, Problem, Progress};
use crate::shared_memory::SharedMemory;

const ENDING: &str = "age";
/// The answer of the plugin (plugins/secret-files/age.rs).
const WRONG: &str = "wrong password";
/// A picture file is never larger.
const LONGEST: u64 = 4 << 30;

/// (No `Debug`: it must never be printed.)
#[derive(Clone, PartialEq, Serialize)]
struct Password {
    password: String,
    #[serde(rename = "key-file")]
    key_file: FileName,
}

struct State {
    /// None: switched off.
    plugin: Option<Plugin>,
    /// Those that have opened something, the last one first.
    known: Vec<Password>,
    /// Typed just now; it stays only if it opens the picture.
    typed: Option<Password>,
    /// Camera data, colours and notes of those that were opened: the file cannot be read for them later.
    about: BTreeMap<PathBuf, Arc<About>>,
}

impl State {
    const fn new(plugin: Option<Plugin>) -> State {
        State { plugin, known: Vec::new(), typed: None, about: BTreeMap::new() }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new(None));

fn state() -> MutexGuard<'static, State> {
    lock(&STATE)
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why such a picture is not shown: no password fits.
#[derive(Debug)]
pub struct Locked;

impl fmt::Display for Locked {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("encrypted")
    }
}

impl std::error::Error for Locked {}

pub fn is_locked(err: &LoadError) -> bool {
    matches!(err, LoadError::Io(err) if err.get_ref().is_some_and(|inner| inner.is::<Locked>()))
}

fn locked() -> LoadError {
    LoadError::Io(std::io::Error::other(Locked))
}

/// The plugin that opens them. True: that is another one than before, so other files can be shown.
pub fn use_plugin(plugin: Option<&Plugin>) -> bool {
    let mut state = state();
    let other = state.plugin.is_some() != plugin.is_some();
    state.plugin = plugin.cloned();
    if plugin.is_none() {
        (state.known, state.typed, state.about) = Default::default();
    }
    other
}

/// "photo.jpg" of "photo.jpg.age"; None: no such name. (Only the name is looked at.)
pub fn name_inside(path: &Path) -> Option<PathBuf> {
    let ending = path.extension()?;
    let inside = path.with_extension("");
    (ending.eq_ignore_ascii_case(ENDING) && crate::folder::is_supported_image(&inside)).then_some(inside)
}

/// An encrypted picture that can be shown here.
pub fn is_sealed(path: &Path) -> bool {
    name_inside(path).is_some() && state().plugin.is_some()
}

/// Something is open, or could be without a question.
pub fn has_passwords() -> bool {
    !state().known.is_empty()
}

/// Tried with the next picture that is loaded.
pub fn try_password(password: &str, key_file: &Path) {
    state().typed = Some(Password { password: password.into(), key_file: key_file.into() });
}

pub fn forget() {
    let mut state = state();
    (state.known, state.typed, state.about) = Default::default();
}

fn about(path: &Path) -> Option<Arc<About>> {
    state().about.get(path).cloned()
}

/// The camera data of any picture, encrypted or not. (Of an encrypted one only after it was opened.)
pub fn read_exif(path: &Path) -> Option<exif::Exif> {
    match about(path) {
        Some(about) => exif::Reader::new().read_raw(about.exif.clone()?).ok(),
        None => image_io::read_exif(path),
    }
}

/// The same for title, description and tags.
pub fn read_notes(path: &Path) -> Notes {
    about(path).map_or_else(|| image_io::read_notes(path), |about| about.notes.clone())
}

/// The same for what a copy of the picture takes along.
pub fn read_metadata(path: &Path) -> Metadata {
    about(path).map_or_else(|| image_io::read_metadata(path), |about| about.metadata.clone())
}

/// Every picture of a folder comes through here. Waits: not on the UI thread.
pub fn load(path: &Path) -> Result<LoadedImage, LoadError> {
    match name_inside(path).filter(|_| is_sealed(path)) {
        Some(name) => open(&STATE, path, &name),
        None => load_image(path),
    }
}

fn json(value: &(impl Serialize + ?Sized)) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn open(all: &Mutex<State>, path: &Path, name: &Path) -> Result<LoadedImage, LoadError> {
    let (plugin, typed, known) = {
        let state = lock(all);
        (state.plugin.clone(), state.typed.clone(), state.known.clone())
    };
    let passwords: Vec<Password> = typed.iter().cloned().chain(known).collect();
    let Some(plugin) = plugin.filter(|_| !passwords.is_empty()) else { return Err(locked()) };
    let meta = std::fs::metadata(path)?;
    if meta.len() == 0 || meta.len() > LONGEST {
        return Err(LoadError::Unsupported);
    }
    // (What comes out is always shorter than the file.)
    let memory = SharedMemory::create(meta.len() as usize)?;
    let set = vec![
        ("files", json(&[FileName::from(path)])),
        ("passwords", json(&passwords)),
        ("memory", memory.name().to_string()),
        ("length", meta.len().to_string()),
    ];
    let job = Job { action: "open".into(), image: None, part: None, path: PathBuf::new(), set };
    let quiet = Progress {
        report: Box::new(|_| ()),
        cancelled: Default::default(),
        used: Default::default(),
        other: None,
    };
    let answer = match crate::plugins::run(&plugin, &job, &quiet) {
        Ok(Answer::Data(answer)) => answer,
        Err(Problem::Said(why)) => {
            let mut state = lock(all);
            // (Another one may have been typed meanwhile.)
            if state.typed == typed {
                state.typed = None;
            }
            return Err(if why == WRONG { locked() } else { LoadError::Decode(why) });
        }
        _ => return Err(LoadError::Decode("secret-files".into())),
    };
    let number = |name: &str| answer[name].as_u64().and_then(|number| usize::try_from(number).ok());
    let (length, which) = number("length").zip(number("password")).ok_or(LoadError::Unsupported)?;
    if length as u64 > meta.len() {
        return Err(LoadError::Unsupported);
    }
    if let Some(good) = passwords.get(which) {
        let mut state = lock(all);
        state.known.retain(|one| one != good);
        state.known.insert(0, good.clone());
        if state.typed.as_ref() == Some(good) {
            state.typed = None;
        }
    }
    // SAFETY: the plugin has said that it is done; it does not write any more.
    let data = Arc::new(unsafe { memory.bytes(0, length) }.to_vec());
    let about = image_io::read_about(name, Arc::clone(&data));
    lock(all).about.insert(path.to_path_buf(), Arc::new(about));
    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    load_data(
        Arc::unwrap_or_clone(data),
        name,
        Origin { path: path.to_path_buf(), size: meta.len(), modified },
    )
}

/// For the strip as long as the picture was not opened: a padlock.
pub fn padlock(side: u32) -> image::RgbaImage {
    let (width, height) = (side.max(8), (side * 3 / 4).max(6));
    let unit = height as f32 / 10.0;
    let (middle, top) = (width as f32 / 2.0, height as f32 / 2.0 - 0.6 * unit);
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = ((x as f32 + 0.5 - middle) / unit, (y as f32 + 0.5 - top) / unit);
        let body = x.abs() < 2.6 && (0.0..4.0).contains(&y);
        let hole = x.hypot(y - 1.8) < 0.6;
        let ring = if y < -1.0 { x.hypot(y + 1.0) } else { x.abs() };
        let shackle = (1.2..2.0).contains(&ring) && y < 0.0;
        image::Rgba(if (body && !hole) || shackle { [150, 150, 150, 255] } else { [128, 128, 128, 40] })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name_inside(Path::new("/a/photo.JPG.age")), Some("/a/photo.JPG".into()));
        assert_eq!(name_inside(Path::new("/a/photo.nef.AGE")), Some("/a/photo.nef".into()));
        for other in ["/a/photo.jpg", "/a/letter.pdf.age", "/a/photos.tar.gz.age", "/a/photo.age", ".age"] {
            assert_eq!(name_inside(Path::new(other)), None, "{other}");
        }
        assert!(is_locked(&locked()) && !is_locked(&LoadError::Unsupported));
        assert!(!is_locked(&LoadError::Io(std::io::ErrorKind::NotFound.into())));
    }

    /// With the plugin as it was built; only a build of the whole workspace has it.
    #[test]
    fn encrypted_pictures_are_read_from_the_memory() {
        let Some(plugin) = crate::plugins::tests::built(crate::plugins::SECRET, "sealed") else { return };
        let dir = crate::test_fixtures::temp_dir("sealed");
        let photo = crate::test_fixtures::camera_file(image::ImageFormat::Png, 1);
        std::fs::write(dir.join("a.png"), photo).unwrap();
        crate::test_fixtures::write_image(&dir.join("b.jpg"), 30, 20);
        std::fs::write(dir.join("key"), "a key").unwrap();
        let quiet = || Progress {
            report: Box::new(|_| ()),
            cancelled: Default::default(),
            used: Default::default(),
            other: None,
        };
        let encrypt = |name: &str, password: &str, key_file: &str| {
            let file = |path: &Path| FileName::from(path);
            let mut set = vec![("files", json(&[file(&dir.join(name))])), ("password", password.to_string())];
            if !key_file.is_empty() {
                set.push(("key-file", json(&file(&dir.join(key_file)))));
            }
            let job = Job { action: "encrypt".into(), image: None, part: None, path: PathBuf::new(), set };
            crate::plugins::run(&plugin, &job, &quiet()).unwrap();
            dir.join(format!("{name}.age"))
        };
        let (a, b) = (encrypt("a.png", "one", ""), encrypt("b.jpg", "two", "key"));
        let before = std::fs::read_dir(&dir).unwrap().count();

        let state = Mutex::new(State::new(Some(plugin)));
        let show = |path: &Path| open(&state, path, &name_inside(path).unwrap());
        let locked = |path: &Path| show(path).is_err_and(|err| is_locked(&err));
        let typed = |password: &str, key_file: &Path| {
            lock(&state).typed = Some(Password { password: password.into(), key_file: key_file.into() });
        };
        assert!(locked(&a), "no password yet");
        typed("wrong", Path::new(""));
        assert!(locked(&a) && lock(&state).typed.is_none(), "a wrong one is not kept");
        typed("one", Path::new(""));
        let shown = show(&a).unwrap();
        assert_eq!(shown.image.to_rgba8(), load_image(&dir.join("a.png")).unwrap().image.to_rgba8());
        assert_eq!((&shown.path, shown.format.to_string()), (&a, "PNG".to_string()));
        // What stands in the file besides the picture is there, too.
        let about = lock(&state).about.get(&a).cloned().unwrap();
        let of_file = image_io::read_metadata(&dir.join("a.png"));
        assert!(about.metadata == of_file && of_file.exif.is_some() && about.exif.is_some());
        // The next one has another password; then both are known.
        assert!(locked(&b));
        typed("two", &dir.join("key"));
        assert_eq!(show(&b).unwrap().image.width(), 30);
        assert!(show(&a).is_ok() && lock(&state).known.len() == 2);
        // A key file that is not there spoils nothing.
        typed("two", &dir.join("nothing"));
        assert!(show(&a).is_err() && show(&a).is_ok());
        // Damaged: said, and no question for a password.
        let mut data = std::fs::read(&a).unwrap();
        *data.last_mut().unwrap() ^= 1;
        std::fs::write(&a, data).unwrap();
        assert!(show(&a).is_err_and(|err| !is_locked(&err)));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), before, "nothing was written");
    }
}
