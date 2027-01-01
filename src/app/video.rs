// A video in the window (round 4, task 49). While paging it is a still picture at first; who stays a second gets a silent
// tour through the whole video in a few seconds. Space or the button plays it with sound. The pictures come from the
// player (src/video.rs); here they are put on the canvas, and the controls are answered.

use super::*;
use crate::image_io::{encode, SaveOptions};
use crate::platform::KeepAwake;
use crate::video::{
    clock, next_of_tour, picture_format, tour_place, tracks, Event, Player, Track, SHORT, TOUR_PICTURES,
    TOUR_STEP,
};

/// The tour begins after this time.
const TOUR_AFTER: Duration = Duration::from_millis(1000);
/// A file without a picture is given up after this time.
const NO_PICTURE_AFTER: Duration = Duration::from_millis(1500);
/// mpv says this of a file with sound alone, and of one whose picture it has no decoder for.
const NOTHING_TO_PLAY: &str = "no audio or video data played";
/// There is one in the file, but it does not come: a slow disk or a graphics card that first wakes up.
const PICTURE_LATEST: Duration = Duration::from_secs(8);
/// The player stays ready for the next video that long.
const REST: Duration = Duration::from_secs(20);
/// Up to this length (seconds) the tour goes to the exact places; in a long video that could take too long.
const EXACT_TOUR: f64 = 180.0;
/// If an exact place takes longer, the rest of the tour takes the nearest full pictures.
const SLOW: Duration = Duration::from_millis(280);
/// The tour waits for a picture that long.
const LATEST: Duration = Duration::from_millis(1500);
/// The keys up and down (seconds). Shift takes two of these steps and Ctrl twelve, see main.slint and `wheel`.
const SKIP: f64 = 5.0;
/// Jumping on stops so long before the end: it would end the video, and that goes back to the start.
const BEFORE_END: f64 = 1.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// The first picture, nothing runs.
    Still,
    /// The silent tour, with the number of its picture.
    Tour(u32),
    /// The user has it in hand: playing or paused.
    Own,
}

/// What is to be done with the picture that was asked for.
#[derive(Clone, PartialEq, Debug)]
enum Purpose {
    Here,
    NewWindow,
    Copy,
    Save(PathBuf, image::ImageFormat),
}

pub struct VideoView {
    path: PathBuf,
    file_size: u64,
    modified: SystemTime,
    /// The player has come to this file.
    opened: bool,
    /// Its first picture is on the screen.
    seen: bool,
    /// It cannot be shown.
    refused: bool,
    size: (f64, f64),
    duration: f64,
    time: f64,
    rate: f64,
    video_codec: String,
    audio_codec: String,
    paused: bool,
    ended: bool,
    /// The user has let it run and not stopped it since (mpv pauses by itself at the end).
    plays: bool,
    mode: Mode,
    /// Sounds and subtitles.
    tracks: Vec<Track>,
    /// The format of its picture; None: only sound.
    picture: Option<String>,
    /// The ones the user has chosen, by number (subtitles 0: none); None: what mpv takes by itself.
    sound: Option<i32>,
    subtitles: Option<i32>,
    timer: slint::Timer,
    /// When the first picture of the tour was asked for (as if nothing had come in between).
    tour_from: Option<Instant>,
    /// When the picture of the tour was asked for that is not there yet.
    asked: Option<Instant>,
    /// Exact places take too long in this video.
    slow: bool,
    purpose: Option<Purpose>,
    /// While it plays the screen does not switch itself off.
    awake: Option<KeepAwake>,
}

impl VideoView {
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn runs(&self) -> bool {
        self.mode == Mode::Own && !self.paused && !self.ended
    }

    fn whole_size(&self) -> (u32, u32) {
        (self.size.0 as u32, self.size.1 as u32)
    }
}

/// The running player, with a number: what an earlier one still says does not count.
#[derive(Default)]
pub struct Running {
    player: Option<Player>,
    number: u64,
    rest: slint::Timer,
}

pub fn connect(ui: &MainWindow) {
    let (volume, muted) = with_state(|st| (st.settings.video_volume, st.settings.video_muted));
    ui.set_video_volume(f32::from(volume.min(100)));
    ui.set_video_muted(muted);
    let on = |ui: &MainWindow, work: fn(&MainWindow)| {
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) {
                work(&ui);
            }
        }
    };
    ui.on_video_toggle(on(ui, toggle));
    ui.on_video_stop(on(ui, stop));
    ui.on_video_mute(on(ui, |ui| {
        ui.set_video_muted(!ui.get_video_muted());
        sound_changed(ui);
    }));
    let weak = ui.as_weak();
    ui.on_video_volume_changed(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_video_muted(false);
            sound_changed(&ui);
        }
    });
    let weak = ui.as_weak();
    ui.on_video_go(move |part, exactly| {
        if let Some(ui) = weak.upgrade() {
            go_to(&ui, f64::from(part), exactly);
        }
    });
    let weak = ui.as_weak();
    ui.on_video_skip(move |steps| {
        if let Some(ui) = weak.upgrade().filter(|ui| !ui.get_modal()) {
            skip(&ui, steps);
        }
    });
    let weak = ui.as_weak();
    ui.on_video_track(move |sound, id| {
        if let Some(ui) = weak.upgrade().filter(|ui| !ui.get_modal()) {
            choose_track(&ui, sound, id);
        }
    });
    let weak = ui.as_weak();
    ui.on_video_step(move |step| {
        if let Some(ui) = weak.upgrade().filter(|ui| !ui.get_modal()) {
            in_hand(&ui, |view, player| {
                (view.paused, view.ended, view.plays) = (true, false, false);
                player.run(&[if step < 0 { "frame-back-step" } else { "frame-step" }]);
            });
        }
    });
    let weak = ui.as_weak();
    ui.on_video_frame(move |new_window| {
        if let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) {
            ask_for_frame(&ui, if new_window { Purpose::NewWindow } else { Purpose::Here });
        }
    });
}

/// Opens a video of the folder. What is on the screen stays until its first picture is there.
pub fn show(ui: &MainWindow, path: PathBuf) {
    let meta = std::fs::metadata(&path).ok();
    let modified = meta.as_ref().and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH);
    let file_size = meta.map_or(0, |m| m.len());
    let full = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
    let started = with_state(|st| {
        leave_image(ui, st);
        pdf::close(ui, st);
        st.requested_at = Instant::now();
        st.video = Some(VideoView {
            path: path.clone(),
            file_size,
            modified,
            opened: false,
            seen: false,
            refused: false,
            size: (0.0, 0.0),
            duration: 0.0,
            time: 0.0,
            rate: 0.0,
            video_codec: String::new(),
            audio_codec: String::new(),
            paused: true,
            ended: false,
            plays: false,
            mode: Mode::Still,
            tracks: Vec::new(),
            picture: None,
            sound: None,
            subtitles: None,
            timer: slint::Timer::default(),
            tour_from: None,
            asked: None,
            slow: false,
            purpose: None,
            awake: None,
        });
        editors::watch_file(&path, modified, file_size);
        editors::offer(ui, st);
        hex_window::follow();
        ui.set_has_image(true);
        ui.set_start_page(false);
        ui.set_video_open(true);
        tell(ui, st);
        st.video.iter().for_each(|view| show_tracks(ui, view));
        if !crate::video::is_available() {
            return Err(None);
        }
        st.running.rest.stop();
        if st.running.player.is_none() {
            st.running.number += 1;
            let number = st.running.number;
            let report = move |event| {
                let _ = slint::invoke_from_event_loop(move || arrived(number, event));
            };
            let player = Player::start(report).map_err(Some)?;
            st.running.player = Some(player);
            sound(st);
        }
        if let Some(player) = &mut st.running.player {
            still(player);
            player.open(&full);
        }
        Ok(())
    });
    if let Err(problem) = started {
        return refuse(ui, problem);
    }
    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        let Some(ui) = weak.upgrade() else { return };
        let opening =
            |st: &mut AppState| st.video.as_ref().is_some_and(|v| v.path == path && !v.seen && !v.refused);
        if with_state(opening) {
            ui.set_loading_text(tr(&ui).invoke_loading(file_name(&path).into()));
            ui.set_loading(true);
        }
    });
}

/// The player is quiet and stands.
fn still(player: &mut Player) {
    player.set("pause", "yes");
    player.set("aid", "no");
    player.set("sid", "no");
}

/// Which sound and which subtitles there are to choose from.
fn show_tracks(ui: &MainWindow, view: &VideoView) {
    // Before it plays, nothing is selected in mpv: then only what the user has chosen.
    let own = view.mode == Mode::Own;
    let rows = |sound: bool, chosen: Option<i32>| {
        let of_kind = view.tracks.iter().filter(|track| track.sound == sound);
        let row = |track: &Track| VideoTrack {
            id: track.id,
            name: track.name.as_str().into(),
            on: if own { track.selected } else { chosen == Some(track.id) },
        };
        of_kind.map(row).collect::<Vec<_>>()
    };
    let (sounds, subtitles) = (rows(true, view.sound), rows(false, view.subtitles));
    ui.set_video_no_subtitles(!subtitles.iter().any(|row| row.on));
    ui.set_video_sounds(ModelRc::new(VecModel::from(sounds)));
    ui.set_video_subtitles(ModelRc::new(VecModel::from(subtitles)));
}

/// It goes on as it is: playing, paused, or not begun yet.
fn choose_track(ui: &MainWindow, sound: bool, id: i32) {
    with_state(|st| {
        let (Some(view), Some(player)) = (&mut st.video, &mut st.running.player) else { return };
        if !view.opened || view.refused {
            return;
        }
        *(if sound { &mut view.sound } else { &mut view.subtitles }) = Some(id);
        if view.mode == Mode::Own {
            choose(player, if sound { "aid" } else { "sid" }, Some(id));
        }
        show_tracks(ui, view);
    });
}

fn choose(player: &mut Player, property: &str, track: Option<i32>) {
    let value = match track {
        None => "auto".to_string(),
        Some(0) => "no".to_string(),
        Some(id) => id.to_string(),
    };
    player.set(property, &value);
}

/// Something else comes, or nothing at all.
pub fn close(ui: &MainWindow, st: &mut AppState) {
    if st.video.take().is_none() {
        return;
    }
    ui.set_video_open(false);
    ui.set_video_state(0);
    ui.set_video_image(slint::Image::default());
    if let Some(player) = &mut st.running.player {
        still(player);
        player.close();
        // The next video of the folder begins faster if it is still there.
        st.running.rest.start(slint::TimerMode::SingleShot, REST, || {
            with_state(|st| {
                if st.video.is_none() {
                    st.running.player = None;
                }
            });
        });
    }
}

/// Before the file is moved, renamed or thrown away: on Windows that is not possible while the player has it open. It stays
/// on the screen as a picture until the next file comes.
pub fn let_go(ui: &MainWindow) {
    let player = with_state(|st| {
        let view = st.video.as_mut()?;
        view.timer.stop();
        (view.opened, view.awake) = (false, None);
        // (That it ends now is no news.)
        st.running.number += 1;
        let player = st.running.player.take();
        tell(ui, st);
        player
    });
    if let Some(player) = player {
        player.end_and_wait();
    }
}

/// The plugin has been switched off, or it is another one: the running one ends. What is shown stays until it is opened again.
pub fn forget_player(st: &mut AppState) {
    // (What it still says does not count.)
    st.running.number += 1;
    st.running.player = None;
    if let Some(view) = &mut st.video {
        view.timer.stop();
        (view.opened, view.awake) = (false, None);
    }
}

/// At the end of the program.
pub fn end() {
    with_state(|st| (st.video, st.running.player) = (None, None));
}

fn arrived(number: u64, event: Event) {
    let Some(ui) = editors::window() else { return };
    enum Then {
        Nothing,
        Refuse(Option<String>),
        Frame(Purpose, Option<image::RgbaImage>),
    }
    let then = with_state(|st| {
        if st.running.number != number {
            return Then::Nothing;
        }
        // Taken in any case, so the player gets its memory back.
        let picture = match (&event, &mut st.running.player) {
            (Event::Frame { memory, slot }, Some(player)) => player.take(*memory, *slot),
            (Event::Ready(memory), Some(player)) => {
                player.ready(*memory);
                None
            }
            _ => None,
        };
        if event == Event::Gone {
            st.running.player = None;
        }
        let Some(view) = &mut st.video else { return Then::Nothing };
        if view.refused {
            // The reason was told before; what still comes does not cover it.
            return Then::Nothing;
        }
        if !view.opened {
            match &event {
                Event::Opened(path) if *path == std::path::absolute(&view.path).unwrap_or_default() => {
                    view.opened = true;
                }
                Event::Gone => return Then::Refuse(Some("video player".into())),
                Event::Failed(Some(path), err) if path.file_name() == view.path.file_name() => {
                    return Then::Refuse(Some(err.clone()));
                }
                Event::Failed(None, err) => return Then::Refuse(Some(err.clone())),
                _ => {}
            }
            return Then::Nothing;
        }
        match event {
            Event::Is(name, value) => {
                heard(&ui, view, &name, &value);
                if name == "dwidth" || name == "dheight" {
                    fit(&ui, st);
                }
                tell(&ui, st);
            }
            Event::Shown => {
                if let Some(asked) = view.asked.take() {
                    view.slow |= asked.elapsed() > SLOW;
                    if let (true, Mode::Tour(picture)) = (timing(), view.mode) {
                        log_timing(&format!(
                            "tour: picture {picture} after {} ms",
                            asked.elapsed().as_millis()
                        ));
                    }
                }
                if !view.seen && view.size.0 < 1.0 {
                    // The size may come a moment later.
                    let wait = if view.picture.is_some() { PICTURE_LATEST } else { NO_PICTURE_AFTER };
                    view.timer.start(slint::TimerMode::SingleShot, wait, no_picture);
                }
                fit(&ui, st);
            }
            Event::Frame { .. } => {
                if let Some(picture) = picture {
                    ui.set_video_image(slint::Image::from_rgba8(picture));
                    if !view.seen {
                        view.seen = true;
                        view.timer.stop();
                        if view.mode == Mode::Still && st.settings.video_tour {
                            view.timer.start(slint::TimerMode::SingleShot, TOUR_AFTER, || tour(0));
                        }
                        if timing() {
                            let ms = st.requested_at.elapsed().as_millis();
                            log_timing(&format!("video shown {ms} ms after the request"));
                        }
                        ui.set_loading(false);
                        ui.set_canvas_message(SharedString::new());
                        st.info_path = None;
                        redraw(&ui, st);
                    }
                }
            }
            Event::Grabbed(done) => {
                let purpose = view.purpose.take();
                let picture = st.running.player.as_mut().and_then(|player| player.grabbed(done));
                if let Some(purpose) = purpose {
                    return Then::Frame(purpose, picture);
                }
            }
            Event::Failed(_, err) => return Then::Refuse(Some(err)),
            Event::Gone => return Then::Refuse(Some("video player".into())),
            Event::Opened(_) | Event::Ready(_) => {}
        }
        Then::Nothing
    });
    match then {
        Then::Nothing => {}
        Then::Refuse(why) => refuse(&ui, why),
        Then::Frame(purpose, picture) => use_frame(&ui, purpose, picture),
    }
}

/// A property of mpv has a new value.
fn heard(ui: &MainWindow, view: &mut VideoView, name: &str, value: &str) {
    let number = value.parse::<f64>().unwrap_or(0.0);
    match name {
        "dwidth" => view.size.0 = number,
        "dheight" => view.size.1 = number,
        "duration" => view.duration = number,
        "time-pos" => view.time = number,
        "container-fps" => view.rate = number,
        "track-list" => {
            view.tracks = tracks(value);
            view.picture = picture_format(value);
            show_tracks(ui, view);
        }
        "video-codec" => view.video_codec = value.to_string(),
        "audio-codec-name" => view.audio_codec = value.to_string(),
        "pause" => view.paused = number != 0.0,
        "eof-reached" => {
            view.ended = number != 0.0;
            if view.ended && matches!(view.mode, Mode::Tour(_)) {
                // A short one has played through.
                let weak = ui.as_weak();
                let _ = weak.upgrade_in_event_loop(|ui| end_of_tour(&ui));
            } else if view.ended && view.plays {
                // Played to the end: it stands at the start again.
                let _ = ui.as_weak().upgrade_in_event_loop(|ui| {
                    if with_state(|st| st.video.as_ref().is_some_and(|view| view.ended && view.plays)) {
                        stop(&ui);
                    }
                });
            }
        }
        _ => {}
    }
}

fn no_picture() {
    let Some(ui) = editors::window() else { return };
    let waits = with_state(|st| {
        st.video.as_ref().filter(|view| !view.seen && !view.refused).map(|view| view.picture.clone())
    });
    let Some(picture) = waits else { return };
    let t = tr(&ui);
    let why = match picture {
        Some(format) => t.invoke_video_not_unpacked(format.into()),
        None => t.invoke_video_without_picture(),
    };
    refuse(&ui, Some(why.into()));
}

/// The player or a format has come (settings, page "Status"): the video that could not be shown is opened once more.
pub fn try_again(ui: &MainWindow) {
    let refused =
        with_state(|st| st.video.as_ref().filter(|view| view.refused).map(|view| view.path.clone()));
    if let Some(path) = refused.filter(|_| ui.get_player_missing() && crate::video::is_available()) {
        // (One that runs already does not see new formats.)
        with_state(|st| st.running.player = None);
        show(ui, path);
    }
}

/// It cannot be shown: None: because the plugin or mpv is missing.
fn refuse(ui: &MainWindow, why: Option<String>) {
    ui.set_loading(false);
    let name = with_state(|st| {
        let Some(view) = &mut st.video else { return String::new() };
        (view.refused, view.awake) = (true, None);
        view.timer.stop();
        let name = file_name(&view.path);
        ui.set_video_image(slint::Image::default());
        redraw(ui, st);
        name
    });
    let t = tr(ui);
    let formats = why.is_some() && crate::video::lacks_formats();
    ui.set_formats_missing(formats);
    ui.set_player_missing(
        formats || (why.is_none() && crate::video::missing() == Some(crate::video::Missing::Library)),
    );
    ui.set_canvas_message(match why {
        None if crate::video::missing() == Some(crate::video::Missing::Plugin) => {
            t.invoke_video_needs_plugin(name.into())
        }
        None => t.invoke_video_needs_mpv(name.into()),
        Some(_) if formats => t.invoke_video_needs_formats(name.into()),
        Some(why) if why == NOTHING_TO_PLAY => t.invoke_load_failed(name.into(), t.invoke_video_nothing()),
        Some(why) => t.invoke_load_failed(name.into(), why.into()),
    });
}

// ---------------------------------------------------------------------------------------------------------------
// The controls

/// What the window shows: 0 nothing, 1 the still picture, 2 the tour, 3 playing, 4 paused.
fn tell(ui: &MainWindow, st: &mut AppState) {
    let Some(view) = &mut st.video else { return };
    let runs = view.runs();
    if runs && view.awake.is_none() {
        view.awake = Some(KeepAwake::start());
    } else if !runs {
        view.awake = None;
    }
    ui.set_video_state(match view.mode {
        _ if view.refused || !view.opened || !view.seen => 0,
        Mode::Still => 1,
        Mode::Tour(_) => 2,
        Mode::Own if runs => 3,
        Mode::Own => 4,
    });
    let time = shown_time(view.mode, view.duration, view.time);
    ui.set_video_part((time / view.duration.max(0.001)).clamp(0.0, 1.0) as f32);
    ui.set_video_clock(clock(time).into());
    ui.set_video_length(clock(view.duration).into());
}

/// The place on the line. In the tour that of its picture: mpv first tells the place that was asked for and then that of the
/// full picture before it, and the line would jump to and fro.
fn shown_time(mode: Mode, duration: f64, time: f64) -> f64 {
    match mode {
        Mode::Tour(picture) => tour_place(duration, picture).unwrap_or(time),
        _ => time,
    }
}

/// The size of the pictures: as large as the window allows, also above their own size.
fn fit(ui: &MainWindow, st: &mut AppState) {
    let (Some(view), Some(player)) = (&st.video, &mut st.running.player) else { return };
    if view.size.0 < 1.0 || view.size.1 < 1.0 {
        return;
    }
    let (w, h) = canvas_physical_size(ui);
    let (x, y, w, h) = place_in_window(view.size, (w, h));
    let scale = place::scale(ui.window());
    ui.set_video_x((f64::from(x) / scale) as f32);
    ui.set_video_y((f64::from(y) / scale) as f32);
    ui.set_video_w((f64::from(w) / scale) as f32);
    ui.set_video_h((f64::from(h) / scale) as f32);
    if view.opened && !view.refused {
        player.draw_in((w, h));
    }
}

/// x, y, width and height in whole pixels.
fn place_in_window(size: (f64, f64), window: (f64, f64)) -> (u32, u32, u32, u32) {
    let scale = (window.0 / size.0).min(window.1 / size.1);
    let whole = |side: f64, most: f64| (side * scale).round().clamp(1.0, most.max(1.0));
    let (w, h) = (whole(size.0, window.0), whole(size.1, window.1));
    (((window.0 - w) / 2.0) as u32, ((window.1 - h) / 2.0) as u32, w as u32, h as u32)
}

/// Called by `redraw`.
pub fn draw(ui: &MainWindow, st: &mut AppState) {
    // (The picture before it goes when the first one of the video is there.)
    if st.video.as_ref().is_some_and(|view| view.seen || view.refused) {
        ui.set_canvas_image(slint::Image::default());
    }
    fit(ui, st);
    tell(ui, st);
}

/// The user takes it in hand: from now on with sound, and the tour does not come back.
fn in_hand(ui: &MainWindow, work: impl FnOnce(&mut VideoView, &mut Player)) {
    with_state(|st| {
        let (Some(view), Some(player)) = (&mut st.video, &mut st.running.player) else { return };
        if !view.opened || view.refused {
            return;
        }
        if view.mode != Mode::Own {
            view.timer.stop();
            view.mode = Mode::Own;
            view.paused = true;
            player.set("pause", "yes");
            choose(player, "aid", view.sound);
            choose(player, "sid", view.subtitles);
            show_tracks(ui, view);
        }
        work(view, player);
        tell(ui, st);
    });
}

pub fn toggle(ui: &MainWindow) {
    let fresh = with_state(|st| st.video.as_ref().is_some_and(|view| view.mode != Mode::Own));
    in_hand(ui, |view, player| {
        if fresh || view.ended {
            player.run(&["seek", "0", "absolute+exact"]);
            (view.paused, view.ended) = (true, false);
        }
        view.paused = !view.paused;
        view.plays = !view.paused;
        player.set("pause", if view.paused { "yes" } else { "no" });
    });
}

/// The window goes: nothing plays without it.
pub fn pause(ui: &MainWindow) {
    if with_state(|st| st.video.as_ref().is_some_and(|view| view.opened)) {
        in_hand(ui, |view, player| {
            (view.paused, view.plays) = (true, false);
            player.set("pause", "yes");
        });
    }
}

fn stop(ui: &MainWindow) {
    in_hand(ui, |view, player| {
        (view.paused, view.ended, view.plays) = (true, false, false);
        player.set("pause", "yes");
        player.run(&["seek", "0", "absolute+exact"]);
    });
}

/// So many steps of five seconds on or back.
pub fn skip(ui: &MainWindow, steps: i32) {
    in_hand(ui, |view, player| {
        let by = f64::from(steps) * SKIP;
        let last = (view.duration - BEFORE_END).max(0.0);
        view.ended = false;
        if by > 0.0 && view.duration > 0.0 && view.time + by > last {
            // (Who is behind that already stays there.)
            view.time = view.time.max(last);
            player.run(&["seek", &format!("{:.3}", view.time), "absolute+exact"]);
        } else {
            view.time = (view.time + by).max(0.0);
            player.run(&["seek", &by.to_string(), "relative+exact"]);
        }
    });
}

/// `exactly`: the mouse was released; while it is held the nearest full picture is enough, that is much faster.
fn go_to(ui: &MainWindow, part: f64, exactly: bool) {
    in_hand(ui, |view, player| {
        let time = part.clamp(0.0, 1.0) * view.duration;
        (view.time, view.ended) = (time, false);
        player.run(&[
            "seek",
            &format!("{time:.3}"),
            if exactly { "absolute+exact" } else { "absolute+keyframes" },
        ]);
    });
}

fn sound(st: &mut AppState) {
    if let Some(player) = &mut st.running.player {
        player.set("volume", &st.settings.video_volume.min(100).to_string());
        player.set("mute", if st.settings.video_muted { "yes" } else { "no" });
    }
}

fn sound_changed(ui: &MainWindow) {
    with_state(|st| {
        st.settings.video_volume = ui.get_video_volume().round().clamp(0.0, 100.0) as u8;
        st.settings.video_muted = ui.get_video_muted();
        sound(st);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// The tour

fn tour(picture: u32) {
    let Some(ui) = editors::window() else { return };
    let over = with_state(|st| {
        let (Some(view), Some(player)) = (&mut st.video, &mut st.running.player) else { return false };
        if view.mode == Mode::Own || view.refused {
            return false;
        }
        if ui.get_modal() || ui.window().is_minimized() {
            // Later, when the question or the dialog is gone.
            view.tour_from = None;
            view.timer.start(slint::TimerMode::SingleShot, TOUR_AFTER, move || tour(picture));
            return false;
        }
        if view.duration <= 0.0 || picture >= TOUR_PICTURES {
            return true;
        }
        if view.asked.is_some_and(|asked| asked.elapsed() < LATEST) {
            // The one before is still being unpacked: every picture that is asked for is seen.
            let soon = Duration::from_millis(20);
            view.timer.start(slint::TimerMode::SingleShot, soon, move || tour(picture));
            return false;
        }
        view.mode = Mode::Tour(picture);
        if let Some(place) = tour_place(view.duration, picture) {
            // The full pictures of a short video may be further apart than the places of the tour.
            let exact = view.duration <= EXACT_TOUR && !view.slow;
            let how = if exact { "absolute+exact" } else { "absolute+keyframes" };
            player.run(&["seek", &format!("{place:.3}"), how]);
            let now = Instant::now();
            view.asked = Some(now);
            let from = *view.tour_from.get_or_insert(now.checked_sub(TOUR_STEP * picture).unwrap_or(now));
            view.timer.start(slint::TimerMode::SingleShot, TOUR_STEP, move || {
                tour(next_of_tour(picture, from.elapsed()));
            });
        } else {
            player.run(&["seek", "0", "absolute+exact"]);
            player.set("pause", "no");
            // A file without an index does not know how long it is.
            let most = Duration::from_secs_f64(SHORT + 1.0);
            view.timer.start(slint::TimerMode::SingleShot, most, move || tour(TOUR_PICTURES));
        }
        tell(&ui, st);
        false
    });
    if over {
        end_of_tour(&ui);
    }
}

/// Back to the still picture.
fn end_of_tour(ui: &MainWindow) {
    with_state(|st| {
        let (Some(view), Some(player)) = (&mut st.video, &mut st.running.player) else { return };
        if !matches!(view.mode, Mode::Tour(_)) {
            return;
        }
        view.timer.stop();
        (view.mode, view.ended) = (Mode::Still, false);
        player.set("pause", "yes");
        player.run(&["seek", "10", "absolute-percent+keyframes"]);
        tell(ui, st);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// A frame as a picture

pub fn copy_frame(ui: &MainWindow) {
    ask_for_frame(ui, Purpose::Copy);
}

/// "Save as" saves the picture that is to be seen, in the size of the video.
pub fn save_frame(ui: &MainWindow) {
    let Some((path, time)) = with_state(|st| st.video.as_ref().map(|v| (v.path.clone(), v.time))) else {
        return;
    };
    in_hand(ui, |view, player| {
        (view.paused, view.plays) = (true, false);
        player.set("pause", "yes");
    });
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut dialog = dialogs::file_dialog()
        .set_title(tr(ui).invoke_save_as_title().as_str())
        .set_file_name(format!("{stem} {}.png", clock(time).replace(':', "-")))
        .add_filter("PNG", &["png"])
        .add_filter("JPEG", &["jpg", "jpeg"])
        .add_filter("WebP", &["webp"]);
    if let Some(folder) = path.parent() {
        dialog = dialog.set_directory(folder);
    }
    let Some(mut target) = dialog.save_file() else { return };
    use image::ImageFormat::{Jpeg, Png, WebP};
    let format = match crate::image_io::format_for_path(&target) {
        Some(format @ (Jpeg | Png | WebP)) => format,
        _ => {
            target.as_mut_os_string().push(".png");
            // The system asked only about the name without it.
            if target.exists() {
                ui.set_info_text(
                    tr(ui).invoke_file_op_failed(FileOpError::Exists(target).to_string().into()),
                );
                return;
            }
            Png
        }
    };
    ask_for_frame(ui, Purpose::Save(target, format));
}

fn ask_for_frame(ui: &MainWindow, purpose: Purpose) {
    let new_window = purpose == Purpose::NewWindow;
    let mut asked = false;
    in_hand(ui, |view, player| {
        // The picture stays as it was seen when the button was pressed.
        (view.paused, view.plays) = (true, false);
        player.set("pause", "yes");
        if player.grab(view.whole_size()) {
            view.purpose = Some(purpose);
            asked = true;
        }
    });
    if new_window && asked {
        ui.set_info_note(tr(ui).invoke_opening_window());
    }
}

fn use_frame(ui: &MainWindow, purpose: Purpose, picture: Option<image::RgbaImage>) {
    let t = tr(ui);
    let Some(picture) = picture else {
        return ui.set_info_text(t.invoke_video_without_picture());
    };
    match purpose {
        Purpose::Here => show_untitled(ui, picture),
        Purpose::NewWindow => in_new_window(ui, picture),
        Purpose::Copy => match with_state(|st| st.clipboard.copy_image(&picture)) {
            Ok(()) => ui.set_info_note(t.invoke_image_copied()),
            Err(err) => ui.set_info_text(t.invoke_file_op_failed(err.into())),
        },
        Purpose::Save(target, format) => {
            let options = with_state(|st| SaveOptions {
                format,
                jpeg_quality: st.settings.jpeg_quality,
                png_compression: st.settings.png_compression,
                webp_lossless: st.settings.webp_lossless,
                webp_quality: st.settings.webp_quality,
                background: [255; 3],
            });
            let shown = file_name(&target);
            ui.set_info_note(t.invoke_saving(shown.clone().into(), -1));
            in_thread(
                ui,
                move || {
                    let picture = image::DynamicImage::ImageRgba8(picture).to_rgb8();
                    let data = encode(&image::DynamicImage::ImageRgb8(picture), &options)
                        .map_err(|err| err.to_string())?;
                    crate::image_io::write_atomic(&target, &data).map_err(|err| err.to_string())
                },
                move |ui, result: Result<(), String>| {
                    let t = tr(ui);
                    match result {
                        Ok(()) => ui.set_info_note(t.invoke_saved_note(shown.into(), false)),
                        Err(err) => ui.set_info_text(t.invoke_save_failed(shown.into(), err.into())),
                    }
                },
            );
        }
    }
}

pub fn in_new_window(ui: &MainWindow, picture: image::RgbaImage) {
    in_thread(
        ui,
        move || open_window(&picture),
        |ui, result| {
            if let Err(err) = result {
                ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
            }
        },
    );
}

/// The program once more, with this picture as a new, unsaved one. It goes through a pipe, not through a file.
fn open_window(picture: &image::RgbaImage) -> std::io::Result<()> {
    use std::io::Write;
    let mut child = std::process::Command::new(crate::integrate::program_file())
        .arg("--picture-from-stdin")
        .arg(format!("{}x{}", picture.width(), picture.height()))
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all(picture.as_raw())?;
    }
    // Its end is waited for, so nothing of it is left over on Linux.
    std::thread::spawn(move || child.wait());
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Texts around it

pub fn show_status(ui: &MainWindow, st: &AppState, view: &VideoView) {
    let name = file_name(&view.path);
    let place = st.folder.as_ref().map(place_in);
    let mut left = vec![("name", name.clone())];
    left.extend(place.clone().map(|place| ("place", place)));
    left.push(("size", human_size(view.file_size)));
    if view.size.0 >= 1.0 {
        let (w, h) = view.whole_size();
        left.push(("video-size", format!("{w} × {h}")));
    }
    if view.duration > 0.0 {
        left.push(("length", clock(view.duration)));
    }
    left.push(("date", format_time(view.modified)));
    set_status_parts(ui, left);
    ui.set_status_right(SharedString::new());
    let kind = short_type(&view.path);
    ui.set_hud_position(format!("{kind} {}", place.unwrap_or_default()).trim().into());
    ui.set_hud_date(format_minutes(view.modified).into());
    ui.set_hud_edited(false);
    ui.set_is_dirty(false);
    ui.set_window_title(format!("{name} - ExoImageViewer").into());
}

/// For the properties panel.
pub fn info_lines(view: &VideoView) -> Vec<InfoLine> {
    let line = |key, value: String| InfoLine { key, value, heading: false };
    let path = &view.path;
    let format = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
    let mut lines = vec![
        InfoLine { key: "file", value: String::new(), heading: true },
        line("name", file_name(path)),
        line("folder", path.parent().map(|p| p.display().to_string()).unwrap_or_default()),
        line("size", human_size(view.file_size)),
        line("modified", format_time(view.modified)),
        line("format", format),
    ];
    if view.size.0 >= 1.0 {
        let (w, h) = view.whole_size();
        lines.push(line("dimensions", format!("{w} × {h}")));
    }
    if view.duration > 0.0 {
        lines.push(line("length", clock(view.duration)));
    }
    if view.rate > 0.0 {
        lines.push(line("frame-rate", format!("{:.2} fps", view.rate).replace(".00", "")));
    }
    for (key, value) in [("video-codec", &view.video_codec), ("audio-codec", &view.audio_codec)] {
        if !value.is_empty() {
            lines.push(line(key, value.clone()));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_fills_the_window() {
        assert_eq!(place_in_window((1920.0, 1080.0), (960.0, 1000.0)), (0, 230, 960, 540));
        assert_eq!(place_in_window((100.0, 100.0), (400.0, 300.0)), (50, 0, 300, 300), "also larger");
        assert_eq!(place_in_window((9000.0, 1.0), (300.0, 300.0)), (0, 149, 300, 1));
    }

    #[test]
    fn the_line_only_goes_on_in_the_tour() {
        // What mpv tells in a video with a full picture every ten seconds.
        let told = |picture: u32| {
            let asked = tour_place(240.0, picture).unwrap();
            [asked, (asked / 10.0).floor() * 10.0]
        };
        let shown: Vec<f64> = (0..TOUR_PICTURES)
            .flat_map(|picture| told(picture).map(|time| shown_time(Mode::Tour(picture), 240.0, time)))
            .collect();
        assert!(shown.is_sorted());
        assert_eq!(shown_time(Mode::Tour(0), 5.0, 2.5), 2.5, "a short one plays");
        assert_eq!(shown_time(Mode::Own, 240.0, 17.0), 17.0);
    }
}
