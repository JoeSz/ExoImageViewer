// The window for making and changing animations (round 3, task 34b). The work itself is in src/animation.rs; here are
// the list, the small pictures (read by threads), the preview, the estimated size and the saving with progress.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use image::DynamicImage;
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::*;
use crate::animation::{
    double_selected, move_selected, there_and_back, AnimationSettings, Fit, Frame, Look, MakeError, Plan,
    Source,
};
use crate::batch::{BatchList, Turn};
use crate::image_io::{
    animation_info, load_image, read_frames, time_on_screen, AnimationFormat, AnimationOptions, SaveError,
};
use crate::{AnimationForm, AnimationRow, AnimationWindow};

// Order of the drop-down lists in ui/animation_window.slint.
const TURNS: [Turn; 6] = [Turn::None, Turn::Right, Turn::Half, Turn::Left, Turn::FlipH, Turn::FlipV];
const FITS: [Fit; 5] = [Fit::Transparent, Fit::Black, Fit::White, Fit::Colour, Fit::Fill];
const FORMATS: [AnimationFormat; 3] = [AnimationFormat::Gif, AnimationFormat::Apng, AnimationFormat::WebP];
/// Shorter times are not kept by the programs that show animations.
const TIMES: std::ops::RangeInclusive<u64> = 20..=60_000;
/// Photos are made smaller than this, unless the user wants something else.
const LARGE: u32 = 1920;
const LARGE_LIMIT: i32 = 1280;

thread_local! {
    /// The window (created on first use, then hidden / shown).
    static ANIMATION_WINDOW: RefCell<Option<AnimationWindow>> = const { RefCell::new(None) };
    static DATA: RefCell<Data> = RefCell::new(Data::default());
}

/// Read from the files and not yet in the list.
static ARRIVED: Mutex<Vec<(usize, Arrived)>> = Mutex::new(Vec::new());

enum Arrived {
    /// The files that were added: a picture, or an animation with so many frames.
    Files(Vec<(Arc<Path>, Option<usize>)>),
    Picture(Source, Small),
    /// Cannot be read. `last`: from this frame on (the ones before it are fine).
    Failed(Source, LoadError),
}

/// A small copy of the picture of a frame.
#[derive(Clone)]
struct Small {
    pixels: SharedPixelBuffer<Rgba8Pixel>,
    /// Of the file.
    size: (u32, u32),
    delay: Option<Duration>,
}

#[derive(Clone)]
struct Row {
    source: Source,
    /// None: not read yet.
    delay: Option<Duration>,
    selected: bool,
}

#[derive(Default)]
struct Data {
    rows: Vec<Row>,
    pictures: HashMap<Source, Small>,
    /// Files that are read or being read.
    known: HashSet<Arc<Path>>,
    /// Goes up when the list is cleared: what still comes for the old one is not wanted.
    round: usize,
    /// Files that were handed to the reading thread, but whose frames are not in the list yet.
    waiting: usize,
    model: Option<Rc<VecModel<AnimationRow>>>,
    shown: usize,
    /// Where a selection with Shift starts.
    anchor: usize,
    playing: bool,
    timer: slint::Timer,
    /// The limit for large photos was set (only once for a list).
    limited: bool,
    estimate: Estimate,
    run: Option<Run>,
    result: Option<PathBuf>,
    /// The animation the question is about.
    asked: Option<PathBuf>,
}

#[derive(Default)]
struct Estimate {
    timer: slint::Timer,
    /// What it is or was made for.
    plan: Option<(Plan, AnimationOptions)>,
    stop: Arc<AtomicBool>,
}

struct Run {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
    _timer: slint::Timer,
}

fn with_window<R>(f: impl FnOnce(&AnimationWindow) -> R) -> Option<R> {
    ANIMATION_WINDOW.with(|cell| cell.borrow().as_ref().map(f))
}

fn with_data<R>(f: impl FnOnce(&mut Data) -> R) -> R {
    DATA.with(|data| f(&mut data.borrow_mut()))
}

/// As if its close button had been pressed.
pub fn close_window() {
    tray::press_close(with_window(ComponentHandle::as_weak));
}

pub fn dress() {
    with_window(skins::dress);
}

pub fn is_running() -> bool {
    with_data(|data| data.run.is_some())
}

/// At the end of the program: a half animation is of no use, nothing is left of it.
pub fn stop_and_wait() {
    if let Some(run) = with_data(|data| data.run.take()) {
        run.stop.store(true, Ordering::Relaxed);
        let _ = run.thread.join();
    }
}

pub fn open() {
    if ANIMATION_WINDOW.with(|cell| cell.borrow().is_none()) {
        match AnimationWindow::new() {
            Ok(window) => {
                fill(&window, &with_state(|st| st.settings.animation));
                connect(&window);
                skins::dress(&window);
                ANIMATION_WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
            }
            Err(err) => {
                eprintln!("exoimageviewer: cannot open the animation window: {err}");
                return;
            }
        }
    }
    with_window(|window| {
        if let Some(ui) = editors::window() {
            dialogs::show_centred(&ui, window, (900.0, 640.0));
        }
    });
}

/// Opens the window with the frames of this animation.
pub fn edit(path: PathBuf) {
    open();
    if is_running() {
        return;
    }
    if with_data(|data| data.rows.is_empty()) {
        add(vec![path]);
    } else {
        with_data(|data| data.asked = Some(path));
        with_window(|w| w.set_stage(3));
    }
}

fn fill(window: &AnimationWindow, saved: &AnimationSettings) {
    let place = |found: Option<usize>| found.unwrap_or(0) as i32;
    window.set_time(saved.delay.clamp(*TIMES.start() as u32, *TIMES.end() as u32) as i32);
    window.set_form(AnimationForm {
        forever: true,
        plays: 1,
        turn: 0,
        max_width: 0,
        max_height: 0,
        fit: place(FITS.iter().position(|f| *f == saved.fit)),
        format: place(FORMATS.iter().position(|f| *f == saved.format)),
        dither: saved.dither,
        quality: i32::from(saved.quality.clamp(1, 100)),
        lossless: saved.lossless,
    });
}

fn pick<T: Copy>(list: &[T], index: i32) -> T {
    list[(index.max(0) as usize).min(list.len() - 1)]
}

fn options_of(form: &AnimationForm) -> AnimationOptions {
    AnimationOptions {
        format: pick(&FORMATS, form.format),
        plays: (!form.forever).then_some(form.plays.max(1) as u32),
        dither: form.dither,
        quality: (!form.lossless).then_some(form.quality.clamp(1, 100) as f32),
    }
}

fn look_of(window: &AnimationWindow) -> Look {
    let form = window.get_form();
    let crop = [window.get_crop_x(), window.get_crop_y(), window.get_crop_w(), window.get_crop_h()];
    let [r, g, b] = with_state(|st| st.settings.fill_color);
    Look {
        turn: pick(&TURNS, form.turn),
        fit: pick(&FITS, form.fit),
        colour: [r, g, b, 255],
        crop: (crop[2] > 0.0).then_some(crop),
        limit: (form.max_width.max(0) as u32, form.max_height.max(0) as u32),
    }
}

/// The time in the field.
fn chosen_time(window: &AnimationWindow) -> Duration {
    let value = window.get_time().max(1) as u64;
    let ms = if window.get_time_unit() == 0 { value } else { (1000 + value / 2) / value };
    Duration::from_millis(ms.clamp(*TIMES.start(), *TIMES.end()))
}

fn connect(window: &AnimationWindow) {
    window.on_add_files(|| {
        let Some(ui) = editors::window() else { return };
        let title = tr(&ui).invoke_images_filter();
        let mut dialog = dialogs::file_dialog().add_filter(title.as_str(), &image_endings());
        if let Some(dir) = start_folder() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(files) = dialog.pick_files() {
            add(files);
        }
    });
    window.on_add_folder(|| {
        let mut dialog = dialogs::file_dialog();
        if let Some(dir) = start_folder() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            add(vec![dir]);
        }
    });
    window.on_add_main_folder(|| add(start_folder().into_iter().collect()));
    window.on_files_dropped(|data| {
        if let Ok(paths) = data.file_paths() {
            add(paths.into_iter().map(|p| Path::new(&p).to_path_buf()).collect());
        }
    });
    window.on_row_clicked(|index, shift, ctrl| {
        stop_playing();
        with_data(|data| {
            let index = (index.max(0) as usize).min(data.rows.len().saturating_sub(1));
            if !shift {
                data.anchor = index;
            }
            let (from, to) = (data.anchor.min(index), data.anchor.max(index));
            for (n, row) in data.rows.iter_mut().enumerate() {
                if ctrl && !shift {
                    row.selected ^= n == index;
                } else {
                    row.selected = (from..=to).contains(&n);
                }
            }
            data.shown = index;
        });
        refresh(false);
    });
    window.on_select_all(|| {
        with_data(|data| data.rows.iter_mut().for_each(|row| row.selected = true));
        refresh(false);
    });
    window.on_remove_selected(|| {
        change_rows(|rows| rows.retain(|row| !row.selected));
    });
    window.on_double_selected(|| change_rows(|rows| double_selected(rows, |row| row.selected)));
    window.on_move_selected(|back| change_rows(|rows| move_selected(rows, |row| row.selected, back)));
    window.on_reverse(|| change_rows(|rows| rows.reverse()));
    window.on_there_and_back(|| change_rows(there_and_back));
    window.on_clear(clear);
    window.on_set_time(|all| {
        if let Some(time) = with_window(chosen_time) {
            change_rows(|rows| {
                rows.iter_mut().filter(|row| all || row.selected).for_each(|row| row.delay = Some(time));
            });
        }
    });
    window.on_change_speed(|faster| {
        change_rows(|rows| {
            for delay in rows.iter_mut().filter_map(|row| row.delay.as_mut()) {
                let ms = delay.as_millis() as u64;
                let ms = if faster { ms / 2 } else { ms * 2 };
                *delay = Duration::from_millis(ms.clamp(*TIMES.start(), *TIMES.end()));
            }
        });
    });
    window.on_changed(|| refresh(true));
    window.on_toggle_play(|| {
        if with_data(|data| data.playing) {
            stop_playing();
        } else if with_data(|data| data.rows.len() > 1) {
            with_data(|data| data.playing = true);
            with_window(|w| w.set_playing(true));
            play_on();
        }
    });
    window.on_save(save);
    window.on_save_frames(save_frames);
    window.on_stop(|| {
        with_data(|data| {
            if let Some(run) = &data.run {
                run.stop.store(true, Ordering::Relaxed);
            }
        });
        with_window(|w| w.set_stopping(true));
    });
    window.on_open_result(|| {
        let result = with_data(|data| data.result.take());
        if let (Some(ui), Some(path)) = (editors::window(), result) {
            if !is_saving() && !ui.get_modal() {
                guarded(&ui, AfterAsk::Open(path));
            }
        }
    });
    window.on_answer(|answer| {
        let Some(path) = with_data(|data| data.asked.take()) else { return };
        if answer == 0 {
            clear();
        }
        add(vec![path]);
    });
    window.on_close_window(|| {
        stop_playing();
        with_window(|w| {
            let _ = w.hide();
        });
    });
    window.window().on_close_requested(|| {
        if is_running() {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        stop_playing();
        slint::CloseRequestResponse::HideWindow
    });
}

/// The folder of the image in the main window.
fn start_folder() -> Option<PathBuf> {
    with_state(|st| {
        st.folder.as_ref().and_then(|f| f.current()).and_then(Path::parent).map(Path::to_path_buf)
    })
}

fn clear() {
    stop_playing();
    with_data(|data| {
        data.rows.clear();
        data.pictures.clear();
        data.known.clear();
        data.round += 1;
        data.waiting = 0;
        data.limited = false;
        data.shown = 0;
    });
    with_window(|w| {
        w.set_crop_w(0.0);
        w.set_error_text(SharedString::new());
        let mut form = w.get_form();
        (form.turn, form.max_width, form.max_height) = (0, 0, 0);
        w.set_form(form);
    });
    refresh(true);
}

fn change_rows(change: impl FnOnce(&mut Vec<Row>)) {
    with_data(|data| {
        change(&mut data.rows);
        data.shown = data.shown.min(data.rows.len().saturating_sub(1));
        data.anchor = data.shown;
    });
    refresh(true);
}

// ---------------------------------------------------------------------------------------------------------------
// Reading the files

/// Adds files and the images of folders; a file may come again.
fn add(paths: Vec<PathBuf>) {
    let mut files = Vec::new();
    for path in paths {
        let mut list = BatchList::default();
        if path.is_dir() {
            let _ = list.add_folder(&path, false);
        } else {
            list.add_files([path]);
        }
        files.extend(list.files);
    }
    if files.is_empty() {
        return;
    }
    crate::folder::sort_entries(&mut files, SortOrder::Name);
    let round = with_data(|data| {
        data.waiting += 1;
        data.round
    });
    with_window(|w| w.set_error_text(SharedString::new()));
    std::thread::spawn(move || {
        let files = files
            .into_iter()
            .map(|path| {
                let frames = animation_info(&path).map(|info| info.frames);
                (Arc::from(path), frames)
            })
            .collect();
        send(round, Arrived::Files(files));
    });
}

fn send(round: usize, news: Arrived) {
    let mut arrived = ARRIVED.lock().expect("arrived lock");
    arrived.push((round, news));
    // Many small pictures at once are put in together.
    if arrived.len() == 1 {
        let _ = slint::invoke_from_event_loop(arrive);
    }
}

fn arrive() {
    let news = std::mem::take(&mut *ARRIVED.lock().expect("arrived lock"));
    let time = with_window(chosen_time).unwrap_or(Duration::from_millis(100));
    let mut failed = Vec::new();
    with_data(|data| {
        for (round, news) in news {
            if round != data.round {
                continue;
            }
            match news {
                Arrived::Files(files) => {
                    data.waiting = data.waiting.saturating_sub(1);
                    take_files(data, files, time);
                }
                Arrived::Picture(source, small) => {
                    for row in data.rows.iter_mut().filter(|row| row.source == source) {
                        row.delay = row.delay.or(small.delay);
                    }
                    data.pictures.insert(source, small);
                }
                Arrived::Failed(source, err) => {
                    // A damaged animation keeps the frames before the damage.
                    data.known.remove(&source.path);
                    data.rows.retain(|row| {
                        row.source.path != source.path
                            || row.source.frame.unwrap_or(0) < source.frame.unwrap_or(0)
                    });
                    data.shown = data.shown.min(data.rows.len().saturating_sub(1));
                    failed.push((source.path, err));
                }
            }
        }
        limit_photos(data);
    });
    if let (Some((path, err)), Some(ui)) = (failed.last(), editors::window()) {
        let text = format!("{}: {}", file_name(path), error_text(&tr(&ui), err));
        with_window(|w| w.set_error_text(text.into()));
    }
    refresh(true);
}

/// Puts the frames into the list and reads the pictures that are not there yet.
fn take_files(data: &mut Data, files: Vec<(Arc<Path>, Option<usize>)>, time: Duration) {
    let mut new = VecDeque::new();
    for (path, frames) in files {
        let sources: Vec<Source> = match frames {
            None => vec![Source { path: Arc::clone(&path), frame: None }],
            Some(count) => (0..count).map(|n| Source { path: Arc::clone(&path), frame: Some(n) }).collect(),
        };
        for source in sources {
            let delay = match source.frame {
                None => Some(time),
                Some(_) => data.pictures.get(&source).and_then(|small| small.delay),
            };
            data.rows.push(Row { source, delay, selected: false });
        }
        if data.known.insert(Arc::clone(&path)) {
            new.push_back((path, frames));
        }
    }
    // The more frames, the smaller the copies.
    let side = match data.rows.len() {
        0..=150 => (480, 360),
        151..=600 => (320, 240),
        _ => (160, 120),
    };
    let round = data.round;
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4).min(new.len());
    let work = Arc::new(Mutex::new(new));
    for _ in 0..threads {
        let work = Arc::clone(&work);
        std::thread::spawn(move || loop {
            let next = work.lock().expect("work lock").pop_front();
            let Some((path, frames)) = next else { return };
            read_file(round, &path, frames, side);
        });
    }
}

fn read_file(round: usize, path: &Arc<Path>, frames: Option<usize>, side: (u32, u32)) {
    let source = |frame| Source { path: Arc::clone(path), frame };
    let Some(count) = frames else {
        let news = match load_image(path) {
            Ok(loaded) => Arrived::Picture(source(None), small(&loaded.seen(), side, None)),
            Err(err) => Arrived::Failed(source(None), err),
        };
        return send(round, news);
    };
    let mut done = 0;
    let end = read_frames(path).and_then(|frames| {
        for frame in frames.take(count) {
            let frame = frame?;
            let small = small(&frame.image, side, Some(time_on_screen(frame.delay)));
            send(round, Arrived::Picture(source(Some(done)), small));
            done += 1;
        }
        Ok(())
    });
    if done < count {
        send(round, Arrived::Failed(source(Some(done)), end.err().unwrap_or(LoadError::Unsupported)));
    }
}

fn small(image: &DynamicImage, side: (u32, u32), delay: Option<Duration>) -> Small {
    let size = (image.width(), image.height());
    let rgba = if size.0 > side.0 || size.1 > side.1 {
        image.thumbnail(side.0, side.1).into_rgba8()
    } else {
        image.to_rgba8()
    };
    let pixels = SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height());
    Small { pixels, size, delay }
}

/// An animation of whole photos would be enormous.
fn limit_photos(data: &mut Data) {
    if data.limited {
        return;
    }
    let Some(size) = data.rows.first().and_then(|row| data.pictures.get(&row.source)).map(|s| s.size) else {
        return;
    };
    data.limited = true;
    if size.0.max(size.1) > LARGE {
        with_window(|w| {
            let mut form = w.get_form();
            if (form.max_width, form.max_height) == (0, 0) {
                (form.max_width, form.max_height) = (LARGE_LIMIT, LARGE_LIMIT);
                w.set_form(form);
            }
        });
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Showing

/// How many frames are not read yet.
fn missing(data: &Data) -> usize {
    data.rows.iter().filter(|row| !data.pictures.contains_key(&row.source)).count() + data.waiting
}

fn seconds(time: Duration) -> String {
    format!("{:.1} s", time.as_secs_f64())
}

/// The list, the preview and the texts. `new_file`: the animation will be another one (its size is estimated again).
fn refresh(new_file: bool) {
    let Some(ui) = editors::window() else { return };
    with_window(|window| {
        let form = window.get_form();
        with_state(|st| {
            st.settings.animation = AnimationSettings {
                format: pick(&FORMATS, form.format),
                dither: form.dither,
                quality: form.quality.clamp(1, 100) as u8,
                lossless: form.lossless,
                fit: pick(&FITS, form.fit),
                delay: chosen_time(window).as_millis() as u32,
            };
        });
        let look = look_of(window);
        with_data(|data| {
            let rows: Vec<AnimationRow> = data
                .rows
                .iter()
                .map(|row| AnimationRow {
                    picture: data
                        .pictures
                        .get(&row.source)
                        .map(|small| slint::Image::from_rgba8(small.pixels.clone()))
                        .unwrap_or_default(),
                    name: match row.source.frame {
                        None => file_name(&row.source.path).into(),
                        Some(n) => format!("{} [{}]", file_name(&row.source.path), n + 1).into(),
                    },
                    time: row.delay.map(|d| format!("{} ms", d.as_millis())).unwrap_or_default().into(),
                    selected: row.selected,
                })
                .collect();
            window.set_selected_count(data.rows.iter().filter(|row| row.selected).count() as i32);
            match &data.model {
                // The same model again: the list stays where it was scrolled to.
                Some(model) => model.set_vec(rows),
                None => {
                    let model = Rc::new(VecModel::from(rows));
                    window.set_rows(Rc::clone(&model).into());
                    data.model = Some(model);
                }
            }
            let missing = missing(data);
            window.set_loading(missing as i32);
            window.set_length_text(seconds(data.rows.iter().filter_map(|row| row.delay).sum()).into());
            if let Some(first) = first_size(data) {
                let (w, h) = look.canvas(first);
                window.set_canvas_width(w as f32);
                window.set_canvas_height(h as f32);
                let (w, h) = look.size(first);
                window.set_size_text(format!("{w} × {h}").into());
            }
            show_frame(window, data);
            if new_file {
                estimate_later(window, data, &ui);
            }
        });
    });
}

fn first_size(data: &Data) -> Option<(u32, u32)> {
    data.rows.first().and_then(|row| data.pictures.get(&row.source)).map(|small| small.size)
}

/// The frame in the preview, as it will be, but not cut.
fn show_frame(window: &AnimationWindow, data: &Data) {
    window.set_shown(data.shown as i32);
    let small = data.rows.get(data.shown).and_then(|row| data.pictures.get(&row.source));
    let (Some(small), Some(first)) = (small, first_size(data)) else {
        window.set_preview(slint::Image::default());
        return;
    };
    let look = Look { crop: None, limit: (480, 360), ..look_of(window) };
    let (w, h) = (small.pixels.width(), small.pixels.height());
    let picture =
        image::RgbaImage::from_raw(w, h, small.pixels.as_bytes().to_vec()).expect("size of the copy");
    let done = look.draw(&DynamicImage::ImageRgba8(picture), small.size, first);
    let pixels = SharedPixelBuffer::clone_from_slice(done.as_raw(), done.width(), done.height());
    window.set_preview(slint::Image::from_rgba8(pixels));
}

fn stop_playing() {
    with_data(|data| {
        data.playing = false;
        data.timer.stop();
    });
    with_window(|w| w.set_playing(false));
}

/// Waits as long as the frame in the preview is shown, then the next one comes.
fn play_on() {
    with_data(|data| {
        let delay = data.rows.get(data.shown).and_then(|row| row.delay).unwrap_or(Duration::from_millis(100));
        data.timer.start(slint::TimerMode::SingleShot, delay, || {
            let playing = with_data(|data| {
                if data.playing && !data.rows.is_empty() {
                    data.shown = (data.shown + 1) % data.rows.len();
                }
                data.playing && !data.rows.is_empty()
            });
            if playing {
                with_window(|window| with_data(|data| show_frame(window, data)));
                play_on();
            }
        });
    });
}

// ---------------------------------------------------------------------------------------------------------------
// The result

fn plan_of(window: &AnimationWindow, data: &Data) -> Option<Plan> {
    if data.rows.is_empty() || missing(data) > 0 {
        return None;
    }
    let time = Duration::from_millis(100);
    let frames = data
        .rows
        .iter()
        .map(|r| Frame { source: r.source.clone(), delay: r.delay.unwrap_or(time) })
        .collect();
    Some(Plan { frames, look: look_of(window), first: first_size(data)? })
}

/// Estimates the size of the file when nothing was changed for a moment.
fn estimate_later(window: &AnimationWindow, data: &mut Data, ui: &MainWindow) {
    let options = options_of(&window.get_form());
    let plan = plan_of(window, data).map(|plan| (plan, options));
    if plan == data.estimate.plan {
        return;
    }
    data.estimate.stop.store(true, Ordering::Relaxed);
    data.estimate.plan = plan;
    window.set_estimate_text(SharedString::new());
    let Some((plan, options)) = data.estimate.plan.clone() else { return data.estimate.timer.stop() };
    let stop = Arc::new(AtomicBool::new(false));
    data.estimate.stop = Arc::clone(&stop);
    let too_large = tr(ui).invoke_animation_too_large();
    data.estimate.timer.start(slint::TimerMode::SingleShot, Duration::from_millis(600), move || {
        let (plan, stop, too_large) = (plan.clone(), Arc::clone(&stop), too_large.to_string());
        std::thread::spawn(move || {
            let text = match plan.estimate(&options, &stop) {
                Ok(size) => human_size(size),
                Err(MakeError::Save(SaveError::Unsupported)) => too_large,
                Err(_) => "?".into(),
            };
            let _ = slint::invoke_from_event_loop(move || {
                // (The flag of an older one is set.)
                if !stop.load(Ordering::Relaxed) {
                    with_window(|w| w.set_estimate_text(text.into()));
                }
            });
        });
    });
}

/// "holiday" for a first frame from "holiday.gif" or "holiday.jpg".
fn suggested_name(data: &Data) -> String {
    let stem = data.rows.first().and_then(|row| row.source.path.file_stem());
    stem.map_or_else(|| "animation".into(), |stem| stem.to_string_lossy().into_owned())
}

fn save() {
    if is_running() {
        return;
    }
    stop_playing();
    let Some(ui) = editors::window() else { return };
    let t = tr(&ui);
    let made = with_window(|window| {
        window.set_error_text(SharedString::new());
        let options = options_of(&window.get_form());
        with_data(|data| plan_of(window, data).map(|plan| (plan, options, suggested_name(data))))
    });
    let Some((plan, options, name)) = made.flatten() else { return };
    let extension = options.format.extension();
    let mut dialog = dialogs::file_dialog()
        .add_filter(extension.to_uppercase(), &[extension])
        .set_file_name(format!("{name}-animation.{extension}"));
    if let Some(dir) = plan.frames[0].source.path.parent() {
        dialog = dialog.set_directory(dir);
    }
    let Some(chosen) = dialog.save_file() else { return };
    let mut target = chosen.clone();
    if !target.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
        let mut name = target.into_os_string();
        name.push(format!(".{extension}"));
        target = name.into();
    }
    let same = |source: &Path| match (source.canonicalize(), target.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => source == target,
    };
    let problem = if plan.frames.iter().any(|frame| same(&frame.source.path)) {
        Some(t.invoke_animation_original())
    } else if target != chosen && target.exists() {
        // The dialog asked about the name without the ending.
        Some(t.invoke_animation_exists(file_name(&target).into()))
    } else {
        None
    };
    if let Some(problem) = problem {
        with_window(|w| w.set_error_text(problem));
        return;
    }
    start(plan, move |plan, stop, done| {
        plan.write(&target, &options, stop, |n| done.store(n, Ordering::Relaxed))
            .map(|size| Finished { path: target.clone(), size: Some(size) })
    });
}

fn save_frames() {
    if is_running() {
        return;
    }
    stop_playing();
    let made = with_window(|window| {
        window.set_error_text(SharedString::new());
        with_data(|data| plan_of(window, data).map(|plan| (plan, suggested_name(data))))
    });
    let Some((plan, name)) = made.flatten() else { return };
    let mut dialog = dialogs::file_dialog();
    if let Some(dir) = plan.frames[0].source.path.parent() {
        dialog = dialog.set_directory(dir);
    }
    let Some(folder) = dialog.pick_folder() else { return };
    let options = with_state(|st| SaveOptions {
        format: image::ImageFormat::Png,
        jpeg_quality: 90,
        png_compression: st.settings.png_compression,
        webp_lossless: true,
        webp_quality: 90.0,
        background: [255; 3],
    });
    start(plan, move |plan, stop, done| {
        plan.save_frames(&folder, &name, &options, stop, |n| done.store(n, Ordering::Relaxed))
            .map(|path| Finished { path, size: None })
    });
}

struct Finished {
    path: PathBuf,
    /// None: a folder with pictures.
    size: Option<u64>,
}

fn start(
    plan: Plan,
    work: impl FnOnce(&Plan, &AtomicBool, &AtomicUsize) -> Result<Finished, MakeError> + Send + 'static,
) {
    let (stop, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    // The estimate would only make it slower.
    with_data(|data| data.estimate.stop.store(true, Ordering::Relaxed));
    let thread = std::thread::spawn({
        let (stop, done) = (Arc::clone(&stop), Arc::clone(&done));
        move || {
            let result = work(&plan, &stop, &done);
            let count = plan.frames.len();
            let _ = slint::invoke_from_event_loop(move || finished(result, count));
        }
    });
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
        with_window(|w| w.set_done_count(done.load(Ordering::Relaxed) as i32));
    });
    with_data(|data| data.run = Some(Run { stop, thread, _timer: timer }));
    with_window(|w| {
        w.set_done_count(0);
        w.set_stopping(false);
        w.set_stage(1);
    });
}

fn finished(result: Result<Finished, MakeError>, count: usize) {
    with_data(|data| {
        data.run = None;
        // Stopped before it was ready: once more.
        data.estimate.plan = None;
    });
    let Some(ui) = editors::window() else { return };
    let t = tr(&ui);
    let (stage, text) = match &result {
        Ok(Finished { path, size: Some(size) }) => {
            (2, t.invoke_animation_saved(path.display().to_string().into(), human_size(*size).into()))
        }
        Ok(Finished { path, size: None }) => {
            (2, t.invoke_animation_frames_saved(count as i32, path.display().to_string().into()))
        }
        Err(MakeError::Stopped) => (0, SharedString::new()),
        Err(MakeError::Load { path, error }) => {
            (0, format!("{}: {}", file_name(path), error_text(&t, error)).into())
        }
        Err(MakeError::Save(SaveError::Unsupported)) => (0, t.invoke_animation_too_large()),
        Err(MakeError::Save(err)) => (0, t.invoke_save_failed("".into(), err.to_string().into())),
    };
    with_window(|w| {
        if stage == 2 {
            w.set_done_text(text);
        } else {
            w.set_error_text(text);
        }
        w.set_done_can_open(result.is_ok());
        w.set_stage(stage);
    });
    with_data(|data| data.result = result.ok().map(|finished| finished.path));
    refresh(true);
}
