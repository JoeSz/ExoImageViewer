// Encrypted pictures ("photo.jpg.age", the format of age): they are shown like the others. The plugin "secret-files" decrypts them into
// memory that this program has made, and from there the picture is read: the decrypted file never lies on a disk. What is changed (the
// picture, its description, its camera data) is changed in the memory, encrypted again with the same password by the plugin, and only
// that is written. The passwords are only in the memory, too, until the program ends or the user wants them forgotten. The question
// for one: src/app/sealed.rs.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::image_io::{
    self, format_for_path, load_data, load_image, more_pictures, read_head, special_format, with_content,
    write_atomic, About, LoadError, LoadedImage, Metadata, Notes, Origin, Place, SaveError, Seen, Shown,
};
use crate::messages::FileName;
use crate::plugins::{Answer, Job, Plugin, Problem, Progress};
use crate::shared_memory::SharedMemory;

const ENDING: &str = "age";
/// The answer of the plugin (plugins/secret-files/age.rs).
const WRONG: &str = "wrong password";
/// A picture file is never larger.
const LONGEST: u64 = 4 << 30;

/// (No `Debug`: it must never be printed.)
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Password {
    password: String,
    #[serde(rename = "key-file", default)]
    key_file: FileName,
}

struct State {
    /// None: switched off.
    plugin: Option<Plugin>,
    /// Those that have opened something, the last one first.
    known: Vec<Password>,
    /// Typed just now; it stays only if it opens the picture.
    typed: Option<Password>,
    /// Those that were opened.
    about: BTreeMap<PathBuf, Arc<Opened>>,
    /// Counts up with every `forget`: what is being opened then must not bring a password back.
    round: u64,
}

/// Camera data, colours and notes: the file cannot be read for them later.
struct Opened {
    about: About,
    /// The picture can be written in its format.
    writable: bool,
    /// With this one it was opened, and will be encrypted again.
    password: Password,
}

impl State {
    const fn new(plugin: Option<Plugin>) -> State {
        State { plugin, known: Vec::new(), typed: None, about: BTreeMap::new(), round: 0 }
    }

    fn forget(&mut self) {
        (self.known, self.typed, self.about) = Default::default();
        self.round += 1;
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
        state.forget();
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

/// Says that a list of passwords comes on the standard input (from ExoImageBrowser, which knows them already).
const HANDED: &str = "EXOIMAGE_PASSWORDS";
/// Of that list, in bytes.
pub const LONGEST_LIST: u64 = 256 * 1024;

/// The list, if the program that starts this one gives one. At the very beginning: programs started from here must not get the variable.
pub fn from_input() -> Option<String> {
    let handed = std::env::var_os(HANDED)?;
    // SAFETY: no other thread runs yet.
    unsafe { std::env::remove_var(HANDED) };
    if handed != "stdin" || std::io::stdin().is_terminal() {
        return None;
    }
    let mut list = String::new();
    std::io::stdin().lock().take(LONGEST_LIST).read_to_string(&mut list).ok()?;
    Some(list)
}

/// Passwords that another program of the user already knows: [{"password":"…","key-file":{"path":"…"}}, …]. They are tried like those
/// that were typed here. False: nothing new.
pub fn hand_over(list: &str) -> bool {
    hand_over_to(&STATE, list)
}

fn hand_over_to(all: &Mutex<State>, list: &str) -> bool {
    // (What is wrong with the list is not told: the text would have a part of it.)
    let Ok(list) = serde_json::from_str::<Vec<Password>>(list) else { return false };
    let mut state = lock(all);
    let mut new = false;
    for one in list.into_iter().rev() {
        new |= !state.known.contains(&one);
        state.known.retain(|known| *known != one);
        state.known.insert(0, one);
    }
    new
}

/// Tried with the next picture that is loaded.
pub fn try_password(password: &str, key_file: &Path) {
    state().typed = Some(Password { password: password.into(), key_file: key_file.into() });
}

pub fn forget() {
    state().forget();
}

fn opened(path: &Path) -> Option<Arc<Opened>> {
    state().about.get(path).cloned()
}

/// The camera data of any picture, encrypted or not. (Of an encrypted one only after it was opened.)
pub fn read_exif(path: &Path) -> Option<exif::Exif> {
    match opened(path) {
        Some(opened) => exif::Reader::new().read_raw(opened.about.exif.clone()?).ok(),
        None => image_io::read_exif(path),
    }
}

/// The same for title, description and tags.
pub fn read_notes(path: &Path) -> Notes {
    opened(path).map_or_else(|| image_io::read_notes(path), |opened| opened.about.notes.clone())
}

/// The same for what other programs have found in the picture.
pub fn read_seen(path: &Path) -> Seen {
    opened(path).map_or_else(|| image_io::read_seen(path), |opened| opened.about.seen.clone())
}

/// The same for what a copy of the picture takes along.
pub fn read_metadata(path: &Path) -> Metadata {
    opened(path).map_or_else(|| image_io::read_metadata(path), |opened| opened.about.metadata.clone())
}

/// The same for the fields that can be changed.
pub fn read_details(path: &Path) -> Option<Vec<Shown>> {
    opened(path).map_or_else(|| image_io::read_details(path), |opened| opened.about.details.clone())
}

/// Where notes can be written: never beside an encrypted picture, everybody could read them there.
pub fn place(path: &Path) -> Place {
    if name_inside(path).is_none() {
        return image_io::place(path);
    }
    opened(path).map_or(Place::Nowhere, |opened| match opened.about.place {
        Place::File => Place::File,
        _ => Place::Nowhere,
    })
}

/// False for formats that cannot be written (GIF, JPEG XL, HEIC, AVIF, SVG, PSD), and for animations and files with several pages: only
/// the picture on the screen would be left of them. An encrypted one has to be open.
pub fn can_save_over(path: &Path) -> bool {
    match name_inside(path) {
        Some(_) => opened(path).is_some_and(|opened| opened.writable),
        None => is_writable(path),
    }
}

fn is_writable(path: &Path) -> bool {
    // Never over a drawing or a file that is only read (JPEG XL, HEIC ...), also if it has a wrong name.
    if !matches!(special_format(path), Ok(None)) {
        return false;
    }
    let format = read_head(path).map(|head| head.format).ok();
    format_for_path(path).is_some() && !format.is_some_and(|format| more_pictures(path, format))
}

/// Every picture of a folder comes through here. Waits: not on the UI thread.
pub fn load(path: &Path) -> Result<LoadedImage, LoadError> {
    match name_inside(path).filter(|_| is_sealed(path)) {
        Some(name) => open(&STATE, path, &name),
        None => load_image(path),
    }
}

fn quiet() -> Progress {
    Progress {
        report: Box::new(|_| ()),
        cancelled: Default::default(),
        used: Default::default(),
        other: None,
    }
}

/// The file of any picture as it would be on the disk, an encrypted one decrypted. Waits: not on the UI thread.
pub fn content(path: &Path) -> Result<Vec<u8>, String> {
    let Some(name) = name_inside(path) else { return std::fs::read(path).map_err(|err| err.to_string()) };
    let data = decrypted(&STATE, path, &name).map_err(|err| err.to_string())?;
    Ok(Arc::unwrap_or_clone(data))
}

/// Writes a file: an encrypted picture (by its name) encrypted, with the password of `like`; everything else as it is. Waits: not on
/// the UI thread.
pub fn write(path: &Path, data: &[u8], like: &Path) -> Result<(), String> {
    write_with(&STATE, path, data, like)
}

fn write_with(all: &Mutex<State>, path: &Path, data: &[u8], like: &Path) -> Result<(), String> {
    if name_inside(path).is_none() {
        return write_atomic(path, data).map_err(|err| err.to_string());
    }
    let (plugin, password) = {
        let state = lock(all);
        let password = state.about.get(path).or(state.about.get(like)).map(|opened| opened.password.clone());
        state.plugin.clone().zip(password).ok_or("no password")?
    };
    // (Every 64 KB get 16 bytes more, and there is a head.)
    let length = data.len() + data.len() / 2048 + 4096;
    let memory = SharedMemory::create(length).map_err(|err| err.to_string())?;
    // SAFETY: the plugin does not know of the memory yet.
    unsafe { memory.bytes_mut(0, data.len()) }.copy_from_slice(data);
    let set = vec![
        ("passwords", json(&[password])),
        ("memory", memory.name().to_string()),
        ("length", length.to_string()),
        ("plain", data.len().to_string()),
    ];
    let job = Job { action: "seal".into(), image: None, part: None, path: PathBuf::new(), set };
    let answer = match crate::plugins::run(&plugin, &job, &quiet()) {
        Ok(Answer::Data(answer)) => answer,
        Err(Problem::Said(why)) => return Err(why),
        _ => return Err("secret-files".into()),
    };
    let sealed = answer["length"].as_u64().and_then(|sealed| usize::try_from(sealed).ok());
    let sealed = sealed.filter(|sealed| (data.len() + 1..=length).contains(sealed)).ok_or("secret-files")?;
    // SAFETY: the plugin has said that it is done.
    write_atomic(path, unsafe { memory.bytes(0, sealed) }).map_err(|err| err.to_string())
}

/// Saves a picture; an encrypted one is only written encrypted. `save` gets the place where it writes to.
pub fn save(
    path: &Path,
    like: &Path,
    save: impl FnOnce(&Path) -> Result<(), SaveError>,
) -> Result<(), String> {
    let Some(name) = name_inside(path) else { return save(path).map_err(|err| err.to_string()) };
    let (result, data) = with_content(&name, Arc::default(), save);
    result.map_err(|err| err.to_string())?;
    write(path, &data, like)
}

/// Changes what stands in the file of any picture besides the picture; `change` gets the place where it finds the file and writes to.
/// `lost`: what else can go wrong, as an error of `change`. Waits for an encrypted one: not on the UI thread then.
pub fn edit<E>(
    path: &Path,
    change: impl FnOnce(&Path) -> Result<(), E>,
    lost: impl Fn(String) -> E,
) -> Result<(), E> {
    edit_with(&STATE, path, change, lost)
}

fn edit_with<E>(
    all: &Mutex<State>,
    path: &Path,
    change: impl FnOnce(&Path) -> Result<(), E>,
    lost: impl Fn(String) -> E,
) -> Result<(), E> {
    let Some(name) = name_inside(path) else { return change(path) };
    let old = decrypted(all, path, &name).map_err(|err| lost(err.to_string()))?;
    let (result, new) = with_content(&name, Arc::clone(&old), change);
    result?;
    if Arc::ptr_eq(&old, &new) {
        return Ok(());
    }
    // (The time stays, as with other files whose picture is the same.)
    let modified = std::fs::metadata(path).and_then(|meta| meta.modified());
    write_with(all, path, &new, path).map_err(&lost)?;
    if let Ok(modified) = modified {
        let _ = std::fs::File::options().write(true).open(path).and_then(|file| file.set_modified(modified));
    }
    look_at(all, path, &name, &new);
    Ok(())
}

/// What stands in the file besides the picture is kept for later.
fn look_at(all: &Mutex<State>, path: &Path, name: &Path, data: &Arc<Vec<u8>>) {
    let (password, round) = {
        let state = lock(all);
        (state.about.get(path).map(|opened| opened.password.clone()), state.round)
    };
    if let Some(password) = password {
        remember(all, path, name, data, password, round);
    }
}

fn remember(
    all: &Mutex<State>,
    path: &Path,
    name: &Path,
    data: &Arc<Vec<u8>>,
    password: Password,
    round: u64,
) {
    let look = |place: &Path| (image_io::read_about(place), is_writable(place));
    let ((about, writable), _) = with_content(name, Arc::clone(data), look);
    let mut state = lock(all);
    if state.round == round {
        state.about.insert(path.to_path_buf(), Arc::new(Opened { about, writable, password }));
    }
}

/// A small one of an encrypted picture, with the sign for it; None: no password fits. One after the other: each needs 256 MB and a
/// second, because the password is slow on purpose. Waits: not on the UI thread.
pub fn small_picture(path: &Path, side: u32) -> Option<image::RgbaImage> {
    static ONE: Mutex<()> = Mutex::new(());
    if !has_passwords() {
        return None;
    }
    let _alone = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let loaded = load(path).ok()?;
    Some(with_sign(&loaded.seen(), side))
}

fn json(value: &(impl Serialize + ?Sized)) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn open(all: &Mutex<State>, path: &Path, name: &Path) -> Result<LoadedImage, LoadError> {
    let data = decrypted(all, path, name)?;
    let meta = std::fs::metadata(path)?;
    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let origin = Origin { path: path.to_path_buf(), size: meta.len(), modified };
    load_data(Arc::unwrap_or_clone(data), name, origin)
}

/// The file inside, in the memory.
fn decrypted(all: &Mutex<State>, path: &Path, name: &Path) -> Result<Arc<Vec<u8>>, LoadError> {
    let (plugin, typed, known, round) = {
        let state = lock(all);
        (state.plugin.clone(), state.typed.clone(), state.known.clone(), state.round)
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
    let answer = match crate::plugins::run(&plugin, &job, &quiet()) {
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
    let good = passwords.get(which).ok_or(LoadError::Unsupported)?;
    {
        let mut state = lock(all);
        if state.round != round {
            return Err(locked());
        }
        state.known.retain(|one| one != good);
        state.known.insert(0, good.clone());
        if state.typed.as_ref() == Some(good) {
            state.typed = None;
        }
    }
    // SAFETY: the plugin has said that it is done; it does not write any more.
    let data = Arc::new(unsafe { memory.bytes(0, length) }.to_vec());
    remember(all, path, name, &data, good.clone(), round);
    Ok(data)
}

/// Is this point part of a padlock? It is about 5 wide and 7 high, around 0, 0.
fn in_padlock(x: f32, y: f32) -> bool {
    let y = y + 0.6;
    let body = x.abs() < 2.6 && (0.0..4.0).contains(&y);
    let hole = x.hypot(y - 1.8) < 0.6;
    let ring = if y < -1.0 { x.hypot(y + 1.0) } else { x.abs() };
    (body && !hole) || ((1.2..2.0).contains(&ring) && y < 0.0)
}

/// For the strip as long as no password fits: only a padlock.
pub fn padlock(side: u32) -> image::RgbaImage {
    let (width, height) = (side.max(8), (side * 3 / 4).max(6));
    let unit = height as f32 / 10.0;
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (x as f32 + 0.5 - width as f32 / 2.0, y as f32 + 0.5 - height as f32 / 2.0);
        image::Rgba(if in_padlock(x / unit, y / unit) { [150, 150, 150, 255] } else { [128, 128, 128, 40] })
    })
}

/// The padlock on a small picture.
const GREEN: [f32; 3] = [52.0, 199.0, 89.0];

/// A small picture, its longer side at most `side`, with a small green padlock in the upper right corner: this one is encrypted.
pub fn with_sign(picture: &image::DynamicImage, side: u32) -> image::RgbaImage {
    /// How much of a square around this point is padlock, 0 to 1.
    fn share(x: f32, y: f32, square: f32) -> f32 {
        const STEPS: i32 = 5;
        let place = |step: i32| ((step as f32 + 0.5) / STEPS as f32 - 0.5) * square;
        let all = (0..STEPS * STEPS).filter(|n| in_padlock(x + place(n % STEPS), y + place(n / STEPS)));
        all.count() as f32 / (STEPS * STEPS) as f32
    }
    let mut small = picture.thumbnail(side, side).into_rgba8();
    let (width, height) = small.dimensions();
    let sign = (width.max(height) as f32 * 0.18).min(width.min(height) as f32);
    let unit = sign / 8.0;
    let (middle_x, middle_y) = (width as f32 - sign * 0.48, sign * 0.55);
    for (x, y, pixel) in small.enumerate_pixels_mut() {
        let (x, y) = ((x as f32 + 0.5 - middle_x) / unit, (y as f32 + 0.5 - middle_y) / unit);
        if x.abs() > 6.0 || y.abs() > 7.0 {
            continue;
        }
        // A soft shadow, a little lower: the green is seen on every picture. Then the padlock itself.
        let shadow = share(x - 0.25, y - 0.45, 2.4) * 0.6;
        for (colour, cover) in [([0.0; 3], shadow), (GREEN, share(x, y, 1.0 / unit))] {
            let below = f32::from(pixel[3]) / 255.0 * (1.0 - cover);
            let whole = cover + below;
            if whole > 0.0 {
                for (value, new) in pixel.0.iter_mut().zip(colour) {
                    *value = ((new * cover + f32::from(*value) * below) / whole).round() as u8;
                }
                pixel[3] = (whole * 255.0).round() as u8;
            }
        }
    }
    small
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_of_another_program() {
        let state = Mutex::new(State::new(None));
        let names = || lock(&state).known.iter().map(|one| one.password.clone()).collect::<Vec<_>>();
        let list = r#"[{"password":"b","key-file":{"path":""}},{"password":"a"}]"#;
        assert!(hand_over_to(&state, list));
        assert_eq!(names(), ["b", "a"]);
        assert!(!hand_over_to(&state, r#"[{"password":"a"}]"#));
        assert_eq!(names(), ["a", "b"]);
        assert!(hand_over_to(&state, r#"[{"password":"a","key-file":{"path":"/key"}}]"#));
        assert!(!hand_over_to(&state, "") && !hand_over_to(&state, "{}") && names().len() == 3);
    }

    #[test]
    fn the_sign_is_in_the_corner() {
        let picture =
            image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(800, 600, image::Rgb([200, 0, 0])));
        let small = with_sign(&picture, 200);
        assert_eq!(small.dimensions(), (200, 150));
        let green = small.enumerate_pixels().filter(|(.., pixel)| pixel.0 == [52, 199, 89, 255]);
        let sign: Vec<_> = green.map(|(x, y, _)| (x, y)).collect();
        assert!(sign.len() > 100 && sign.iter().all(|(x, y)| *x > 150 && *y < 45));
        assert_eq!(small.get_pixel(10, 140).0, [200, 0, 0, 255]);
        with_sign(&image::DynamicImage::new_rgb8(3, 1), 200);
    }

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
        let opened = lock(&state).about.get(&a).cloned().unwrap();
        let of_file = image_io::read_metadata(&dir.join("a.png"));
        assert!(opened.about.metadata == of_file && of_file.exif.is_some() && opened.about.exif.is_some());
        assert!(opened.writable && opened.about.place == Place::File);
        // Its description is changed: the file is still encrypted, with the same password, and the picture is the same.
        let time = std::fs::metadata(&a).unwrap().modified().unwrap();
        let edit = image_io::NotesEdit { title: Some("Titkos tó".into()), ..Default::default() };
        edit_with(&state, &a, |place| image_io::write_notes(place, &edit), SaveError::Encode).unwrap();
        let written = std::fs::read(&a).unwrap();
        assert!(
            written.starts_with(b"age-encryption.org/v1") && !written.windows(6).any(|six| six == b"Titkos")
        );
        assert_eq!(lock(&state).about[&a].about.notes.title, "Titkos tó");
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), time);
        assert_eq!(show(&a).unwrap().image.to_rgba8(), shown.image.to_rgba8());
        // Nothing to change, or something goes wrong: the file stays as it is.
        edit_with(&state, &a, |_| Ok(()), |why| why).unwrap();
        assert_eq!(edit_with(&state, &a, |_| Err("no".to_string()), |why| why), Err("no".into()));
        assert_eq!(std::fs::read(&a).unwrap(), written);
        // Another file with the same password; without one nothing is written.
        let copy = dir.join("copy.png.age");
        write_with(&state, &copy, b"content", &a).unwrap();
        assert_eq!(*decrypted(&state, &copy, &name_inside(&copy).unwrap()).unwrap(), b"content");
        std::fs::remove_file(&copy).unwrap();
        assert!(write_with(&Mutex::new(State::new(None)), &copy, b"content", &a).is_err() && !copy.exists());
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
