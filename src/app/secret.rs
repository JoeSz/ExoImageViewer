// The window "Encrypt and hide": the lists of files, what goes where, and the talk with the plugin "secret-files", which does the
// work. The password goes to the plugin through its input and is forgotten when the window closes; it is never saved.

use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use super::*;
use crate::messages::FileName;
use crate::plugins::{Answer, Job, Plugin, Problem, Progress};
use crate::{SecretFile, SecretFinding, SecretResult, SecretShare, SecretWindow};

/// What the window is for (`task` in ui/secret_window.slint).
const ENCRYPT: i32 = 0;
const DECRYPT: i32 = 1;
const HIDE: i32 = 2;
const ACTIONS: [&str; 5] = ["encrypt", "decrypt", "hide", "find", "examine"];
/// The picture of one bit is shown in this size at most. (Pixels are left out, not mixed: mixed noise would be grey.)
const PLANE_SIDE: u32 = 720;

#[derive(Default)]
struct Data {
    /// The files of each task.
    files: [Vec<PathBuf>; 5],
    carriers: Vec<PathBuf>,
    key_file: Option<PathBuf>,
    /// None: beside the original.
    folder: Option<PathBuf>,
    /// Stops what runs now: the work, or finding out how much fits.
    stop: Option<Arc<AtomicBool>>,
    /// Counts the plans: an older one that comes late is not shown.
    plan: u64,
    /// The first of the new files.
    written: Option<PathBuf>,
    /// The files that were examined, and the one whose bits are shown.
    examined: Vec<PathBuf>,
    shown: Option<(PathBuf, Arc<image::RgbaImage>)>,
}

thread_local! {
    static SECRET_WINDOW: RefCell<Option<SecretWindow>> = const { RefCell::new(None) };
    static DATA: RefCell<Data> = RefCell::default();
}

fn with_window<R>(f: impl FnOnce(&SecretWindow) -> R) -> Option<R> {
    let window = SECRET_WINDOW.with_borrow(|window| window.as_ref().map(SecretWindow::clone_strong));
    window.as_ref().map(f)
}

/// As if its close button had been pressed.
pub fn close_window() {
    tray::press_close(with_window(ComponentHandle::as_weak));
}

pub fn dress() {
    with_window(skins::dress);
}

/// At the end of the program.
pub fn stop() {
    DATA.with_borrow(|data| data.stop.iter().for_each(|stop| stop.store(true, Ordering::Relaxed)));
}

pub fn connect(ui: &MainWindow) {
    let weak = ui.as_weak();
    ui.on_open_secret(move |task| {
        if let Some(ui) = weak.upgrade() {
            open(&ui, task);
        }
    });
}

fn open(ui: &MainWindow, task: i32) {
    if with_window(|_| ()).is_none() {
        match create() {
            Ok(window) => SECRET_WINDOW.set(Some(window)),
            Err(err) => {
                eprintln!("exoimageviewer: cannot open the window for encrypting: {err}");
                return;
            }
        }
    }
    with_window(|window| {
        if !window.get_working() {
            window.set_done(false);
            window.set_task(task);
            take_shown(task);
            refresh(window);
        }
        dialogs::show_centred(ui, window, (720.0, 690.0));
    });
}

/// The picture on the screen is most likely what it is about.
fn take_shown(task: i32) {
    let Some(path) = with_state(|st| current_file(st)) else { return };
    let fits = task != DECRYPT || path.extension().is_some_and(|ending| ending == "age");
    DATA.with_borrow_mut(|data| {
        let list = if task == HIDE { &mut data.carriers } else { &mut data.files[task as usize] };
        if list.is_empty() && fits {
            list.push(path);
        }
    });
}

fn create() -> Result<SecretWindow, slint::PlatformError> {
    let window = SecretWindow::new()?;
    crate::theme::name_window(window.window(), "secret");
    skins::dress(&window);
    window.on_task_chosen(|task| {
        with_window(|window| {
            window.set_task(task);
            refresh(window);
        });
    });
    window.on_add_files(|carriers| {
        if let Some(files) = with_folder(dialogs::file_dialog()).pick_files() {
            add(carriers, files);
        }
    });
    window.on_add_folder(|carriers| {
        if let Some(folder) = with_folder(dialogs::file_dialog()).pick_folder() {
            add(carriers, vec![folder]);
        }
    });
    window.on_files_dropped(|carriers, data| {
        if let Ok(paths) = data.file_paths() {
            add(carriers, paths.into_iter().map(|path| Path::new(&path).to_path_buf()).collect());
        }
    });
    window.on_removed(|carriers, index| {
        change(carriers, |list| {
            if (index as usize) < list.len() {
                list.remove(index as usize);
            }
        });
    });
    window.on_choose_key_file(|| {
        if let Some(file) = with_folder(dialogs::file_dialog()).pick_file() {
            DATA.with_borrow_mut(|data| data.key_file = Some(file));
            with_window(refresh);
        }
    });
    window.on_no_key_file(|| {
        DATA.with_borrow_mut(|data| data.key_file = None);
        with_window(refresh);
    });
    window.on_choose_folder(|| {
        if let Some(folder) = with_folder(dialogs::file_dialog()).pick_folder() {
            DATA.with_borrow_mut(|data| data.folder = Some(folder));
            with_window(refresh);
        }
    });
    window.on_beside(|| {
        DATA.with_borrow_mut(|data| data.folder = None);
        with_window(refresh);
    });
    window.on_wish_changed(|| {
        with_window(make_plan);
    });
    window.on_finding_chosen(|index| {
        with_window(|window| choose(window, index));
    });
    window.on_plane_changed(|| {
        with_window(show_plane);
    });
    window.on_begin(|| {
        with_window(start);
    });
    window.on_stop(|| {
        stop();
        with_window(|window| window.set_stopping(true));
    });
    window.on_again(|| {
        with_window(|window| {
            window.set_done(false);
            refresh(window);
        });
    });
    window.on_open_result(|| {
        let folder =
            DATA.with_borrow(|data| data.written.as_deref().and_then(Path::parent).map(Path::to_path_buf));
        if let Some(folder) = folder {
            let _ = with_state(|st| st.platform.open_url(&folder.display().to_string()));
        }
    });
    window.on_closed(|| {
        with_window(|window| {
            if close(window) {
                let _ = window.hide();
            }
        });
    });
    window.window().on_close_requested(|| match with_window(close) {
        Some(false) => slint::CloseRequestResponse::KeepWindowShown,
        _ => slint::CloseRequestResponse::HideWindow,
    });
    Ok(window)
}

/// Forgets everything. While it works the window stays: false.
fn close(window: &SecretWindow) -> bool {
    if window.get_working() {
        return false;
    }
    stop();
    window.set_password("".into());
    window.set_password_again("".into());
    DATA.with_borrow_mut(|data| *data = Data { plan: data.plan + 1, ..Data::default() });
    true
}

fn with_folder(dialog: rfd::FileDialog) -> rfd::FileDialog {
    match with_state(|st| current_file(st)).as_deref().and_then(Path::parent) {
        Some(folder) => dialog.set_directory(folder),
        None => dialog,
    }
}

fn change(carriers: bool, f: impl FnOnce(&mut Vec<PathBuf>)) {
    with_window(|window| {
        let task = window.get_task() as usize;
        DATA.with_borrow_mut(|data| f(if carriers { &mut data.carriers } else { &mut data.files[task] }));
        refresh(window);
    });
}

fn add(carriers: bool, paths: Vec<PathBuf>) {
    change(carriers, |list| {
        for path in paths {
            if !list.contains(&path) {
                list.push(path);
            }
        }
    });
}

/// Where the new files go: chosen, or beside the first one.
fn folder_of(window: &SecretWindow, data: &Data) -> Option<PathBuf> {
    if data.folder.is_some() {
        return data.folder.clone();
    }
    let task = window.get_task();
    let first = if task == HIDE { data.carriers.first() } else { data.files[task as usize].first() }?;
    let beside = if first.is_dir() && task > DECRYPT { first } else { first.parent()? };
    Some(if task == HIDE { beside.join(window.invoke_folder_name().as_str()) } else { beside.to_path_buf() })
}

fn refresh(window: &SecretWindow) {
    let row = |path: &PathBuf| SecretFile {
        name: path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().as_ref().into(),
        place: path.parent().unwrap_or(Path::new("")).to_string_lossy().as_ref().into(),
        folder: path.is_dir(),
    };
    let rows = |paths: &[PathBuf]| ModelRc::new(VecModel::from(paths.iter().map(row).collect::<Vec<_>>()));
    DATA.with_borrow(|data| {
        let files = &data.files[window.get_task() as usize];
        window.set_files(rows(files));
        window.set_carriers(rows(&data.carriers));
        window.set_has_folder(files.iter().any(|path| path.is_dir()));
        let text =
            |path: &Option<PathBuf>| path.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
        window.set_key_file(text(&data.key_file).into());
        let folder = match window.get_task() {
            // They can come from several folders.
            ENCRYPT | DECRYPT if data.folder.is_none() => window.invoke_beside_text().to_string(),
            _ => text(&folder_of(window, data)),
        };
        window.set_folder(folder.into());
    });
    make_plan(window);
}

/// What the plugin gets, without the password.
fn settings_of(window: &SecretWindow, data: &Data) -> Vec<(&'static str, String)> {
    let names = |paths: &[PathBuf]| {
        let names: Vec<FileName> = paths.iter().map(|path| path.as_path().into()).collect();
        serde_json::to_string(&names).unwrap_or_default()
    };
    let one = |path: &Option<PathBuf>| {
        path.as_ref().map(|path| serde_json::to_string(&FileName::from(path.as_path())).unwrap_or_default())
    };
    let yes = |on: bool| if on { "1" } else { "0" }.to_string();
    let task = window.get_task();
    let folder = if task <= DECRYPT { data.folder.clone() } else { folder_of(window, data) };
    vec![
        ("files", names(&data.files[task as usize])),
        ("carriers", names(&data.carriers)),
        ("folder", one(&folder).unwrap_or_default()),
        ("key-file", one(&data.key_file).unwrap_or_default()),
        ("planes", window.get_planes().to_string()),
        ("spread", yes(window.get_spread())),
        ("convert", yes(window.get_convert())),
        ("container", yes(window.get_container())),
        ("each", yes(window.get_each())),
    ]
}

/// Lets the plugin do it on a thread of its own; `then` gets the answer on the thread of the window.
fn ask(
    plugin: Arc<Plugin>,
    action: &str,
    set: Vec<(&'static str, String)>,
    stop: Arc<AtomicBool>,
    shows: bool,
    then: impl FnOnce(&SecretWindow, Result<serde_json::Value, String>) + Send + 'static,
) {
    let job = Job { action: action.into(), image: None, part: None, path: PathBuf::new(), set };
    std::thread::spawn(move || {
        let report = move |value: f32| {
            if shows {
                let _ = slint::invoke_from_event_loop(move || {
                    with_window(|window| window.set_progress(value));
                });
            }
        };
        let progress =
            Progress { report: Box::new(report), cancelled: stop, used: Mutex::default(), other: None };
        let answer = match crate::plugins::run(&plugin, &job, &progress) {
            Ok(Answer::Data(data)) => Ok(data),
            Ok(_) | Err(Problem::Ended) => Err("the plugin has ended".to_string()),
            Err(Problem::Cancelled) => Err("stopped".into()),
            Err(Problem::Said(why)) => Err(why),
            Err(other) => Err(format!("{other:?}")),
        };
        let _ = slint::invoke_from_event_loop(move || {
            with_window(|window| then(window, answer));
        });
    });
}

/// Which picture would get how much. (Without the password: it is worked out while the user is still choosing.)
fn make_plan(window: &SecretWindow) {
    let number = DATA.with_borrow_mut(|data| {
        // An older plan is not needed any more.
        data.stop.iter().for_each(|stop| stop.store(true, Ordering::Relaxed));
        data.plan += 1;
        data.plan
    });
    let set = DATA.with_borrow(|data| {
        let wanted =
            window.get_task() == HIDE && !data.files[HIDE as usize].is_empty() && !data.carriers.is_empty();
        wanted.then(|| settings_of(window, data))
    });
    let (Some(set), Some(plugin)) = (set, plugins::secret()) else {
        window.set_plan_state(0);
        return;
    };
    window.set_plan_state(1);
    let stop = Arc::new(AtomicBool::new(false));
    DATA.with_borrow_mut(|data| data.stop = Some(Arc::clone(&stop)));
    ask(plugin, "plan", set, stop, false, move |window, answer| {
        if DATA.with_borrow(|data| data.plan) == number {
            show_plan(window, answer);
        }
    });
}

fn show_plan(window: &SecretWindow, answer: Result<serde_json::Value, String>) {
    let size = |value: &serde_json::Value| -> SharedString { human_size(value.as_u64().unwrap_or(0)).into() };
    let plan = match answer {
        Ok(plan) => plan,
        Err(why) => {
            window.set_plan_problem(short(&why));
            window.set_plan_state(4);
            return;
        }
    };
    if let Some(shares) = plan["shares"].as_array() {
        let text = |value: &serde_json::Value| -> SharedString { value.as_str().unwrap_or_default().into() };
        let row = |share: &serde_json::Value| SecretShare {
            from: text(&share["from"]),
            name: text(&share["name"]),
            size: size(&share["bytes"]),
            way: ["pixels", "jpeg", "converted", "container"]
                .iter()
                .position(|way| share["way"] == *way)
                .unwrap_or(0) as i32,
            planes: share["planes"].as_i64().unwrap_or(1) as i32,
        };
        window.set_shares(ModelRc::new(VecModel::from(shares.iter().map(row).collect::<Vec<_>>())));
        window.set_plan_state(2);
        return;
    }
    let room = &plan["no-room"];
    window.set_need(size(&room["need"]));
    window.set_have(size(&room["have"]));
    window.set_with_convert(room["with_convert"] == true);
    window.set_with_container(room["with_container"] == true);
    window.set_plan_state(3);
}

/// The window has a text for some reasons; those begin like this.
fn short(why: &str) -> SharedString {
    let known = ["same name", "wrong password", "damaged"];
    known.iter().find(|known| why.starts_with(**known)).copied().unwrap_or(why).into()
}

fn start(window: &SecretWindow) {
    let Some(plugin) = plugins::secret().filter(|_| !window.get_working()) else { return };
    let stop = Arc::new(AtomicBool::new(false));
    let set = DATA.with_borrow_mut(|data| {
        // (The plan is a matter of its own; it may not come into the work.)
        data.plan += 1;
        data.stop.iter().for_each(|stop| stop.store(true, Ordering::Relaxed));
        data.stop = Some(Arc::clone(&stop));
        data.written = None;
        let mut set = settings_of(window, data);
        set.push(("password", window.get_password().into()));
        set
    });
    window.set_progress(0.0);
    window.set_stopping(false);
    window.set_working(true);
    ask(plugin, ACTIONS[window.get_task() as usize], set, stop, true, |window, answer| {
        window.set_working(false);
        show_results(window, answer);
    });
}

fn show_results(window: &SecretWindow, answer: Result<serde_json::Value, String>) {
    let mut rows = Vec::new();
    let mut problem = SharedString::new();
    let mut written = None;
    let path = |name: &serde_json::Value| {
        serde_json::from_value::<FileName>(name.clone()).map(PathBuf::from).unwrap_or_default()
    };
    let name = |path: &Path| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    match answer {
        Err(why) => problem = short(&why),
        Ok(data) if data["examined"].is_array() => {
            let (found, files): (Vec<_>, Vec<_>) = data["examined"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|row| {
                    let file = path(&row["file"]);
                    (finding(window, name(&file), &row["found"], data["noticeable"].as_f64()), file)
                })
                .unzip();
            // What is strange first.
            let mut order: Vec<usize> = (0..files.len()).collect();
            order.sort_by_key(|at| [2, 1, 0, 3].iter().position(|verdict| *verdict == found[*at].verdict));
            DATA.with_borrow_mut(|data| data.examined = order.iter().map(|at| files[*at].clone()).collect());
            let found: Vec<_> = order.iter().map(|at| found[*at].clone()).collect();
            window.set_findings(ModelRc::new(VecModel::from(found)));
            choose(window, 0);
        }
        Ok(data) => {
            let empty = Vec::new();
            let list = |value: &serde_json::Value| value.as_array().unwrap_or(&empty).clone();
            let mut good = |file: &serde_json::Value| {
                let path = path(file);
                rows.push(SecretResult { name: path.display().to_string().into(), problem: "".into() });
                written.get_or_insert(path);
            };
            list(&data["written"]).iter().for_each(&mut good);
            let sets = list(&data["sets"]);
            sets.iter().for_each(|set| list(&set["written"]).iter().for_each(&mut good));
            for failed in list(&data["failed"]) {
                let why = failed["why"].as_str().unwrap_or_default();
                rows.push(SecretResult { name: name(&path(&failed["file"])).into(), problem: short(why) });
            }
            for set in sets.iter().filter(|set| !set["written"].is_array()) {
                let from: Vec<String> = list(&set["from"]).iter().map(|file| name(&path(file))).collect();
                let why = set["problem"].as_str().unwrap_or("missing");
                rows.push(SecretResult { name: from.join(", ").into(), problem: short(why) });
            }
            for file in list(&data["left-out"]) {
                let file = file.as_str().unwrap_or_default().into();
                rows.push(SecretResult { name: file, problem: "left out".into() });
            }
            if data["stopped"] == true {
                problem = "stopped".into();
            } else if data["sets"].is_array() && sets.is_empty() {
                problem = "nothing".into();
            } else if written.is_none() {
                problem = rows.first().map(|row| row.problem.clone()).unwrap_or_default();
            }
        }
    }
    window.set_can_open(written.is_some());
    DATA.with_borrow_mut(|data| data.written = written);
    window.set_results(ModelRc::new(VecModel::from(rows)));
    window.set_problem(problem);
    window.set_done(true);
}

/// What the plugin has seen in a file, in words.
fn finding(
    window: &SecretWindow,
    name: String,
    found: &serde_json::Value,
    noticeable: Option<f64>,
) -> SecretFinding {
    let (mut lines, mut verdict) = (Vec::new(), 0);
    if found.is_null() {
        lines.push(window.invoke_cannot_text());
        verdict = 3;
    }
    for extra in found["extras"].as_array().into_iter().flatten() {
        let text = |name: &str| -> SharedString { extra[name].as_str().unwrap_or_default().into() };
        let size = human_size(extra["bytes"].as_u64().unwrap_or(0));
        lines.push(window.invoke_extra_text(text("place"), text("name"), size.into(), text("kind")));
        let usual = matches!(extra["kind"].as_str(), Some("video" | "picture")) || extra["place"] == "field";
        verdict = verdict.max(if usual { 1 } else { 2 });
    }
    let percent = |value: f64| (value * 100.0).round() as i32;
    let in_order = found["in_order"].as_f64().unwrap_or(0.0);
    let replaced = found["replaced"].as_f64().filter(|share| *share >= noticeable.unwrap_or(1.0));
    if in_order > 0.0 {
        lines.push(window.invoke_in_order_text(percent(in_order)));
    } else if let Some(share) = replaced {
        lines.push(window.invoke_replaced_text(percent(share)));
    }
    if found["in_numbers"] == true {
        lines.push(window.invoke_in_numbers_text());
    }
    if in_order > 0.0 || replaced.is_some() || found["in_numbers"] == true {
        verdict = 2;
    }
    if lines.is_empty() {
        lines.push(window.invoke_nothing_text());
    }
    SecretFinding { name: name.into(), verdict, lines: ModelRc::new(VecModel::from(lines)) }
}

/// Another file of those that were examined: its bits are read on a thread of their own.
fn choose(window: &SecretWindow, index: i32) {
    window.set_finding(index);
    window.set_plane(Image::default());
    let path = DATA.with_borrow_mut(|data| {
        data.shown = None;
        data.examined.get(index as usize).cloned()
    });
    let Some(path) = path else { return };
    std::thread::spawn(move || {
        let Ok(loaded) = crate::image_io::load_image(&path) else { return };
        let small = every_nth(&loaded.image.to_rgba8(), PLANE_SIDE);
        let _ = slint::invoke_from_event_loop(move || {
            with_window(|window| {
                let wanted = DATA.with_borrow_mut(|data| {
                    let wanted = data.examined.get(window.get_finding() as usize) == Some(&path);
                    if wanted {
                        data.shown = Some((path, Arc::new(small)));
                    }
                    wanted
                });
                if wanted {
                    show_plane(window);
                }
            });
        });
    });
}

fn every_nth(image: &image::RgbaImage, side: u32) -> image::RgbaImage {
    let step = image.width().max(image.height()).div_ceil(side).max(1);
    image::RgbaImage::from_fn(image.width().div_ceil(step), image.height().div_ceil(step), |x, y| {
        *image.get_pixel(x * step, y * step)
    })
}

/// One bit of one colour, black and white.
fn show_plane(window: &SecretWindow) {
    let Some(image) = DATA.with_borrow(|data| data.shown.as_ref().map(|(_, image)| Arc::clone(image))) else {
        return;
    };
    let (colour, bit) = (window.get_plane_colour().clamp(0, 2) as usize, window.get_plane_bit().clamp(0, 7));
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(image.width(), image.height());
    for (to, from) in buffer.make_mut_slice().iter_mut().zip(image.pixels()) {
        let value = if from.0[3] > 0 && from.0[colour] >> bit & 1 == 1 { 255 } else { 0 };
        *to = Rgba8Pixel { r: value, g: value, b: value, a: 255 };
    }
    window.set_plane(Image::from_rgba8(buffer));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_are_left_out_not_mixed() {
        let image = image::RgbaImage::from_fn(1500, 40, |x, _| image::Rgba([(x % 2) as u8 * 255, 0, 0, 255]));
        let small = every_nth(&image, 720);
        assert_eq!(small.dimensions(), (500, 14));
        assert!(small.pixels().all(|pixel| matches!(pixel.0[0], 0 | 255)));
        assert_eq!(every_nth(&small, 720), small);
    }
}
