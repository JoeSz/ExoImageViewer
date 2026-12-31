// The batch window (round 2, tasks 19-20): file list, live preview of the new names, the question before the start,
// progress and report; the recipes (saved settings, round 3, task 38). The work itself is in src/batch.

use slint::Model;

use super::*;
use crate::batch::{
    default_threads, full_order, plan, read_facts, steps::Look as Filtered, system_trash, Anchor, AutoTone,
    BatchError, BatchList, BatchOps, BatchOptions, BatchReport, BatchRun, BatchSettings, CollisionMode,
    DateSource, ExifSpec, Failure, FileFacts, Made, MoreOps, NameProblem, NameSettings, OutFormat,
    ResizeSpec, Shape, StepKind, Turn,
};
use crate::image_io::{Clean, MetaError};
use crate::{BatchForm, BatchReportRow, BatchRow, BatchShape, BatchWindow};

thread_local! {
    /// The window (created on first use, then hidden / shown).
    static BATCH_WINDOW: RefCell<Option<BatchWindow>> = const { RefCell::new(None) };
    static BATCH: RefCell<BatchData> = RefCell::new(BatchData::default());
}

#[derive(Default)]
struct BatchData {
    list: BatchList,
    /// Date and size of each listed file, read on a worker thread.
    facts: std::collections::HashMap<PathBuf, FileFacts>,
    run: Option<Running>,
}

struct Running {
    run: BatchRun,
    /// Shows the progress and notices the end.
    _timer: slint::Timer,
    /// Originals may be gone or changed after the run: the main window looks again.
    touches_originals: bool,
}

// Order of the drop-down lists in ui/batch.slint.
const COLLISION_MODES: [CollisionMode; 4] =
    [CollisionMode::Ask, CollisionMode::Number, CollisionMode::Skip, CollisionMode::Overwrite];
const TURNS: [Turn; 5] = [Turn::Right, Turn::Half, Turn::Left, Turn::FlipH, Turn::FlipV];
const FILTERS: [Filtered; 3] = [Filtered::Gray, Filtered::Sepia, Filtered::Negative];
const ANCHORS: [Anchor; 9] = [
    Anchor::TopLeft,
    Anchor::Top,
    Anchor::TopRight,
    Anchor::Left,
    Anchor::Center,
    Anchor::Right,
    Anchor::BottomLeft,
    Anchor::Bottom,
    Anchor::BottomRight,
];
const FORMATS: [Option<OutFormat>; 6] = [
    None,
    Some(OutFormat::Jpg),
    Some(OutFormat::Png),
    Some(OutFormat::Webp),
    Some(OutFormat::Bmp),
    Some(OutFormat::Tiff),
];
const CLEANS: [Clean; 3] = [Clean::Keep, Clean::Gps, Clean::All];
const PNG_LEVELS: [PngLevel; 3] = [PngLevel::Fast, PngLevel::Default, PngLevel::Best];

/// The place of `value` in a drop-down list.
fn index_of<T: PartialEq>(list: &[T], value: &T) -> i32 {
    list.iter().position(|v| v == value).unwrap_or(0) as i32
}

fn pick<T: Copy>(list: &[T], index: i32) -> T {
    list[(index.max(0) as usize).min(list.len() - 1)]
}

fn with_window<R>(f: impl FnOnce(&BatchWindow) -> R) -> Option<R> {
    BATCH_WINDOW.with(|cell| cell.borrow().as_ref().map(f))
}

fn main_window() -> Option<MainWindow> {
    WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade))
}

/// As if its close button had been pressed.
pub fn close_window() {
    tray::press_close(with_window(ComponentHandle::as_weak));
}

pub fn dress() {
    with_window(skins::dress);
}

pub fn is_running() -> bool {
    BATCH.with(|b| b.borrow().run.is_some())
}

/// At the end of the program: the files in work are finished, the rest is left.
pub fn stop_and_wait() {
    if let Some(running) = BATCH.with(|b| b.borrow_mut().run.take()) {
        running.run.stop();
        running.run.finish();
    }
}

pub fn open() {
    let exists = BATCH_WINDOW.with(|cell| cell.borrow().is_some());
    if !exists {
        match BatchWindow::new() {
            Ok(window) => {
                let saved = with_state(|st| st.settings.batch.clone());
                fill(&window, &saved);
                connect(&window);
                skins::dress(&window);
                BATCH_WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
            }
            Err(err) => {
                eprintln!("exoimageviewer: cannot open the batch window: {err}");
                return;
            }
        }
    }
    if with_window(|w| w.get_stage()) == Some(0) {
        list_recipes(None);
    }
    // The watermark may have been saved since the last time.
    refresh();
    with_window(|window| {
        if let Some(ui) = main_window() {
            dialogs::show_centred(&ui, window, (900.0, 640.0));
        }
    });
}

fn fill(window: &BatchWindow, saved: &BatchSettings) {
    let names = &saved.names;
    window.set_sort_index(i32::from(saved.sort == SortOrder::Modified));
    window.set_rename(names.rename);
    window.set_pattern(names.pattern.as_str().into());
    window.set_counter_start(names.counter_start.min(999_999) as i32);
    window.set_counter_step(names.counter_step.clamp(1, 1000) as i32);
    window.set_date_index(i32::from(names.date_source == DateSource::Modified));
    window.set_replace_from(names.replace_from.as_str().into());
    window.set_replace_to(names.replace_to.as_str().into());
    window.set_collision_index(index_of(&COLLISION_MODES, &names.collision));
    window.set_form(form_from(&saved.ops));
    let order: Vec<i32> =
        full_order(&saved.ops.order).iter().map(|kind| index_of(&StepKind::ALL, kind)).collect();
    window.set_order(ModelRc::new(VecModel::from(order)));
}

// ---------------------------------------------------------------------------------------------------------------
// Recipes

/// The names in the list of the window (without "none").
fn recipe_names() -> Vec<String> {
    with_state(|st| st.settings.batch_recipes.keys().cloned().collect())
}

/// Fills the list. Chosen is `name`, else the recipe that is exactly what the window shows.
fn list_recipes(name: Option<&str>) {
    let Some(ui) = main_window() else { return };
    let Some(now) = with_window(settings_of) else { return };
    let names = recipe_names();
    let index = match name {
        Some(name) => names.iter().position(|n| n == name),
        None => with_state(|st| st.settings.batch_recipes.values().position(|recipe| *recipe == now)),
    };
    let rows: Vec<SharedString> = std::iter::once(tr(&ui).invoke_batch_no_recipe())
        .chain(names.iter().map(|name| name.as_str().into()))
        .collect();
    with_window(|w| {
        w.set_recipes(ModelRc::new(VecModel::from(rows)));
        w.set_recipe_index(index.map_or(0, |i| i as i32 + 1));
    });
}

/// The recipe chosen in the list.
fn chosen_recipe(window: &BatchWindow) -> Option<(String, BatchSettings)> {
    let index = usize::try_from(window.get_recipe_index() - 1).ok()?;
    with_state(|st| st.settings.batch_recipes.iter().nth(index).map(|(n, s)| (n.clone(), s.clone())))
}

/// The saved name that differs from this one at most in upper and lower case.
fn same_name(name: &str) -> Option<String> {
    recipe_names().into_iter().find(|known| known.to_lowercase() == name.to_lowercase())
}

/// Written at once: other windows of the program and the command line use them too.
fn write_recipes() {
    with_state(|st| {
        if let Err(err) = st.settings.save() {
            eprintln!("exoimageviewer: could not save the settings: {err:#}");
        }
    });
}

fn connect_recipes(window: &BatchWindow) {
    window.on_recipe_chosen(|| {
        let order = with_window(|w| {
            let (_, recipe) = chosen_recipe(w)?;
            fill(w, &recipe);
            Some(recipe.sort)
        });
        if let Some(order) = order.flatten() {
            BATCH.with(|b| b.borrow_mut().list.sort(order));
        }
        refresh();
    });
    window.on_recipe_name_edited(|| {
        with_window(|w| w.set_recipe_exists(same_name(w.get_recipe_name().trim()).is_some()));
    });
    window.on_save_recipe(|| {
        let Some((name, settings)) =
            with_window(|w| (w.get_recipe_name().trim().to_string(), settings_of(w)))
        else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let old = same_name(&name);
        with_state(|st| {
            let recipes = &mut st.settings.batch_recipes;
            if let Some(old) = old {
                recipes.remove(&old);
            }
            recipes.insert(name.clone(), settings);
        });
        write_recipes();
        list_recipes(Some(&name));
        with_window(|w| w.set_stage(0));
        refresh();
    });
    window.on_delete_recipe(|| {
        if let Some((name, _)) = with_window(chosen_recipe).flatten() {
            with_state(|st| st.settings.batch_recipes.remove(&name));
            write_recipes();
        }
        list_recipes(None);
        with_window(|w| w.set_stage(0));
        refresh();
    });
}

/// The step at place `from` comes to place `to`. The rows stay, only their contents move: the mouse still holds its row.
fn move_step(window: &BatchWindow, from: i32, to: i32) {
    let model = window.get_order();
    let mut order: Vec<i32> = model.iter().collect();
    let (from, to) = (from.max(0) as usize, to.max(0) as usize);
    if from >= order.len() || to >= order.len() {
        return;
    }
    let kind = order.remove(from);
    order.insert(to, kind);
    for (row, kind) in order.into_iter().enumerate() {
        if model.row_data(row) != Some(kind) {
            model.set_row_data(row, kind);
        }
    }
}

fn shape_from(shape: &Shape) -> BatchShape {
    let side = |v: u32, max: u32| v.min(max) as i32;
    BatchShape {
        unit: i32::from(!shape.by_ratio),
        ratio_w: side(shape.ratio_w.max(1), 1000),
        ratio_h: side(shape.ratio_h.max(1), 1000),
        width: side(shape.width, 30_000),
        height: side(shape.height, 30_000),
        turn: shape.turn_with_image,
        anchor: index_of(&ANCHORS, &shape.anchor),
    }
}

fn shape_of(shape: &BatchShape) -> Shape {
    Shape {
        by_ratio: shape.unit == 0,
        ratio_w: shape.ratio_w.max(1) as u32,
        ratio_h: shape.ratio_h.max(1) as u32,
        width: shape.width.max(0) as u32,
        height: shape.height.max(0) as u32,
        turn_with_image: shape.turn,
        anchor: pick(&ANCHORS, shape.anchor),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Fields and settings

fn form_from(ops: &BatchOps) -> BatchForm {
    let more = &ops.more;
    let adjust = &more.adjust;
    let hex = |color| SharedString::from(color_hex(color));
    BatchForm {
        fix_orientation: ops.fix_orientation,
        turn_on: ops.turn != Turn::None,
        turn: index_of(&TURNS, &ops.turn),
        trim: more.do_trim,
        trim_tolerance: i32::from(more.trim_tolerance.min(100)),
        crop: more.do_crop,
        crop_shape: shape_from(&more.crop),
        denoise: more.do_denoise,
        denoise_strength: i32::from(more.denoise.clamp(1, 100)),
        auto_tone: more.do_auto_tone,
        auto_kind: i32::from(more.auto_tone == AutoTone::Levels),
        adjust: more.do_adjust,
        brightness: f32::from(adjust.brightness),
        contrast: f32::from(adjust.contrast),
        gamma_log: adjust.gamma.clamp(0.1, 5.0).log10(),
        saturation: f32::from(adjust.saturation),
        hue: f32::from(adjust.hue),
        red: f32::from(adjust.red),
        green: f32::from(adjust.green),
        blue: f32::from(adjust.blue),
        filter: more.do_filter,
        filter_kind: index_of(&FILTERS, &more.filter),
        blur: more.do_blur,
        blur_radius: more.blur.clamp(1, 100) as i32,
        sharpen: more.do_sharpen,
        sharpen_strength: more.sharpen.clamp(1, 200) as i32,
        background: more.do_background,
        background_color: hex(more.background),
        canvas: more.do_canvas,
        canvas_shape: shape_from(&more.canvas),
        canvas_transparent: more.canvas_transparent,
        canvas_color: hex(more.canvas_color),
        frame: more.do_frame,
        frame_width: more.frame.clamp(1, 5000) as i32,
        frame_unit: i32::from(more.frame_percent),
        frame_color: hex(more.frame_color),
        dpi_on: ops.dpi.is_some(),
        dpi: i32::from(ops.dpi.unwrap_or(300).clamp(1, 9999)),
        resize: ops.do_resize,
        resize_unit: i32::from(ops.resize.percent.is_some()),
        width: ops.resize.width.min(30_000) as i32,
        height: ops.resize.height.min(30_000) as i32,
        percent: ops.resize.percent.unwrap_or(50.0).clamp(1.0, 1000.0).round() as i32,
        keep_aspect: ops.resize.keep_aspect,
        only_shrink: ops.resize.only_shrink,
        enhance: ops.do_enhance,
        look: look_index(ops.enhance.look),
        strength: (ops.enhance.strength.clamp(0.01, 1.0) * 100.0).round() as i32,
        watermark: ops.do_watermark,
        format: index_of(&FORMATS, &ops.convert),
        quality: i32::from(ops.quality.clamp(1, 100)),
        png_index: index_of(&PNG_LEVELS, &ops.png_compression),
        webp_lossless: ops.webp_lossless,
        folder: ops.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default().into(),
        overwrite_originals: ops.overwrite_originals,
        trash_originals: ops.trash_originals,
        exif_clean: index_of(&CLEANS, &ops.exif.clean),
        artist: ops.exif.artist.as_str().into(),
        copyright: ops.exif.copyright.as_str().into(),
        file_time: ops.exif.file_time_from_exif,
    }
}

/// Many images at once: noise is looked at only where it is seen, in the dark ones.
fn enhance_from(look: i32, percent: i32) -> crate::edit::Enhance {
    let look = look_of(look);
    crate::edit::Enhance {
        look,
        strength: percent.clamp(1, 100) as f32 / 100.0,
        denoise: look == crate::edit::Look::Dark,
    }
}

fn ops_from(form: &BatchForm, order: Vec<StepKind>) -> BatchOps {
    let folder = form.folder.trim();
    let color = |text: &SharedString| hex_or(text, [255; 3]);
    BatchOps {
        fix_orientation: form.fix_orientation,
        turn: if form.turn_on { pick(&TURNS, form.turn) } else { Turn::None },
        do_resize: form.resize,
        do_enhance: form.enhance,
        enhance: enhance_from(form.look, form.strength),
        do_watermark: form.watermark,
        convert: pick(&FORMATS, form.format),
        quality: form.quality.clamp(1, 100) as u8,
        png_compression: pick(&PNG_LEVELS, form.png_index),
        webp_lossless: form.webp_lossless,
        folder: (!folder.is_empty()).then(|| crate::settings::expand_home(folder)),
        overwrite_originals: form.overwrite_originals,
        trash_originals: form.trash_originals,
        dpi: form.dpi_on.then_some(form.dpi.clamp(1, 9999) as u16),
        order,
        resize: ResizeSpec {
            width: form.width.max(0) as u32,
            height: form.height.max(0) as u32,
            percent: (form.resize_unit == 1).then_some(form.percent.clamp(1, 1000) as f32),
            keep_aspect: form.keep_aspect,
            only_shrink: form.only_shrink,
        },
        exif: ExifSpec {
            clean: pick(&CLEANS, form.exif_clean),
            artist: form.artist.as_str().into(),
            copyright: form.copyright.as_str().into(),
            file_time_from_exif: form.file_time,
        },
        more: MoreOps {
            do_trim: form.trim,
            trim_tolerance: form.trim_tolerance.clamp(0, 100) as u8,
            do_crop: form.crop,
            crop: shape_of(&form.crop_shape),
            do_denoise: form.denoise,
            denoise: form.denoise_strength.clamp(1, 100) as u8,
            do_auto_tone: form.auto_tone,
            auto_tone: if form.auto_kind == 1 { AutoTone::Levels } else { AutoTone::Contrast },
            do_adjust: form.adjust,
            adjust: tone::slider_values(
                [form.brightness, form.contrast, form.saturation, form.hue],
                form.gamma_log,
                [form.red, form.green, form.blue],
            ),
            do_filter: form.filter,
            filter: pick(&FILTERS, form.filter_kind),
            do_blur: form.blur,
            blur: form.blur_radius.clamp(1, 100) as u32,
            do_sharpen: form.sharpen,
            sharpen: form.sharpen_strength.clamp(1, 200) as u32,
            do_background: form.background,
            background: color(&form.background_color),
            do_canvas: form.canvas,
            canvas: shape_of(&form.canvas_shape),
            canvas_transparent: form.canvas_transparent,
            canvas_color: color(&form.canvas_color),
            do_frame: form.frame,
            frame: form.frame_width.clamp(1, 5000) as u32,
            frame_percent: form.frame_unit == 1,
            frame_color: color(&form.frame_color),
        },
    }
}

/// All fields of the window as settings.
fn settings_of(window: &BatchWindow) -> BatchSettings {
    let order: Vec<StepKind> = window.get_order().iter().map(|kind| pick(&StepKind::ALL, kind)).collect();
    BatchSettings {
        sort: if window.get_sort_index() == 1 { SortOrder::Modified } else { SortOrder::Name },
        names: NameSettings {
            rename: window.get_rename(),
            pattern: window.get_pattern().into(),
            counter_start: window.get_counter_start().max(0) as u64,
            counter_step: window.get_counter_step().max(1) as u64,
            date_source: if window.get_date_index() == 1 {
                DateSource::Modified
            } else {
                DateSource::ExifOrModified
            },
            replace_from: window.get_replace_from().into(),
            replace_to: window.get_replace_to().into(),
            collision: pick(&COLLISION_MODES, window.get_collision_index()),
        },
        ops: ops_from(&window.get_form(), full_order(&order)),
    }
}

fn connect(window: &BatchWindow) {
    window.on_add_files(|| {
        let mut dialog = dialogs::file_dialog().add_filter("Images", &image_endings());
        if let Some(dir) = start_folder() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(files) = dialog.pick_files() {
            add(|list| {
                list.add_files(files);
            });
        }
    });
    window.on_add_folder(|| {
        let mut dialog = dialogs::file_dialog();
        if let Some(dir) = start_folder() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            add(|list| {
                let _ = list.add_folder(&dir, false);
            });
        }
    });
    window.on_add_main_folder(|| {
        if let Some(dir) = start_folder() {
            add(|list| {
                let _ = list.add_folder(&dir, false);
            });
        }
    });
    window.on_remove_selected(|| {
        let index = with_window(|w| w.get_selected()).unwrap_or(-1);
        if index >= 0 {
            BATCH.with(|b| b.borrow_mut().list.remove(&[index as usize]));
            refresh();
        }
    });
    window.on_clear_list(|| {
        BATCH.with(|b| {
            let mut b = b.borrow_mut();
            b.list.clear();
            b.facts.clear();
        });
        refresh();
    });
    window.on_sort_list(|| {
        if let Some(order) = with_window(|w| settings_of(w).sort) {
            BATCH.with(|b| b.borrow_mut().list.sort(order));
            refresh();
        }
    });
    window.on_changed(refresh);
    window.on_move_step(|from, to| {
        with_window(|w| move_step(w, from, to));
        refresh();
    });
    window.on_shift_step(|kind, by| {
        with_window(|w| {
            let place = w.get_order().iter().position(|k| k == kind).map_or(-1, |place| place as i32);
            if place >= 0 && place + by >= 0 {
                move_step(w, place, place + by);
            }
        });
        refresh();
    });
    window.on_reset_order(|| {
        with_window(|w| {
            w.set_order(ModelRc::new(VecModel::from((0..StepKind::ALL.len() as i32).collect::<Vec<_>>())));
        });
        refresh();
    });
    connect_recipes(window);
    window.on_browse_folder(|| {
        let current = with_window(|w| settings_of(w).ops.folder).flatten();
        let mut dialog = dialogs::file_dialog();
        if let Some(dir) = current.filter(|dir| dir.is_dir()).or_else(start_folder) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            with_window(|w| {
                let mut form = w.get_form();
                form.folder = dir.display().to_string().into();
                w.set_form(form);
            });
            refresh();
        }
    });
    window.on_prepare(prepare);
    window.on_start_run(start);
    window.on_stop_run(|| {
        BATCH.with(|b| {
            if let Some(running) = &b.borrow().run {
                running.run.stop();
            }
        });
        with_window(|w| w.set_stopping(true));
    });
    window.on_close_window(|| {
        with_window(|w| {
            let _ = w.hide();
        });
    });
    // The title bar's close button: not while a run is going on (the stop button is in this window).
    window.window().on_close_requested(|| {
        if is_running() {
            slint::CloseRequestResponse::KeepWindowShown
        } else {
            slint::CloseRequestResponse::HideWindow
        }
    });
}

/// The folder of the image in the main window.
fn start_folder() -> Option<PathBuf> {
    with_state(|st| {
        st.folder.as_ref().and_then(|f| f.current()).and_then(Path::parent).map(Path::to_path_buf)
    })
}

/// Changes the list, then reads the facts of the new files.
fn add(change: impl FnOnce(&mut BatchList)) {
    let order = with_window(|w| settings_of(w).sort).unwrap_or_default();
    BATCH.with(|b| {
        let mut b = b.borrow_mut();
        change(&mut b.list);
        // The order shown is the order used (the counter follows it).
        b.list.sort(order);
    });
    load_facts();
}

/// Reads the missing facts on a worker thread (the names wait for them).
fn load_facts() {
    let missing: Vec<PathBuf> = BATCH.with(|b| {
        let b = b.borrow();
        b.list.files.iter().filter(|f| !b.facts.contains_key(*f)).cloned().collect()
    });
    refresh();
    if missing.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new().name("batch-facts".into()).spawn(move || {
        // In small groups, so a long list fills in bit by bit.
        for group in missing.chunks(64) {
            let facts: Vec<_> = group.iter().map(|f| (f.clone(), read_facts(f))).collect();
            let _ = slint::invoke_from_event_loop(move || {
                BATCH.with(|b| b.borrow_mut().facts.extend(facts));
                refresh();
            });
        }
    });
    if let Err(err) = spawned {
        eprintln!("exoimageviewer: cannot read the batch files: {err}");
    }
}

/// The live preview: old name → new name, problems marked. Also keeps the fields for the next run.
fn refresh() {
    with_window(|window| {
        let settings = settings_of(window);
        let has_watermark = with_state(|st| {
            st.settings.batch = settings.clone();
            st.settings.watermark.is_some()
        });
        window.set_has_watermark(has_watermark);
        window.set_usual_order(settings.ops.order == StepKind::ALL);
        window.set_recipe_changed(chosen_recipe(window).is_some_and(|(_, recipe)| recipe != settings));
        window.set_error_text(SharedString::new());
        BATCH.with(|b| {
            let b = b.borrow();
            let planned = plan(&b.list.files, &b.facts, &settings);
            let rows: Vec<BatchRow> = planned
                .iter()
                .map(|p| {
                    let waiting = settings.names.rename && !b.facts.contains_key(&p.source);
                    BatchRow {
                        old_name: file_name(&p.source).into(),
                        new_name: if waiting { "…".into() } else { file_name(&p.target).into() },
                        problem: p.problem.map_or(0, problem_number),
                    }
                })
                .collect();
            let problems = planned.iter().filter(|p| p.problem.is_some()).count();
            if window.get_selected() >= rows.len() as i32 {
                window.set_selected(rows.len() as i32 - 1);
            }
            window.set_reading(b.list.files.iter().any(|f| !b.facts.contains_key(f)));
            window.set_problem_count(problems as i32);
            window.set_rows(ModelRc::new(VecModel::from(rows)));
        });
    });
}

fn problem_number(problem: NameProblem) -> i32 {
    match problem {
        NameProblem::Collision => 1,
        NameProblem::Empty => 2,
        NameProblem::ExistsOnDisk => 3,
    }
}

/// "Start…": the plan once more (files may have appeared meanwhile), the watermark tried, then the question.
fn prepare() {
    // The button can still have the keyboard under the progress or the report.
    if with_window(|w| w.get_stage()) != Some(0) {
        return;
    }
    refresh();
    let Some(ui) = main_window() else { return };
    let watermark = with_state(|st| st.settings.watermark.clone());
    with_window(|window| {
        let folder = settings_of(window).ops.folder;
        if !window.get_form().overwrite_originals && folder.is_some_and(|f| !f.is_absolute()) {
            window.set_error_text(tr(&ui).invoke_batch_folder_relative());
            return;
        }
        let form = window.get_form();
        let colors = [
            (form.background, &form.background_color),
            (form.canvas && !form.canvas_transparent, &form.canvas_color),
            (form.frame, &form.frame_color),
        ];
        if colors.iter().any(|(used, text)| *used && parse_hex_color(text).is_none()) {
            window.set_error_text(tr(&ui).invoke_batch_color());
            return;
        }
        if form.watermark {
            let problem = match &watermark {
                None => Some(tr(&ui).invoke_batch_no_watermark()),
                Some(mark) => crate::edit::draw_watermark(&image::DynamicImage::new_rgb8(1, 1), mark)
                    .err()
                    .map(|err| overlay_error_text(&ui, &err)),
            };
            if let Some(problem) = problem {
                window.set_error_text(problem);
                return;
            }
        }
        window.set_stage(1);
    });
}

/// The answer to the question. `collision`: how taken names are handled (-1 = as set in the window).
fn start(collision: i32) {
    if is_running() {
        return;
    }
    let Some(mut settings) = with_window(settings_of) else { return };
    if collision >= 0 {
        // For this run only; the setting stays "ask".
        settings.names.collision = pick(&COLLISION_MODES, collision);
    }
    let (watermark, background) = with_state(|st| (st.settings.watermark.clone(), st.settings.fill_color));
    let list = BATCH.with(|b| {
        let b = b.borrow();
        plan(&b.list.files, &b.facts, &settings)
    });
    let total = list.len();
    let ops = settings.ops;
    let touches_originals = ops.overwrite_originals || ops.trash_originals;
    let opts = BatchOptions { ops, watermark, background };
    let run = BatchRun::start(list, settings.names.collision, opts, default_threads(), system_trash);
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), poll);
    BATCH.with(|b| b.borrow_mut().run = Some(Running { run, _timer: timer, touches_originals }));
    with_window(|w| {
        w.set_done_count(0);
        w.set_total_count(total as i32);
        w.set_stopping(false);
        w.set_stage(2);
    });
}

fn poll() {
    let state = BATCH
        .with(|b| b.borrow().run.as_ref().map(|running| (running.run.progress(), running.run.is_finished())));
    let Some(((done, _), finished)) = state else { return };
    with_window(|w| w.set_done_count(done as i32));
    if !finished {
        return;
    }
    if let Some(running) = BATCH.with(|b| b.borrow_mut().run.take()) {
        let Running { run, _timer, touches_originals } = running;
        // Not dropped inside its own callback.
        slint::Timer::single_shot(Duration::ZERO, move || drop(_timer));
        show_report(run.finish(), touches_originals);
    }
}

fn show_report(report: BatchReport, touches_originals: bool) {
    let Some(ui) = main_window() else { return };
    let mut rows = Vec::new();
    let mut row = |path: &Path, kind, detail: SharedString| {
        rows.push(BatchReportRow { name: file_name(path).into(), kind, detail });
    };
    for (path, why) in &report.failed {
        row(path, 0, failure_text(&ui, why));
    }
    for (path, why) in &report.skipped {
        row(path, problem_number(*why), SharedString::new());
    }
    for done in &report.ok {
        if done.made == Made::Recompressed {
            row(&done.source, 4, SharedString::new());
        }
        if done.notes.extras_lost {
            row(&done.target, 8, SharedString::new());
        }
        if done.notes.first_only {
            row(&done.target, 9, SharedString::new());
        }
        if done.notes.extras_dropped {
            row(&done.target, 6, SharedString::new());
        }
        if done.notes.time_failed {
            row(&done.target, 7, SharedString::new());
        }
        if let Some(err) = &done.trash_error {
            row(&done.source, 5, err.into());
        }
    }
    with_window(|w| {
        w.set_ok_count(report.ok.len() as i32);
        w.set_skipped_count(report.skipped.len() as i32);
        w.set_failed_count(report.failed.len() as i32);
        w.set_not_started_count(report.not_started as i32);
        w.set_report(ModelRc::new(VecModel::from(rows)));
        w.set_stage(3);
    });
    if touches_originals {
        // Replaced, renamed or thrown away: these are not in the list any more; changed ones are read again.
        BATCH.with(|b| {
            let mut b = b.borrow_mut();
            b.list.files.retain(|f| f.is_file());
            b.facts.clear();
        });
        look_again(&ui, &report);
    }
    // The preview: the new files exist now. Facts are read again if they were dropped.
    load_facts();
}

/// The main window after originals were changed: its image again, under its new name if it was renamed. Unsaved
/// edits there are left alone.
fn look_again(ui: &MainWindow, report: &BatchReport) {
    let shown = with_state(|st| {
        let busy = st.is_dirty() || ui.get_modal();
        st.shown.as_ref().filter(|_| !busy).map(|s| s.loaded.path.clone())
    });
    let Some(shown) = shown else { return };
    if is_saving() {
        return;
    }
    let same_folder =
        report.ok.iter().any(|d| d.source.parent() == shown.parent() || d.target.parent() == shown.parent());
    if !same_folder {
        return;
    }
    let renamed = report.ok.iter().find(|d| d.source == shown).map(|d| d.target.clone());
    let same_place = |p: &PathBuf| p.is_file() && p.parent() == shown.parent();
    if shown.is_file() {
        open_path(ui, &shown);
    } else if let Some(new) = renamed.filter(same_place) {
        open_path(ui, &new);
    } else if let Some(folder) = shown.parent() {
        open_path(ui, folder);
    }
}

fn failure_text(ui: &MainWindow, failure: &Failure) -> SharedString {
    let t = tr(ui);
    match failure {
        Failure::Batch(BatchError::Load(err)) => error_text(&t, err),
        Failure::Batch(BatchError::Watermark(err)) => overlay_error_text(ui, err),
        Failure::Batch(BatchError::Meta(MetaError::Unsupported)) => t.invoke_batch_meta_unsupported(),
        Failure::Batch(BatchError::Meta(MetaError::Damaged)) => t.invoke_batch_meta_damaged(),
        Failure::Batch(BatchError::Meta(MetaError::TooLarge)) => t.invoke_batch_meta_too_large(),
        Failure::Batch(BatchError::NoWatermark) => t.invoke_batch_no_watermark(),
        Failure::Batch(BatchError::MorePictures) => t.invoke_batch_more_pictures(),
        Failure::Batch(BatchError::Exists) => t.invoke_batch_exists(),
        Failure::Batch(BatchError::Save(crate::image_io::SaveError::Unsupported)) => {
            t.invoke_batch_unsupported()
        }
        other => other.to_string().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_roundtrip() {
        let ops = BatchOps {
            fix_orientation: true,
            turn: Turn::FlipV,
            do_resize: true,
            do_enhance: true,
            enhance: enhance_from(2, 45),
            do_watermark: true,
            convert: Some(OutFormat::Tiff),
            quality: 77,
            png_compression: PngLevel::Best,
            webp_lossless: true,
            folder: Some(PathBuf::from("/tmp/kész képek")),
            overwrite_originals: true,
            trash_originals: true,
            dpi: Some(150),
            order: StepKind::ALL.iter().rev().copied().collect(),
            more: MoreOps {
                do_trim: true,
                trim_tolerance: 33,
                do_crop: true,
                crop: Shape {
                    by_ratio: false,
                    ratio_w: 16,
                    ratio_h: 9,
                    width: 640,
                    height: 0,
                    turn_with_image: false,
                    anchor: Anchor::BottomLeft,
                },
                do_denoise: true,
                denoise: 55,
                do_auto_tone: true,
                auto_tone: AutoTone::Levels,
                do_adjust: true,
                adjust: Adjustments {
                    brightness: 5,
                    contrast: -7,
                    gamma: 1.37,
                    saturation: 100,
                    hue: -45,
                    red: 1,
                    green: -2,
                    blue: 3,
                },
                do_filter: true,
                filter: Filtered::Negative,
                do_blur: true,
                blur: 12,
                do_sharpen: true,
                sharpen: 150,
                do_background: true,
                background: [1, 2, 3],
                do_canvas: true,
                canvas: Shape { anchor: Anchor::Right, ..Shape::default() },
                canvas_transparent: true,
                canvas_color: [4, 5, 6],
                do_frame: true,
                frame: 9,
                frame_percent: true,
                frame_color: [7, 8, 9],
            },
            resize: ResizeSpec {
                width: 800,
                height: 0,
                percent: Some(25.0),
                keep_aspect: false,
                only_shrink: false,
            },
            exif: ExifSpec {
                clean: Clean::Gps,
                artist: "Ágnes".into(),
                copyright: "© 2026".into(),
                file_time_from_exif: true,
            },
        };
        assert_eq!(ops_from(&form_from(&ops), ops.order.clone()), ops);
        let usual = BatchOps::default();
        assert_eq!(ops_from(&form_from(&usual), usual.order.clone()), usual);
    }
}
