// Playing animations (round 3, task 34a). A thread of its own reads the frames, a few ahead of the one on the screen,
// and keeps only those near it, so a long animation does not fill the memory. The frame on the screen is the shown
// image: copying, saving, cropping, the magnifier ... work on it like on any other image.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex};

use super::*;
use crate::image_io::{animation_info, read_frames, time_on_screen, AnimationInfo};

/// Memory for the frames.
const BUDGET: usize = 400_000_000;
/// While a tool or a question is open the animation waits; looked at again after this time.
const LOOK_AGAIN: Duration = Duration::from_millis(200);

type Frame = (Arc<Prepared>, Duration);

#[derive(Default)]
struct Inner {
    info: Option<AnimationInfo>,
    frames: BTreeMap<usize, Frame>,
    wanted: usize,
    /// How many frames are kept.
    room: usize,
    stop: bool,
}

impl Inner {
    fn count(&self) -> usize {
        self.info.map_or(0, |info| info.frames)
    }

    /// Two thirds of the room are for the frames that come, one third for going back.
    fn ahead(&self) -> usize {
        (self.room * 2 / 3).max(2)
    }

    fn keeps(&self, index: usize) -> bool {
        let count = self.count();
        if count <= self.room {
            return index < count;
        }
        let after = (index + count - self.wanted) % count;
        after < self.ahead() || count - after <= self.room.saturating_sub(self.ahead())
    }

    fn missing(&self) -> Option<usize> {
        let count = self.count();
        let ahead = if count <= self.room { count } else { self.ahead() };
        (0..ahead).map(|n| (self.wanted + n) % count).find(|index| !self.frames.contains_key(index))
    }

    fn tidy(&mut self) {
        let far: Vec<usize> = self.frames.keys().copied().filter(|index| !self.keeps(*index)).collect();
        for index in far {
            self.frames.remove(&index);
        }
    }
}

struct Shared {
    inner: Mutex<Inner>,
    work: Condvar,
}

/// The frames of one file.
struct Reader {
    shared: Arc<Shared>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.inner.lock().expect("frames lock").stop = true;
        self.shared.work.notify_all();
    }
}

impl Reader {
    /// `news` is called (on the reading thread) when the file turns out to be an animation, and after every frame.
    fn new(first: Arc<Prepared>, budget: usize, news: fn()) -> Reader {
        let shared = Arc::new(Shared { inner: Mutex::default(), work: Condvar::new() });
        let reader = Reader { shared: Arc::clone(&shared) };
        std::thread::spawn(move || read(&first, budget, &shared, news));
        reader
    }

    fn info(&self) -> Option<AnimationInfo> {
        self.shared.inner.lock().expect("frames lock").info
    }

    /// The frame, if it is there; it and the ones after it are read from now on.
    fn get(&self, index: usize) -> Option<Frame> {
        let mut inner = self.shared.inner.lock().expect("frames lock");
        if inner.wanted != index {
            inner.wanted = index;
            inner.tidy();
            self.shared.work.notify_one();
        }
        inner.frames.get(&index).map(|(prepared, delay)| (Arc::clone(prepared), *delay))
    }
}

fn read(first: &Prepared, budget: usize, shared: &Shared, news: fn()) {
    let file = &first.loaded;
    let Some(info) = animation_info(&file.path) else { return };
    {
        let mut inner = shared.inner.lock().expect("frames lock");
        inner.info = Some(info);
        // The pixels, the same again with the opacity worked in, and the smaller ones.
        let one = file.image.width() as usize * file.image.height() as usize * 4 * 7 / 3;
        inner.room = (budget / one.max(1)).max(4);
    }
    news();
    let mut frames = None;
    let mut next = 0;
    loop {
        let target = {
            let mut inner = shared.inner.lock().expect("frames lock");
            loop {
                if inner.stop {
                    return;
                }
                if let Some(target) = inner.missing() {
                    break target;
                }
                inner = shared.work.wait(inner).expect("frames lock");
            }
        };
        if frames.is_none() || target < next {
            // Files can only be read forwards.
            frames = read_frames(&file.path).ok();
            next = 0;
        }
        let Some(Ok(frame)) = frames.as_mut().and_then(Iterator::next) else {
            // Damaged: it ends here.
            let mut inner = shared.inner.lock().expect("frames lock");
            if let Some(info) = &mut inner.info {
                info.frames = next;
            }
            if next < 2 {
                return;
            }
            inner.wanted = inner.wanted.min(next - 1);
            frames = None;
            drop(inner);
            news();
            continue;
        };
        let index = next;
        next += 1;
        if !shared.inner.lock().expect("frames lock").keeps(index) {
            continue;
        }
        let loaded = LoadedImage {
            path: file.path.clone(),
            image: Arc::new(frame.image),
            svg: None,
            format: file.format,
            orientation: file.orientation,
            file_size: file.file_size,
            modified: file.modified,
            colours: file.colours.clone(),
        };
        let prepared = Prepared::new(loaded);
        // Made here and kept: there is no time for it while the animation runs.
        prepared.mips.full();
        let frame = (Arc::new(prepared), time_on_screen(frame.delay));
        let mut inner = shared.inner.lock().expect("frames lock");
        inner.frames.insert(index, frame);
        inner.tidy();
        drop(inner);
        news();
    }
}

/// The animation on the screen.
pub struct Player {
    reader: Reader,
    index: usize,
    running: bool,
    /// When the next frame comes; None: the time of this one is not known yet.
    due: Option<Instant>,
    /// How many times it was played to the end.
    rounds: u32,
    /// The user asked for this frame, it is still being read.
    asked: Option<usize>,
    timer: slint::Timer,
}

pub fn connect(ui: &MainWindow) {
    ui.on_animation_toggle(when_free(ui, |ui| guarded(ui, AfterAsk::Frame(0))));
    let weak = ui.as_weak();
    ui.on_animation_step(move |step| {
        if let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) {
            guarded(&ui, AfterAsk::Frame(step));
        }
    });
    let weak = ui.as_weak();
    ui.on_animation_go(move |frame| {
        let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) else { return };
        let here = with_state(|st| st.player.as_ref().map_or(0, |player| player.index as i32 + 1));
        if frame != here {
            guarded(&ui, AfterAsk::Frame(frame - here));
        } else {
            // Stays on this one, also if another one was asked for.
            stay(&ui);
        }
    });
    ui.on_animation_save_frame(when_free(ui, save_as));
    ui.on_animation_edit(when_free(ui, |ui| {
        if stop(ui) {
            if let Some(path) = with_state(|st| st.shown.as_ref().map(|s| s.loaded.path.clone())) {
                animation_window::edit(path);
            }
        }
    }));
}

/// A new image is on the screen: if it is an animation, it starts.
pub fn image_shown(ui: &MainWindow, st: &mut AppState) {
    st.player = None;
    ui.set_animation_frames(0);
    let Some(shown) = &st.shown else { return };
    let formats = [image::ImageFormat::Gif, image::ImageFormat::Png, image::ImageFormat::WebP];
    let format = shown.loaded.format;
    // (Pasted images and screenshots have no file.)
    let possible = format == FileFormat::Jxl || formats.iter().any(|f| format == *f);
    // (Of an encrypted one only the first picture is there: the others would be read from the file.)
    if possible && shown.loaded.path.is_file() && !crate::sealed::is_sealed(&shown.loaded.path) {
        let reader = Reader::new(Arc::clone(shown), BUDGET, || {
            let _ = slint::invoke_from_event_loop(arrived);
        });
        st.player = Some(Player {
            reader,
            index: 0,
            running: true,
            due: None,
            rounds: 0,
            asked: None,
            timer: slint::Timer::default(),
        });
    }
}

/// Another frame was read.
fn arrived() {
    let Some(ui) = editors::window() else { return };
    with_state(|st| {
        let Some(player) = &mut st.player else { return };
        let Some(info) = player.reader.info() else { return };
        if ui.get_animation_frames() != info.frames as i32 {
            show_place(&ui, player);
        }
        if let Some(index) = player.asked {
            show_asked(&ui, st, index);
        } else {
            advance(&ui, st);
        }
    });
}

/// "Frame 12 / 40" and the buttons in the status bar.
fn show_place(ui: &MainWindow, player: &Player) {
    let frames = player.reader.info().map_or(0, |info| info.frames);
    ui.set_animation_frames(frames as i32);
    ui.set_animation_frame(player.index as i32 + 1);
    ui.set_animation_running(player.running);
}

/// Something works on this frame: the animation waits.
fn is_held(ui: &MainWindow, st: &AppState) -> bool {
    ui.get_modal()
        || st.overlay.is_some()
        || st.selection.is_some()
        || st.saving.is_some()
        || st.waiting.is_some()
        || st.tone.is_pending()
}

/// Shows the next frame if it is time for it, and comes back when the one after it is due.
fn advance(ui: &MainWindow, st: &mut AppState) {
    let held = is_held(ui, st);
    let changed = st.edit.is_some();
    let Some(player) = &mut st.player else { return };
    if changed {
        // This frame was changed: the animation ends here.
        player.running = false;
        return show_place(ui, player);
    }
    let Some(info) = player.reader.info().filter(|info| info.frames > 1 && player.running) else { return };
    let now = Instant::now();
    if held {
        player.due = None;
        return come_back(player, LOOK_AGAIN);
    }
    let Some(due) = player.due else {
        if let Some((_, delay)) = player.reader.get(player.index) {
            player.due = Some(now + delay);
            come_back(player, delay);
        }
        return;
    };
    if now < due {
        return come_back(player, due - now);
    }
    let next = (player.index + 1) % info.frames;
    if next == 0 && info.plays.is_some_and(|plays| player.rounds + 1 >= plays) {
        player.running = false;
        player.rounds = 0;
        return paused(ui, st);
    }
    // Not read yet: `arrived` comes back.
    let Some((prepared, delay)) = player.reader.get(next) else { return };
    player.rounds += u32::from(next == 0);
    player.index = next;
    // The times add up exactly, unless the computer is too slow for the animation.
    let start = if now - due < Duration::from_millis(100) { due } else { now };
    let due = start + delay;
    player.due = Some(due);
    come_back(player, due.saturating_duration_since(now));
    show_place(ui, player);
    show(ui, st, prepared);
}

fn come_back(player: &Player, after: Duration) {
    player.timer.start(slint::TimerMode::SingleShot, after, || {
        if let Some(ui) = editors::window() {
            with_state(|st| advance(&ui, st));
        }
    });
}

/// Only the picture: the panels follow when the animation stops.
fn show(ui: &MainWindow, st: &mut AppState, prepared: Arc<Prepared>) {
    st.shown = Some(prepared);
    st.tone.image_changed();
    if st.draw_after_resize {
        return; // the window is just changing its size
    }
    if st.pan_buffer.is_some() {
        pan_again(ui, st);
    } else if let (Some(mips), Some(view)) = (st.current_mips(), &st.view) {
        let buffer = render_shown(st, mips, view, ui.get_canvas_background().color());
        ui.set_canvas_image(slint::Image::from_rgba8(buffer));
    }
    lens::refresh(ui, st);
}

/// Stopped: now everything belongs to this frame.
fn paused(ui: &MainWindow, st: &mut AppState) {
    if let Some(player) = &st.player {
        player.timer.stop();
        show_place(ui, player);
    }
    st.info_path = None;
    redraw(ui, st);
}

/// Stops the animation at the frame on the screen. False: it is no animation.
pub fn stop(ui: &MainWindow) -> bool {
    with_state(|st| {
        let Some(player) = st.player.as_mut().filter(|p| p.reader.info().is_some_and(|i| i.frames > 1))
        else {
            return false;
        };
        if player.running {
            player.running = false;
            paused(ui, st);
        }
        true
    })
}

/// Stops here; a frame that is still being read is not shown any more.
fn stay(ui: &MainWindow) {
    with_state(|st| {
        if let Some(player) = &mut st.player {
            player.asked = None;
        }
    });
    stop(ui);
}

/// 1, 2 ...: the frame on the screen, for the name of a file.
pub fn frame_number(st: &AppState) -> Option<usize> {
    let player = st.player.as_ref()?;
    (player.reader.info()?.frames > 1).then_some(player.index + 1)
}

/// 0: starts or stops the animation; otherwise that many frames on or back. Changes of the frame are gone or saved.
pub fn go(ui: &MainWindow, step: i32) {
    with_state(|st| {
        let Some(player) = &mut st.player else { return };
        let Some(info) = player.reader.info().filter(|info| info.frames > 1) else { return };
        player.asked = None;
        player.due = None;
        player.rounds = 0;
        player.running = step == 0 && !player.running;
        let running = player.running;
        let index = (player.index as i64 + i64::from(step)).rem_euclid(info.frames as i64) as usize;
        if st.edit.take().is_some() {
            ui.set_can_undo(false);
            ui.set_can_redo(false);
        }
        tone::reset(ui, st);
        if step == 0 {
            st.selection = None;
            paused(ui, st);
            if running {
                advance(ui, st);
            }
        } else {
            show_asked(ui, st, index);
        }
    });
}

fn show_asked(ui: &MainWindow, st: &mut AppState, index: usize) {
    let Some(player) = &mut st.player else { return };
    // A damaged file may have turned out shorter meanwhile.
    let index = index.min(player.reader.info().map_or(0, |info| info.frames.saturating_sub(1)));
    let Some((prepared, _)) = player.reader.get(index) else {
        player.asked = Some(index);
        return;
    };
    player.asked = None;
    player.index = index;
    st.shown = Some(prepared);
    st.tone.image_changed();
    paused(ui, st);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::{load_image, AnimationFormat, AnimationOptions, AnimationWriter};
    use image::Rgba;

    /// Frame n has the colour n.
    fn animation(path: &Path, frames: usize) -> Arc<Prepared> {
        let options =
            AnimationOptions { format: AnimationFormat::Apng, plays: None, dither: false, quality: None };
        let mut writer = AnimationWriter::create(path, (30, 20), frames, &options).unwrap();
        for n in 0..frames {
            let frame = image::RgbaImage::from_pixel(30, 20, Rgba([n as u8, 0, 0, 255]));
            writer.add(&frame, Duration::from_millis(20 + n as u64)).unwrap();
        }
        writer.finish().unwrap();
        Arc::new(Prepared::new(load_image(path).unwrap()))
    }

    fn wait(reader: &Reader, index: usize) -> Frame {
        let start = Instant::now();
        loop {
            if let Some(frame) = reader.get(index) {
                return frame;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "frame {index}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn colour(frame: &Frame) -> u8 {
        frame.0.mips.full().get_pixel(3, 3).0[0]
    }

    #[test]
    fn long_animation_stays_small() {
        let dir = crate::test_fixtures::temp_dir("player");
        let first = animation(&dir.join("a.png"), 40);
        // Room for nine frames.
        let reader = Reader::new(first, 30 * 20 * 4 * 7 / 3 * 9, || {});
        // Once round, back, and far away.
        let order = (0..40).chain([0, 39, 38, 37, 36, 35, 20, 19, 2]);
        for index in order {
            let frame = wait(&reader, index);
            assert_eq!((colour(&frame), frame.1), (index as u8, Duration::from_millis(20 + index as u64)));
            assert!(reader.shared.inner.lock().unwrap().frames.len() <= 9);
        }
        assert_eq!(reader.info().unwrap().frames, 40);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn short_animation_is_kept_and_damaged_one_ends_early() {
        let dir = crate::test_fixtures::temp_dir("player-short");
        let path = dir.join("a.png");
        let first = animation(&path, 6);
        let reader = Reader::new(Arc::clone(&first), BUDGET, || {});
        (0..6).for_each(|index| assert_eq!(colour(&wait(&reader, index)), index as u8));
        assert_eq!(reader.shared.inner.lock().unwrap().frames.len(), 6);
        drop(reader);
        // Cut off in the middle.
        let data = std::fs::read(&path).unwrap();
        std::fs::write(&path, &data[..data.len() * 6 / 10]).unwrap();
        let reader = Reader::new(first, BUDGET, || {});
        let start = Instant::now();
        while reader.info().is_none_or(|info| info.frames == 6) {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        let frames = reader.info().unwrap().frames;
        assert!((2..6).contains(&frames), "{frames}");
        assert_eq!(usize::from(colour(&wait(&reader, frames - 1))), frames - 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
