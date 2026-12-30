// Connects the program state with the Slint window: opening, loading (through the prefetch cache), paging, zoom,
// panning, selection, colour picker and the status bar. Every UI callback ends up here.
//
// The state lives in a thread-local on the UI thread. Rule to avoid a double borrow: `with_state` is never called
// while another `with_state` is running, so functions that call it (show_path, open_path, ...) are only called
// outside of a `with_state` block; `redraw` and `update_status` get the state passed in instead.

mod about;
mod animation_window;
mod assistant;
mod bars;
mod batch_window;
mod clear;
mod cloud;
mod colours;
mod compare;
mod details;
mod develop;
mod dialogs;
mod document_ai;
mod draw;
mod editors;
mod effects;
mod hex_window;
mod image_editor;
mod lens;
mod menu;
mod models;
mod notes;
mod ollama;
mod panels;
mod pdf;
mod place;
mod player;
mod plugins;
mod print_window;
mod redeye;
mod sealed;
mod secret;
mod series;
mod skins;
mod standby;
mod status;
mod straighten;
mod strip;
mod subject;
mod tone;
mod toolbar;
mod tree;
mod vector;
mod video;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use self::panels::Panel;
use crate::clipboard::Clipboard;
use crate::edit::is_jpeg_lossless_op;
use crate::edit::{
    Adjustments, AfterAsk, Decision, EditOp, Filter, History, Placement, TextBackground, TextOverlay,
    TextStyle, UnsavedGuard, Watermark, WatermarkSource,
};
use crate::fileops::{copy_or_move_to, transfer, unique_name, CopyMode, FileOpError};
use crate::filetypes::{self, Kind};
use crate::folder::FolderList;
use crate::fonts::default_font;
use crate::image_io::{
    align_all_crops, exif_orientation, format_for_path, mcu_size, read_head, save_image_with_progress,
    special_format, transform_jpeg, FileFormat, LoadError, LoadedImage, LosslessError, SaveOptions,
};
use crate::info::{gps_position, histogram, image_info, map_url, InfoLine};
use crate::platform::{Platform, ShotMode};
use crate::prefetch::{PrefetchEvent, Prefetcher, Prepared, Priority};
use crate::screen::Screen;
use crate::settings::{
    PngLevel, Settings, ShotFormat, ShotMethod, SortOrder, ThemeChoice, Transparency, WindowCache, WindowMode,
};
use crate::view::{
    format_color, parse_hex_color, parse_rgb_color, pixel_at, render_behind, render_picture, render_view,
    render_view_with, Handle, MipChain, Selection, Shape, ShapeKind, Under, ViewState,
};

/// The edits of the shown image: the undo history and the mip levels of the current (edited) image.
struct EditState {
    history: History,
    mips: MipChain,
}
use crate::{
    ColorWindow, InfoRow, LoadRow, MainWindow, ModelRow, OverlayForm, PageEntry, PluginAction, PluginName,
    PluginRow, SelNumbers, SettingsWindow, StatusPart, StatusRow, TextWindow, Theme, Tr, TypeRow, VideoTrack,
};

/// The free part of the screen (without the taskbar / panels) and the window frame, logical pixels (task 4b).
#[derive(Clone, Copy)]
struct WorkArea {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    frame_w: f64,
    frame_h: f64,
    /// From the system (KWin, Windows); false: remembered from a maximised window.
    exact: bool,
    /// Scale of the screen it was measured with.
    scale: f64,
}

/// The usual values in the zoom field's list (percent); the current zoom is added in its place.
const ZOOM_CHOICES: [f64; 12] =
    [10.0, 20.0, 25.0, 100.0 / 3.0, 50.0, 200.0 / 3.0, 75.0, 100.0, 150.0, 200.0, 300.0, 400.0];

/// How the view follows a change of the window size.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FitMode {
    /// Fit the whole image again (the start mode for every image).
    Window,
    /// Fit the width again.
    Width,
    /// The user zoomed or panned: keep the zoom, keep the centre.
    Free,
}

/// What the pressed mouse button is doing.
#[derive(Clone, Copy)]
enum Gesture {
    /// Left or middle button: moving the image.
    Pan { last: (f64, f64) },
    /// Right button: drawing a new selection from `start`.
    Select { start: (f64, f64) },
    /// Left button on the selection: resizing (edge / corner) or moving it (inside).
    Handle { handle: Handle, start_img: (f64, f64), original: Selection },
    /// Left button in colour-picker mode.
    Pick,
    /// Left button while drawing on the image.
    Draw,
    /// Left button on a corner while straightening.
    Corner,
    /// Left button while marking what is to go.
    Clear,
    /// Nothing to do (no image).
    Idle,
}

struct Press {
    button: i32,
    start: (f64, f64),
    /// The mouse went further than a few pixels: a drag, not a click.
    moved: bool,
    gesture: Gesture,
}

// Mouse buttons as sent by main.slint.
const LEFT: i32 = 0;
const RIGHT: i32 = 1;
const MIDDLE: i32 = 2;
/// Further than this (physical pixels) = a drag, not a click.
const CLICK_SLOP: f64 = 4.0;

// Mouse cursor codes for main.slint (`canvas-cursor`).
const CURSOR_DEFAULT: i32 = 0;
const CURSOR_GRABBING: i32 = 2;
const CURSOR_CROSS: i32 = 3;
const CURSOR_GRAB: i32 = 9;
const CURSOR_MOVE: i32 = 4;
const CURSOR_RESIZE: i32 = 7;

/// The largest picture in the strip.
pub const LARGEST_SMALL: u32 = strip::LARGEST;

struct AppState {
    settings: Settings,
    folder: Option<FolderList>,
    prefetch: Prefetcher,
    /// The image on the screen.
    shown: Option<Arc<Prepared>>,
    view: Option<ViewState>,
    fit_mode: FitMode,
    /// How it was when the open panel (drawing, effects ...) came.
    before_panel: Option<FitMode>,
    /// The image the user asked for and is waiting for (None when it is shown).
    waiting: Option<PathBuf>,
    /// The padded picture shown while panning (see `pan_redraw`).
    pan_buffer: Option<PanBuffer>,
    /// A new image waits for the window's new size before it is drawn (see `display`).
    draw_after_resize: bool,
    /// When the window last got its size and place from the program.
    placed_at: Instant,
    /// The window was maximised or full screen at the last change of its size.
    was_large: bool,
    /// When `waiting` was requested (for the EXOIMAGEVIEWER_TIMING output).
    requested_at: Instant,
    selection: Option<Selection>,
    /// The form of it, and the line that is being drawn by hand (image pixels).
    shape: Shape,
    way: Vec<(f64, f64)>,
    /// The selection as it was before something is added to it (true) or taken away.
    changing: Option<(Selection, Shape, bool)>,
    press: Option<Press>,
    /// Last mouse position over the canvas, in physical pixels.
    pointer: Option<(f64, f64)>,
    /// Touchpad scrolling arrives in small pieces; they are added up to whole steps.
    wheel_sum: f32,
    wheel_time: Instant,
    /// Colour picker: the colour in the colour window, and whether it is held (a click on the image).
    picker_color: Option<[u8; 4]>,
    picker_frozen: bool,
    /// The text last written into the zoom field (it is only rewritten when the zoom changes).
    zoom_label: String,
    /// The image the properties panel shows (it is only filled again for another image).
    info_path: Option<PathBuf>,
    /// GPS position of the image in the properties panel (for the map buttons).
    gps: Option<(f64, f64)>,
    /// The file `gps` was read from (it is read once per image, for the menu).
    gps_for: Option<PathBuf>,
    work_area: Option<WorkArea>,
    /// Edits of the shown image (None = unchanged), and the question before they would be lost.
    edit: Option<EditState>,
    guard: UnsavedGuard,
    /// What the open question panel is about.
    asking: Option<Asking>,
    /// What to do after a save that the unsaved-changes question started (e.g. page on).
    after_save: Option<AfterAsk>,
    /// "Save as" target while its options panel is open.
    pending_save: Option<PathBuf>,
    /// A screenshot waiting to be shown (after the unsaved-changes question).
    pending_shot: Option<image::RgbaImage>,
    /// Small copy of the image while "Improve image" is open (the previews are made from it).
    adjust_thumb: Option<image::DynamicImage>,
    /// Text / watermark panel: small copy of the image and where the text was dragged to.
    overlay: Option<OverlayEdit>,
    /// Blur, pixelate or sharpen while its panel is open: kind and strength, shown on the canvas.
    effect: Option<(crate::edit::EffectKind, f32)>,
    /// The sidebar was hidden before the effect was opened from the menu: it is hidden again afterwards.
    effect_sidebar: bool,
    /// A RAW file while its panel is open, and what was set for the last one.
    develop: Option<develop::Develop>,
    next_develop: u64,
    developed: Option<(PathBuf, crate::raw::Settings)>,
    /// The drawing while its panel is open.
    draw: Option<draw::DrawEdit>,
    /// The four corners while the straightening panel is open.
    straighten: Option<straighten::StraightenEdit>,
    /// What is marked while the panel "Remove an object" is open.
    clear: Option<clear::ClearEdit>,
    /// The "Adjust" tab: what is set there and not yet applied.
    tone: tone::ToneEdit,
    lens: lens::Lens,
    /// Sharp pictures of drawings (SVG).
    vector: vector::Vector,
    /// The animation on the screen.
    player: Option<player::Player>,
    /// Two images side by side, while that is open.
    compare: Option<compare::Compare>,
    /// The PDF on the screen; then there is no image.
    pdf: Option<pdf::PdfView>,
    next_pdf: u64,
    /// The video on the screen; then there is no image. And the program that plays it.
    video: Option<video::VideoView>,
    running: video::Running,
    /// What was typed for protected PDFs, only in the memory and until the program ends.
    pdf_passwords: std::collections::HashMap<PathBuf, String>,
    /// The last text panel values, so the next text starts from them (this session only).
    last_text_form: Option<OverlayForm>,
    /// Zoom and place to come back to when this file is loaded again.
    keep_view: Option<(PathBuf, ViewState, FitMode)>,
    saving: Option<RunningSave>,
    platform: Box<dyn Platform>,
    clipboard: Clipboard,
}

/// The subject of the question panel; the answer is the index of its button.
enum Asking {
    /// Cancel, Keep both (new name), Overwrite: copying / moving to a folder where the name exists.
    Exists { src: PathBuf, target: PathBuf, mode: CopyMode },
    /// Cancel, Discard changes, Save.
    Unsaved,
    /// Cancel, Overwrite.
    Overwrite(PathBuf),
    /// Keep drawing, Throw away: the drawing panel is closed with elements in it.
    DropDrawing,
    /// Keep the own changes, Load again: another program changed the file while there are unsaved changes.
    Changed(PathBuf),
    /// Cancel, Remove: the position or all data of this file.
    Clean { path: PathBuf, clean: crate::image_io::Clean },
    /// Cancel, Re-encode, Align to the block grid (the block size is shown in the question).
    Align { target: PathBuf, mcu_w: u32, mcu_h: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveMode {
    /// Lossless JPEG where possible; ask when a crop is off the block grid.
    Ask,
    /// Lossless with the crops moved onto the block grid.
    Align,
    /// Always decode / encode (the configured quality).
    Reencode,
}

enum SaveResult {
    /// The lossless JPEG way turned out impossible: save again, re-encoded.
    Reencode,
    Done {
        lossless: bool,
    },
    NeedAlign {
        mcu_w: u32,
        mcu_h: u32,
    },
    Failed(String),
}

impl AppState {
    /// The form of the selection; without one all of the image counts.
    fn shape_in_use(&self) -> Shape {
        self.selection.map(|_| self.shape.clone()).unwrap_or_default()
    }

    /// The image on the screen: the edited one if there are edits.
    fn current_image(&self) -> Option<&image::DynamicImage> {
        match &self.edit {
            Some(edit) => Some(edit.history.current()),
            None => self.shown.as_ref().map(|shown| &*shown.loaded.image),
        }
    }

    fn current_mips(&self) -> Option<&MipChain> {
        match &self.edit {
            Some(edit) => Some(&edit.mips),
            None => self.shown.as_ref().map(|shown| &shown.mips),
        }
    }

    fn is_dirty(&self) -> bool {
        self.tone.is_pending() || self.edit.as_ref().is_some_and(|edit| edit.history.is_dirty())
    }
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
    /// The colour window (created on first use, then hidden / shown).
    static COLOR_WINDOW: RefCell<Option<ColorWindow>> = const { RefCell::new(None) };
    static SETTINGS_WINDOW: RefCell<Option<SettingsWindow>> = const { RefCell::new(None) };
    static FAVORITES_MODEL: RefCell<Option<std::rc::Rc<VecModel<SharedString>>>> = const { RefCell::new(None) };
    /// The wallpaper being set (waited for at the end of the program).
    static WALLPAPER_JOB: RefCell<Option<std::thread::JoinHandle<()>>> = const { RefCell::new(None) };
    /// The window, for prefetch events that arrive from a worker thread.
    static WINDOW: RefCell<Option<slint::Weak<MainWindow>>> = const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut AppState) -> R) -> R {
    STATE.with(|cell| f(cell.borrow_mut().as_mut().expect("the state is set in run()")))
}

/// EXOIMAGEVIEWER_TIMING=1: print start-up and loading times (and wheel values) to the terminal.
pub fn timing() -> bool {
    std::env::var_os("EXOIMAGEVIEWER_TIMING").is_some()
}

/// One timing line: to the terminal, and on Windows (no terminal for a GUI program) also appended to
/// %TEMP%\exoimageviewer-timing.txt, with the wall-clock time, so it can be compared with the moment the
/// windows\exoimageviewer-timing.cmd launcher wrote there.
pub fn log_timing(message: &str) {
    let line = format!("{} {message}", chrono::Local::now().format("%H:%M:%S%.3f"));
    eprintln!("timing: {line}");
    if cfg!(windows) {
        use std::io::Write;
        let path = std::env::temp_dir().join("exoimageviewer-timing.txt");
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

/// What the command line asks for besides a file.
pub enum StartTask {
    /// A screenshot after so many seconds.
    Screenshot(Option<(ShotMode, u32)>),
    /// Next to the clock, waiting for the shortcut.
    StandBy,
    /// A new, unsaved picture from another window of the program.
    Picture(image::RgbaImage),
}

/// Opens the main window (and `initial`, a file or folder, if given) and runs until it is closed.
/// The settings are saved on exit.
pub fn run(
    settings: Settings,
    initial: Option<PathBuf>,
    listener: Option<crate::single_instance::Listener>,
    task: StartTask,
    started: Instant,
) -> anyhow::Result<()> {
    let ui = MainWindow::new()?;
    crate::theme::name_window(ui.window(), "main");
    menu::connect(&ui);

    // The language must be chosen after the window exists: before that Slint has no context to store it in.
    apply_language(settings.language.as_deref());
    ui.set_show_menubar(settings.show_menubar);
    ui.set_show_toolbar(settings.show_toolbar);
    toolbar::connect(&ui, &settings.toolbar, &settings.own_buttons);
    ui.set_show_statusbar(settings.show_statusbar);
    ui.set_show_image_border(settings.show_image_border);
    ui.set_show_sidebar(settings.show_sidebar);
    // (At the start it is simply there.)
    ui.set_sidebar_slides_in(settings.show_sidebar);
    strip::connect(&ui, &settings);
    tree::connect(&ui, &settings);
    ui.set_show_hud_position(settings.hud_position);
    // Qt's wheel step in a scroll area is small compared with a web page.
    ui.set_sidebar_wheel_factor(if cfg!(target_os = "linux") { 3.75 } else { 1.0 });
    ui.set_show_hud_date(settings.hud_date);
    let wallpaper_modes = crate::wallpaper::modes(crate::wallpaper::desktop());
    let flags: Vec<bool> = crate::wallpaper::ALL_MODES.iter().map(|m| wallpaper_modes.contains(m)).collect();
    ui.set_wallpaper_modes(ModelRc::new(VecModel::from(flags)));
    crate::screenshot::use_settings(&settings.screenshot);
    ui.set_screenshot_wait(settings.screenshot.delay_s as i32);
    ui.set_screenshot_area_enabled(crate::screenshot::area_available(
        crate::platform::detect().name() == "linux-kde",
    ));
    let fit_window_to_images = settings.window_mode == WindowMode::FitImage;
    let window_cache = settings.window_cache;

    // Two loader threads: one decodes the image the user waits for, the other the neighbours.
    let budget = u64::from(settings.prefetch_mb) * 1024 * 1024;
    let prefetch = Prefetcher::new(budget, 2, || {
        // Called on a worker thread: hand over to the UI thread. Fails only when the window is gone.
        let _ = slint::invoke_from_event_loop(handle_prefetch_events);
    });

    WINDOW.with(|cell| *cell.borrow_mut() = Some(ui.as_weak()));
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(AppState {
            settings,
            folder: None,
            prefetch,
            shown: None,
            view: None,
            fit_mode: FitMode::Window,
            before_panel: None,
            waiting: None,
            pan_buffer: None,
            draw_after_resize: false,
            placed_at: Instant::now(),
            was_large: false,
            requested_at: Instant::now(),
            selection: None,
            shape: Shape::default(),
            way: Vec::new(),
            changing: None,
            press: None,
            pointer: None,
            wheel_sum: 0.0,
            wheel_time: Instant::now(),
            picker_color: None,
            picker_frozen: false,
            zoom_label: String::new(),
            info_path: None,
            gps: None,
            gps_for: None,
            work_area: None,
            edit: None,
            guard: UnsavedGuard::default(),
            asking: None,
            after_save: None,
            pending_save: None,
            pending_shot: None,
            adjust_thumb: None,
            overlay: None,
            effect: None,
            effect_sidebar: false,
            draw: None,
            straighten: None,
            clear: None,
            tone: tone::ToneEdit::default(),
            lens: lens::Lens::default(),
            vector: vector::Vector::default(),
            player: None,
            compare: None,
            pdf: None,
            next_pdf: 0,
            video: None,
            running: video::Running::default(),
            develop: None,
            next_develop: 0,
            developed: None,
            pdf_passwords: std::collections::HashMap::new(),
            last_text_form: None,
            keep_view: None,
            saving: None,
            platform: crate::platform::detect(),
            clipboard: Clipboard::new(),
        })
    });

    // The close button of the window: ask first if there are unsaved changes.
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        let Some(ui) = weak.upgrade() else { return slint::CloseRequestResponse::HideWindow };
        if is_saving() || batch_blocks_closing(&ui) || !hex_window::may_quit(&ui) {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        draw::accept(&ui);
        if with_state(|st| st.is_dirty()) {
            guarded(&ui, AfterAsk::Close);
            slint::CloseRequestResponse::KeepWindowShown
        } else {
            let _ = slint::quit_event_loop();
            slint::CloseRequestResponse::HideWindow
        }
    });
    if fit_window_to_images {
        let (area, scale) = find_work_area(&ui, window_cache.as_ref());
        if timing() {
            log_timing(&format!(
                "work area: {:?} scale {scale}",
                area.map(|a| (a.x, a.y, a.w, a.h, a.frame_w, a.frame_h, a.exact))
            ));
        }
        with_state(|st| st.work_area = area);
        if let (Some(area), Some(path)) = (&area, &initial) {
            let least = with_state(|st| st.settings.least_canvas.map(f64::from).into());
            presize_window(&ui, path, area, scale, window_cache.as_ref(), least);
        }
    }
    if timing() {
        with_state(|st| log_timing(&format!("platform: {}", st.platform.name())));
    }

    ui.set_start_page(true);
    set_status_message(&ui, tr(&ui).invoke_no_image());
    connect_callbacks(&ui);
    bars::refresh(&ui);
    with_state(|st| {
        filetypes::choose(&st.settings.types_off, &st.settings.types_on, &st.settings.types_more);
        show_canvas_color(&ui, st.settings.canvas_color);
    });
    let (transparency, theme, skinned) =
        with_state(|st| (st.settings.transparency, st.settings.theme, !st.settings.skin.is_empty()));
    set_transparency(&ui, transparency);
    if theme != ThemeChoice::System || skinned {
        set_theme(&ui, theme);
    }
    // Also with the theme of the system, where nothing has to be set.
    crate::theme::see_through_menus(with_state(|st| st.settings.see_through_menus));

    if timing() {
        let mut first = true;
        let notifier = ui.window().set_rendering_notifier(move |state, _| {
            if first && matches!(state, slint::RenderingState::AfterRendering) {
                first = false;
                log_timing(&format!("first frame {} ms after main()", started.elapsed().as_millis()));
            }
        });
        if notifier.is_err() {
            // Not every backend reports frames (Qt does not): measure when the event loop runs instead.
            slint::Timer::single_shot(Duration::ZERO, move || {
                log_timing(&format!("window up {} ms after main()", started.elapsed().as_millis()));
            });
        }
    }

    if let Some(path) = initial {
        open_path(&ui, &path);
    }
    // --screenshot: taken before the window appears (so it is not on the picture).
    if let StartTask::Picture(picture) = &task {
        show_untitled(&ui, picture.clone());
    }
    if let StartTask::Screenshot(Some((mode, delay))) = task {
        std::thread::sleep(Duration::from_secs(u64::from(delay)));
        let kde = with_state(|st| st.platform.name() == "linux-kde");
        set_area_texts(&ui);
        handle_shot(&ui, crate::screenshot::capture(mode, kde));
    }
    // Single instance: later starts hand their file over (after asking about unsaved changes).
    if let Some(listener) = listener {
        listener.serve(|start| {
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade))
                else {
                    return;
                };
                standby::end(&ui);
                if let Some(passwords) = start.passwords {
                    sealed::handed(&ui, &passwords);
                }
                if let Some(path) = start.file {
                    if !is_saving() {
                        guarded(&ui, AfterAsk::Open(path));
                    }
                }
            });
        });
    }

    // The event loop ends with the main window (quit_event_loop), not with whichever window was hidden last.
    ui.show()?;
    if fit_window_to_images && !wayland_session() {
        // A position given before the window existed may be ignored (Windows): place it once more now.
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(ui) = weak.upgrade() {
                with_state(|st| place_window_for_image(&ui, st, true));
            }
        });
    }
    let _ = std::thread::Builder::new().name("integration".into()).spawn(|| {
        crate::integrate::follow_update();
        crate::update::clean_up();
    });
    if matches!(task, StartTask::StandBy) {
        standby::start(&ui);
    }
    slint::run_event_loop_until_quit()?;
    // Normally none is running any more (closing is refused then); never cut off a file in work.
    batch_window::stop_and_wait();
    animation_window::stop_and_wait();
    video::end();
    plugins::end();
    series::stop_and_wait();
    standby::stop_and_wait();
    if let Some(job) = WALLPAPER_JOB.with(|job| job.borrow_mut().take()) {
        let _ = job.join();
    }
    let _ = ui.hide();

    if let Some(state) = STATE.with(|cell| cell.borrow_mut().take()) {
        if let Err(err) = state.settings.save() {
            eprintln!("exoimageviewer: could not save the settings: {err:#}");
        }
    }
    Ok(())
}

fn tr(ui: &MainWindow) -> Tr<'_> {
    ui.global::<Tr>()
}

/// Wraps an action so the closure only holds a weak reference to the window (no reference cycle). Actions wait
/// while a save runs (they could change or leave the image being saved).
fn action(ui: &MainWindow, f: impl Fn(&MainWindow) + 'static) -> impl Fn() + 'static {
    let weak = ui.as_weak();
    move || {
        if let Some(ui) = weak.upgrade() {
            if !is_saving() {
                f(&ui);
            }
        }
    }
}

/// Like `action`, for everything that changes or leaves the image: does nothing while a question, dialog or panel is
/// open (it would work on the image behind it).
fn when_free(ui: &MainWindow, f: impl Fn(&MainWindow) + 'static) -> impl Fn() + 'static {
    action(ui, move |ui| {
        if !ui.get_modal() {
            f(ui);
        }
    })
}

fn connect_callbacks(ui: &MainWindow) {
    ui.on_quit(action(ui, |ui| guarded(ui, AfterAsk::Close)));
    ui.on_open_file(when_free(ui, open_dialog));
    ui.on_go_first(when_free(ui, |ui| guarded(ui, AfterAsk::First)));
    ui.on_go_last(when_free(ui, |ui| guarded(ui, AfterAsk::Last)));
    ui.on_refresh(when_free(ui, |ui| guarded(ui, AfterAsk::Refresh)));

    // Editing (task 7).
    let weak = ui.as_weak();
    ui.on_edit_op(move |name| {
        if is_saving() {
            return;
        }
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_modal() {
            return;
        }
        let op = match name.as_str() {
            // Darker and lighter are the brightness of the "Adjust" tab.
            "filter-darken" => return tone::brighter(&ui, -10),
            "filter-lighten" => return tone::brighter(&ui, 10),
            "filter-grayscale" => Some(EditOp::Filter(Filter::Grayscale)),
            "filter-sepia" => Some(EditOp::Filter(Filter::Sepia)),
            "filter-invert" => Some(EditOp::Filter(Filter::Invert)),
            "rotate-left" => Some(EditOp::Rotate270),
            "rotate-right" => Some(EditOp::Rotate90),
            "flip-h" => Some(EditOp::FlipH),
            "flip-v" => Some(EditOp::FlipV),
            "crop" => return crop(&ui),
            _ => None,
        };
        if let Some(op) = op {
            edit(&ui, |history| history.push(op));
        }
    });
    let weak = ui.as_weak();
    ui.on_selection_typed(move |to| {
        let Some(ui) = weak.upgrade() else { return };
        if is_saving() {
            return;
        }
        with_state(|st| {
            let Some((w, h)) = st.current_image().map(|img| (img.width(), img.height())) else { return };
            if st.selection.is_some() {
                st.selection = Some(typed_selection([to.x, to.y, to.w, to.h], w, h));
                redraw(&ui, st);
            }
        });
    });
    let weak = ui.as_weak();
    ui.on_shape_chosen(move |number| {
        if let Some(ui) = weak.upgrade() {
            // (-1: the next one, for the button.)
            let next = (ui.get_selection_shape() + 1) % ShapeKind::ALL.len() as i32;
            choose_shape(&ui, if number < 0 { next } else { number });
        }
    });
    ui.set_selection_shape(with_state(|st| st.settings.selection_shape.number()));
    ui.on_select_subject(when_free(ui, subject::select));
    ui.on_undo(when_free(ui, tone::undo));
    ui.on_redo(when_free(ui, tone::redo));
    ui.on_open_resize(when_free(ui, |ui| {
        let size = with_state(|st| st.current_image().map(|img| (img.width(), img.height())));
        if let Some((w, h)) = size {
            ui.set_orig_w(w as i32);
            ui.set_orig_h(h as i32);
            ui.set_new_w(w as i32);
            ui.set_new_h(h as i32);
            ui.set_resize_open(true);
        }
    }));
    let weak = ui.as_weak();
    ui.on_resize_accepted(move |w, h| {
        if is_saving() {
            return;
        }
        let Some(ui) = weak.upgrade() else { return };
        let (w, h) = (w.max(1) as u32, h.max(1) as u32);
        // More would not fit into the memory, and could not be opened again.
        if u64::from(w) * u64::from(h) > crate::image_io::MAX_PIXELS {
            ui.set_info_text(tr(&ui).invoke_too_large(w as i32, h as i32));
            return;
        }
        let op = EditOp::Resize { w, h };
        edit(&ui, |history| history.push(op));
    });
    connect_edit_dialogs(ui);
    connect_enhance(ui);
    effects::connect(ui);
    draw::connect(ui);
    straighten::connect(ui);
    clear::connect(ui);
    tone::connect(ui);
    lens::connect(ui);
    compare::connect(ui);
    pdf::connect(ui);
    video::connect(ui);
    plugins::connect(ui);
    develop::connect(ui);
    redeye::connect(ui);
    player::connect(ui);
    print_window::connect(ui);
    series::connect(ui);
    standby::connect(ui);
    notes::connect(ui);
    details::connect(ui);
    assistant::connect(ui);
    about::connect(ui);
    hex_window::connect(ui);
    secret::connect(ui);
    sealed::connect(ui);
    editors::connect(ui);
    ui.on_open_batch(when_free(ui, |_| batch_window::open()));
    ui.on_open_animation(when_free(ui, |_| animation_window::open()));
    ui.on_copy_gps(action(ui, copy_gps));
    let weak = ui.as_weak();
    ui.on_set_wallpaper(move |index| {
        if let Some(ui) = weak.upgrade() {
            if !is_saving() {
                set_wallpaper(&ui, index);
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_ask_answer(move |answer| {
        if let Some(ui) = weak.upgrade() {
            ask_answered(&ui, answer);
        }
    });
    ui.on_save(when_free(ui, save));
    ui.on_save_as(when_free(ui, |ui| {
        if ui.get_video_open() {
            video::save_frame(ui);
        } else if ui.get_pdf_open() {
            pdf::open_save(ui);
        } else {
            save_as(ui);
        }
    }));
    ui.on_document_text(action(ui, |ui| pdf::read_text(ui, pdf::Part::Page, false)));
    ui.on_document_text_all(action(ui, |ui| pdf::read_text(ui, pdf::Part::Whole, false)));
    ui.on_copy_image(action(ui, |ui| {
        if ui.get_video_open() {
            video::copy_frame(ui);
        } else if ui.get_pdf_open() {
            pdf::copy_page(ui);
        } else {
            copy_image(ui);
        }
    }));
    ui.on_paste_image(action(ui, |ui| {
        if ui.get_draw_open() {
            draw::paste(ui);
        } else if !ui.get_modal() {
            guarded(ui, AfterAsk::Paste);
        }
    }));
    let weak = ui.as_weak();
    ui.on_screenshot(move |mode| {
        let Some(ui) = weak.upgrade() else { return };
        if is_saving() || ui.get_modal() {
            return;
        }
        let mode = shot_mode(mode);
        if matches!(mode, ShotMode::Fixed(_)) && rectangle_missing(&ui) {
            return;
        }
        let delay =
            if ui.get_screenshot_delay() { with_state(|st| st.settings.screenshot.delay_s) } else { 0 };
        take_screenshot(&ui, mode, delay);
    });
    ui.on_trash_current(when_free(ui, trash_current));
    ui.on_open_rename(when_free(ui, |ui| guarded(ui, AfterAsk::Rename)));
    let weak = ui.as_weak();
    ui.on_rename_accepted(move |name| {
        if is_saving() {
            return;
        }
        if let Some(ui) = weak.upgrade() {
            rename_accepted(&ui, &name);
        }
    });
    let weak = ui.as_weak();
    ui.on_favorite(move |slot, move_it| {
        if is_saving() {
            return;
        }
        if let Some(ui) = weak.upgrade() {
            let slot = slot.clamp(0, 9) as usize;
            if ui.get_modal() {
                return;
            }
            // A move leaves the image: unsaved changes are asked about first.
            if move_it {
                guarded(&ui, AfterAsk::MoveTo(slot));
            } else {
                favorite(&ui, slot, CopyMode::Copy);
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_info_value_copied(move |value| {
        if let Some(ui) = weak.upgrade() {
            ui.set_info_note(tr(&ui).invoke_value_copied(value));
        }
    });
    ui.on_copy_info(action(ui, copy_info));
    ui.on_load_map(action(ui, load_map));
    let weak = ui.as_weak();
    ui.on_open_map(move |service| {
        if let Some(ui) = weak.upgrade() {
            open_map(&ui, &service);
        }
    });
    let weak = ui.as_weak();
    ui.on_save_options_answer(move |ok| {
        if let Some(ui) = weak.upgrade() {
            save_options_answer(&ui, ok);
        }
    });
    ui.on_fit_window(action(ui, fit_all));
    ui.on_fit_width(action(ui, |ui| {
        if !pdf::zoom(ui, pdf::Zoom::Fit(crate::pdf::Fit::Width)) {
            change_view(ui, FitMode::Width, ViewState::fit_width);
        }
    }));
    ui.on_actual_size(action(ui, |ui| {
        if !pdf::zoom(ui, pdf::Zoom::To(1.0)) {
            change_view(ui, FitMode::Free, ViewState::actual_size);
        }
    }));
    // Ctrl+H: 100%, and once more: the whole image again.
    ui.on_actual_size_or_fit(action(ui, |ui| {
        if pdf::zoom(ui, pdf::Zoom::FullOrPage) {
            return;
        }
        let at_full = with_state(|st| st.view.as_ref().is_some_and(|v| (v.zoom - 1.0).abs() < 1e-6));
        if at_full {
            fit_all(ui);
        } else {
            change_view(ui, FitMode::Free, ViewState::actual_size);
        }
    }));
    let weak = ui.as_weak();
    ui.on_transparency_chosen(move |index| {
        if let (Some(ui), Some(choice)) = (weak.upgrade(), TRANSPARENCIES.get(index.max(0) as usize)) {
            set_transparency(&ui, *choice);
        }
    });
    let weak = ui.as_weak();
    ui.on_theme_chosen(move |index| {
        if let (Some(ui), Some(choice)) = (weak.upgrade(), THEMES.get(index.max(0) as usize)) {
            set_theme(&ui, *choice);
        }
    });
    ui.on_toggle_fullscreen(action(ui, toggle_fullscreen));
    let weak = ui.as_weak();
    ui.on_pointer_left(action(ui, |ui| {
        with_state(|st| {
            st.pointer = None;
            lens::refresh(ui, st);
        })
    }));
    let panel_weak = ui.as_weak();
    ui.on_panel_toggled(move |open| {
        if let Some(ui) = panel_weak.upgrade() {
            panel_toggled(&ui, open);
        }
    });
    ui.on_canvas_resized(move || {
        let Some(ui) = weak.upgrade() else { return };
        let ui = &ui;
        toolbar::update(ui);
        // The user maximised the window: its size is the current work area (another screen, another panel).
        if ui.window().is_maximized() && !ui.window().is_fullscreen() {
            remember_work_area(ui);
        }
        let large = ui.window().is_maximized() || ui.window().is_fullscreen();
        let left = with_state(|st| {
            redraw(ui, st);
            std::mem::replace(&mut st.was_large, large) && !large
        });
        // Back from full screen or maximised: another image, or another monitor, may need another size.
        if left {
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(1), move || {
                if let Some(ui) = weak.upgrade() {
                    with_state(|st| fit_window_to_image(&ui, st));
                }
            });
        }
    });
    // Esc, one thing per press: what is open on top, then colour picker off, then selection off, then quit (setting
    // `escape_quits`). Leaving full screen is handled in main.slint before this is called.
    ui.on_escape(action(ui, |ui| {
        if close_top(ui) || plugins::cancel() {
            return;
        }
        if ui.get_picker_mode() {
            set_picker(ui, false);
            return;
        }
        let quit = with_state(|st| {
            if st.selection.take().is_some() {
                redraw(ui, st);
                false
            } else {
                st.settings.escape_quits
            }
        });
        if quit {
            guarded(ui, AfterAsk::Close);
        }
    }));
    // main.slint already switched `picker-mode`; open or close the colour window to match.
    ui.on_picker_toggled(action(ui, |ui| set_picker(ui, ui.get_picker_mode())));
    ui.on_menubar_toggled(action(ui, |ui| {
        with_state(|st| st.settings.show_menubar = ui.get_show_menubar());
        bars::refresh(ui);
    }));
    bars::connect(ui);
    ui.on_sidebar_toggled(action(ui, |ui| {
        with_state(|st| st.effect_sidebar = false);
        effects::close(ui);
        with_state(|st| {
            st.settings.show_sidebar = ui.get_show_sidebar();
            ui.set_sidebar_tab(0);
            st.info_path = None; // fill the panel again
            redraw(ui, st);
        });
        bars::refresh(ui);
    }));
    ui.on_hud_toggled(action(ui, |ui| {
        with_state(|st| {
            st.settings.hud_position = ui.get_show_hud_position();
            st.settings.hud_date = ui.get_show_hud_date();
        })
    }));
    ui.on_ui_toggled(action(ui, |ui| {
        with_state(|st| {
            st.settings.show_toolbar = ui.get_show_toolbar();
            st.settings.show_statusbar = ui.get_show_statusbar();
            st.settings.show_image_border = ui.get_show_image_border();
            update_overlay(ui, st);
        });
        bars::refresh(ui);
    }));
    ui.on_open_browser(action(ui, open_browser));
    ui.on_open_settings(when_free(ui, open_settings));

    // The keys 1 to 9: 100 % to 900 %; 0: the whole image.
    let weak = ui.as_weak();
    ui.on_zoom_digit(move |digit| {
        let Some(ui) = weak.upgrade() else { return };
        if digit <= 0 {
            fit_all(&ui);
        } else if !pdf::zoom(&ui, pdf::Zoom::To(f64::from(digit))) {
            change_view(&ui, FitMode::Free, |view| {
                view.zoom_at(view.view_w / 2.0, view.view_h / 2.0, f64::from(digit))
            });
        }
    });
    let weak = ui.as_weak();
    ui.on_zoom_entered(move |text| {
        let Some(ui) = weak.upgrade() else { return };
        if let Some(percent) = parse_zoom_percent(&text) {
            if !pdf::zoom(&ui, pdf::Zoom::To(percent / 100.0)) {
                change_view(&ui, FitMode::Free, |view| {
                    view.zoom_at(view.view_w / 2.0, view.view_h / 2.0, percent / 100.0)
                });
            }
        }
        // Always write the field again: after a wrong input it shows the real zoom.
        with_state(|st| {
            st.zoom_label.clear();
            update_zoom_field(&ui, st);
        });
    });

    ui.on_zoom_slid({
        let weak = ui.as_weak();
        move |place| {
            let Some(ui) = weak.upgrade() else { return };
            let zoom = zoom_of_place(place);
            if !pdf::zoom(&ui, pdf::Zoom::To(zoom)) {
                change_view(&ui, FitMode::Free, |view| {
                    view.zoom_at(view.view_w / 2.0, view.view_h / 2.0, zoom)
                });
            }
        }
    });

    let weak = ui.as_weak();
    ui.on_navigate(move |delta| {
        if is_saving() {
            return;
        }
        if let Some(ui) = weak.upgrade() {
            if !ui.get_modal() {
                guarded(&ui, if delta > 0 { AfterAsk::Next } else { AfterAsk::Prev });
            }
        }
    });

    let weak = ui.as_weak();
    ui.on_zoom_center(move |steps| {
        if let Some(ui) = weak.upgrade() {
            if !pdf::zoom(&ui, pdf::Zoom::Steps(steps)) {
                change_view(&ui, FitMode::Free, |view| {
                    view.zoom_step(view.view_w / 2.0, view.view_h / 2.0, steps)
                });
            }
        }
    });

    let weak = ui.as_weak();
    ui.on_wheel(move |delta, ctrl, shift, x, y| {
        if let Some(ui) = weak.upgrade() {
            wheel(&ui, delta, ctrl, shift, x, y);
        }
    });

    let weak = ui.as_weak();
    ui.on_pointer_moved(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            // Wayland: on a monitor with another scale the window keeps its size, nothing else tells of it.
            if place::tell_scale(&ui) {
                with_state(|st| redraw(&ui, st));
            }
            pointer_moved(&ui, x, y);
            with_state(|st| lens::refresh(&ui, st));
        }
    });

    let weak = ui.as_weak();
    ui.on_pointer_down(move |button, x, y| {
        if let Some(ui) = weak.upgrade() {
            pointer_down(&ui, button, x, y);
        }
    });

    let weak = ui.as_weak();
    ui.on_pointer_up(move |button, x, y| {
        if let Some(ui) = weak.upgrade() {
            pointer_up(&ui, button, x, y);
        }
    });

    let weak = ui.as_weak();
    ui.on_data_dropped(move |data: slint::DataTransfer| {
        if is_saving() {
            return;
        }
        let Some(ui) = weak.upgrade() else { return };
        // While drawing: they are laid on the image.
        if ui.get_draw_open() {
            let files: Vec<PathBuf> =
                data.file_paths().map(|paths| paths.map(|p| p.to_path_buf()).collect()).unwrap_or_default();
            if !files.is_empty() {
                draw::insert_files(&ui, &files);
            }
            return;
        }
        // Several files dropped: the first one is opened, the folder list gives the others.
        if let Some(first) = data.file_paths().ok().and_then(|paths| paths.into_iter().next()) {
            guarded(&ui, AfterAsk::Open(Path::new(&first).to_path_buf()));
        }
    });

    let weak = ui.as_weak();
    ui.on_always_on_top_toggled(move |checked| {
        let Some(ui) = weak.upgrade() else { return };
        // The window's `always-on-top` follows the checkbox by itself (X11, Windows, macOS).
        // Wayland does not let a program raise itself: undo the tick and tell how to do it by hand.
        if checked && wayland_session() {
            ui.set_always_on_top_checked(false);
            ui.set_info_text(tr(&ui).invoke_always_on_top_wayland());
        }
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Opening, loading, paging

/// The endings for the open dialog.
fn openable() -> Vec<String> {
    let mut endings = filetypes::endings(&[Kind::Image, Kind::Raw]);
    endings.extend(crate::documents::endings());
    endings.extend(crate::video::playable());
    endings
}

/// The same for the dialogs that take only images.
fn image_endings() -> Vec<String> {
    filetypes::endings(&[Kind::Image, Kind::Raw])
}

fn open_dialog(ui: &MainWindow) {
    let start_dir = with_state(|st| {
        st.folder.as_ref().and_then(|f| f.current()).and_then(Path::parent).map(Path::to_path_buf)
    });
    let t = tr(ui);
    let mut dialog = dialogs::file_dialog()
        .set_title(t.invoke_open_title().as_str())
        .add_filter(t.invoke_images_filter().as_str(), &openable())
        .add_filter(t.invoke_all_files_filter().as_str(), &["*"]);
    if let Some(dir) = start_dir {
        dialog = dialog.set_directory(dir);
    }
    // Blocks until the dialog is closed (no state is borrowed meanwhile).
    if let Some(path) = dialog.pick_file() {
        guarded(ui, AfterAsk::Open(path));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Editing and the unsaved-changes question (task 7)

/// Closes the topmost message, question, dialog or panel as its "Cancel" would. False: nothing was open.
fn close_top(ui: &MainWindow) -> bool {
    if !ui.get_modal() {
        return false;
    }
    if !ui.get_info_text().is_empty() {
        ui.set_info_text(SharedString::new());
    } else if ui.get_ask_open() {
        ui.set_ask_open(false);
        ask_answered(ui, 0);
    } else if ui.get_save_options_open() {
        ui.set_save_options_open(false);
        save_options_answer(ui, false);
    } else if ui.get_effect_open() {
        effects::close(ui);
    } else if ui.get_draw_open() {
        draw::escape(ui);
    } else if ui.get_clear_busy() {
        plugins::cancel();
    } else {
        close_dialogs(ui);
    }
    // The field that had the keyboard is gone.
    ui.invoke_focus_canvas();
    true
}

/// Closes the dialogs and panels without taking anything over.
fn close_dialogs(ui: &MainWindow) {
    ui.set_rename_open(false);
    ui.set_resize_open(false);
    ui.set_rotate_open(false);
    ui.set_enhance_open(false);
    ui.set_overlay_open(false);
    print_window::close(ui);
    ui.set_about_open(false);
    ui.set_series_open(false);
    ui.set_pdf_password_open(false);
    ui.set_pdf_save_open(false);
    ui.set_redeye_open(false);
    effects::close(ui);
    develop::close(ui);
    draw::discard(ui);
    straighten::close(ui);
    clear::close(ui);
    compare::close(ui);
    with_state(|st| {
        st.adjust_thumb = None;
        st.overlay = None;
    });
}

/// Runs `action` now, or asks first when there are unsaved edits (the action then waits for the answer).
fn guarded(ui: &MainWindow, action: AfterAsk) {
    if notes::keep_open(ui) || details::keep_open(ui) {
        return;
    }
    if action == AfterAsk::Close {
        if !hex_window::may_quit(ui) {
            return;
        }
        // An open drawing is not lost: it counts as a change of the image.
        draw::accept(ui);
        // The question has to be seen, not a dialog above it.
        close_dialogs(ui);
    } else if ui.get_dialog_open() {
        // No other image while a dialog works on this one.
        return;
    }
    let decision = with_state(|st| {
        let dirty = st.is_dirty();
        st.guard.request(dirty, action)
    });
    match decision {
        Decision::Proceed(action) => run_action(ui, action),
        Decision::Ask => with_state(|st| ask(ui, st, Asking::Unsaved)),
        Decision::Ignore => {}
    }
}

/// The program cannot end while a batch runs: says so and shows the batch window (it has the stop button).
fn batch_blocks_closing(ui: &MainWindow) -> bool {
    let running = batch_window::is_running();
    if running {
        ui.set_info_text(tr(ui).invoke_batch_running());
        batch_window::open();
    } else if animation_window::is_running() {
        ui.set_info_text(tr(ui).invoke_animation_running());
        animation_window::open();
        return true;
    }
    running
}

/// Opens the question panel.
fn ask(ui: &MainWindow, st: &mut AppState, asking: Asking) {
    // Replaces an open question about unsaved changes: what waited for its answer is dropped. Otherwise the guard
    // would wait for ever and refuse every image change.
    if matches!(st.asking, Some(Asking::Unsaved)) {
        st.guard.answer();
    }
    let t = tr(ui);
    let (text, buttons) = match &asking {
        Asking::Exists { target, .. } => (
            t.invoke_exists_question(file_name(target).into()),
            vec![t.invoke_button_cancel(), t.invoke_button_new_name(), t.invoke_button_overwrite()],
        ),
        Asking::Unsaved => (
            t.invoke_unsaved_question(),
            vec![t.invoke_button_cancel(), t.invoke_button_discard(), t.invoke_button_save()],
        ),
        Asking::Overwrite(path) => (
            t.invoke_overwrite_question(file_name(path).into()),
            vec![t.invoke_button_cancel(), t.invoke_button_overwrite()],
        ),
        Asking::DropDrawing => (
            t.invoke_drop_drawing_question(),
            vec![
                t.invoke_button_keep_drawing(),
                t.invoke_button_drop_drawing(),
                t.invoke_button_apply_drawing(),
            ],
        ),
        Asking::Changed(path) => (
            t.invoke_changed_question(file_name(path).into()),
            vec![t.invoke_button_keep_changes(), t.invoke_button_load_again()],
        ),
        Asking::Clean { path, clean } => (
            t.invoke_clean_question(file_name(path).into(), *clean == crate::image_io::Clean::All),
            vec![t.invoke_button_cancel(), t.invoke_button_clean(*clean == crate::image_io::Clean::All)],
        ),
        Asking::Align { mcu_w, mcu_h, .. } => {
            let quality = i32::from(st.settings.jpeg_quality);
            (
                t.invoke_align_question(*mcu_w as i32, *mcu_h as i32),
                vec![t.invoke_button_cancel(), t.invoke_button_reencode(quality), t.invoke_button_align()],
            )
        }
    };
    ui.set_ask_text(text);
    ui.set_ask_buttons(ModelRc::new(VecModel::from(buttons)));
    ui.set_ask_open(true);
    st.asking = Some(asking);
}

/// A button of the question panel was pressed (`answer` = its index, 0 is always Cancel).
fn ask_answered(ui: &MainWindow, answer: i32) {
    let asking = with_state(|st| st.asking.take());
    match (asking, answer) {
        (Some(Asking::Unsaved), 1) => {
            // Discard: back to the unchanged image, then do what the user wanted.
            let waiting = with_state(|st| {
                st.edit = None;
                tone::reset(ui, st);
                rebuild_view_after_edit(ui, st);
                st.guard.answer()
            });
            if let Some(action) = waiting {
                run_action(ui, action);
            }
        }
        (Some(Asking::Unsaved), 2) => {
            // Save, then do what the user wanted (no overwrite question: "Save" was the answer).
            let target = with_state(|st| {
                st.after_save = st.guard.answer();
                st.shown.as_ref().map(|s| s.loaded.path.clone())
            });
            match target.filter(|path| crate::sealed::can_save_over(path)) {
                Some(path) => start_save(ui, path, SaveMode::Ask),
                None => save_as(ui),
            }
        }
        (Some(Asking::Unsaved), _) => {
            with_state(|st| st.guard.answer());
        }
        (Some(Asking::Exists { src, target, mode }), 1) => {
            finish_transfer(ui, &src, &unique_name(&target), mode)
        }
        (Some(Asking::Exists { src, target, mode }), 2) => finish_transfer(ui, &src, &target, mode),
        (Some(Asking::Overwrite(target)), 1) => start_save(ui, target, SaveMode::Ask),
        (Some(Asking::DropDrawing), 1) => draw::discard(ui),
        (Some(Asking::DropDrawing), 2) => draw::accept(ui),
        (Some(Asking::Clean { path, clean }), 1) => details::clean(ui, &path, clean),
        (Some(Asking::Changed(path)), 1) => editors::load_again(ui, &path),
        (Some(Asking::Align { target, .. }), 1) => start_save(ui, target, SaveMode::Reencode),
        (Some(Asking::Align { target, .. }), 2) => start_save(ui, target, SaveMode::Align),
        _ => with_state(|st| st.after_save = None), // cancelled
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Saving (task 8)

/// Ctrl+S: over the original file, after a question; where that is not possible: "Save as".
fn save(ui: &MainWindow) {
    let target = with_state(|st| {
        if !st.is_dirty() {
            return None;
        }
        st.shown.as_ref().map(|s| s.loaded.path.clone())
    });
    let Some(target) = target else { return };
    if !crate::sealed::can_save_over(&target) {
        save_as(ui);
        return;
    }
    with_state(|st| ask(ui, st, Asking::Overwrite(target)));
}

/// Ctrl+Shift+S: the system's save dialog (it asks itself before overwriting); the format from the extension.
fn save_as(ui: &MainWindow) {
    tone::settle(ui);
    // Of an animation the frame on the screen is saved.
    player::stop(ui);
    let source = with_state(|st| st.shown.as_ref().map(|s| s.loaded.path.clone()));
    let Some(source) = source else { return };
    let t = tr(ui);
    let inside = crate::sealed::name_inside(&source);
    let (sealed, source) = (inside.is_some(), inside.unwrap_or(source));
    // A drawing or a file with layers is saved as PNG (lossless, transparent), a JPEG XL or HEIC image as JPEG, both under a new name.
    let source = match special_format(&source) {
        Ok(Some(FileFormat::Svg | FileFormat::Layered(_))) => source.with_extension("png"),
        Ok(Some(_)) => source.with_extension("jpg"),
        _ => source,
    };
    let source = match with_state(|st| player::frame_number(st)) {
        Some(number) => {
            let name = source.file_stem().unwrap_or_default().to_string_lossy();
            source.with_file_name(format!("{name}-{number:03}.png"))
        }
        None => source,
    };
    let filters: [(&str, &[&str]); 6] = [
        ("JPEG", &["jpg", "jpeg"]),
        ("PNG", &["png"]),
        ("WebP", &["webp"]),
        ("BMP", &["bmp"]),
        ("TIFF", &["tif", "tiff"]),
        ("ICO", &["ico"]),
    ];
    let ask = with_state(|st| st.settings.ask_save_options);

    // Linux: the system's save dialog through the portal, with the options as drop-down lists in it.
    let choices = if ask { with_state(|st| save_choices(ui, &st.settings)) } else { Vec::new() };
    let title = if sealed { t.invoke_save_unsealed_title() } else { t.invoke_save_as_title() };
    match crate::portal::save_file(&title, &file_name(&source), source.parent(), &filters, &choices) {
        Ok(None) => {
            with_state(|st| st.after_save = None);
            return;
        }
        Ok(Some(answer)) => {
            with_state(|st| apply_save_choices(&mut st.settings, &answer.choices));
            let mut target = answer.path;
            if target.extension().is_none() {
                target.set_extension("jpg");
            }
            if format_for_path(&target).is_none() {
                with_state(|st| st.after_save = None);
                ui.set_info_text(t.invoke_cannot_save_format());
                return;
            }
            start_save(ui, target, SaveMode::Ask);
            return;
        }
        Err(()) => {} // no portal: rfd and the options panel below
    }

    let mut dialog = dialogs::file_dialog().set_title(title.as_str()).set_file_name(file_name(&source));
    for (name, extensions) in filters {
        dialog = dialog.add_filter(name, extensions);
    }
    if let Some(dir) = source.parent() {
        dialog = dialog.set_directory(dir);
    }
    let Some(mut target) = dialog.save_file() else {
        with_state(|st| st.after_save = None);
        return;
    };
    if target.extension().is_none() {
        target.set_extension("jpg");
    }
    let Some(format) = format_for_path(&target) else {
        with_state(|st| st.after_save = None);
        ui.set_info_text(t.invoke_cannot_save_format());
        return;
    };
    // BMP / TIFF have no options; and the user may have chosen to always use the values from the settings.
    let has_options =
        matches!(format, image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP);
    if !has_options || !with_state(|st| st.settings.ask_save_options) {
        start_save(ui, target, SaveMode::Ask);
        return;
    }
    // The options panel for the format, pre-filled from the settings; it continues in save_options_answer.
    with_state(|st| {
        let s = &st.settings;
        ui.set_save_format(
            match format {
                image::ImageFormat::Jpeg => "jpeg",
                image::ImageFormat::Png => "png",
                image::ImageFormat::WebP => "webp",
                _ => "other",
            }
            .into(),
        );
        ui.set_save_file_name(file_name(&target).into());
        ui.set_opt_quality(i32::from(s.jpeg_quality));
        ui.set_opt_png_index(match s.png_compression {
            PngLevel::Fast => 0,
            PngLevel::Default => 1,
            PngLevel::Best => 2,
        });
        ui.set_opt_webp_lossless(s.webp_lossless);
        ui.set_opt_webp_quality(s.webp_quality.round() as i32);
        st.pending_save = Some(target);
    });
    ui.set_save_options_open(true);
}

/// The drop-down lists of the portal save dialog, preselected from the settings.
fn save_choices(ui: &MainWindow, s: &Settings) -> Vec<crate::portal::Choice> {
    let t = tr(ui);
    let label = |key: &str| t.invoke_save_choice_label(key.into()).to_string();
    let mut qualities: Vec<u8> = vec![100, 95, 90, 85, 80, 75, 70, 60, 50];
    if !qualities.contains(&s.jpeg_quality) {
        qualities.push(s.jpeg_quality);
        qualities.sort_unstable_by(|a, b| b.cmp(a));
    }
    let numbers = |values: &[u8]| values.iter().map(|q| (q.to_string(), q.to_string())).collect::<Vec<_>>();
    let webp_default =
        if s.webp_lossless { "lossless".to_string() } else { (s.webp_quality.round() as u8).to_string() };
    let mut webp_values = qualities.clone();
    let webp_quality = s.webp_quality.round() as u8;
    if !webp_values.contains(&webp_quality) {
        webp_values.push(webp_quality);
        webp_values.sort_unstable_by(|a, b| b.cmp(a));
    }
    let mut webp_options = vec![("lossless".to_string(), label("lossless"))];
    webp_options.extend(numbers(&webp_values));
    vec![
        crate::portal::Choice {
            id: "jpeg",
            label: label("jpeg"),
            options: numbers(&qualities),
            default: s.jpeg_quality.to_string(),
        },
        crate::portal::Choice {
            id: "png",
            label: label("png"),
            options: ["fast", "normal", "best"].iter().map(|k| (k.to_string(), label(k))).collect(),
            default: match s.png_compression {
                PngLevel::Fast => "fast",
                PngLevel::Default => "normal",
                PngLevel::Best => "best",
            }
            .to_string(),
        },
        crate::portal::Choice {
            id: "webp",
            label: label("webp"),
            options: webp_options,
            default: webp_default,
        },
    ]
}

/// The values picked in the portal save dialog become the settings (and the next defaults).
fn apply_save_choices(s: &mut Settings, chosen: &[(String, String)]) {
    for (id, value) in chosen {
        match (id.as_str(), value.as_str()) {
            ("jpeg", v) => {
                if let Ok(q) = v.parse::<u8>() {
                    s.jpeg_quality = q.clamp(1, 100);
                }
            }
            ("png", "fast") => s.png_compression = PngLevel::Fast,
            ("png", "best") => s.png_compression = PngLevel::Best,
            ("png", _) => s.png_compression = PngLevel::Default,
            ("webp", "lossless") => s.webp_lossless = true,
            ("webp", v) => {
                if let Ok(q) = v.parse::<f32>() {
                    s.webp_lossless = false;
                    s.webp_quality = q.clamp(0.0, 100.0);
                }
            }
            _ => {}
        }
    }
    if let Err(err) = s.save() {
        eprintln!("exoimageviewer: could not save the settings: {err:#}");
    }
}

/// OK / Cancel in the "Save as" options panel. The chosen values become the new defaults (settings).
fn save_options_answer(ui: &MainWindow, ok: bool) {
    let target = with_state(|st| {
        let target = st.pending_save.take();
        if !ok {
            st.after_save = None;
            return None;
        }
        let s = &mut st.settings;
        s.jpeg_quality = ui.get_opt_quality().clamp(1, 100) as u8;
        s.png_compression = match ui.get_opt_png_index() {
            0 => PngLevel::Fast,
            2 => PngLevel::Best,
            _ => PngLevel::Default,
        };
        s.webp_lossless = ui.get_opt_webp_lossless();
        s.webp_quality = ui.get_opt_webp_quality().clamp(0, 100) as f32;
        if let Err(err) = s.save() {
            eprintln!("exoimageviewer: could not save the settings: {err:#}");
        }
        target
    });
    if let Some(target) = target {
        start_save(ui, target, SaveMode::Ask);
    }
}

/// Everything a save needs, owned, so it runs on a worker thread while the window stays responsive.
struct SaveJob {
    target: PathBuf,
    mode: SaveMode,
    source_path: PathBuf,
    /// The colour profile of the pixels, if they are not sRGB.
    colours: Option<crate::colour::Profile>,
    ops: Vec<EditOp>,
    /// The pixels to encode; None when the lossless JPEG way is tried first (no copy needed then).
    image: Option<image::DynamicImage>,
    options: SaveOptions,
}

/// A save running in the background; the timer shows its progress.
struct RunningSave {
    _timer: slint::Timer,
}

/// Starts a save in the background; the window shows "Saving …" and takes no input until it is done.
fn start_save(ui: &MainWindow, target: PathBuf, mode: SaveMode) {
    tone::settle(ui);
    let job = match with_state(|st| prepare_save(st, &target, mode)) {
        Ok(job) => job,
        Err(result) => return finish_save(ui, target, result),
    };
    let progress = Arc::new(AtomicU8::new(0));
    let reports = job.options.format == image::ImageFormat::Png && job.image.is_some();
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    let shown = Arc::clone(&progress);
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_saving_percent(if reports { i32::from(shown.load(Ordering::Relaxed)) } else { -1 });
        }
    });
    ui.set_saving_name(file_name(&target).into());
    ui.set_saving_percent(if reports { 0 } else { -1 });
    ui.set_saving(true);
    with_state(|st| st.saving = Some(RunningSave { _timer: timer }));
    let spawned = std::thread::Builder::new().name("save".into()).spawn(move || {
        let result = run_save(&job, &progress);
        let target = job.target;
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) {
                finish_save(&ui, target, result);
            }
        });
    });
    if let Err(err) = spawned {
        finish_save(ui, target, SaveResult::Failed(err.to_string()));
    }
}

/// True while a save runs: actions that would change the image or leave it wait.
fn is_saving() -> bool {
    with_state(|st| st.saving.is_some())
}

/// After the save: either does what was waiting (paging, closing) or shows the saved file (read again from disk).
fn finish_save(ui: &MainWindow, target: PathBuf, result: SaveResult) {
    with_state(|st| st.saving = None);
    ui.set_saving(false);
    let t = tr(ui);
    let name: SharedString = file_name(&target).into();
    match result {
        SaveResult::NeedAlign { mcu_w, mcu_h } => {
            with_state(|st| ask(ui, st, Asking::Align { target, mcu_w, mcu_h }))
        }
        SaveResult::Failed(reason) => {
            with_state(|st| st.after_save = None);
            ui.set_info_text(t.invoke_save_failed(name, reason.into()));
        }
        // The lossless way was not possible after all: save again with re-encoding.
        SaveResult::Reencode => start_save(ui, target, SaveMode::Reencode),
        SaveResult::Done { lossless } => {
            ui.set_info_note(t.invoke_saved_note(name, lossless));
            editors::saved(&target);
            let then = with_state(|st| {
                if let Some(edit) = st.edit.as_mut() {
                    edit.history.mark_saved();
                }
                update_status(ui, st);
                st.after_save.take()
            });
            match then {
                Some(action) => run_action(ui, action),
                None => open_path(ui, &target),
            }
        }
    }
}

/// The actual save. JPEG to JPEG with only rotate / flip / crop: lossless (libjpeg-turbo, Linux); otherwise the
/// edited pixels are encoded with the configured quality. EXIF and ICC are kept, the EXIF orientation becomes 1.
fn prepare_save(st: &AppState, target: &Path, mode: SaveMode) -> Result<SaveJob, SaveResult> {
    let Some(shown) = &st.shown else { return Err(SaveResult::Failed("no image".into())) };
    let inside = crate::sealed::name_inside(target);
    let Some(format) = format_for_path(inside.as_deref().unwrap_or(target)) else {
        return Err(SaveResult::Failed("unsupported format".into()));
    };
    let Some(image) = st.current_image() else { return Err(SaveResult::Failed("no image".into())) };
    let source = &shown.loaded;
    let ops: Vec<EditOp> = st.edit.as_ref().map(|e| e.history.ops().to_vec()).unwrap_or_default();
    let lossless_first = source.format == image::ImageFormat::Jpeg
        && format == image::ImageFormat::Jpeg
        && mode != SaveMode::Reencode
        && ops.iter().all(is_jpeg_lossless_op);
    Ok(SaveJob {
        target: target.to_path_buf(),
        mode,
        source_path: source.path.clone(),
        colours: source.colours.clone(),
        ops,
        image: if lossless_first { None } else { Some(image.clone()) },
        options: SaveOptions {
            format,
            jpeg_quality: st.settings.jpeg_quality,
            png_compression: st.settings.png_compression,
            webp_lossless: st.settings.webp_lossless,
            webp_quality: st.settings.webp_quality,
            background: st.settings.fill_color,
        },
    })
}

/// The actual save (worker thread). JPEG to JPEG with only rotate / flip / crop: lossless (libjpeg-turbo);
/// otherwise the edited pixels are encoded with the configured quality. EXIF and ICC are kept, the EXIF orientation
/// becomes 1.
fn run_save(job: &SaveJob, progress: &AtomicU8) -> SaveResult {
    let Some(image) = &job.image else {
        let Ok(data) = crate::sealed::content(&job.source_path) else { return SaveResult::Reencode };
        let ops = match (job.mode, mcu_size(&data)) {
            (SaveMode::Align, Some((w, h))) => align_all_crops(&job.ops, w, h),
            _ => job.ops.clone(),
        };
        // From the file as it is now: something else (the batch window) may have turned it since it was opened.
        let orientation = crate::sealed::read_metadata(&job.source_path)
            .exif
            .as_deref()
            .and_then(exif_orientation)
            .unwrap_or(1);
        return match transform_jpeg(&data, orientation, &ops) {
            Ok(out) => match crate::sealed::write(&job.target, &out, &job.source_path) {
                Ok(()) => SaveResult::Done { lossless: true },
                Err(why) => SaveResult::Failed(why),
            },
            Err(LosslessError::NotAligned { mcu_w, mcu_h }) if job.mode == SaveMode::Ask => {
                SaveResult::NeedAlign { mcu_w, mcu_h }
            }
            // Not possible here (odd image size, damaged file ...): re-encode.
            Err(_) => SaveResult::Reencode,
        };
    };
    let mut meta = crate::sealed::read_metadata(&job.source_path);
    // (Not every file says it where the notes are.)
    if let Some(own) = &job.colours {
        meta.icc = Some(own.to_vec());
    }
    let save = |place: &Path| save_image_with_progress(image, &meta, place, &job.options, progress);
    match crate::sealed::save(&job.target, &job.source_path, save) {
        Ok(()) => SaveResult::Done { lossless: false },
        Err(why) => SaveResult::Failed(why),
    }
}

fn run_action(ui: &MainWindow, action: AfterAsk) {
    match action {
        AfterAsk::Next => navigate(ui, 1),
        AfterAsk::Prev => navigate(ui, -1),
        AfterAsk::First => jump(ui, FolderList::go_first),
        AfterAsk::Last => jump(ui, FolderList::go_last),
        AfterAsk::Open(path) => open_path(ui, &path),
        AfterAsk::Folder(root, path) => tree::go(ui, root, &path),
        AfterAsk::Pick(path) => {
            with_state(|st| st.folder.as_mut().is_some_and(|folder| folder.select(&path)));
            show_path(ui, path);
        }
        AfterAsk::Close => {
            if batch_blocks_closing(ui) {
                return;
            }
            with_state(|st| {
                st.edit = None;
                tone::reset(ui, st);
            });
            let _ = ui.hide();
            let _ = slint::quit_event_loop();
        }
        AfterAsk::Paste => paste_image(ui),
        AfterAsk::ShowShot => {
            if let Some(image) = with_state(|st| st.pending_shot.take()) {
                show_untitled(ui, image);
            }
        }
        AfterAsk::EditWith(program) => editors::start_program(ui, program),
        AfterAsk::OwnButton(id) => toolbar::start_own(ui, id),
        AfterAsk::Compare => compare::open(ui),
        AfterAsk::Frame(step) => player::go(ui, step),
        AfterAsk::Rename => open_rename(ui),
        AfterAsk::MoveTo(slot) => favorite(ui, slot, CopyMode::Move),
        AfterAsk::Refresh => {
            tree::refresh(ui, false);
            sealed::ask_again();
            refresh(ui);
        }
        AfterAsk::Reorder => {
            let current =
                with_state(|st| st.folder.as_ref().and_then(|f| f.current()).map(Path::to_path_buf));
            if let Some(path) = current {
                open_path(ui, &path);
            }
        }
    }
}

/// The folder and the image again from the disk; zoom and place stay. If the image is gone, the one after it.
fn refresh(ui: &MainWindow) {
    strip::forget_all();
    let read = with_state(|st| {
        let read = st.folder.as_mut().map(FolderList::refresh);
        let current = st.folder.as_ref().and_then(|f| f.current()).map(Path::to_path_buf);
        if let Some(path) = &current {
            st.prefetch.forget(path);
            if let Some(view) = &st.view {
                st.keep_view = Some((path.clone(), view.clone(), st.fit_mode));
            }
        }
        read.map(|read| read.map(|()| current))
    });
    match read {
        None => {}
        Some(Ok(Some(path))) => show_path(ui, path),
        Some(Ok(None)) => show_without_image(ui, tr(ui).invoke_no_images_in_folder()),
        Some(Err(err)) => {
            show_without_image(ui, tr(ui).invoke_cannot_open_folder(err.to_string().into()));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// File operations and clipboard (task 9)

/// The file on the screen (None for a pasted, never saved image).
fn current_file(st: &AppState) -> Option<PathBuf> {
    let path = match (&st.pdf, &st.video) {
        (Some(pdf), _) => pdf.path(),
        (_, Some(video)) => video.path(),
        _ => &st.shown.as_ref()?.loaded.path,
    };
    path.is_file().then(|| path.to_path_buf())
}

/// After the current file left the folder (trash, move): the next one, or an empty canvas.
fn show_after_removal(ui: &MainWindow, removed: &Path) {
    let next = with_state(|st| {
        st.edit = None;
        let folder = st.folder.as_mut()?;
        folder.remove(removed);
        folder.current().map(Path::to_path_buf)
    });
    match next {
        Some(path) => show_path(ui, path),
        None => show_without_image(ui, tr(ui).invoke_no_images_in_folder()),
    }
}

/// Delete: to the trash (never deleted for good), then the next image. Edits of it are dropped with it.
fn trash_current(ui: &MainWindow) {
    let Some(path) = with_state(|st| current_file(st)) else { return };
    video::let_go(ui);
    let result = with_state(|st| st.platform.trash(&path));
    let t = tr(ui);
    match result {
        Ok(()) => {
            ui.set_info_note(t.invoke_trashed(file_name(&path).into()));
            show_after_removal(ui, &path);
        }
        Err(err) => ui.set_info_text(t.invoke_file_op_failed(err.to_string().into())),
    }
}

/// Ctrl+digit / Alt+digit: copy / move the file to favourite folder `slot` (0..9).
fn favorite(ui: &MainWindow, slot: usize, mode: CopyMode) {
    let (path, folder) =
        with_state(|st| (current_file(st), st.settings.favorites.get(slot).cloned().flatten()));
    let Some(path) = path else { return };
    let t = tr(ui);
    let Some(folder) = folder else {
        ui.set_info_text(t.invoke_favorite_not_set((slot as i32 + 1) % 10));
        return;
    };
    if mode == CopyMode::Move {
        video::let_go(ui);
    }
    match copy_or_move_to(&path, &folder, mode) {
        Ok(target) => transfer_done(ui, &path, &target, mode),
        Err(FileOpError::Exists(target)) => {
            with_state(|st| ask(ui, st, Asking::Exists { src: path, target, mode }));
        }
        Err(err) => ui.set_info_text(t.invoke_file_op_failed(err.to_string().into())),
    }
}

/// After the "already exists" question: new name or overwrite.
fn finish_transfer(ui: &MainWindow, src: &Path, target: &Path, mode: CopyMode) {
    match transfer(src, target, mode) {
        Ok(()) => transfer_done(ui, src, target, mode),
        Err(err) => ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into())),
    }
}

fn transfer_done(ui: &MainWindow, src: &Path, target: &Path, mode: CopyMode) {
    let t = tr(ui);
    let name: SharedString = file_name(src).into();
    let folder: SharedString = target.parent().map(|p| p.display().to_string()).unwrap_or_default().into();
    match mode {
        CopyMode::Copy => ui.set_info_note(t.invoke_copied_to(name, folder)),
        CopyMode::Move => {
            ui.set_info_note(t.invoke_moved_to(name, folder));
            show_after_removal(ui, src);
        }
    }
}

fn open_rename(ui: &MainWindow) {
    if let Some(path) = with_state(|st| current_file(st)) {
        ui.set_rename_text(file_name(&path).into());
        ui.set_rename_open(true);
    }
}

fn rename_accepted(ui: &MainWindow, new_name: &str) {
    let Some(path) = with_state(|st| current_file(st)) else { return };
    video::let_go(ui);
    match crate::fileops::rename(&path, new_name) {
        Ok(target) if target == path => {}
        // Read the folder again (the order may change) and show the file under its new name.
        Ok(target) => open_path(ui, &target),
        Err(err) => ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into())),
    }
}

/// Ctrl+Shift+B: the image browser (settings, or ExoImageBrowser if it is there) with the shown picture or its folder.
fn open_browser(ui: &MainWindow) {
    use crate::image_browser::{command, found, look_for};
    let (picture, chosen) = with_state(|st| {
        let picture = current_file(st).map(|path| std::path::absolute(&path).unwrap_or(path));
        (picture, st.settings.image_browser.clone())
    });
    let t = tr(ui);
    let folder = picture.as_ref().and_then(|path| path.parent().map(Path::to_path_buf));
    let folder = folder.or_else(|| std::env::current_dir().ok()).unwrap_or_default();
    let command = match chosen.filter(|chosen| !chosen.trim().is_empty()) {
        Some(chosen) => command(&chosen, picture.as_deref(), &folder),
        None => {
            let viewer = crate::integrate::program_file();
            let Some(program) = look_for(&viewer, std::env::var_os("PATH").as_deref()) else {
                ui.set_info_text(t.invoke_browser_not_set());
                return;
            };
            found(&program, picture.as_deref(), &folder)
        }
    };
    if let Err(err) = with_state(|st| st.platform.start(&command)) {
        ui.set_info_text(t.invoke_file_op_failed(err.to_string().into()));
    }
}

/// Ctrl+C: the selection, or the whole (edited) image, to the clipboard.
fn copy_image(ui: &MainWindow) {
    let result = with_state(|st| {
        let image = colours::usual(tone::finished_image(st)?, colours::of_shown(st));
        let rgba = match st.selection {
            Some(sel) => crate::view::cut_out(&image, sel, &st.shape),
            None => image.to_rgba8(),
        };
        Some(st.clipboard.copy_image(&rgba))
    });
    let t = tr(ui);
    match result {
        Some(Ok(())) => ui.set_info_note(t.invoke_image_copied()),
        Some(Err(err)) => ui.set_info_text(t.invoke_file_op_failed(err.into())),
        None => {}
    }
}

/// Ctrl+V: the clipboard image as a new, unsaved image ("Untitled"; saving opens "Save as").
fn paste_image(ui: &MainWindow) {
    let Some(rgba) = with_state(|st| st.clipboard.paste_image()) else {
        ui.set_info_note(tr(ui).invoke_no_clipboard_image());
        return;
    };
    show_untitled(ui, rgba);
}

/// Shows an image that has no file yet (clipboard, screenshot) as "Untitled", unsaved: "Save" goes to "Save as".
fn show_untitled(ui: &MainWindow, rgba: image::RgbaImage) {
    let image = Arc::new(image::DynamicImage::ImageRgba8(rgba));
    let loaded = LoadedImage {
        // No extension on purpose: "Save" then goes to "Save as".
        path: PathBuf::from(tr(ui).invoke_untitled().as_str()),
        image: Arc::clone(&image),
        svg: None,
        format: image::ImageFormat::Png.into(),
        orientation: 1,
        file_size: 0,
        modified: SystemTime::now(),
        colours: None,
    };
    display(ui, Arc::new(Prepared::new(loaded)));
    with_state(|st| {
        let mut history = History::new(image);
        history.mark_unsaved();
        let mips = MipChain::build(history.current_arc());
        st.edit = Some(EditState { history, mips });
        update_status(ui, st);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Screenshots (task 10)

/// By its place in `settings::SHOT_KINDS`, as in the menu.
fn shot_mode(place: i32) -> ShotMode {
    match place {
        1 => ShotMode::CurrentScreen,
        2 => ShotMode::ActiveWindow,
        3 => ShotMode::WindowContent,
        4 => ShotMode::Region,
        5 => ShotMode::Fixed(with_state(|st| st.settings.screenshot.rect)),
        _ => ShotMode::AllScreens,
    }
}

/// Where a single monitor or window can only be chosen by hand (`choice` is false), everything is taken instead.
fn possible(mode: ShotMode, choice: bool) -> ShotMode {
    match mode {
        ShotMode::CurrentScreen | ShotMode::ActiveWindow | ShotMode::WindowContent if !choice => {
            ShotMode::AllScreens
        }
        mode => mode,
    }
}

/// True when the fixed rectangle has no size yet: the settings open where it is set.
fn rectangle_missing(ui: &MainWindow) -> bool {
    let [_, _, w, h] = with_state(|st| st.settings.screenshot.rect);
    if w > 0 && h > 0 {
        return false;
    }
    open_settings(ui);
    SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_screenshots()));
    ui.set_info_text(tr(ui).invoke_rectangle_missing());
    true
}

fn set_area_texts(ui: &MainWindow) {
    let t = tr(ui);
    crate::screenshot::set_area_texts(t.invoke_area_start().into(), t.invoke_area_end().into());
}

/// From the menu: the window steps aside (it should not be on the picture), the screenshot is taken on a worker
/// thread after the delay, then the window comes back with the result.
fn take_screenshot(ui: &MainWindow, mode: ShotMode, delay_s: u32) {
    let kde = with_state(|st| st.platform.name() == "linux-kde");
    set_area_texts(ui);
    let _ = ui.hide();
    let spawned = std::thread::Builder::new().name("screenshot".into()).spawn(move || {
        // A moment for the compositor to remove the window from the screen.
        std::thread::sleep(Duration::from_millis(400 + u64::from(delay_s) * 1000));
        let result = crate::screenshot::capture(mode, kde);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else {
                return;
            };
            let _ = ui.show();
            handle_shot(&ui, result);
        });
    });
    if let Err(err) = spawned {
        let _ = ui.show();
        ui.set_info_text(tr(ui).invoke_screenshot_failed(err.to_string().into()));
    }
}

/// What happens with a new screenshot (settings): save it, to the clipboard, show it here.
fn handle_shot(ui: &MainWindow, result: Result<crate::screenshot::Shot, String>) {
    let t = tr(ui);
    let shot = match result {
        Ok(shot) => shot,
        Err(err) if err == crate::screenshot::CANCELLED => return,
        Err(err) if crate::screenshot::is_spectacle_missing(&err) => {
            ui.set_info_text(t.invoke_spectacle_missing());
            return;
        }
        Err(err) => {
            ui.set_info_text(t.invoke_screenshot_failed(err.into()));
            return;
        }
    };
    let (settings, options) =
        with_state(|st| (st.settings.screenshot.clone(), crate::screenshot::save_options(&st.settings)));
    let mut notes: Vec<String> = Vec::new();
    if settings.save_to_file {
        let path = crate::screenshot::file_for(&settings, chrono::Local::now());
        match crate::screenshot::save(&shot.image, &path, &options) {
            Ok(()) => notes.push(t.invoke_screenshot_saved(path.display().to_string().into()).to_string()),
            Err(err) => notes.push(t.invoke_screenshot_failed(err.into()).to_string()),
        }
    }
    if settings.to_clipboard {
        if let Err(err) = with_state(|st| st.clipboard.copy_image(&shot.image)) {
            notes.push(t.invoke_screenshot_failed(err.into()).to_string());
        } else {
            notes.push(t.invoke_image_copied().to_string());
        }
    }
    match shot.note {
        Some(crate::screenshot::ShotNote::SpectacleFallback) => {
            ui.set_info_text(t.invoke_screenshot_by_spectacle())
        }
        Some(crate::screenshot::ShotNote::CropYourself) => {
            ui.set_info_text(t.invoke_screenshot_crop_yourself())
        }
        None => {}
    }
    if !notes.is_empty() {
        ui.set_info_note(notes.join("   ").into());
    }
    if settings.open_in_viewer || (!settings.save_to_file && !settings.to_clipboard) {
        with_state(|st| st.pending_shot = Some(shot.image));
        guarded(ui, AfterAsk::ShowShot);
    }
}

/// Changes the history of the shown image with `change` (push / undo / redo) and shows the result. What is set in the
/// "Adjust" tab and not yet applied becomes a step before it.
/// Runs on the UI thread: a 24 MP rotation takes about a tenth of a second.
fn edit(ui: &MainWindow, change: impl FnOnce(&mut History)) {
    with_state(|st| {
        let Some(shown) = &st.shown else { return };
        if st.edit.is_none() {
            let original = Arc::clone(&shown.loaded.image);
            let mips = MipChain::build(Arc::clone(&original));
            shown.mips.forget_full();
            st.edit = Some(EditState { history: History::new(original), mips });
        }
        let tone = tone::take(ui, st);
        let Some(edit) = st.edit.as_mut() else { return };
        let before = (edit.history.ops().len(), edit.history.can_redo());
        let applied = tone.is_some();
        if let Some(tone) = tone {
            edit.history.push(EditOp::Tone(Box::new(tone)));
        }
        change(&mut edit.history);
        if !applied && (edit.history.ops().len(), edit.history.can_redo()) == before {
            return; // nothing to undo / redo
        }
        edit.mips = MipChain::build(edit.history.current_arc());
        st.selection = None;
        rebuild_view_after_edit(ui, st);
    });
}

/// The numbers typed for the selection (x, y, width, height), kept inside the image.
fn typed_selection(to: [f32; 4], img_w: u32, img_h: u32) -> Selection {
    let x = (to[0].max(0.0) as u32).min(img_w.saturating_sub(1));
    let y = (to[1].max(0.0) as u32).min(img_h.saturating_sub(1));
    let w = (to[2].max(1.0) as u32).min(img_w - x);
    let h = (to[3].max(1.0) as u32).min(img_h - y);
    Selection { x, y, w, h }
}

/// "1,5", "1.5", "-12°" → degrees (-360..=360). None if it is no number.
fn parse_angle(text: &str) -> Option<f32> {
    let value: f32 = text.trim().trim_end_matches('°').trim().replace(',', ".").parse().ok()?;
    value.is_finite().then(|| value.clamp(-360.0, 360.0))
}

/// A small copy of the shown image (made from the zoom levels, so it is quick) that fits into `max_w` x `max_h`
/// physical pixels; never bigger than the image.
fn small_copy(st: &AppState, max_w: f64, max_h: f64, background: [u8; 4]) -> Option<image::RgbaImage> {
    let (iw, ih) = st.current_image().map(|img| (img.width(), img.height()))?;
    // The zoom levels are drawn on a background; with "transparent" as background the copy keeps its alpha instead.
    if background[3] == 0 && st.current_image()?.color().has_alpha() {
        let scale = (max_w / f64::from(iw)).min(max_h / f64::from(ih)).min(1.0);
        let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
        let rgba = st.current_image()?.to_rgba8();
        let mut small = image::imageops::thumbnail(&rgba, side(iw), side(ih));
        if let Some(change) = colours::change(st, colours::of_shown(st)) {
            change.plain(&mut small);
        }
        return Some(small);
    }
    let zoom = (max_w / f64::from(iw)).min(max_h / f64::from(ih)).min(1.0);
    let pw = (f64::from(iw) * zoom).round().max(1.0);
    let ph = (f64::from(ih) * zoom).round().max(1.0);
    let buffer = render_view(st.current_mips()?, &ViewState::new(iw, ih, pw, ph), background, Under::Canvas);
    let mut small = image::RgbaImage::from_raw(buffer.width(), buffer.height(), buffer.as_bytes().to_vec())?;
    if let Some(change) = colours::change(st, colours::of_shown(st)) {
        change.plain(&mut small);
    }
    Some(small)
}

fn slint_image(img: &image::RgbaImage) -> slint::Image {
    slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
        img.as_raw(),
        img.width(),
        img.height(),
    ))
}

fn color_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

// Order of the buttons in the dialog and of the list in the batch window.
const LOOKS: [crate::edit::Look; 3] =
    [crate::edit::Look::Natural, crate::edit::Look::Wow, crate::edit::Look::Dark];

fn look_of(index: i32) -> crate::edit::Look {
    LOOKS.get(index.max(0) as usize).copied().unwrap_or_default()
}

fn look_index(look: crate::edit::Look) -> i32 {
    LOOKS.iter().position(|l| *l == look).unwrap_or(0) as i32
}

/// "Improve image" (task 23): dialog with preview, then one step that can be undone.
fn connect_enhance(ui: &MainWindow) {
    let values = |ui: &MainWindow| crate::edit::Enhance {
        look: look_of(ui.get_enhance_look()),
        strength: ui.get_enhance_strength().clamp(0.0, 100.0) / 100.0,
        denoise: ui.get_enhance_denoise(),
    };
    let refresh = move |ui: &MainWindow| {
        let e = values(ui);
        let after = with_state(|st| st.adjust_thumb.as_ref().map(|t| crate::edit::auto_enhance(t, &e)));
        if let Some(after) = after {
            ui.set_adjust_after(slint_image(&after.to_rgba8()));
        }
    };
    ui.on_open_enhance(action(ui, move |ui| {
        if ui.get_modal() {
            return;
        }
        tone::settle(ui);
        let scale = place::scale(ui.window());
        let found = with_state(|st| {
            Some((small_copy(st, 460.0 * scale, 340.0 * scale, [0; 4])?, st.settings.enhance))
        });
        let Some((thumb, last)) = found else { return };
        ui.set_adjust_before(slint_image(&thumb));
        with_state(|st| st.adjust_thumb = Some(image::DynamicImage::ImageRgba8(thumb)));
        ui.set_enhance_look(look_index(last.look));
        ui.set_enhance_strength((last.strength * 100.0).round());
        ui.set_enhance_denoise(last.denoise);
        refresh(ui);
        ui.set_enhance_open(true);
    }));
    ui.on_enhance_changed(action(ui, refresh));
    ui.on_enhance_accepted(action(ui, move |ui| {
        let e = values(ui);
        with_state(|st| {
            st.adjust_thumb = None;
            st.settings.enhance = e;
        });
        ui.set_adjust_before(slint::Image::default());
        ui.set_adjust_after(slint::Image::default());
        if e.strength > 0.0 {
            edit(ui, |history| history.push(EditOp::Enhance(e)));
        }
    }));
}

/// The text / watermark panel while it is open.
struct OverlayEdit {
    /// The image the preview is made on (canvas size at most).
    thumb: image::DynamicImage,
    /// thumb width / image width.
    zoom: f64,
    img_w: u32,
    img_h: u32,
    /// Top-left corner of the text box when placed by hand, in image pixels.
    manual: (i32, i32),
    /// The fields and that corner when the panel was opened.
    start: (OverlayForm, (i32, i32)),
}

const PLACEMENTS: [Placement; 5] = [
    Placement::TopLeft,
    Placement::TopRight,
    Placement::BottomLeft,
    Placement::BottomRight,
    Placement::Center,
];

fn hex_or(text: &str, default: [u8; 3]) -> [u8; 3] {
    parse_hex_color(text).map_or(default, |[r, g, b, _]| [r, g, b])
}

/// The text style of the panel, sizes multiplied by `scale` (the preview is smaller than the image).
fn form_style(form: &OverlayForm, scale: f64) -> TextStyle {
    let [r, g, b] = hex_or(&form.color, [255, 255, 255]);
    let bg = hex_or(&form.background_color, [0, 0, 0]);
    TextStyle {
        font_family: form.font.to_string(),
        size_px: (f64::from(form.size.max(1)) * scale) as f32,
        color: [r, g, b, 255],
        bold: form.bold,
        italic: form.italic,
        background: match form.background {
            1 => TextBackground::HalfTransparent(bg),
            2 => TextBackground::Solid(bg),
            _ => TextBackground::None,
        },
    }
}

/// The edit step the panel describes; `scale` < 1 for the preview (sizes, margin and hand position scaled).
fn form_op(form: &OverlayForm, manual: (i32, i32), scale: f64) -> EditOp {
    let margin = (f64::from(form.margin.max(0)) * scale).round() as u32;
    let placement = |hand: bool| match form.placement {
        5 if hand => Placement::Manual {
            x: (f64::from(manual.0) * scale).round() as i32,
            y: (f64::from(manual.1) * scale).round() as i32,
        },
        i => PLACEMENTS[(i.max(0) as usize).min(4)],
    };
    if form.mode == 0 {
        return EditOp::Text(TextOverlay {
            text: form.text.to_string(),
            style: form_style(form, scale),
            placement: placement(true),
            margin_px: margin,
        });
    }
    let source = if form.source == 0 {
        WatermarkSource::Image(PathBuf::from(form.picture.trim()))
    } else {
        WatermarkSource::Text { text: form.text.to_string(), style: form_style(form, 1.0) }
    };
    EditOp::Watermark(Watermark {
        placement: placement(false),
        margin_px: margin,
        width_percent: form.width_percent.clamp(1, 100) as f32,
        opacity: form.opacity.clamp(0, 100) as f32 / 100.0,
        source,
    })
}

/// The panel values for a saved watermark (or the defaults).
fn watermark_form(saved: Option<&Watermark>, font: &str) -> OverlayForm {
    let mut form = OverlayForm {
        mode: 1,
        text: "©".into(),
        font: font.into(),
        size: 64,
        color: "#ffffff".into(),
        bold: true,
        italic: false,
        background: 0,
        background_color: "#000000".into(),
        placement: 3,
        margin: 20,
        source: 1,
        picture: SharedString::new(),
        width_percent: 20,
        opacity: 50,
    };
    let Some(w) = saved else { return form };
    form.placement = PLACEMENTS.iter().position(|p| *p == w.placement).unwrap_or(3) as i32;
    form.margin = w.margin_px as i32;
    form.width_percent = w.width_percent.round() as i32;
    form.opacity = (w.opacity * 100.0).round() as i32;
    match &w.source {
        WatermarkSource::Image(path) => {
            form.source = 0;
            form.picture = path.display().to_string().into();
        }
        WatermarkSource::Text { text, style } => {
            form.source = 1;
            form.text = text.as_str().into();
            form.font = style.font_family.as_str().into();
            form.size = style.size_px.round() as i32;
            form.color = color_hex([style.color[0], style.color[1], style.color[2]]).into();
            form.bold = style.bold;
            form.italic = style.italic;
            (form.background, form.background_color) = match style.background {
                TextBackground::None => (0, "#000000".into()),
                TextBackground::HalfTransparent(c) => (1, color_hex(c).into()),
                TextBackground::Solid(c) => (2, color_hex(c).into()),
            };
        }
    }
    form
}

fn overlay_error_text(ui: &MainWindow, err: &crate::edit::OverlayError) -> SharedString {
    match err {
        crate::edit::OverlayError::NoFont => tr(ui).invoke_no_font(),
        crate::edit::OverlayError::Image(reason) => tr(ui).invoke_watermark_picture_failed(reason.into()),
    }
}

/// Draws the panel's text / watermark on the small copy and shows it.
fn refresh_overlay(ui: &MainWindow) {
    let form = ui.get_overlay_form();
    let result = with_state(|st| {
        let o = st.overlay.as_ref()?;
        let op = form_op(&form, o.manual, o.zoom);
        Some(match &op {
            EditOp::Text(t) => crate::edit::draw_text(&o.thumb, t),
            EditOp::Watermark(w) => crate::edit::draw_watermark(&o.thumb, w),
            _ => Ok(o.thumb.clone()),
        })
    });
    match result {
        Some(Ok(img)) => {
            ui.set_overlay_preview(slint_image(&img.to_rgba8()));
            ui.set_overlay_error(SharedString::new());
        }
        Some(Err(err)) => ui.set_overlay_error(overlay_error_text(ui, &err)),
        None => {}
    }
}

/// Text and watermark (task 16).
fn connect_overlay_panel(ui: &MainWindow) {
    let weak = ui.as_weak();
    ui.on_open_overlay(move |mode| {
        let Some(ui) = weak.upgrade() else { return };
        if panels::again(&ui, Panel::Overlay(mode == 0)) || is_saving() || ui.get_modal() {
            return;
        }
        tone::settle(&ui);
        let scale = place::scale(ui.window());
        let (cw, ch) = canvas_physical_size(&ui);
        let bg = ui.get_canvas_background().color();
        let fonts = crate::fonts::system_fonts();
        let font = default_font(&fonts);
        let ready = with_state(|st| {
            let (img_w, img_h) = st.current_image().map(|img| (img.width(), img.height()))?;
            let small = small_copy(st, cw, ch, [bg.red(), bg.green(), bg.blue(), 255])?;
            ui.set_overlay_preview_w((f64::from(small.width()) / scale) as f32);
            ui.set_overlay_preview_h((f64::from(small.height()) / scale) as f32);
            let zoom = f64::from(small.width()) / f64::from(img_w);
            let manual = (img_w as i32 / 3, img_h as i32 / 3);
            st.overlay = Some(OverlayEdit {
                thumb: image::DynamicImage::ImageRgba8(small),
                zoom,
                img_w,
                img_h,
                manual,
                start: Default::default(),
            });
            let mut form = if mode == 0 {
                st.last_text_form.clone().unwrap_or_else(|| OverlayForm {
                    mode: 0,
                    text: SharedString::new(),
                    size: (img_h / 20).clamp(12, 400) as i32,
                    placement: 2,
                    ..watermark_form(None, &font)
                })
            } else {
                watermark_form(st.settings.watermark.as_ref(), &font)
            };
            // The font may be gone since the last time.
            if !fonts.contains(&form.font.to_string()) {
                form.font = font.as_str().into();
            }
            ui.set_font_index(fonts.iter().position(|name| *name == form.font.as_str()).unwrap_or(0) as i32);
            if let Some(overlay) = st.overlay.as_mut() {
                overlay.start = (form.clone(), manual);
            }
            ui.set_overlay_form(form);
            Some(())
        });
        if ready.is_none() {
            return;
        }
        ui.set_fonts(ModelRc::new(VecModel::from(
            fonts.into_iter().map(SharedString::from).collect::<Vec<_>>(),
        )));
        ui.set_overlay_error(SharedString::new());
        ui.set_overlay_open(true);
        refresh_overlay(&ui);
    });
    ui.on_overlay_changed(action(ui, refresh_overlay));
    let weak = ui.as_weak();
    ui.on_overlay_dragged(move |fx, fy| {
        let Some(ui) = weak.upgrade() else { return };
        let mut form = ui.get_overlay_form();
        if form.mode != 0 {
            return;
        }
        let style = form_style(&form, 1.0);
        let (bw, bh) = crate::edit::text_box_size(&form.text, &style).unwrap_or((0, 0));
        with_state(|st| {
            if let Some(o) = st.overlay.as_mut() {
                // The box's middle goes under the pointer.
                let x = f64::from(fx.clamp(0.0, 1.0)) * f64::from(o.img_w) - f64::from(bw) / 2.0;
                let y = f64::from(fy.clamp(0.0, 1.0)) * f64::from(o.img_h) - f64::from(bh) / 2.0;
                o.manual = (x.round() as i32, y.round() as i32);
            }
        });
        if form.placement != 5 {
            form.placement = 5;
            ui.set_overlay_form(form);
        }
        refresh_overlay(&ui);
    });
    ui.on_overlay_browse(action(ui, |ui| {
        let mut dialog =
            dialogs::file_dialog().add_filter("PNG, WebP, JPEG", &["png", "webp", "jpg", "jpeg"]);
        let current = PathBuf::from(ui.get_overlay_form().picture.as_str());
        if let Some(dir) = current.parent().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            let mut form = ui.get_overlay_form();
            form.picture = path.display().to_string().into();
            ui.set_overlay_form(form);
            refresh_overlay(ui);
        }
    }));
    ui.on_overlay_save_default(action(ui, |ui| {
        let form = ui.get_overlay_form();
        if let EditOp::Watermark(w) = form_op(&form, (0, 0), 1.0) {
            with_state(|st| st.settings.watermark = Some(w));
            ui.set_overlay_error(tr(ui).invoke_watermark_saved());
        }
    }));
    ui.on_overlay_accepted(action(ui, |ui| {
        let form = ui.get_overlay_form();
        let manual = with_state(|st| st.overlay.as_ref().map_or((0, 0), |o| o.manual));
        let op = form_op(&form, manual, 1.0);
        // A missing watermark picture is reported here (the step itself would just leave the image as it was).
        if let EditOp::Watermark(w) = &op {
            if let Err(err) = crate::edit::draw_watermark(&image::DynamicImage::new_rgb8(1, 1), w) {
                ui.set_overlay_error(overlay_error_text(ui, &err));
                return;
            }
        }
        let empty_text = match &op {
            EditOp::Text(t) => t.text.trim().is_empty(),
            EditOp::Watermark(Watermark { source: WatermarkSource::Text { text, .. }, .. }) => {
                text.trim().is_empty()
            }
            _ => false,
        };
        with_state(|st| {
            st.overlay = None;
            if form.mode == 0 {
                st.last_text_form = Some(form.clone());
            }
        });
        ui.set_overlay_open(false);
        ui.set_overlay_preview(slint::Image::default());
        ui.invoke_focus_canvas();
        if !empty_text {
            edit(ui, |history| history.push(op));
        }
    }));
}

/// Fine rotation (task 14) and colour correction (task 15).
fn connect_edit_dialogs(ui: &MainWindow) {
    connect_overlay_panel(ui);
    ui.on_open_rotate(action(ui, |ui| {
        if panels::again(ui, Panel::Rotate) || is_saving() || ui.get_modal() {
            return;
        }
        tone::settle(ui);
        let scale = place::scale(ui.window());
        let (cw, ch) = canvas_physical_size(ui);
        let bg = ui.get_canvas_background().color();
        let ready = with_state(|st| {
            let small = small_copy(st, cw, ch, [bg.red(), bg.green(), bg.blue(), 255])?;
            ui.set_rotate_preview_w((f64::from(small.width()) / scale) as f32);
            ui.set_rotate_preview_h((f64::from(small.height()) / scale) as f32);
            ui.set_rotate_preview(slint_image(&small));
            let fill = st.settings.fill_color;
            ui.set_rotate_fill(slint::Color::from_rgb_u8(fill[0], fill[1], fill[2]));
            ui.set_rotate_fill_text(color_hex(fill).into());
            ui.set_rotate_transparent(st.settings.rotate_transparent);
            ui.set_rotate_crop(st.settings.rotate_crop);
            Some(())
        });
        if ready.is_some() {
            ui.set_rotate_angle(0.0);
            ui.set_rotate_open(true);
        }
    }));
    let weak = ui.as_weak();
    ui.on_rotate_angle_typed(move |text| {
        if let (Some(ui), Some(angle)) = (weak.upgrade(), parse_angle(&text)) {
            ui.set_rotate_angle((angle * 10.0).round() / 10.0);
        }
    });
    let weak = ui.as_weak();
    ui.on_rotate_fill_typed(move |text| {
        let Some(ui) = weak.upgrade() else { return };
        if let Some([r, g, b, _]) = parse_hex_color(&text) {
            ui.set_rotate_fill(slint::Color::from_rgb_u8(r, g, b));
            with_state(|st| st.settings.fill_color = [r, g, b]);
        }
    });
    let weak = ui.as_weak();
    ui.on_rotate_accepted(move |angle| {
        let Some(ui) = weak.upgrade() else { return };
        let transparent = ui.get_rotate_transparent();
        let crop = ui.get_rotate_crop();
        let fill = with_state(|st| {
            st.settings.rotate_crop = crop;
            st.settings.rotate_transparent = transparent;
            st.settings.fill_color
        });
        ui.set_rotate_preview(slint::Image::default());
        if angle.abs() < 0.05 || is_saving() {
            return;
        }
        let background = (!transparent).then_some([fill[0], fill[1], fill[2], 255]);
        edit(&ui, |history| history.push(EditOp::RotateAngle { degrees: angle, background, crop }));
    });
}

/// Undo and redo can be used. (Undo also takes back what is only set in the "Adjust" tab.)
fn show_history_buttons(ui: &MainWindow, st: &AppState) {
    let history = st.edit.as_ref().map(|edit| &edit.history);
    ui.set_can_undo(st.tone.can_undo() || history.is_some_and(History::can_undo));
    // (A pending change in the "Adjust" tab cuts the way forward, like every new step.)
    let forward = !st.tone.is_pending() && history.is_some_and(History::can_redo);
    ui.set_can_redo(st.tone.can_redo() || forward);
}

/// The current image after an edit, undo or discard: a new (fitted) view, or the same zoom and place if the image kept
/// its size. Updates the edit buttons.
fn rebuild_view_after_edit(ui: &MainWindow, st: &mut AppState) {
    let size = st.current_image().map(|img| (img.width(), img.height()));
    let same_size = size.is_some() && size == st.view.as_ref().map(|view| (view.img_w, view.img_h));
    if let (Some((w, h)), false) = (size, same_size) {
        let (vw, vh) = canvas_physical_size(ui);
        st.view = Some(ViewState::new(w, h, vw, vh));
        st.fit_mode = FitMode::Window;
    }
    show_history_buttons(ui, st);
    st.tone.image_changed();
    st.zoom_label.clear();
    redraw(ui, st);
    if !same_size {
        fit_window_to_image(ui, st);
    }
}

/// Opens a file (its folder becomes the list) or a folder (its first image).
fn open_path(ui: &MainWindow, path: &Path) {
    let sort = with_state(|st| st.settings.sort);
    let result = if path.is_dir() { FolderList::open_dir(path, sort) } else { FolderList::open(path, sort) };
    match result {
        Ok(folder) => {
            let current = folder.current().map(Path::to_path_buf);
            with_state(|st| st.folder = Some(folder));
            match current {
                Some(file) => show_path(ui, file),
                None => {
                    show_without_image(ui, tr(ui).invoke_no_images_in_folder());
                    // Not the last image any more.
                    set_status_message(ui, path.display().to_string().into());
                }
            }
        }
        Err(err) => show_without_image(ui, tr(ui).invoke_cannot_open_folder(err.to_string().into())),
    }
}

/// Drops the current image and shows `message` on the canvas instead.
fn show_without_image(ui: &MainWindow, message: SharedString) {
    ui.set_loading(false);
    with_state(|st| {
        leave_image(ui, st);
        pdf::close(ui, st);
        video::close(ui, st);
        let more = st.folder.as_ref().is_some_and(|f| !f.is_empty());
        ui.set_has_image(more);
        ui.set_start_page(!more);
        redraw(ui, st);
    });
    // The bytes of a damaged file are worth a look, too.
    hex_window::follow();
    ui.set_canvas_message(message);
}

/// Longer work in a thread; then `then` runs in the window with its result.
fn in_thread<T: Send + 'static>(
    ui: &MainWindow,
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(&MainWindow, T) + Send + 'static,
) {
    let spawned = std::thread::Builder::new().name("work".into()).stack_size(16 << 20).spawn(move || {
        let result = work();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = editors::window() {
                then(&ui, result);
            }
        });
    });
    if let Err(err) = spawned {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
    }
}

/// "Jpg": the ending of a file, for the text on the image.
fn short_type(path: &Path) -> String {
    let inside = crate::sealed::name_inside(path);
    let path = inside.as_deref().unwrap_or(path);
    let ending = path.extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default();
    ending.chars().take(1).flat_map(char::to_uppercase).chain(ending.chars().skip(1)).collect()
}

/// No image is on the screen or on its way any more.
fn leave_image(ui: &MainWindow, st: &mut AppState) {
    st.waiting = None;
    st.shown = None;
    player::image_shown(ui, st);
    st.edit = None;
    tone::reset(ui, st);
    st.view = None;
    st.selection = None;
}

/// Shows `path`: at once from the cache, or after loading (the old image stays until then). Also asks the
/// prefetcher for the neighbours, so the next page is ready before the user gets there.
fn show_path(ui: &MainWindow, path: PathBuf) {
    with_state(|st| {
        strip::follow(ui, st);
        tree::follow(ui, st);
    });
    if crate::pdf::is_document(&path) {
        pdf::show(ui, path, pdf::Start::Top);
        return;
    }
    if crate::video::is_video(&path) {
        video::show(ui, path);
        return;
    }
    let (cached, had_image) = with_state(|st| {
        st.waiting = Some(path.clone());
        st.requested_at = Instant::now();
        let neighbours = st.folder.as_ref().map(|f| f.neighbors(2)).unwrap_or_default();
        let mut wanted = vec![path.clone()];
        wanted.extend(neighbours.iter().cloned());
        st.prefetch.set_wanted(&wanted);
        let cached = st.prefetch.get(&path);
        if cached.is_none() {
            st.prefetch.request(path.clone(), Priority::Now);
        }
        for neighbour in neighbours {
            st.prefetch.request(neighbour, Priority::Soon);
        }
        (cached, st.shown.is_some())
    });
    match cached {
        Some(prepared) => display(ui, prepared),
        None => {
            let loading = tr(ui).invoke_loading(file_name(&path).into());
            ui.set_start_page(false);
            if !had_image {
                ui.set_canvas_message(loading.clone());
            }
            set_status_message(ui, loading.clone());
            // Still loading after a moment: show it on the image too (the old image stays until then, and without
            // a sign one would think nothing happened and page again).
            let weak = ui.as_weak();
            slint::Timer::single_shot(Duration::from_millis(120), move || {
                let Some(ui) = weak.upgrade() else { return };
                if with_state(|st| st.waiting.as_ref() == Some(&path)) {
                    ui.set_loading_text(loading);
                    ui.set_loading(true);
                }
            });
        }
    }
}

/// Puts a prepared image on the screen, fitted to the window.
fn display(ui: &MainWindow, prepared: Arc<Prepared>) {
    with_state(|st| {
        if timing() {
            let (name, ms) = (file_name(&prepared.loaded.path), st.requested_at.elapsed().as_millis());
            log_timing(&format!("{name} shown {ms} ms after the request"));
        }
        let (w, h) = canvas_physical_size(ui);
        let (img_w, img_h) = (prepared.loaded.image.width(), prepared.loaded.image.height());
        st.view = Some(ViewState::new(img_w, img_h, w, h));
        st.fit_mode = FitMode::Window;
        if let Some((path, mut view, mode)) = st.keep_view.take() {
            if path == prepared.loaded.path && (view.img_w, view.img_h) == (img_w, img_h) {
                view.resize_view(w, h);
                (st.view, st.fit_mode) = (Some(view), mode);
            }
        }
        pdf::close(ui, st);
        video::close(ui, st);
        let raw =
            prepared.loaded.format == FileFormat::Raw && !crate::sealed::is_sealed(&prepared.loaded.path);
        ui.set_is_raw(raw);
        editors::watch(&prepared.loaded);
        if let Some(before) = st.shown.replace(prepared) {
            before.mips.forget_full();
        }
        st.vector.forget();
        player::image_shown(ui, st);
        editors::offer(ui, st);
        hex_window::follow();
        st.edit = None; // a new image starts without edits
        tone::reset(ui, st);
        st.tone.image_changed();
        ui.set_can_undo(false);
        ui.set_can_redo(false);
        st.waiting = None;
        st.selection = None;
        ui.set_loading(false);
        ui.set_canvas_message(SharedString::new());
        ui.set_has_image(true);
        if fit_window_to_image(ui, st) {
            // The window changes size first: the new image is drawn once the canvas has its new size
            // (canvas_resized), so the picture does not appear in the old window and jump; at the latest after
            // 250 ms.
            st.draw_after_resize = true;
            update_status(ui, st);
            let weak = ui.as_weak();
            slint::Timer::single_shot(Duration::from_millis(250), move || {
                let Some(ui) = weak.upgrade() else { return };
                with_state(|st| {
                    if st.draw_after_resize {
                        redraw(&ui, st);
                    }
                });
            });
        } else {
            redraw(ui, st);
        }
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Window size follows the image (task 4b), like the old JSImageViewer

/// Without exact data (a work area remembered from a maximised window, which has no frame): room kept free for the
/// borders of a normal window, logical pixels.
const FRAME_MARGIN: f64 = 16.0;

/// The window parts around the canvas (menu, toolbar, status bar) before they were ever measured, logical pixels.
const CHROME_GUESS: (f64, f64) = (0.0, 90.0);

impl WorkArea {
    fn from_screen(screen: &Screen) -> Self {
        WorkArea {
            x: screen.x,
            y: screen.y,
            w: screen.w,
            h: screen.h,
            frame_w: screen.frame_w,
            frame_h: screen.frame_h,
            exact: true,
            scale: screen.scale,
        }
    }

    /// The remembered size of a maximised window (physical pixels).
    fn from_cache(cache: &WindowCache) -> Option<Self> {
        let scale = f64::from(cache.scale);
        (scale > 0.0 && cache.work_w > 0 && cache.work_h > 0).then(|| WorkArea {
            x: f64::from(cache.work_x) / scale,
            y: f64::from(cache.work_y) / scale,
            w: f64::from(cache.work_w) / scale,
            h: f64::from(cache.work_h) / scale,
            frame_w: FRAME_MARGIN,
            frame_h: FRAME_MARGIN,
            exact: false,
            scale,
        })
    }

    /// The largest client area (window without its frame).
    fn client_max(&self) -> (f64, f64) {
        ((self.w - self.frame_w).max(1.0), (self.h - self.frame_h).max(1.0))
    }

    /// Whether the middle of a window (corner, size) is in the area.
    fn holds(&self, corner: (f64, f64), size: (f64, f64)) -> bool {
        let (x, y) = (corner.0 + size.0 / 2.0, corner.1 + size.1 / 2.0);
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    /// Top-left corner of the frame for a window of this client size, centred in the area.
    fn centred(&self, client: (f64, f64)) -> (f64, f64) {
        let outer = (client.0 + self.frame_w, client.1 + self.frame_h);
        ((self.x + (self.w - outer.0) / 2.0).max(self.x), (self.y + (self.h - outer.1) / 2.0).max(self.y))
    }
}

/// The work area from the system (KWin, Windows), else the remembered one. Also the screen scale, if known.
fn find_work_area(ui: &MainWindow, cache: Option<&WindowCache>) -> (Option<WorkArea>, f64) {
    let cached_scale = cache.map(|c| f64::from(c.scale)).filter(|s| *s > 0.0);
    match screen_now(ui) {
        Some(screen) => {
            let scale = if screen.scale > 0.0 { Some(screen.scale) } else { cached_scale };
            (Some(WorkArea::from_screen(&screen)), scale.unwrap_or(1.0))
        }
        None => (cache.and_then(WorkArea::from_cache), cached_scale.unwrap_or(1.0)),
    }
}

/// The screen the window is on, in the pixels the window counts in.
fn screen_now(ui: &MainWindow) -> Option<Screen> {
    let screen = crate::screen::query()?;
    if cfg!(target_os = "linux") && !wayland_session() {
        return Some(screen.in_logical(place::scale(ui.window()).max(0.1)));
    }
    Some(screen)
}

/// The user maximised the window: where nothing exact is known, its size is the work area. Remembered.
fn remember_work_area(ui: &MainWindow) {
    if with_state(|st| st.work_area.is_some_and(|area| area.exact)) {
        return;
    }
    let size = place::size(ui.window());
    let position = ui.window().position();
    let scale = place::scale(ui.window()) as f32;
    with_state(|st| {
        let cache = st.settings.window_cache.get_or_insert_with(WindowCache::default);
        cache.work_x = position.x;
        cache.work_y = position.y;
        cache.work_w = (size.0 * f64::from(scale)).round() as u32;
        cache.work_h = (size.1 * f64::from(scale)).round() as u32;
        cache.scale = scale;
        st.work_area = WorkArea::from_cache(cache);
    });
}

/// Start with an image: the window gets its size before it appears, so the window manager places it at that size
/// (centred, smart, ... as set in the system) and nothing jumps.
fn presize_window(
    ui: &MainWindow,
    path: &Path,
    area: &WorkArea,
    scale: f64,
    cache: Option<&WindowCache>,
    least: (f64, f64),
) {
    if path.is_dir() {
        return;
    }
    // A drawing would have to be read twice: the window gets its size when it is there.
    if matches!(special_format(path), Ok(Some(FileFormat::Svg))) {
        return;
    }
    let Ok(head) = read_head(path) else { return };
    let img = (f64::from(head.width), f64::from(head.height));
    let chrome = match cache {
        Some(c) if c.chrome_h > 0 && c.scale > 0.0 => {
            (f64::from(c.chrome_w) / f64::from(c.scale), f64::from(c.chrome_h) / f64::from(c.scale))
        }
        _ => CHROME_GUESS,
    };
    let client = fit_window_size((img.0 / scale, img.1 / scale), chrome, area.client_max(), least);
    ui.window().set_size(slint::LogicalSize::new(client.0 as f32, client.1 as f32));
    if !wayland_session() {
        place::move_to(ui.window(), area.centred(client), scale);
    }
}

/// Window size for an image: the image at 100% plus the window parts around the canvas (menu, toolbar, status bar,
/// panel), but at most the work area (then the image is shown smaller) and at least a small minimum.
fn fit_window_size(img: (f64, f64), chrome: (f64, f64), work: (f64, f64), min: (f64, f64)) -> (f64, f64) {
    let max_canvas = ((work.0 - chrome.0).max(1.0), (work.1 - chrome.1).max(1.0));
    let scale = (max_canvas.0 / img.0).min(max_canvas.1 / img.1).min(1.0);
    let canvas = ((img.0 * scale).max(min.0), (img.1 * scale).max(min.1));
    ((canvas.0 + chrome.0).min(work.0).round(), (canvas.1 + chrome.1).min(work.1).round())
}

/// True when the window size changes (the canvas then gets a new size a moment later).
fn fit_window_to_image(ui: &MainWindow, st: &mut AppState) -> bool {
    place_window_for_image(ui, st, false)
}

/// For `screen::place`: remembers the monitor KWin found the window on.
fn keep_area(ui: &MainWindow) -> Box<dyn FnOnce(Option<Screen>) + Send> {
    let weak = ui.as_weak();
    Box::new(move |area| {
        if let Some(area) = area {
            let _ = weak.upgrade_in_event_loop(move |_| {
                with_state(|st| st.work_area = Some(WorkArea::from_screen(&area)));
            });
        }
    })
}

/// Gives the window the size of the image (fit-image mode), centred in the work area. On KDE KWin does it (the
/// only way on Wayland, where a program cannot move its window), elsewhere the program itself. `force`: also when
/// the size stays.
fn place_window_for_image(ui: &MainWindow, st: &mut AppState, force: bool) -> bool {
    if st.settings.window_mode != WindowMode::FitImage
        || ui.window().is_fullscreen()
        || ui.window().is_maximized()
    {
        return false;
    }
    // The monitor the window is on now, not the one it was opened on. (On Wayland KWin looks itself.)
    let window = place::size(ui.window());
    let corner = place::corner(ui.window());
    let scale = place::scale(ui.window());
    let known = |st: &AppState| {
        st.work_area.is_some_and(|area| area.holds(corner, window) && (area.scale - scale).abs() < 0.01)
    };
    if cfg!(windows) || (!wayland_session() && !known(st)) {
        if let Some(screen) = screen_now(ui) {
            st.work_area = Some(WorkArea::from_screen(&screen));
        }
    }
    // Only a remembered area of another monitor is there (X11 without KWin): then the window stays where it is.
    let movable = known(st) || st.work_area.is_some_and(|area| area.exact);
    let img = compare::size(st)
        .or_else(|| st.current_image().map(|image| (image.width() as f64, image.height() as f64)));
    let (Some(area), Some(img)) = (st.work_area, img) else { return false };
    let window =
        slint::PhysicalSize::new((window.0 * scale).round() as u32, (window.1 * scale).round() as u32);
    let (canvas_w, canvas_h) = canvas_physical_size(ui);
    let chrome = ((window.width as f64 - canvas_w).max(0.0), (window.height as f64 - canvas_h).max(0.0));
    if timing() {
        log_timing(&format!("window: {window:?} at {corner:?}, canvas {canvas_w}x{canvas_h}, scale {scale}"));
    }
    // (An open panel under the canvas is not there at the next start.)
    if !ui.get_dialog_open() {
        let cache = st.settings.window_cache.get_or_insert_with(WindowCache::default);
        cache.chrome_w = chrome.0 as u32;
        cache.chrome_h = chrome.1 as u32;
        cache.scale = scale as f32;
    }
    let mut area = area;
    if let Some((w, h)) = crate::screen::real_frame() {
        // Right after the start the menu bar may not be on the window yet: then at least the calculated height.
        let least = if ui.get_show_menubar() { area.frame_h } else { 0.0 };
        (area.frame_w, area.frame_h) = (w / scale, (h / scale).max(least));
    }
    let fit = crate::screen::Fit {
        img: (img.0 / scale, img.1 / scale),
        chrome: (chrome.0 / scale, chrome.1 / scale),
        min: st.settings.least_canvas.map(f64::from).into(),
    };
    let client = fit_window_size(fit.img, fit.chrome, area.client_max(), fit.min);
    let physical =
        slint::PhysicalSize::new((client.0 * scale).round() as u32, (client.1 * scale).round() as u32);
    if physical == window && !force {
        // It may have been moved to another monitor, where another size fits: KWin looks, now and then.
        if wayland_session() && st.placed_at.elapsed() > Duration::from_secs(2) {
            st.placed_at = Instant::now();
            crate::screen::place(&fit, false, keep_area(ui));
        }
        return false;
    }
    st.placed_at = Instant::now();
    // The size always by the program itself (works everywhere); the place: on Wayland only the compositor can
    // (KWin, through the script), elsewhere the program.
    let size = slint::LogicalSize::new(client.0 as f32, client.1 as f32);
    if wayland_session() {
        // Only one side may resize the window: two at once (the program and KWin) can leave a Wayland window
        // stuck without redrawing. KWin sizes and centres it; if it does not confirm, the program sets the size.
        let weak = ui.as_weak();
        let keep = keep_area(ui);
        let done = Box::new(move |area: Option<Screen>| {
            if area.is_none() {
                let _ = weak.upgrade_in_event_loop(move |ui| ui.window().set_size(size));
            }
            keep(area);
        });
        if !crate::screen::place(&fit, force, done) {
            ui.window().set_size(size);
        }
    } else {
        ui.window().set_size(size);
        if movable {
            place::move_to(ui.window(), area.centred(client), scale);
        }
    }
    physical != window
}

// ---------------------------------------------------------------------------------------------------------------
// Language, properties panel, settings window

/// `Some("hu")` etc. from the settings, or None = the system language.
fn apply_language(language: Option<&str>) {
    let code = language.map(str::to_string).unwrap_or_else(system_language);
    if let Err(err) = slint::select_bundled_translation(&code) {
        eprintln!("exoimageviewer: language '{code}' not available: {err}");
    }
}

/// The language of the texts that are not in the translations of the window (plugins): "hu", "de", or "en" and "".
fn shown_language() -> String {
    with_state(|st| st.settings.language.clone()).unwrap_or_else(system_language)
}

/// "hu" or "de" if the system language is one of the translations, otherwise "" (English).
fn system_language() -> String {
    let locale = sys_locale::get_locale().unwrap_or_default().to_lowercase();
    ["hu", "de"].into_iter().find(|code| locale.starts_with(code)).unwrap_or("").to_string()
}

/// Fills the properties panel for the shown image (only when it is open and the image changed).
fn update_info_panel(ui: &MainWindow, st: &mut AppState) {
    if !ui.get_show_sidebar() {
        return;
    }
    let path = match (&st.pdf, &st.video) {
        (Some(pdf), _) => Some(pdf.path().to_path_buf()),
        (_, Some(video)) => Some(video.path().to_path_buf()),
        _ => st.shown.as_ref().map(|shown| shown.loaded.path.clone()),
    };
    if path.is_some() && path == st.info_path {
        return;
    }
    let lines = match (&st.pdf, &st.video) {
        (Some(pdf), _) => pdf::info_lines(pdf),
        (_, Some(video)) => video::info_lines(video),
        _ => match &st.shown {
            Some(shown) => {
                let notes = crate::sealed::read_notes(&shown.loaded.path);
                notes::show(ui, Some((&shown.loaded.path, &notes)));
                details::show(ui, Some(&shown.loaded.path));
                image_info(&shown.loaded, &notes)
            }
            None => Vec::new(),
        },
    };
    if st.pdf.is_some() || st.shown.is_none() {
        notes::show(ui, None);
        details::show(ui, None);
    }
    let rows: Vec<InfoRow> = if lines.is_empty() {
        vec![InfoRow { key: "no-image".into(), value: SharedString::new(), heading: false }]
    } else {
        lines
            .iter()
            .map(|l| InfoRow { key: l.key.into(), value: l.value.clone().into(), heading: l.heading })
            .collect()
    };
    ui.set_info_rows(ModelRc::new(VecModel::from(rows)));
    fill_info_cards(ui, &lines);
    let histogram = st.current_image().map(|img| histogram(img, 64)).unwrap_or_default();
    ui.set_histogram(ModelRc::new(VecModel::from(histogram)));
    st.gps = path.as_deref().filter(|_| st.pdf.is_none() && st.video.is_none()).and_then(gps_position);
    ui.set_map_image(slint::Image::default());
    ui.set_map_loading(false);
    ui.set_map_failed(false);
    st.info_path = path;
}

/// The cards of the panel from the lines of `image_info` (camera with exposure chips, file, description, place).
fn fill_info_cards(ui: &MainWindow, lines: &[InfoLine]) {
    let get = |key: &str| {
        lines.iter().find(|l| !l.heading && l.key == key).map(|l| l.value.clone()).unwrap_or_default()
    };
    let join = |parts: &[String], sep: &str| {
        parts.iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(sep)
    };
    let strings = |items: Vec<String>| {
        let items: Vec<SharedString> = items.into_iter().filter(|s| !s.is_empty()).map(Into::into).collect();
        ModelRc::new(VecModel::from(items))
    };

    // "Canon Canon EOS R6": the model often repeats the make.
    let (make, model) = (get("make"), get("model"));
    let camera = if model.to_lowercase().starts_with(&make.to_lowercase()) {
        model
    } else {
        join(&[make, model], " ")
    };
    ui.set_info_camera_title(camera.into());
    ui.set_info_camera_sub(get("lens").into());
    let iso = get("iso");
    let iso = if iso.is_empty() { iso } else { format!("ISO {iso}") };
    ui.set_info_chips(strings(vec![get("aperture"), get("exposure-time"), iso, get("focal-length")]));

    ui.set_info_file_title(get("name").into());
    ui.set_info_file_lines(strings(vec![
        join(&[get("size"), get("format")], " · "),
        get("dimensions"),
        get("taken"),
        get("modified"),
    ]));

    ui.set_info_gps(join(&[get("latitude"), get("longitude"), get("altitude")], "\n").into());
}

/// "Copy all": every line of the panel as text (headings and "label: value").
fn copy_info(ui: &MainWindow) {
    use slint::Model;
    let t = tr(ui);
    let mut text = String::new();
    for row in ui.get_info_rows().iter() {
        let label = t.invoke_info_label(row.key.clone());
        if row.heading {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!("{label}\n"));
        } else if row.value.is_empty() {
            text.push_str(&format!("{label}\n"));
        } else {
            text.push_str(&format!("{label}: {}\n", row.value));
        }
    }
    ui.invoke_copy_text(text.into());
    ui.set_info_note(t.invoke_info_copied());
}

/// "Load map": OpenStreetMap tiles around the position, fetched in the background (2x the panel size for a sharp
/// picture on scaled screens).
fn load_map(ui: &MainWindow) {
    let Some(((lat, lon), path)) = with_state(|st| st.gps.zip(st.info_path.clone())) else { return };
    ui.set_map_loading(true);
    ui.set_map_failed(false);
    std::thread::spawn(move || {
        let failed = std::sync::atomic::AtomicBool::new(false);
        let map = crate::map::render(lat, lon, crate::map::ZOOM, 524, 300, |z, x, y| {
            let tile = crate::map::osm_tile(z, x, y);
            if tile.is_none() {
                failed.store(true, Ordering::Relaxed);
            }
            tile
        });
        let failed = failed.load(Ordering::Relaxed);
        let (w, h) = map.dimensions();
        let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(map.as_raw(), w, h);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else {
                return;
            };
            // The user may have paged on meanwhile.
            if with_state(|st| st.info_path.as_ref() != Some(&path)) {
                return;
            }
            ui.set_map_loading(false);
            ui.set_map_failed(failed);
            if !failed {
                ui.set_map_image(slint::Image::from_rgba8(buffer));
            }
        });
    });
}

/// Reads the GPS position once per shown file (for the menu items; the properties panel reads it too).
fn refresh_gps(ui: &MainWindow, st: &mut AppState) {
    let path = st.shown.as_ref().map(|shown| shown.loaded.path.clone());
    if path != st.gps_for {
        st.gps = path.as_deref().and_then(gps_position);
        st.gps_for = path;
    }
    ui.set_has_gps(st.gps.is_some());
}

/// "47.497912, 19.040235" to the clipboard (decimal point whatever the language: maps expect it).
fn copy_gps(ui: &MainWindow) {
    if let Some((lat, lon)) = with_state(|st| st.gps) {
        ui.invoke_copy_text(format!("{lat:.6}, {lon:.6}").into());
        ui.set_info_note(tr(ui).invoke_gps_copied());
    }
}

/// The shown (edited) image as the desktop wallpaper; written and set on a worker thread.
fn set_wallpaper(ui: &MainWindow, index: i32) {
    let Some(&mode) = crate::wallpaper::ALL_MODES.get(index.max(0) as usize) else { return };
    // (It would lie on the disk for everybody to see.)
    let sealed =
        |st: &mut AppState| st.shown.as_ref().is_some_and(|s| crate::sealed::is_sealed(&s.loaded.path));
    if with_state(sealed) {
        ui.set_info_note(tr(ui).invoke_sealed_no_wallpaper());
        return;
    }
    let Some((img, own)) = with_state(|st| Some((tone::finished_image(st)?, colours::of_shown(st).cloned())))
    else {
        return;
    };
    let weak = ui.as_weak();
    // One after the other: a quick second choice waits for the first.
    let before = WALLPAPER_JOB.with(|job| job.borrow_mut().take());
    let spawned = std::thread::Builder::new().name("wallpaper".into()).spawn(move || {
        if let Some(before) = before {
            let _ = before.join();
        }
        let result = crate::wallpaper::folder().ok_or_else(|| "no data folder".to_string()).and_then(|dir| {
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string();
            let file = crate::wallpaper::write_copy(&colours::usual(img, own.as_ref()), &dir, &stamp)?;
            crate::wallpaper::set(&file, mode, crate::wallpaper::desktop())?;
            // Only now nobody needs the old copy any more.
            crate::wallpaper::remove_others(&dir, &file);
            Ok(())
        });
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(()) => ui.set_info_note(tr(&ui).invoke_wallpaper_set()),
            Err(err) => ui.set_info_text(tr(&ui).invoke_wallpaper_failed(err.into())),
        });
    });
    match spawned {
        Ok(job) => WALLPAPER_JOB.with(|slot| *slot.borrow_mut() = Some(job)),
        Err(err) => ui.set_info_text(tr(ui).invoke_wallpaper_failed(err.to_string().into())),
    }
}

/// A map service button: the photo's position in the browser.
fn open_map(ui: &MainWindow, service: &str) {
    let result = with_state(|st| {
        let (lat, lon) = st.gps?;
        let url = map_url(service, lat, lon)?;
        Some(st.platform.open_url(&url).map_err(|e| e.to_string()))
    });
    if let Some(Err(err)) = result {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.into()));
    }
}

fn rect_field([x, y, w, h]: [u32; 4]) -> crate::RectField {
    let number = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
    crate::RectField { x: number(x), y: number(y), w: number(w), h: number(h) }
}

#[derive(Debug, PartialEq)]
enum WrongKeys {
    /// No key combination: the old one stays.
    None(String),
    /// Already used by one above it: the lower one gets none.
    Twice(String),
}

type KeysOfKinds = std::collections::BTreeMap<String, String>;

/// The keys of the stand-by as typed, one for each of `SHOT_KINDS` ("" = none), and what was wrong with them.
fn typed_keys(typed: &[String], old: &KeysOfKinds) -> (KeysOfKinds, Option<WrongKeys>) {
    let (mut keys, mut wrong) = (KeysOfKinds::new(), None);
    for (kind, text) in crate::settings::SHOT_KINDS.iter().zip(typed) {
        if text.trim().is_empty() {
            continue;
        }
        let new = match crate::hotkey::Shortcut::parse(text) {
            Some(shortcut) => shortcut.to_string(),
            None => {
                wrong = Some(WrongKeys::None(text.clone()));
                let Some(old) = old.get(*kind) else { continue };
                old.clone()
            }
        };
        if keys.values().any(|used| *used == new) {
            wrong = Some(WrongKeys::Twice(new));
        } else {
            keys.insert(kind.to_string(), new);
        }
    }
    (keys, wrong)
}

fn browse(window: &SettingsWindow, field: i32) {
    let folder_field = |old: SharedString| {
        let old = crate::settings::expand_home(&old);
        // (A folder that will be made later: the one above it.)
        let start = old.ancestors().find(|dir| dir.is_dir()).map(Path::to_path_buf);
        let dialog = dialogs::file_dialog();
        let dialog = if let Some(start) = start { dialog.set_directory(start) } else { dialog };
        dialog.pick_folder().map(|dir| dir.display().to_string())
    };
    let program = || dialogs::file_dialog().pick_file().map(|file| file.display().to_string());
    match field {
        0 => {
            if let Some(program) = program() {
                window.set_image_browser(program.into());
            }
        }
        // (The common folder of the AI programs.)
        5 => {
            if let Some(folder) = folder_field(window.get_common_models()) {
                window.set_common_models(folder.into());
                window.invoke_models_folder_edited();
            }
        }
        4 => {
            if let Some(folder) = folder_field(window.get_models_folder()) {
                window.set_models_folder(folder.into());
                window.invoke_models_folder_edited();
            }
        }
        1 => {
            if let Some(program) = program() {
                window.set_shot_command(format!("\"{program}\" {{file}}").into());
            }
        }
        2 => {
            if let Some(folder) = folder_field(window.get_shot_folder()) {
                window.set_shot_folder(folder.into());
            }
        }
        _ => {
            if let Some(folder) = folder_field(window.get_series_folder()) {
                window.set_series_folder(folder.into());
            }
        }
    }
}

fn open_settings(ui: &MainWindow) {
    let exists = SETTINGS_WINDOW.with(|cell| cell.borrow().is_some());
    if !exists {
        let window = match SettingsWindow::new() {
            Ok(window) => window,
            Err(err) => {
                eprintln!("exoimageviewer: cannot open the settings window: {err}");
                return;
            }
        };
        let weak = ui.as_weak();
        window.on_ok(move || {
            if let Some(ui) = weak.upgrade() {
                apply_settings_window(&ui);
            }
        });
        window.window().on_close_requested(|| {
            skins::leave_settings(false);
            slint::CloseRequestResponse::HideWindow
        });
        window.on_cancel(|| {
            skins::leave_settings(false);
            SETTINGS_WINDOW.with(|cell| {
                if let Some(window) = cell.borrow().as_ref() {
                    let _ = window.hide();
                }
            })
        });
        let weak = window.as_weak();
        window.on_types_all(move |tab, on| {
            use slint::Model;
            let Some(types) = weak.upgrade().map(|window| window.get_types()) else { return };
            for place in 0..types.row_count() {
                if let Some(mut row) = types.row_data(place).filter(|row| row.tab == tab) {
                    row.on = on;
                    types.set_row_data(place, row);
                }
            }
        });
        let weak = window.as_weak();
        window.on_types_typed(move |text| {
            if let Some(window) = weak.upgrade() {
                window.set_types_known(filetypes::known_ones(&text).join(", ").into());
            }
        });
        // The ten favourite folders: one model shared by the window and this code.
        let model = std::rc::Rc::new(VecModel::from(vec![SharedString::new(); 10]));
        window.set_favorites(ModelRc::from(model.clone()));
        let edited = model.clone();
        window.on_favorite_edited(move |index, text| {
            use slint::Model;
            if (0..10).contains(&index) {
                edited.set_row_data(index as usize, text);
            }
        });
        let browsed = model.clone();
        window.on_browse_favorite(move |index| {
            use slint::Model;
            let current = browsed.row_data(index as usize).unwrap_or_default();
            let mut dialog = dialogs::file_dialog();
            if !current.is_empty() {
                dialog = dialog.set_directory(current.as_str());
            } else if let Some(folder) = with_state(|st| {
                // An empty slot starts in the folder of the shown image.
                current_file(st).and_then(|file| file.parent().map(Path::to_path_buf))
            }) {
                dialog = dialog.set_directory(folder);
            }
            if let Some(folder) = dialog.pick_folder() {
                browsed.set_row_data(index as usize, folder.display().to_string().into());
            }
        });
        FAVORITES_MODEL.with(|cell| *cell.borrow_mut() = Some(model));
        let weak = ui.as_weak();
        window.on_toggle_integration(move || {
            if let Some(ui) = weak.upgrade() {
                toggle_integration(&ui);
            }
        });
        let weak = window.as_weak();
        window.on_browse(move |field| {
            if let Some(window) = weak.upgrade() {
                browse(&window, field);
            }
        });
        window.on_keys_caught(|text, ctrl, alt, shift, logo| {
            let caught = crate::hotkey::Shortcut::pressed(&text, [ctrl, alt, shift, logo]);
            caught.map(|keys| keys.to_string()).unwrap_or_default().into()
        });
        let weak = window.as_weak();
        window.on_rect_from_selection(move || {
            let Some(window) = weak.upgrade() else { return };
            let selection = with_state(|st| st.selection);
            window.set_no_selection(selection.is_none());
            if let Some(s) = selection {
                window.set_rect(rect_field([s.x, s.y, s.w, s.h]));
            }
        });
        window.set_settings_file(Settings::path().display().to_string().into());
        window.on_open_settings_folder(|| {
            let path = Settings::path();
            if let Some(folder) = path.parent() {
                let _ = with_state(|st| st.platform.open_url(&folder.display().to_string()));
            }
        });
        skins::dress(&window);
        editors::connect_settings(&window);
        status::connect_settings(&window);
        plugins::connect_settings(&window);
        models::connect_settings(&window);
        assistant::connect_settings(&window);
        image_editor::connect_settings(&window);
        cloud::connect_settings(&window);
        ollama::connect_settings(&window);
        toolbar::connect_settings(&window);
        skins::connect_settings(&window);
        SETTINGS_WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
    }
    // Favourites into the shared model.
    let favorites = with_state(|st| st.settings.favorites.clone());
    FAVORITES_MODEL.with(|cell| {
        use slint::Model;
        if let Some(model) = cell.borrow().as_ref() {
            for (index, folder) in favorites.iter().enumerate() {
                let text = folder.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                model.set_row_data(index, text.into());
            }
        }
    });
    // Fill in the current values every time it opens (a cancelled edit is forgotten).
    let settings = with_state(|st| st.settings.clone());
    SETTINGS_WINDOW.with(|cell| {
        let cell = cell.borrow();
        let Some(window) = cell.as_ref() else { return };
        editors::fill_settings(window);
        toolbar::fill_settings(&settings.toolbar);
        skins::fill_settings(window);
        window.set_language_index(match settings.language.as_deref() {
            Some("en") => 1,
            Some("hu") => 2,
            Some("de") => 3,
            _ => 0,
        });
        window.set_sort_index(if settings.sort == SortOrder::Modified { 1 } else { 0 });
        window.set_window_mode_index(if settings.window_mode == WindowMode::Fixed { 1 } else { 0 });
        window.set_jpeg_quality(i32::from(settings.jpeg_quality));
        window.set_png_index(match settings.png_compression {
            PngLevel::Fast => 0,
            PngLevel::Default => 1,
            PngLevel::Best => 2,
        });
        window.set_webp_lossless(settings.webp_lossless);
        window.set_webp_quality(settings.webp_quality.round() as i32);
        window.set_ask_save_options(settings.ask_save_options);
        window.set_single_instance(settings.single_instance);
        window.set_hud_position(settings.hud_position);
        window.set_shot_open(settings.screenshot.open_in_viewer);
        window.set_shot_clipboard(settings.screenshot.to_clipboard);
        window.set_shot_save(settings.screenshot.save_to_file);
        let format = ShotFormat::ALL.iter().position(|f| *f == settings.screenshot.format).unwrap_or(0);
        window.set_shot_format(format as i32);
        window.set_shot_method_offered(cfg!(target_os = "linux"));
        let method = ShotMethod::ALL.iter().position(|m| *m == settings.screenshot.method).unwrap_or(0);
        window.set_shot_method(method as i32);
        window.set_shot_command(settings.screenshot.command.clone().into());
        let mut looks = crate::theme::looks();
        // A chosen one that is not there now stays chosen.
        if !settings.look.is_empty() && !looks.contains(&settings.look) {
            looks.push(settings.look.clone());
        }
        let place = looks.iter().position(|look| *look == settings.look).map_or(0, |i| i + 1);
        window.set_look_offered(!looks.is_empty());
        let system = std::iter::once(window.invoke_as_the_system());
        let looks: Vec<SharedString> = system.chain(looks.iter().map(SharedString::from)).collect();
        window.set_looks(ModelRc::new(VecModel::from(looks)));
        window.set_look_index(place as i32);
        window.set_shot_folder(settings.screenshot.folder.display().to_string().into());
        window.set_shot_pattern(settings.screenshot.name_pattern.clone().into());
        window.set_series_folder(settings.series.folder.display().to_string().into());
        window.set_series_name(settings.series.name_pattern.clone().into());
        window.set_shot_pointer(settings.screenshot.pointer);
        window.set_shot_delay(settings.screenshot.delay_s as i32);
        window.set_rect(rect_field(settings.screenshot.rect));
        window.set_no_selection(false);
        let keys =
            |kind: &&str| SharedString::from(settings.standby.keys.get(*kind).map_or("", String::as_str));
        let keys: Vec<SharedString> = crate::settings::SHOT_KINDS.iter().map(keys).collect();
        window.set_standby_keys(ModelRc::new(VecModel::from(keys)));
        window.set_standby_into_series(settings.standby.into_series);
        window.set_hud_date(settings.hud_date);
        window.set_prefetch_mb(settings.prefetch_mb as i32);
        window.set_wrap_around(settings.wrap_around);
        window.set_wheel_index(i32::from(settings.wheel_zooms));
        window.set_theme_index(THEMES.iter().position(|t| *t == settings.theme).unwrap_or(0) as i32);
        window.set_transparency_index(
            TRANSPARENCIES.iter().position(|t| *t == settings.transparency).unwrap_or(0) as i32,
        );
        window.set_escape_quits(settings.escape_quits);
        window.set_show_menubar(ui.get_show_menubar());
        window.set_show_toolbar(ui.get_show_toolbar());
        window.set_show_statusbar(ui.get_show_statusbar());
        window.set_show_strip(ui.get_show_strip());
        window.set_see_through_menus(settings.see_through_menus);
        window.set_magnifier_size(settings.magnifier.size as i32);
        window.set_colour_profiles(settings.colour_profiles);
        window.set_least_w(settings.least_canvas[0] as i32);
        window.set_least_h(settings.least_canvas[1] as i32);
        let own = settings.canvas_color.unwrap_or([64, 64, 64]);
        window.set_canvas_index(match settings.canvas_color {
            None => 0,
            Some(color) => CANVAS_COLORS.iter().position(|c| *c == color).map_or(4, |i| i as i32 + 1),
        });
        window.set_canvas_text(color_hex(own).into());
        let types: Vec<TypeRow> = filetypes::FILE_TYPES
            .iter()
            .map(|of| TypeRow {
                tab: of.kind as i32,
                name: of.name.into(),
                types: of.endings.join(" ").into(),
                more: settings.types_more.get(of.name).map(String::as_str).unwrap_or_default().into(),
                on: of.is_on(&settings.types_off, &settings.types_on),
            })
            .collect();
        window.set_types(ModelRc::new(VecModel::from(types)));
        window.set_types_round(window.get_types_round().wrapping_add(1));
        window.set_own_open(false);
        window.set_video_tour(settings.video_tour);
        assistant::fill(window);
        image_editor::fill(window);
        ollama::fill(window);
        plugins::fill_settings(window, &plugins::switched(&settings));
        window.set_image_browser(settings.image_browser.clone().unwrap_or_default().into());
        dialogs::show_centred(ui, window, (680.0, 640.0));
    });
    show_integration_state(ui);
    status::look(ui);
}

/// The status line and button of the "System" tab.
fn show_integration_state(ui: &MainWindow) {
    use crate::integrate::{self, IntegrationState};
    let t = tr(ui);
    let available = integrate::available();
    let exe = crate::integrate::program_file();
    let (installed, text) = match integrate::state(&exe) {
        IntegrationState::Installed => (true, t.invoke_integration_installed()),
        IntegrationState::OtherLocation(path) => {
            (false, t.invoke_integration_elsewhere(path.display().to_string().into()))
        }
        IntegrationState::NotInstalled => (false, t.invoke_integration_missing()),
    };
    let info = if !available {
        t.invoke_integration_info("none".into())
    } else if cfg!(windows) {
        t.invoke_integration_info("windows".into())
    } else {
        t.invoke_integration_info("linux".into())
    };
    SETTINGS_WINDOW.with(|cell| {
        if let Some(window) = cell.borrow().as_ref() {
            window.set_integration_available(available);
            window.set_integration_info(info);
            window.set_integration_installed(installed);
            window.set_integration_status(text);
        }
    });
}

/// The button of the "System" tab: integrate, or remove the integration (acts at once).
fn toggle_integration(ui: &MainWindow) {
    use crate::integrate;
    let exe = crate::integrate::program_file();
    let result = if integrate::state(&exe) == integrate::IntegrationState::Installed {
        integrate::remove()
    } else {
        integrate::install(&exe)
    };
    if let Err(err) = result {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
    }
    show_integration_state(ui);
}

/// OK in the settings window: take over the values, apply what can be applied at once, save.
/// The look chosen in the list: "" for the first line, "as the system".
fn chosen_look(window: &SettingsWindow) -> String {
    use slint::Model;
    let index = window.get_look_index().max(0) as usize;
    if index == 0 {
        return String::new();
    }
    window.get_looks().row_data(index).unwrap_or_default().to_string()
}

/// White, black and grey of the list "Around the image" (between "as the program" and an own colour).
const CANVAS_COLORS: [[u8; 3]; 3] = [[255, 255, 255], [0, 0, 0], [128, 128, 128]];

/// The "View" and "File types" tabs. True: the images of a folder are others now.
fn apply_view_settings(ui: &MainWindow, window: &SettingsWindow) -> bool {
    use slint::Model;
    // "OK" with the form of a button still open: it counts, too.
    if window.get_own_open() {
        window.invoke_own_done();
    }
    let color = match window.get_canvas_index() {
        0 => None,
        i @ 1..=3 => Some(CANVAS_COLORS[i as usize - 1]),
        _ => parse_hex_color(&window.get_canvas_text())
            .map(|[r, g, b, _]| [r, g, b])
            .or(with_state(|st| st.settings.canvas_color)),
    };
    let (mut off, mut on) = (Vec::new(), Vec::new());
    let mut more = BTreeMap::new();
    for (row, of) in window.get_types().iter().zip(filetypes::FILE_TYPES) {
        // (Only what is other than usual.)
        if row.on == of.quiet {
            let list = if row.on { &mut on } else { &mut off };
            list.extend(of.endings.iter().map(|ending| ending.to_string()));
        }
        let added = filetypes::cleaned(&row.more);
        if !added.is_empty() {
            more.insert(of.name.to_string(), added);
        }
    }
    ui.set_show_toolbar(window.get_show_toolbar());
    ui.set_show_statusbar(window.get_show_statusbar());
    ui.set_show_strip(window.get_show_strip());
    crate::theme::see_through_menus(window.get_see_through_menus());
    show_canvas_color(ui, color);
    filetypes::choose(&off, &on, &more);
    let videos_changed = plugins::take_settings(ui, window);
    with_state(|st| {
        let s = &mut st.settings;
        s.show_strip = window.get_show_strip();
        s.video_tour = window.get_video_tour();
        s.see_through_menus = window.get_see_through_menus();
        s.show_toolbar = window.get_show_toolbar();
        (s.toolbar, s.own_buttons) = toolbar::from_settings_window(ui);
        s.show_statusbar = window.get_show_statusbar();
        s.magnifier.size = window.get_magnifier_size().max(0) as u32;
        s.colour_profiles = window.get_colour_profiles();
        s.least_canvas = [window.get_least_w().max(0) as u32, window.get_least_h().max(0) as u32];
        s.canvas_color = color;
        let types_changed = s.types_off != off || s.types_on != on || s.types_more != more;
        (s.types_off, s.types_on, s.types_more) = (off, on, more);
        strip::follow(ui, st);
        types_changed || videos_changed
    })
}

fn apply_settings_window(ui: &MainWindow) {
    let values = SETTINGS_WINDOW.with(|cell| {
        let cell = cell.borrow();
        let window = cell.as_ref()?;
        let _ = window.hide();
        Some((
            window.get_language_index(),
            window.get_sort_index(),
            window.get_window_mode_index(),
            window.get_jpeg_quality(),
            window.get_prefetch_mb(),
            window.get_wrap_around(),
            window.get_escape_quits(),
            window.get_show_menubar(),
        ))
    });
    let Some((language, sort, mode, quality, prefetch, wrap, escape, menubar)) = values else { return };
    let browser = SETTINGS_WINDOW
        .with(|cell| cell.borrow().as_ref().map(|w| w.get_image_browser().trim().to_string()))
        .unwrap_or_default();
    let saving = SETTINGS_WINDOW.with(|cell| {
        cell.borrow().as_ref().map(|w| {
            (
                w.get_png_index(),
                w.get_webp_lossless(),
                w.get_webp_quality(),
                w.get_ask_save_options(),
                w.get_single_instance(),
                w.get_hud_position(),
                w.get_hud_date(),
            )
        })
    });
    let Some((png, webp_lossless, webp_quality, ask_options, single, hud_position, hud_date)) = saving else {
        return;
    };
    let shot = SETTINGS_WINDOW.with(|cell| {
        cell.borrow().as_ref().map(|w| crate::settings::ScreenshotSettings {
            open_in_viewer: w.get_shot_open(),
            to_clipboard: w.get_shot_clipboard(),
            save_to_file: w.get_shot_save(),
            format: ShotFormat::ALL.get(w.get_shot_format().max(0) as usize).copied().unwrap_or_default(),
            folder: crate::settings::expand_home(&w.get_shot_folder()),
            name_pattern: w.get_shot_pattern().trim().to_string(),
            method: ShotMethod::ALL.get(w.get_shot_method().max(0) as usize).copied().unwrap_or_default(),
            command: w.get_shot_command().trim().to_string(),
            pointer: w.get_shot_pointer(),
            delay_s: w.get_shot_delay().max(1) as u32,
            rect: {
                let r = w.get_rect();
                [r.x, r.y, r.w, r.h].map(|n| n.max(0) as u32)
            },
        })
    });
    let standby = SETTINGS_WINDOW.with(|cell| {
        use slint::Model;
        let keys = |w: &SettingsWindow| w.get_standby_keys().iter().map(String::from).collect::<Vec<_>>();
        cell.borrow().as_ref().map(|w| (keys(w), w.get_standby_into_series()))
    });
    if let Some((typed, into_series)) = standby {
        let old = with_state(|st| st.settings.standby.keys.clone());
        let (keys, wrong) = typed_keys(&typed, &old);
        with_state(|st| {
            st.settings.standby.keys = keys;
            st.settings.standby.into_series = into_series;
        });
        match wrong {
            Some(WrongKeys::None(keys)) => ui.set_info_text(tr(ui).invoke_no_shortcut(keys.into())),
            Some(WrongKeys::Twice(keys)) => ui.set_info_text(tr(ui).invoke_shortcut_twice(keys.into())),
            None => {}
        }
    }
    with_state(|st| editors::offer(ui, st));
    let view = SETTINGS_WINDOW.with(|cell| {
        cell.borrow().as_ref().map(|w| (w.get_wheel_index(), w.get_theme_index(), w.get_transparency_index()))
    });
    if let Some((wheel, theme, transparency)) = view {
        with_state(|st| st.settings.wheel_zooms = wheel == 1);
        let theme = THEMES.get(theme.max(0) as usize).copied().unwrap_or_default();
        let look = SETTINGS_WINDOW.with(|cell| cell.borrow().as_ref().map(chosen_look)).unwrap_or_default();
        let skin_changed = skins::leave_settings(true);
        let changed = with_state(|st| {
            let changed = skin_changed || theme != st.settings.theme || look != st.settings.look;
            st.settings.look = look;
            changed
        });
        if changed {
            set_theme(ui, theme);
        }
        set_transparency(ui, TRANSPARENCIES.get(transparency.max(0) as usize).copied().unwrap_or_default());
    }
    let series = SETTINGS_WINDOW.with(|cell| {
        let folder_and_name = |w: &SettingsWindow| {
            (crate::settings::expand_home(&w.get_series_folder()), w.get_series_name().trim().to_string())
        };
        cell.borrow().as_ref().map(folder_and_name)
    });
    let types_changed = SETTINGS_WINDOW
        .with(|cell| cell.borrow().as_ref().map(|window| apply_view_settings(ui, window)))
        .unwrap_or_default();
    let favorites: Vec<Option<PathBuf>> = FAVORITES_MODEL.with(|cell| {
        use slint::Model;
        let cell = cell.borrow();
        (0..10)
            .map(|i| {
                let text = cell.as_ref().and_then(|m| m.row_data(i)).unwrap_or_default();
                (!text.trim().is_empty()).then(|| PathBuf::from(text.trim()))
            })
            .collect()
    });

    let mut other_favorites = false;
    let (sort_changed, mode_now_fit, language) = with_state(|st| {
        let s = &mut st.settings;
        s.language = match language {
            1 => Some("en".to_string()),
            2 => Some("hu".to_string()),
            3 => Some("de".to_string()),
            _ => None,
        };
        let new_sort = if sort == 1 { SortOrder::Modified } else { SortOrder::Name };
        let sort_changed = new_sort != s.sort;
        s.sort = new_sort;
        let new_mode = if mode == 1 { WindowMode::Fixed } else { WindowMode::FitImage };
        let mode_now_fit = new_mode == WindowMode::FitImage && s.window_mode != WindowMode::FitImage;
        s.window_mode = new_mode;
        s.jpeg_quality = quality.clamp(1, 100) as u8;
        s.png_compression = match png {
            0 => PngLevel::Fast,
            2 => PngLevel::Best,
            _ => PngLevel::Default,
        };
        s.webp_lossless = webp_lossless;
        s.webp_quality = webp_quality.clamp(0, 100) as f32;
        s.ask_save_options = ask_options;
        s.single_instance = single;
        s.hud_position = hud_position;
        s.hud_date = hud_date;
        if let Some(shot) = shot {
            let defaults = crate::settings::ScreenshotSettings::default();
            s.screenshot = crate::settings::ScreenshotSettings {
                folder: if shot.folder.as_os_str().is_empty() { defaults.folder } else { shot.folder },
                name_pattern: if shot.name_pattern.is_empty() {
                    defaults.name_pattern
                } else {
                    shot.name_pattern
                },
                ..shot
            };
        }
        if let Some((folder, name)) = series {
            let defaults = crate::settings::SeriesSettings::default();
            s.series.folder = if folder.as_os_str().is_empty() { defaults.folder } else { folder };
            s.series.name_pattern = if name.is_empty() { defaults.name_pattern } else { name };
        }
        s.prefetch_mb = prefetch.max(128) as u32; // used from the next start (the cache size is fixed)
        s.wrap_around = wrap;
        s.escape_quits = escape;
        s.show_menubar = menubar;
        if let Some(programs) = editors::from_settings_window() {
            s.programs = programs;
        }
        s.image_browser = (!browser.is_empty()).then_some(browser);
        other_favorites = s.favorites[..] != favorites[..];
        for (slot, folder) in s.favorites.iter_mut().zip(favorites) {
            *slot = folder;
        }
        if let Err(err) = s.save() {
            eprintln!("exoimageviewer: could not save the settings: {err:#}");
        }
        (sort_changed, mode_now_fit, s.language.clone())
    });
    let kde = with_state(|st| {
        crate::screenshot::use_settings(&st.settings.screenshot);
        ui.set_screenshot_wait(st.settings.screenshot.delay_s as i32);
        st.platform.name() == "linux-kde"
    });
    ui.set_screenshot_area_enabled(crate::screenshot::area_available(kde));

    apply_language(language.as_deref());
    plugins::offer(ui);
    if other_favorites {
        tree::refresh(ui, true);
    }
    ui.set_show_menubar(menubar);
    bars::refresh(ui);
    ui.set_show_hud_position(hud_position);
    ui.set_show_hud_date(hud_date);
    if mode_now_fit {
        if with_state(|st| st.work_area.is_none()) {
            let cache = with_state(|st| st.settings.window_cache);
            let (area, _) = find_work_area(ui, cache.as_ref());
            with_state(|st| st.work_area = area);
        }
        with_state(|st| place_window_for_image(ui, st, true));
    }
    if sort_changed || types_changed {
        // Read the folder again in the new order; the current image stays (it comes from the cache). With unsaved
        // changes the list is only sorted: no question for a setting, and nothing is lost.
        if with_state(|st| st.is_dirty()) {
            with_state(|st| {
                let sort = st.settings.sort;
                if let Some(folder) = st.folder.as_mut() {
                    folder.set_sort(sort);
                }
                update_status(ui, st);
            });
        } else {
            run_action(ui, AfterAsk::Reorder);
        }
    }
}

/// Runs on the UI thread when the prefetcher has news.
fn handle_prefetch_events() {
    let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else { return };
    while let Some(event) = with_state(|st| st.prefetch.try_recv()) {
        let compared = with_state(|st| match &event {
            PrefetchEvent::Ready(path) => compare::arrived(&ui, st, path, None),
            PrefetchEvent::Failed(path, err) => compare::arrived(&ui, st, path, Some(err)),
        });
        if compared {
            continue;
        }
        match event {
            PrefetchEvent::Ready(path) => {
                sealed::arrived(&ui, &path);
                let prepared = with_state(|st| {
                    if st.waiting.as_ref() == Some(&path) {
                        st.prefetch.get(&path)
                    } else {
                        None // a neighbour, or the user paged on meanwhile
                    }
                });
                if let Some(prepared) = prepared {
                    display(&ui, prepared);
                }
            }
            PrefetchEvent::Failed(path, err) => {
                if with_state(|st| st.waiting.as_ref() == Some(&path)) {
                    let t = tr(&ui);
                    if crate::sealed::is_locked(&err) {
                        sealed::refused(&ui, &path);
                    } else {
                        let message = t.invoke_load_failed(file_name(&path).into(), error_text(&t, &err));
                        show_without_image(&ui, message);
                    }
                    // Instead of "Loading ...".
                    let place = with_state(|st| st.folder.as_ref().map(place_in));
                    let parts =
                        std::iter::once(("name", file_name(&path))).chain(place.map(|p| ("place", p)));
                    set_status_parts(&ui, parts.collect());
                }
            }
        }
    }
}

fn error_text(t: &Tr<'_>, err: &LoadError) -> SharedString {
    match err {
        err if crate::sealed::is_locked(err) => t.invoke_sealed_short(),
        LoadError::Io(io) => t.invoke_cannot_read(io.to_string().into()),
        LoadError::Unsupported => t.invoke_unsupported(),
        LoadError::Decode(detail) => t.invoke_damaged(detail.into()),
        LoadError::TooLarge { width, height } => t.invoke_too_large(*width as i32, *height as i32),
        LoadError::TooComplex => t.invoke_too_complex(),
        LoadError::NoPlugin => t.invoke_no_plugin(),
    }
}

fn navigate(ui: &MainWindow, delta: i32) {
    // While an image is still loading, paging waits (otherwise a second wheel notch jumps one image further).
    if with_state(|st| st.waiting.is_some() && st.requested_at.elapsed() < Duration::from_secs(10)) {
        return;
    }
    let next = with_state(|st| {
        let wrap = st.settings.wrap_around;
        let folder = st.folder.as_mut()?;
        let before = folder.position();
        let path = if delta > 0 { folder.next(wrap) } else { folder.prev(wrap) }?.to_path_buf();
        let after = folder.position();
        // Went round the end (red glow on the on-image position, like the old JSImageViewer).
        let wrapped = (delta > 0 && after < before) || (delta < 0 && after > before);
        Some((path, wrapped))
    });
    if let Some((path, wrapped)) = next {
        ui.set_hud_wrapped(wrapped);
        show_path(ui, path);
    } else if let Some(count) = with_state(|st| st.folder.as_ref().map(FolderList::len)) {
        // The end of the folder: without a word it would look as if the program were stuck.
        ui.set_canvas_note(tr(ui).invoke_folder_end(delta > 0, count < 2));
    }
}

fn jump(ui: &MainWindow, go: fn(&mut FolderList) -> Option<&Path>) {
    if with_state(|st| st.waiting.is_some() && st.requested_at.elapsed() < Duration::from_secs(10)) {
        return;
    }
    let target = with_state(|st| st.folder.as_mut().and_then(|folder| go(folder).map(Path::to_path_buf)));
    if let Some(path) = target {
        show_path(ui, path);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Zoom, wheel, mouse

/// Changes the view with `f`, remembers how it should follow window resizes, draws again.
/// "Fit": the whole image in the window; where the window follows the image (setting), it takes the image's size again.
fn fit_all(ui: &MainWindow) {
    if pdf::zoom(ui, pdf::Zoom::Fit(crate::pdf::Fit::Page)) {
        return;
    }
    change_view(ui, FitMode::Window, ViewState::fit_window);
    with_state(|st| fit_window_to_image(ui, st));
}

/// A panel under the picture came or went. Zooming while it is open is only for the work with it: a picture that filled
/// the window before does so again afterwards, however the panel was closed.
fn panel_toggled(ui: &MainWindow, open: bool) {
    let before = with_state(|st| {
        if open {
            st.before_panel = Some(st.fit_mode);
            return None;
        }
        st.before_panel.take().filter(|_| st.fit_mode == FitMode::Free)
    });
    match before {
        Some(FitMode::Window) => change_view(ui, FitMode::Window, ViewState::fit_window),
        Some(FitMode::Width) => change_view(ui, FitMode::Width, ViewState::fit_width),
        Some(FitMode::Free) | None => {}
    }
}

fn change_view(ui: &MainWindow, mode: FitMode, f: impl FnOnce(&mut ViewState)) {
    with_state(|st| {
        if let Some(view) = st.view.as_mut() {
            f(view);
            st.fit_mode = mode;
            redraw(ui, st);
        }
    });
}

/// A classic mouse wheel notch is 120 (Windows, X11). On Wayland Qt may pass a notch as a pixel value instead
/// (e.g. 15 or 48), and a touchpad sends many small values.
const WHEEL_NOTCH: f32 = 120.0;
/// Values at least this big come from a wheel notch: every such event is one step on its own.
const WHEEL_EVENT_MIN: f32 = 10.0;

fn wheel(ui: &MainWindow, delta: f32, ctrl: bool, shift: bool, x: f32, y: f32) {
    // The setting swaps the two.
    // While drawing, blurring or straightening there is no other image to go to: the wheel always zooms.
    let zooms = ctrl != with_state(|st| st.settings.wheel_zooms)
        || ui.get_draw_open()
        || ui.get_effect_open()
        || ui.get_redeye_open()
        || ui.get_straighten_open()
        || ui.get_clear_open();
    if ui.get_develop_open() {
        return;
    }
    if timing() {
        log_timing(&format!("wheel delta {delta}"));
    }
    // Shift + wheel scrolls through the pages of a PDF; the wheel alone goes to the next file, as with images.
    if ui.get_pdf_open() && shift && !ctrl {
        if !ui.get_modal() {
            pdf::wheel(ui, delta);
        }
        return;
    }
    let steps = with_state(|st| wheel_steps(&mut st.wheel_sum, &mut st.wheel_time, delta, Instant::now()));
    // A video: Shift jumps ten seconds, Ctrl a minute; down is on, as with the files. There is nothing to zoom, so the
    // wheel alone always goes to the next file.
    if ui.get_video_open() {
        if steps != 0 && !ui.get_modal() {
            if (ctrl || shift) && ui.get_video_state() > 0 {
                video::skip(ui, -steps * if ctrl { 12 } else { 2 });
            } else {
                guarded(ui, if steps > 0 { AfterAsk::Prev } else { AfterAsk::Next });
            }
        }
        return;
    }
    // While the magnifier is there, the wheel alone sets its enlargement.
    if steps == 0 || (!ctrl && lens::wheel(ui, steps)) || (ui.get_modal() && !zooms) {
        return;
    }
    if zooms {
        // Ctrl + wheel: zoom around the mouse pointer on the 2% / 5% grid; wheel up = closer.
        let (px, py) = to_physical(ui, x, y);
        if !pdf::zoom(ui, pdf::Zoom::Around(steps, (px, py))) {
            change_view(ui, FitMode::Free, |view| view.zoom_fine(px, py, steps * zoom_steps_per_notch(view)));
        }
    } else {
        // Wheel alone: wheel up = previous image, down = next (one image per notch).
        guarded(ui, if steps > 0 { AfterAsk::Prev } else { AfterAsk::Next });
    }
}

/// Two steps of the zoom grid per notch, four for a big image (more than twice the canvas), so getting close does not
/// take ages.
fn zoom_steps_per_notch(view: &ViewState) -> i32 {
    let fit = (view.view_w / f64::from(view.img_w)).min(view.view_h / f64::from(view.img_h));
    if fit < 0.5 {
        4
    } else {
        2
    }
}

/// Turns one wheel event into whole steps (positive = wheel up). A notch-sized event is one step (several only
/// for a really large value, e.g. 240 = two notches at once); small touchpad values are added up until they make
/// a notch. A pause or a change of direction starts a new sum.
fn wheel_steps(sum: &mut f32, last: &mut Instant, delta: f32, now: Instant) -> i32 {
    if now.duration_since(*last) > Duration::from_millis(300) || *sum * delta < 0.0 {
        *sum = 0.0;
    }
    *last = now;
    if delta.abs() >= WHEEL_EVENT_MIN {
        *sum = 0.0;
        let notches = (delta.abs() / WHEEL_NOTCH).round().max(1.0) as i32;
        return notches * delta.signum() as i32;
    }
    *sum += delta;
    let steps = (*sum / (WHEEL_NOTCH / 2.0)).trunc() as i32;
    *sum -= steps as f32 * (WHEEL_NOTCH / 2.0);
    steps
}

/// Mouse like in the old JSImageViewer: left (or middle) = move the image, right drag = selection, right click
/// without moving = context menu (or removes the selection), left on the selection = resize / move it.
fn pointer_down(ui: &MainWindow, button: i32, x: f32, y: f32) {
    // (The photo that is being developed is always shown whole.)
    if ui.get_develop_open() {
        return;
    }
    let point = to_physical(ui, x, y);
    let picker = ui.get_picker_mode();
    let drawing = with_state(|st| {
        // Selecting while drawing: Shift + right button, or the panel's button for it and the left one.
        let area = st.draw.is_some()
            && (button == RIGHT && ui.get_shift_held() || button == LEFT && ui.get_draw_area());
        let drawing = st.draw.is_some() && button == LEFT && !area;
        if drawing {
            draw::pressed(st, point);
        }
        let corner = button == LEFT && straighten::pressed(ui, st, point);
        let marking = button == LEFT && clear::pressed(ui, st, point);
        let gesture = match (&st.view, button) {
            (None, LEFT | MIDDLE) if st.pdf.is_some() => Gesture::Pan { last: point },
            (None, _) => Gesture::Idle,
            (Some(_), LEFT) if corner => Gesture::Corner,
            (Some(_), LEFT) if marking => Gesture::Clear,
            (Some(_), LEFT) if drawing => Gesture::Draw,
            // Drawing and the corners need the left button: the right one moves the image, like the middle one.
            (Some(_), RIGHT)
                if !area && (st.draw.is_some() || st.straighten.is_some() || st.clear.is_some()) =>
            {
                Gesture::Pan { last: point }
            }
            (Some(view), RIGHT) => {
                st.way = vec![view.screen_to_image(point.0, point.1)];
                st.changing = to_change(ui, st.selection, &st.shape, st.way[0]);
                Gesture::Select { start: point }
            }
            (Some(_), MIDDLE) => Gesture::Pan { last: point },
            (Some(_), LEFT) if picker => Gesture::Pick,
            (Some(view), LEFT) => {
                let handle_px = 6.0 * place::scale(ui.window());
                let hit = |sel: Selection| sel.hit_test(view, point.0, point.1, handle_px).map(|h| (sel, h));
                let first = view.screen_to_image(point.0, point.1);
                st.changing = to_change(ui, st.selection, &st.shape, first).filter(|_| area);
                match st.selection.filter(|_| st.changing.is_none()).and_then(hit) {
                    Some((original, handle)) => Gesture::Handle {
                        handle,
                        start_img: view.screen_to_image(point.0, point.1),
                        original,
                    },
                    None if area => {
                        st.way = vec![view.screen_to_image(point.0, point.1)];
                        Gesture::Select { start: point }
                    }
                    None => Gesture::Pan { last: point },
                }
            }
            (Some(_), _) => Gesture::Idle,
        };
        if matches!(gesture, Gesture::Pan { .. }) {
            ui.set_canvas_cursor(CURSOR_GRABBING);
        }
        st.press = Some(Press { button, start: point, moved: false, gesture });
        drawing
    });
    if drawing {
        draw::after_press(ui);
    }
}

fn pointer_moved(ui: &MainWindow, x: f32, y: f32) {
    let point = to_physical(ui, x, y);
    with_state(|st| {
        st.pointer = Some(point);
        let Some(press) = st.press.as_mut() else {
            // Colour picker: the colour window follows the mouse until a click holds the colour.
            if ui.get_picker_mode() && !st.picker_frozen {
                if let Some(color) = color_under(st, point) {
                    st.picker_color = Some(color);
                    show_in_color_window(color, false);
                }
            }
            update_hover_cursor(ui, st, point);
            update_status(ui, st);
            return;
        };
        if !press.moved
            && ((point.0 - press.start.0).abs() > CLICK_SLOP || (point.1 - press.start.1).abs() > CLICK_SLOP)
        {
            press.moved = true;
        }
        let (moved, gesture) = (press.moved, press.gesture);
        if let (true, Gesture::Pan { last }) = (st.pdf.is_some(), gesture) {
            if let Some(press) = st.press.as_mut() {
                press.gesture = Gesture::Pan { last: point };
            }
            pdf::drag(ui, st, point.0 - last.0, point.1 - last.1);
            return;
        }
        let Some(view) = st.view.as_mut() else { return };
        match gesture {
            Gesture::Pan { last } => {
                let before = (view.offset_x, view.offset_y);
                view.pan_by(point.0 - last.0, point.1 - last.1);
                // (An image that is seen whole does not move, and goes on following the window.)
                if (view.offset_x - before.0).abs().max((view.offset_y - before.1).abs()) > 1e-6 {
                    st.fit_mode = FitMode::Free;
                }
                if let Some(press) = st.press.as_mut() {
                    press.gesture = Gesture::Pan { last: point };
                }
                pan_redraw(ui, st);
            }
            Gesture::Draw => draw::dragged(ui, st, point),
            Gesture::Corner => straighten::dragged(ui, st, point),
            Gesture::Clear => clear::dragged(ui, st, point),
            Gesture::Select { start } if moved => {
                // (The frame around an eye is always a rectangle.)
                let kind =
                    if ui.get_redeye_open() { ShapeKind::Rectangle } else { st.settings.selection_shape };
                if st.changing.is_some() {
                    // (While the line is drawn, not so exactly: it has to follow the mouse.)
                    st.way.push(view.screen_to_image(point.0, point.1));
                    let size = (view.img_w, view.img_h);
                    change_selection(st, size, 700.0);
                } else if kind == ShapeKind::Freehand {
                    st.way.push(view.screen_to_image(point.0, point.1));
                    let drawn = crate::view::around(&st.way, view.img_w, view.img_h);
                    st.selection = drawn.as_ref().map(|(selection, _)| *selection);
                    st.shape = drawn.map(|(_, shape)| shape).unwrap_or_default();
                } else {
                    // Shift: as wide as high. (While drawing, Shift only means that something is selected.)
                    let even = ui.get_shift_held() && st.draw.is_none();
                    let end = if even { evenly(start, point) } else { point };
                    st.selection = Selection::from_drag(view, start, end);
                    st.shape = if kind == ShapeKind::Ellipse { Shape::Ellipse } else { Shape::Rectangle };
                }
                selection_changed(ui, st);
            }
            Gesture::Handle { handle, start_img, original } if moved => {
                let (ix, iy) = view.screen_to_image(point.0, point.1);
                st.selection = Some(original.drag_handle(
                    handle,
                    ix - start_img.0,
                    iy - start_img.1,
                    view.img_w,
                    view.img_h,
                ));
                selection_changed(ui, st);
            }
            _ => update_status(ui, st),
        }
    });
}

/// With Ctrl a line is drawn that changes the selection: begun inside of it, it takes away, begun outside it adds.
fn to_change(
    ui: &MainWindow,
    selection: Option<Selection>,
    shape: &Shape,
    (x, y): (f64, f64),
) -> Option<(Selection, Shape, bool)> {
    let sel = selection.filter(|_| ui.get_ctrl_held() && !ui.get_redeye_open())?;
    Some((sel, shape.clone(), !shape.holds(sel, x, y)))
}

/// The selection as it was, with what the mouse has gone around added or taken away.
fn change_selection(st: &mut AppState, size: (u32, u32), longest: f64) {
    let Some((sel, shape, add)) = &st.changing else { return };
    let changed = match crate::view::around(&st.way, size.0, size.1) {
        Some((other, line)) => crate::view::combined((*sel, shape), (other, &line), *add, longest),
        None => Some((*sel, shape.clone())),
    };
    st.selection = changed.as_ref().map(|(selection, _)| *selection);
    st.shape = changed.map(|(_, shape)| shape).unwrap_or_default();
}

/// The end of a square from `start`, in the direction of `end`.
fn evenly(start: (f64, f64), end: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let side = dx.abs().max(dy.abs());
    (start.0 + side.copysign(dx), start.1 + side.copysign(dy))
}

/// "Crop to selection". A form other than a rectangle leaves the corners see-through.
fn crop(ui: &MainWindow) {
    let Some((sel, shape)) = with_state(|st| st.selection.map(|sel| (sel, st.shape.clone()))) else { return };
    if shape.is_rectangle() {
        return edit(ui, |history| history.push(EditOp::Crop(sel)));
    }
    edit(ui, |history| history.push(EditOp::CropShape(sel, shape)));
    if with_state(|st| current_file(st).is_some_and(|file| !plugins::keeps_alpha(&file))) {
        // Saved as JPEG it would get a background again.
        ui.set_info_note(tr(ui).invoke_plugin_see_through());
    }
}

/// Which form the mouse draws from now on; a selection that is there gets it, too (but no line can be drawn for it).
fn choose_shape(ui: &MainWindow, number: i32) {
    let kind = ShapeKind::ALL.get(number as usize).copied().unwrap_or_default();
    with_state(|st| {
        st.settings.selection_shape = kind;
        match kind {
            ShapeKind::Rectangle => st.shape = Shape::Rectangle,
            ShapeKind::Ellipse => st.shape = Shape::Ellipse,
            ShapeKind::Freehand => {}
        }
        selection_changed(ui, st);
    });
    ui.set_selection_shape(kind.number());
    ui.set_info_note(tr(ui).invoke_shape_chosen(kind.number()));
}

/// The selection was drawn or moved: only its frame is new, or (blur, pixelate, sharpen) the picture too.
fn selection_changed(ui: &MainWindow, st: &mut AppState) {
    if st.effect.is_some() {
        redraw(ui, st);
    } else {
        update_overlay(ui, st);
        update_status(ui, st);
    }
}

fn pointer_up(ui: &MainWindow, button: i32, x: f32, y: f32) {
    let point = to_physical(ui, x, y);
    let mut context_menu = false;
    let mut copy: Option<String> = None;
    let mut eye = None;
    let mut on_video = false;
    with_state(|st| {
        let Some(press) = st.press.take() else { return };
        if press.button != button {
            st.press = Some(press); // another button was released; keep the running gesture
            return;
        }
        if ui.get_redeye_open() {
            eye = redeye::target(st, &press, point);
        }
        let way = (point.0 - press.start.0).hypot(point.1 - press.start.1);
        on_video = st.video.is_some() && button == LEFT && way < 6.0 * place::scale(ui.window());
        match press.gesture {
            // Right click without moving: remove the selection, or (without one) open the context menu.
            Gesture::Select { .. } if !press.moved && st.changing.is_some() => {}
            Gesture::Select { .. } if st.changing.is_some() => {
                if let Some(size) = st.view.as_ref().map(|view| (view.img_w, view.img_h)) {
                    change_selection(st, size, 2048.0);
                    selection_changed(ui, st);
                }
            }
            Gesture::Select { .. } | Gesture::Idle if !press.moved && button == RIGHT => {
                if st.selection.take().is_some() {
                    redraw(ui, st);
                } else {
                    context_menu = true;
                }
            }
            Gesture::Select { .. } if !press.moved => {
                st.selection = None;
                redraw(ui, st);
            }
            // Left click inside the selection: zoom to it (like the old program).
            Gesture::Handle { handle: Handle::Inside, original, .. } if !press.moved => {
                if let Some(view) = st.view.as_mut() {
                    let Selection { x, y, w, h } = original;
                    view.show_rect(x as f64, y as f64, w as f64, h as f64);
                    st.fit_mode = FitMode::Free;
                }
                redraw(ui, st);
            }
            Gesture::Draw => draw::released(ui, st),
            Gesture::Corner => straighten::released(ui, st),
            // Colour picker click: hold the colour (and copy its HEX), or, if held, follow the mouse again.
            Gesture::Pick if !press.moved => {
                if st.picker_frozen {
                    st.picker_frozen = false;
                    if let Some(color) = color_under(st, point).or(st.picker_color) {
                        st.picker_color = Some(color);
                        show_in_color_window(color, false);
                    }
                } else if let Some(color) = color_under(st, point) {
                    st.picker_frozen = true;
                    st.picker_color = Some(color);
                    show_in_color_window(color, true);
                    let (hex, rgb) = format_color(color);
                    ui.set_info_note(tr(ui).invoke_color_copied(hex.clone().into(), rgb.into()));
                    copy = Some(hex);
                }
            }
            _ => {}
        }
        update_hover_cursor(ui, st, point);
    });
    if let Some(eye) = eye {
        redeye::fix(ui, eye);
    }
    if on_video && !is_saving() && !ui.get_modal() {
        video::toggle(ui);
    }
    if context_menu && !ui.get_modal() {
        ui.invoke_show_context_menu(x, y);
    }
    if let Some(text) = copy {
        ui.invoke_copy_text(text.into());
    }
}

/// Switches the colour picker on or off, with its window.
fn set_picker(ui: &MainWindow, on: bool) {
    ui.set_picker_mode(on);
    if on {
        let exists = COLOR_WINDOW.with(|cell| cell.borrow().is_some());
        if !exists {
            match create_color_window(ui) {
                Ok(window) => COLOR_WINDOW.with(|cell| *cell.borrow_mut() = Some(window)),
                Err(err) => eprintln!("exoimageviewer: cannot open the colour window: {err}"),
            }
        }
        let color = with_state(|st| {
            st.picker_frozen = false;
            st.picker_color
        });
        show_in_color_window(color.unwrap_or([128, 128, 128, 255]), false);
        COLOR_WINDOW.with(|cell| {
            if let Some(window) = cell.borrow().as_ref() {
                dialogs::show_centred(ui, window, (300.0, 420.0));
                crate::theme::keep_above("color", "main");
            }
        });
    } else {
        COLOR_WINDOW.with(|cell| {
            if let Some(window) = cell.borrow().as_ref() {
                let _ = window.hide();
            }
        });
    }
    with_state(|st| {
        update_hover_cursor(ui, st, st.pointer.unwrap_or_default());
        update_status(ui, st);
    });
}

/// The colour window (like the old ColorForm). Its fields are editable: a typed colour is held.
fn create_color_window(ui: &MainWindow) -> Result<ColorWindow, slint::PlatformError> {
    crate::theme::name_window(ui.window(), "");
    let window = ColorWindow::new()?;
    crate::theme::name_window(window.window(), "color");
    skins::dress(&window);

    let weak = ui.as_weak();
    window.on_escape(move || {
        if let Some(ui) = weak.upgrade() {
            set_picker(&ui, false);
        }
    });
    // The close button of the window: the same as Esc (the window hides itself).
    let weak = ui.as_weak();
    window.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_picker_mode(false);
            with_state(|st| update_status(&ui, st));
        }
        slint::CloseRequestResponse::HideWindow
    });

    let typed = |parse: fn(&str) -> Option<[u8; 4]>| {
        move |text: SharedString| {
            let color = with_state(|st| {
                if let Some(color) = parse(&text) {
                    st.picker_color = Some(color);
                    st.picker_frozen = true;
                }
                st.picker_color
            });
            // A wrong input is replaced by the current colour again.
            show_in_color_window(color.unwrap_or([128, 128, 128, 255]), with_state(|st| st.picker_frozen));
        }
    };
    window.on_hex_edited(typed(parse_hex_color));
    window.on_rgb_edited(typed(parse_rgb_color));

    let copy = |rgb_form: bool, weak: slint::Weak<MainWindow>| {
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(color) = with_state(|st| st.picker_color) {
                let (hex, rgb) = format_color(color);
                ui.invoke_copy_text(if rgb_form { rgb } else { hex }.into());
            }
        }
    };
    window.on_copy_hex(copy(false, ui.as_weak()));
    window.on_copy_rgb(copy(true, ui.as_weak()));
    Ok(window)
}

/// Shows a colour in the colour window (if it is open).
fn show_in_color_window(color: [u8; 4], frozen: bool) {
    COLOR_WINDOW.with(|cell| {
        let cell = cell.borrow();
        let Some(window) = cell.as_ref() else { return };
        let [r, g, b, _] = color;
        let (hex, rgb) = format_color(color);
        window.set_swatch(slint::Color::from_rgb_u8(r, g, b));
        // Black text on light colours, white on dark ones (perceived brightness).
        let light = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 140.0;
        let shade = if light { 0 } else { 255 };
        window.set_text_color(slint::Color::from_rgb_u8(shade, shade, shade));
        window.set_hex_text(hex.into());
        window.set_rgb_text(rgb.into());
        window.set_frozen(frozen);
    });
}

/// The image pixel colour under a screen point, if the point is on the image.
fn color_under(st: &AppState, point: (f64, f64)) -> Option<[u8; 4]> {
    let (img, view) = (st.current_image()?, st.view.as_ref()?);
    let (ix, iy) = view.screen_to_image(point.0, point.1);
    if ix < 0.0 || iy < 0.0 || ix >= img.width() as f64 || iy >= img.height() as f64 {
        return None;
    }
    let mut color = pixel_at(img, ix as u32, iy as u32);
    if let Some(tables) = st.tone.shown() {
        tables.map(&mut color[..3]);
    }
    Some(color)
}

/// The mouse cursor while no button is pressed: crosshair for the picker, arrows over the selection handles.
fn update_hover_cursor(ui: &MainWindow, st: &AppState, point: (f64, f64)) {
    let area = st.draw.is_some() && ui.get_draw_area();
    let drawing = draw::cursor(st, point).filter(|_| !area);
    let cursor = if let Some(cursor) = drawing.or_else(|| straighten::cursor(st, point)) {
        cursor
    } else if st.view.is_none() {
        CURSOR_DEFAULT
    } else if ui.get_picker_mode() || ui.get_redeye_open() || ui.get_clear_open() {
        CURSOR_CROSS
    } else {
        let handle_px = 6.0 * place::scale(ui.window());
        match (st.selection, st.view.as_ref()) {
            (Some(sel), Some(view)) => match sel.hit_test(view, point.0, point.1, handle_px) {
                Some(Handle::Inside) => CURSOR_MOVE,
                Some(Handle::N | Handle::S) => 5,
                Some(Handle::E | Handle::W) => 6,
                Some(Handle::NW | Handle::SE) => CURSOR_RESIZE,
                Some(Handle::NE | Handle::SW) => 8,
                None if area => CURSOR_CROSS,
                None => CURSOR_DEFAULT,
            },
            _ if area => CURSOR_CROSS,
            _ => CURSOR_DEFAULT,
        }
    };
    ui.set_canvas_cursor(cursor);
}

fn toggle_fullscreen(ui: &MainWindow) {
    let full = !ui.window().is_fullscreen();
    ui.window().set_fullscreen(full);
    ui.set_fullscreen(full);
}

/// Wayland session (where a program cannot keep itself above other windows). Qt forced to X11 (xcb) counts as X11.
fn wayland_session() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        && !std::env::var("QT_QPA_PLATFORM").is_ok_and(|platform| platform.contains("xcb"))
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing and status bar

fn to_physical(ui: &MainWindow, x: f32, y: f32) -> (f64, f64) {
    let scale = place::scale(ui.window());
    (x as f64 * scale, y as f64 * scale)
}

fn canvas_physical_size(ui: &MainWindow) -> (f64, f64) {
    let scale = place::scale(ui.window());
    let w = (ui.get_canvas_width() as f64 * scale).round().max(1.0);
    let h = (ui.get_canvas_height() as f64 * scale).round().max(1.0);
    (w, h)
}

/// The image on the canvas, with the undecided settings of the "Adjust" tab.
fn render_shown(
    st: &AppState,
    mips: &MipChain,
    view: &ViewState,
    around: slint::Color,
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let around = [around.red(), around.green(), around.blue(), 255];
    // A drawing as it is in its file: sharp at every zoom. Changed, it is an image of pixels.
    let unchanged =
        st.shown.as_ref().filter(|shown| std::ptr::eq(&shown.mips, mips) && st.tone.shown().is_none());
    if let Some(picture) = unchanged.and_then(|shown| vector::picture(st, &shown.loaded, view)) {
        return draw_vector(st, &picture, view, around);
    }
    let change = colours::change(st, colours::of_shown(st));
    match (st.tone.shown(), change) {
        (None, None) => render_view(mips, view, around, under(st)),
        (tables, change) => {
            let recolor = |row: &mut [u8]| {
                tables.iter().for_each(|tables| tables.map_premultiplied(row));
                change.iter().for_each(|change| change.premultiplied(row));
            };
            render_view_with(mips, view, around, under(st), Some(&recolor))
        }
    }
}

/// A drawing that was made for this view (it is always sRGB).
fn draw_vector(
    st: &AppState,
    picture: &image::RgbaImage,
    view: &ViewState,
    around: [u8; 4],
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    match colours::change(st, None) {
        Some(change) => {
            let mut picture = picture.clone();
            let row = picture.width() as usize * 4;
            crate::edit::par_rows(&mut picture, row, |_, row| change.premultiplied(row));
            render_picture(&picture, view, around, under(st))
        }
        None => render_picture(picture, view, around, under(st)),
    }
}

/// An image as it is in its file.
fn render_prepared(
    st: &AppState,
    prepared: &Prepared,
    view: &ViewState,
    around: slint::Color,
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let around = [around.red(), around.green(), around.blue(), 255];
    match vector::picture(st, &prepared.loaded, view) {
        Some(picture) => draw_vector(st, &picture, view, around),
        None => match colours::change(st, prepared.loaded.colours.as_ref()) {
            Some(change) => {
                let recolor = |row: &mut [u8]| change.premultiplied(row);
                render_view_with(&prepared.mips, view, around, under(st), Some(&recolor))
            }
            None => render_view(&prepared.mips, view, around, under(st)),
        },
    }
}

/// Renders the visible part into a new buffer of exactly the canvas size and shows it.
fn redraw(ui: &MainWindow, st: &mut AppState) {
    place::tell_scale(ui);
    colours::look_at_screen();
    st.draw_after_resize = false;
    st.pan_buffer = None;
    set_canvas_shift(ui, 0.0, 0.0);
    if st.pdf.is_some() {
        pdf::draw(ui, st);
        refresh_gps(ui, st);
        update_overlay(ui, st);
        update_zoom_field(ui, st);
        update_info_panel(ui, st);
        update_status(ui, st);
        return;
    }
    if st.video.is_some() {
        video::draw(ui, st);
        refresh_gps(ui, st);
        update_overlay(ui, st);
        update_zoom_field(ui, st);
        update_info_panel(ui, st);
        update_status(ui, st);
        return;
    }
    if develop::draw(ui, st) {
        update_overlay(ui, st);
        update_status(ui, st);
        return;
    }
    let (w, h) = canvas_physical_size(ui);
    // The view is taken out for a moment, so the mip levels (borrowed from the state) and the view can be used
    // together.
    let mut view = st.view.take();
    let mut base = None;
    match (st.current_mips(), view.as_mut()) {
        (Some(mips), Some(view)) => {
            if (view.view_w, view.view_h) != (w, h) {
                view.resize_view(w, h);
                match st.fit_mode {
                    FitMode::Window => view.fit_window(),
                    FitMode::Width => view.fit_width(),
                    FitMode::Free => {}
                }
            }
            let bg = ui.get_canvas_background().color();
            let mut buffer = render_shown(st, mips, view, bg);
            effects::preview(st, view, &mut buffer);
            if st.draw.is_some() || st.straighten.is_some() || st.clear.is_some() {
                base = Some((view.clone(), buffer.clone()));
                draw::preview(ui, st, view, &mut buffer);
                straighten::preview(ui, st, view, &mut buffer);
                clear::preview(st, view, &mut buffer);
            }
            ui.set_canvas_image(slint::Image::from_rgba8(buffer));
            if timing() {
                log_timing(&format!(
                    "drawn {:.1} ms after the request",
                    st.requested_at.elapsed().as_secs_f64() * 1000.0
                ));
            }
        }
        _ => ui.set_canvas_image(slint::Image::default()),
    }
    st.view = view;
    if st.straighten.is_some() {
        straighten::keep_base(st, base);
    } else if st.clear.is_some() {
        clear::keep_base(st, base);
    } else {
        draw::keep_base(st, base);
    }
    refresh_gps(ui, st);
    update_overlay(ui, st);
    update_zoom_field(ui, st);
    update_info_panel(ui, st);
    tone::refresh_if_stale(ui, st);
    update_status(ui, st);
    lens::refresh(ui, st);
}

// Order of the menu and the settings window.
const TRANSPARENCIES: [Transparency; 4] =
    [Transparency::Checker, Transparency::White, Transparency::Black, Transparency::Theme];
const THEMES: [ThemeChoice; 3] = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark];

/// What is seen through transparent areas (setting).
fn under(st: &AppState) -> Under {
    match st.settings.transparency {
        Transparency::Checker => Under::Checker,
        Transparency::White => Under::Color([255; 3]),
        Transparency::Black => Under::Color([0; 3]),
        Transparency::Theme => Under::Canvas,
    }
}

fn set_transparency(ui: &MainWindow, choice: Transparency) {
    let index = TRANSPARENCIES.iter().position(|t| *t == choice).unwrap_or(0) as i32;
    ui.set_transparency(index);
    with_state(|st| {
        st.settings.transparency = choice;
        redraw(ui, st);
    });
}

/// The colour around the image; None = that of the program.
fn show_canvas_color(ui: &MainWindow, color: Option<[u8; 3]>) {
    if let Some([r, g, b]) = color {
        ui.set_canvas_color(slint::Color::from_rgb_u8(r, g, b));
    }
    ui.set_canvas_colored(color.is_some());
}

/// Light / dark for all windows.
fn set_theme(ui: &MainWindow, choice: ThemeChoice) {
    let index = THEMES.iter().position(|t| *t == choice).unwrap_or(0) as i32;
    ui.set_theme(index);
    let look = with_state(|st| {
        st.settings.theme = choice;
        st.settings.look.clone()
    });
    crate::theme::set_look(&look);
    skins::show(ui);
    if timing() {
        let dark = is_dark(ui.get_canvas_background().color());
        log_timing(&format!("theme {choice:?}: dark {dark}"));
    }
}

fn is_dark(c: slint::Color) -> bool {
    u32::from(c.red()) + u32::from(c.green()) + u32::from(c.blue()) < 3 * 128
}

/// Extra physical pixels rendered on every side of the canvas while panning: small moves then only shift the
/// picture (no rendering, no upload), which keeps panning smooth.
const PAN_MARGIN: f64 = 320.0;

/// The view a padded pan picture was rendered for.
struct PanBuffer {
    offset_x: f64,
    offset_y: f64,
    zoom: f64,
    view_w: f64,
    view_h: f64,
}

/// Panning: shift the padded picture if it still covers the canvas, otherwise render a new padded one.
fn pan_redraw(ui: &MainWindow, st: &mut AppState) {
    let Some(view) = st.view.clone() else { return };
    if let Some(b) = &st.pan_buffer {
        if b.zoom == view.zoom && b.view_w == view.view_w && b.view_h == view.view_h {
            let dx = ((b.offset_x - view.offset_x) * view.zoom).round();
            let dy = ((b.offset_y - view.offset_y) * view.zoom).round();
            if dx.abs() <= PAN_MARGIN && dy.abs() <= PAN_MARGIN {
                set_canvas_shift(ui, dx - PAN_MARGIN, dy - PAN_MARGIN);
                update_overlay(ui, st);
                update_status(ui, st);
                return;
            }
        }
    }
    if !draw_pan_picture(ui, st, &view) {
        return;
    }
    set_canvas_shift(ui, -PAN_MARGIN, -PAN_MARGIN);
    st.pan_buffer = Some(PanBuffer {
        offset_x: view.offset_x,
        offset_y: view.offset_y,
        zoom: view.zoom,
        view_w: view.view_w,
        view_h: view.view_h,
    });
    update_overlay(ui, st);
    update_status(ui, st);
}

/// The same padded picture once more, at its place (a sharp one came later).
fn pan_again(ui: &MainWindow, st: &AppState) {
    if let (Some(b), Some(view)) = (&st.pan_buffer, &st.view) {
        let (offset_x, offset_y, zoom) = (b.offset_x, b.offset_y, b.zoom);
        draw_pan_picture(
            ui,
            st,
            &ViewState { offset_x, offset_y, zoom, view_w: b.view_w, view_h: b.view_h, ..view.clone() },
        );
    }
}

/// The picture for panning: the canvas and a margin around it.
fn draw_pan_picture(ui: &MainWindow, st: &AppState, view: &ViewState) -> bool {
    let Some(mips) = st.current_mips() else { return false };
    let mut padded = view.clone();
    padded.view_w += 2.0 * PAN_MARGIN;
    padded.view_h += 2.0 * PAN_MARGIN;
    padded.offset_x -= PAN_MARGIN / view.zoom;
    padded.offset_y -= PAN_MARGIN / view.zoom;
    let bg = ui.get_canvas_background().color();
    let mut buffer = render_shown(st, mips, &padded, bg);
    effects::preview(st, &padded, &mut buffer);
    draw::preview(ui, st, &padded, &mut buffer);
    straighten::preview(ui, st, &padded, &mut buffer);
    clear::preview(st, &padded, &mut buffer);
    ui.set_canvas_image(slint::Image::from_rgba8(buffer));
    true
}

/// Where the canvas picture sits (physical pixels; 0 = normal, negative while a padded pan picture is shown).
fn set_canvas_shift(ui: &MainWindow, x: f64, y: f64) {
    let scale = place::scale(ui.window());
    ui.set_canvas_image_x((x / scale) as f32);
    ui.set_canvas_image_y((y / scale) as f32);
}

/// "33%"; below 10% one decimal ("2.5%").
fn zoom_label(zoom: f64) -> String {
    let percent = zoom * 100.0;
    if percent < 10.0 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    }
}

/// "128", "128%", " 33,5 % " -> percent. None for anything else or zero / negative.
fn parse_zoom_percent(text: &str) -> Option<f64> {
    let number = text.trim().trim_end_matches('%').trim().replace(',', ".");
    let percent: f64 = number.parse().ok()?;
    (percent.is_finite() && percent > 0.0).then_some(percent)
}

/// The zoom slider: every eighth of its way doubles the zoom, 100 % is in the middle (and holds the slider a little).
fn zoom_of_place(place: f32) -> f64 {
    if place.abs() < 0.03 {
        return 1.0;
    }
    // Whole percents, as the field beside it shows them.
    ((f64::from(place) * 4.0).exp2() * 100.0).round() / 100.0
}

fn place_of_zoom(zoom: f64) -> f32 {
    (zoom.log2() / 4.0).clamp(-1.0, 1.0) as f32
}

/// Writes the current zoom into the zoom field and refreshes its list, but only when the zoom changed and the
/// user is not typing in it.
fn update_zoom_field(ui: &MainWindow, st: &mut AppState) {
    let zoom = match &st.pdf {
        Some(pdf) => pdf.zoom(),
        None => st.view.as_ref().map(|view| view.zoom),
    };
    let label = zoom.map(zoom_label).unwrap_or_default();
    ui.set_zoom_place(zoom.map_or(0.0, place_of_zoom));
    if label == st.zoom_label || ui.get_zoom_editing() {
        return;
    }
    let mut choices: Vec<(f64, String)> =
        ZOOM_CHOICES.iter().map(|&percent| (percent, zoom_label(percent / 100.0))).collect();
    if let Some(zoom) = zoom {
        choices.push((zoom * 100.0, label.clone()));
    }
    choices.sort_by(|a, b| a.0.total_cmp(&b.0));
    choices.dedup_by(|a, b| a.1 == b.1);
    let model: Vec<SharedString> = choices.into_iter().map(|(_, text)| text.into()).collect();
    ui.set_zoom_choices(ModelRc::new(VecModel::from(model)));
    ui.set_zoom_text(label.clone().into());
    st.zoom_label = label;
}

/// The selection frame over the canvas, in logical pixels for main.slint.
fn update_overlay(ui: &MainWindow, st: &AppState) {
    // The image's place on the canvas, for the frame around it.
    if let (true, Some(view)) = (st.settings.show_image_border, st.view.as_ref()) {
        let scale = place::scale(ui.window());
        let (x0, y0) = view.image_to_screen(0.0, 0.0);
        let (x1, y1) = view.image_to_screen(f64::from(view.img_w), f64::from(view.img_h));
        ui.set_image_x((x0 / scale) as f32);
        ui.set_image_y((y0 / scale) as f32);
        ui.set_image_w(((x1 - x0) / scale) as f32);
        ui.set_image_h(((y1 - y0) / scale) as f32);
    }
    match (st.selection, st.view.as_ref()) {
        (Some(sel), Some(view)) => {
            let scale = place::scale(ui.window());
            let (l, t, r, b) = sel.screen_rect(view);
            ui.set_sel_x((l / scale) as f32);
            ui.set_sel_y((t / scale) as f32);
            ui.set_sel_w(((r - l) / scale) as f32);
            ui.set_sel_h(((b - t) / scale) as f32);
            let outline = st.shape.outline(((r - l) / scale) as f32, ((b - t) / scale) as f32);
            ui.set_sel_outline(outline.into());
            ui.set_has_selection(true);
        }
        _ => ui.set_has_selection(false),
    }
}

/// Between two parts of the status bar.
pub(crate) const SEPARATOR: &str = " | ";

/// "12/345": the place of the picture in its folder.
fn place_in(folder: &FolderList) -> String {
    format!("{}/{}", folder.position(), folder.len())
}

/// The left text of the status bar with what each part is (see ui/status_parts.slint).
fn set_status_parts(ui: &MainWindow, parts: Vec<(&str, String)>) {
    let text = parts.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join(SEPARATOR);
    // Called at every move of the mouse: nothing to do for the same text.
    if ui.get_status_left() == text.as_str() {
        return;
    }
    ui.set_status_left(text.into());
    let part = |(kind, text): (&str, String)| StatusPart { kind: kind.into(), text: text.into() };
    ui.set_status_parts(ModelRc::new(VecModel::from(parts.into_iter().map(part).collect::<Vec<_>>())));
}

/// A message in place of it.
fn set_status_message(ui: &MainWindow, message: SharedString) {
    ui.set_status_left(message);
    ui.set_status_parts(ModelRc::default());
}

fn update_status(ui: &MainWindow, st: &AppState) {
    strip::follow(ui, st);
    tree::follow(ui, st);
    if let Some(pdf) = &st.pdf {
        return pdf::show_status(ui, st, pdf);
    }
    if let Some(video) = &st.video {
        return video::show_status(ui, st, video);
    }
    let (Some(shown), Some(view)) = (&st.shown, &st.view) else {
        ui.set_status_right(SharedString::new());
        ui.set_hud_position(SharedString::new());
        ui.set_hud_date(SharedString::new());
        ui.set_hud_edited(false);
        ui.set_window_title("ExoImageViewer".into());
        return;
    };
    let img = &shown.loaded;
    let name = file_name(&img.path);
    // The size of what is on the screen (after a crop or resize the edited image).
    let (w, h) = st.current_image().map_or((0, 0), |image| (image.width(), image.height()));
    if st.waiting.is_none() {
        let mut left = vec![("name", name.clone())];
        left.extend(st.folder.as_ref().map(|folder| ("place", place_in(folder))));
        left.push(("size", human_size(img.file_size)));
        let bits = st.current_image().map_or(0, |image| image.color().bits_per_pixel());
        left.push(("pixels", format!("{w} × {h} × {bits} BPP")));
        left.push(("ratio", aspect_ratio(w, h)));
        left.push(("date", format_time(img.modified)));
        set_status_parts(ui, left);
    }
    // On-image text: "Jpg 12/345" (type with a capital, position in the folder), the file date.
    let kind = short_type(&img.path);
    let position = st.folder.as_ref().map(|f| format!(" {}/{}", f.position(), f.len())).unwrap_or_default();
    ui.set_hud_position(format!("{kind}{position}").trim().into());
    ui.set_hud_date(format_minutes(img.modified).into());
    ui.set_hud_edited(st.is_dirty());

    // The zoom is shown in the zoom field next to this text.
    let mut right = Vec::new();
    // The selection has number fields of its own.
    if let Some(sel) = st.selection {
        ui.set_sel_numbers(SelNumbers { x: sel.x as f32, y: sel.y as f32, w: sel.w as f32, h: sel.h as f32 });
        ui.set_sel_max_w(w as f32);
        ui.set_sel_max_h(h as f32);
    }
    if let Some((sx, sy)) = st.pointer {
        let (ix, iy) = view.screen_to_image(sx, sy);
        if ix >= 0.0 && iy >= 0.0 && ix < w as f64 && iy < h as f64 {
            right.push(format!("{}, {}", ix.floor(), iy.floor()));
            if ui.get_picker_mode() {
                if let Some(color) = color_under(st, (sx, sy)) {
                    let (hex, rgb) = format_color(color);
                    right.push(format!("{hex}  {rgb}"));
                }
            }
        }
    }
    ui.set_status_right(right.join(SEPARATOR).into());
    // "*" in front of the name: unsaved changes.
    ui.set_is_dirty(st.is_dirty());
    let mark = if st.is_dirty() { "* " } else { "" };
    ui.set_window_title(format!("{mark}{name} - ExoImageViewer").into());
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// 1536 -> "1.5 KB" (binary units, like KDE's file manager).
pub(crate) fn human_size(bytes: u64) -> String {
    const UNIT: f64 = 1024.0;
    let b = bytes as f64;
    if b < UNIT {
        format!("{bytes} B")
    } else if b < UNIT * UNIT {
        format!("{:.1} KB", b / UNIT)
    } else if b < UNIT * UNIT * UNIT {
        format!("{:.1} MB", b / UNIT / UNIT)
    } else {
        format!("{:.2} GB", b / UNIT / UNIT / UNIT)
    }
}

/// 6000 x 4000 -> "3:2"; ratios without small whole numbers -> "1.78:1".
fn aspect_ratio(w: u32, h: u32) -> String {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }
    let d = gcd(w, h).max(1);
    let (a, b) = (w / d, h / d);
    if a <= 32 && b <= 32 {
        format!("{a}:{b}")
    } else {
        format!("{:.2}:1", w as f64 / h.max(1) as f64)
    }
}

pub(crate) fn format_time(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M:%S").to_string()
}

/// For the text on the image.
fn format_minutes(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watermark_form_roundtrip() {
        let saved = Watermark {
            placement: Placement::TopRight,
            margin_px: 15,
            width_percent: 30.0,
            opacity: 0.75,
            source: WatermarkSource::Text {
                text: "© Joe".into(),
                style: TextStyle {
                    font_family: "Noto Sans".into(),
                    size_px: 48.0,
                    color: [255, 200, 0, 255],
                    bold: true,
                    italic: true,
                    background: TextBackground::HalfTransparent([1, 2, 3]),
                },
            },
        };
        let form = watermark_form(Some(&saved), "Other");
        assert_eq!(form_op(&form, (0, 0), 1.0), EditOp::Watermark(saved.clone()));
        let picture = Watermark { source: WatermarkSource::Image(PathBuf::from("/x/logo.png")), ..saved };
        let form = watermark_form(Some(&picture), "Other");
        assert_eq!(form_op(&form, (0, 0), 1.0), EditOp::Watermark(picture));
        // Text by hand: the position and the sizes scale with the preview.
        let text = OverlayForm { mode: 0, placement: 5, size: 40, margin: 10, ..watermark_form(None, "F") };
        let EditOp::Text(t) = form_op(&text, (100, 50), 0.5) else { panic!() };
        assert_eq!(t.placement, Placement::Manual { x: 50, y: 25 });
        assert_eq!((t.style.size_px, t.margin_px), (20.0, 5));
    }

    #[test]
    fn angle_text_parsed() {
        assert_eq!(parse_angle("1,5"), Some(1.5));
        assert_eq!(parse_angle(" -12.3° "), Some(-12.3));
        assert_eq!(parse_angle("720"), Some(360.0));
        assert_eq!(parse_angle("abc"), None);
        assert_eq!(parse_angle("NaN"), None);
        assert_eq!(color_hex([255, 0, 16]), "#ff0010");
    }

    #[test]
    fn wheel_every_notch_is_a_step() {
        let base = Instant::now();
        let (mut sum, mut last) = (0.0, base);
        let slow = |i: u64| base + Duration::from_secs(i);
        // Wayland style small notches, slow: every one counts (this was the bug: they were summed and lost).
        for i in 1..=3 {
            assert_eq!(wheel_steps(&mut sum, &mut last, -15.0, slow(i)), -1);
        }
        // Classic notches, fast.
        let now = base + Duration::from_secs(10);
        assert_eq!(wheel_steps(&mut sum, &mut last, 120.0, now), 1);
        assert_eq!(wheel_steps(&mut sum, &mut last, 120.0, now), 1);
        assert_eq!(wheel_steps(&mut sum, &mut last, 240.0, now), 2);
        // Touchpad: small values add up to one step.
        let mut steps = 0;
        for _ in 0..30 {
            steps += wheel_steps(&mut sum, &mut last, 3.0, now);
        }
        assert_eq!(steps, 1);
    }

    #[test]
    fn keys_typed_in_the_settings() {
        let typed = |texts: [&str; 7]| texts.map(String::from);
        let map = |pairs: &[(&str, &str)]| -> KeysOfKinds {
            pairs.iter().map(|(kind, keys)| (kind.to_string(), keys.to_string())).collect()
        };
        let old = map(&[("all", "Ctrl+Print"), ("window", "F9")]);
        let (keys, wrong) = typed_keys(&typed(["ctrl+print", "", "f8", "", "", "", "F7"]), &old);
        assert_eq!((keys, wrong), (map(&[("all", "Ctrl+Print"), ("window", "F8"), ("series", "F7")]), None));
        let (keys, wrong) = typed_keys(&typed(["F6", "x", "y", "", "F6", "", ""]), &old);
        assert_eq!(keys, map(&[("all", "F6"), ("window", "F9")]));
        assert_eq!(wrong, Some(WrongKeys::Twice("F6".into())));
        assert!(typed_keys(&typed([""; 7]), &old).0.is_empty());
    }

    #[test]
    fn typed_selection_stays_in_the_image() {
        let typed = |to: [f32; 4]| {
            let s = typed_selection(to, 100, 50);
            (s.x, s.y, s.w, s.h)
        };
        assert_eq!(typed([10.0, 5.0, 20.0, 30.0]), (10, 5, 20, 30));
        assert_eq!(typed([90.0, 40.0, 50.0, 50.0]), (90, 40, 10, 10));
        assert_eq!(typed([500.0, -3.0, 0.0, 9.0]), (99, 0, 1, 9));
    }

    #[test]
    fn window_fits_image() {
        let chrome = (0.0, 100.0);
        let work = (1920.0, 1040.0);
        let min = (480.0, 320.0);
        // Small image: window = image + chrome.
        assert_eq!(fit_window_size((800.0, 600.0), chrome, work, min), (800.0, 700.0));
        // Big image: the canvas is at most work - chrome, aspect kept: 6000x4000 -> 1410x940.
        assert_eq!(fit_window_size((6000.0, 4000.0), chrome, work, min), (1410.0, 1040.0));
        // Tiny image: the minimum.
        assert_eq!(fit_window_size((50.0, 50.0), chrome, work, min), (480.0, 420.0));
    }

    #[test]
    fn zoom_field_text() {
        assert_eq!(zoom_label(1.0 / 3.0), "33%");
        assert_eq!(zoom_label(0.025), "2.5%");
        assert_eq!(parse_zoom_percent("128"), Some(128.0));
        assert_eq!(parse_zoom_percent(" 128 % "), Some(128.0));
        assert_eq!(parse_zoom_percent("33,5%"), Some(33.5));
        assert_eq!(parse_zoom_percent("abc"), None);
        assert_eq!(parse_zoom_percent("0"), None);
        assert_eq!(parse_zoom_percent("-5"), None);
    }

    #[test]
    fn zoom_slider() {
        assert_eq!([-1.0, -0.5, 0.02, 0.25, 1.0].map(zoom_of_place), [0.06, 0.25, 1.0, 2.0, 16.0]);
        assert_eq!([0.01, 0.25, 1.0, 4.0, 32.0].map(place_of_zoom), [-1.0, -0.5, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn status_helpers() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024 + 300 * 1024), "5.3 MB");
        assert_eq!(aspect_ratio(6000, 4000), "3:2");
        assert_eq!(aspect_ratio(1920, 1080), "16:9");
        assert_eq!(aspect_ratio(1000, 333), "3.00:1");
        assert_eq!(aspect_ratio(0, 0), "0:0");
    }

    /// A window without a screen that only notes the size limits its layout asks for.
    struct Probe {
        window: slint::Window,
        renderer: slint::platform::software_renderer::SoftwareRenderer,
        limits: std::cell::Cell<Option<slint::platform::LayoutConstraints>>,
    }

    impl slint::platform::WindowAdapter for Probe {
        fn window(&self) -> &slint::Window {
            &self.window
        }

        fn size(&self) -> slint::PhysicalSize {
            slint::PhysicalSize::new(1000, 700)
        }

        fn renderer(&self) -> &dyn slint::platform::Renderer {
            &self.renderer
        }

        fn update_window_properties(&self, properties: slint::platform::WindowProperties<'_>) {
            self.limits.set(Some(properties.layout_constraints()));
        }
    }

    thread_local! {
        static PROBE: std::cell::RefCell<Option<std::rc::Rc<Probe>>> = const { std::cell::RefCell::new(None) };
    }

    struct NoScreen;

    impl slint::platform::Platform for NoScreen {
        fn create_window_adapter(
            &self,
        ) -> Result<std::rc::Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            let probe = std::rc::Rc::new_cyclic(|me: &std::rc::Weak<Probe>| Probe {
                window: slint::Window::new(me.clone()),
                renderer: Default::default(),
                limits: Default::default(),
            });
            PROBE.set(Some(probe.clone()));
            Ok(probe)
        }
    }

    /// One element that may not grow is enough to fix the size of the whole window.
    #[test]
    fn main_window_can_be_widened() {
        // The buttons of the desktop come from Qt, and Qt wants a platform even when nothing is shown.
        #[cfg(target_os = "linux")]
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        slint::platform::set_platform(Box::new(NoScreen)).unwrap();
        let ui = MainWindow::new().unwrap();
        ui.show().unwrap();
        type Open = fn(&MainWindow, bool);
        let states: [(&str, Open); 7] = [
            ("nothing", |_, _| ()),
            ("sidebar", |ui, on| ui.set_show_sidebar(on)),
            ("strip", |ui, on| ui.set_show_strip(on)),
            ("drawing", |ui, on| ui.set_draw_open(on)),
            ("straightening", |ui, on| ui.set_straighten_open(on)),
            ("red eyes", |ui, on| ui.set_redeye_open(on)),
            ("removing", |ui, on| ui.set_clear_open(on)),
        ];
        for (name, open) in states {
            open(&ui, true);
            ui.hide().unwrap();
            ui.show().unwrap();
            let limits = PROBE.with_borrow(|probe| probe.as_ref().and_then(|p| p.limits.take()));
            let limits = limits.expect("no limits asked for");
            assert!(limits.max.is_none_or(|max| max.width > 10_000.0), "{name}: {limits:?}");
            open(&ui, false);
        }
    }
}
