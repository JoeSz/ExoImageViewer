// The plugins in the window (task 44): their actions in the "Tools" menu, the tab of the settings, and one that is
// running, with its progress and a way to stop it. Finding and running them: src/plugins.rs.

use super::*;
use crate::plugins::{Answer, Area, Input, Job, Kind, Output, Plugin, Problem, Progress, Switched, Used};
use std::sync::atomic::{AtomicBool, Ordering};

/// The reason that the plugin for images gives if there is no graphics card (plugins/image-ai/engine.rs).
const NO_CARD: &str = "no graphics card found";

/// The action of the plugin for images that reads text.
const READ_TEXT: &str = "read-text";
/// The one that flattens a bent page.
const FLATTEN: &str = "flatten-page";
/// The one that says where eyes are, for the button of the red-eye panel.
const FIND_EYES: &str = "find-eyes";
const SELECT_SUBJECT: &str = "select-subject";
/// More of a text is not put into its window (it can be copied and saved whole).
const LONGEST_SHOWN: usize = 200_000;

thread_local! {
    /// The whole text of the text window.
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    /// The actions of the menu: the plugin and the place of the action in it.
    static ACTIONS: RefCell<Vec<(Arc<Plugin>, usize)>> = const { RefCell::new(Vec::new()) };
    /// The one that runs; true: it shall stop.
    static RUNNING: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    /// The same before it was translated; empty: it was not.
    static ORIGINAL: RefCell<String> = const { RefCell::new(String::new()) };
    static TEXT_WINDOW: RefCell<Option<TextWindow>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow) {
    offer(ui);
    let weak = ui.as_weak();
    ui.on_run_plugin(move |index| {
        let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) else { return };
        if let Some((plugin, action)) = ACTIONS.with(|all| all.borrow().get(index as usize).cloned()) {
            if plugin.id == crate::plugins::ASSISTANT {
                return assistant::from_menu(&ui, &plugin.actions[action].id);
            }
            // In a document it reads the page (also if that has a text of its own, which may be a bad one).
            if ui.get_pdf_open() && plugin.actions[action].id == READ_TEXT {
                return pdf::read_text(&ui, pdf::Part::Page, true);
            }
            match plugin.actions[action].input {
                Input::Marked => clear::open(&ui, &plugin, action),
                _ => run(&ui, &plugin, action),
            }
        }
    });
    ui.on_cancel_plugin(|| {
        cancel();
    });
    ui.on_manage_plugins(action(ui, |ui| {
        open_settings(ui);
        SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_plugins()));
    }));
    ui.on_manage_models(action(ui, |ui| show_settings(ui, crate::plugins::IMAGE_AI)));
    let weak = ui.as_weak();
    ui.on_plugin_settings(move |id| {
        if let Some(ui) = weak.upgrade() {
            show_settings(&ui, &id);
        }
    });
}

/// The settings with the page of this plugin.
pub fn show_settings(ui: &MainWindow, id: &str) {
    open_settings(ui);
    SETTINGS_WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            match window.get_plugins().iter().position(|row| row.id == id) {
                Some(place) => window.invoke_show_plugin(place as i32),
                None => window.invoke_show_plugins(),
            }
        }
    });
}

pub fn switched(settings: &Settings) -> Switched {
    Switched { on: settings.plugins.clone(), off: settings.plugins_off.clone() }
}

/// Reads the plugins that are switched on: fills the menu and tells who plays videos. True: that is another one now, or its
/// library has come or gone.
pub fn offer(ui: &MainWindow) -> bool {
    let on = crate::plugins::switched_on(&with_state(|st| switched(&st.settings)));
    let other_videos = crate::video::use_plugin(on.iter().find(|plugin| plugin.player.is_some()));
    if other_videos {
        with_state(video::forget_player);
    }
    let other_pictures =
        crate::sealed::use_plugin(on.iter().find(|plugin| plugin.id == crate::plugins::SECRET));
    let other_layers = crate::layers::use_plugin(on.iter().find(|plugin| plugin.pictures.is_some()));
    let other = crate::documents::use_plugins(&on) || other_videos || other_pictures || other_layers;
    if other {
        strip::forget_all();
    }
    ui.set_video_available(crate::video::is_available());
    // Those with models have a menu of their own under "Image"; there only what can be done with the models that are here.
    let with_models_on = on.iter().any(|plugin| !plugin.models.is_empty() && plugin.models_offered());
    ui.set_secret_offered(on.iter().any(|plugin| plugin.id == crate::plugins::SECRET));
    // (The image editor only if a model was chosen: without one it can do nothing.)
    let editor = with_state(|st| st.settings.image_editor.clone());
    let talks = |plugin: &Plugin| {
        plugin.id == crate::plugins::ASSISTANT || plugin.id == crate::plugins::IMAGE_EDIT && editor.is_ready()
    };
    ui.set_ai_offered(with_models_on || on.iter().any(talks));
    let language = shown_language();
    let far = with_state(|st| st.settings.assistant.place == "internet");
    let (mut actions, mut rows, mut with_models) = (Vec::new(), Vec::new(), Vec::new());
    let names: Vec<PluginName> = on
        .iter()
        .map(|plugin| PluginName {
            id: plugin.id.as_str().into(),
            name: crate::plugins::in_language(&plugin.names, &plugin.name, &language).into(),
        })
        .collect();
    ui.set_plugin_names(ModelRc::new(VecModel::from(names)));
    for plugin in on.into_iter().map(Arc::new) {
        let folder = models::folder_of(&plugin);
        for (place, action) in plugin.actions.iter().enumerate() {
            if !plugin.is_ready(action, &folder) {
                continue;
            }
            let mut title = crate::plugins::in_language(&action.labels, &action.label, &language).to_string();
            // Seen before it is chosen: this one sends the picture away.
            let sent = plugin.id == crate::plugins::IMAGE_EDIT && editor.place == "internet";
            if plugin.id == crate::plugins::ASSISTANT && far || sent {
                title += " (internet)";
            }
            let row = PluginAction {
                title: title.into(),
                file: action.input == Input::Path,
                reads: action.id == READ_TEXT,
                index: actions.len() as i32,
            };
            let ai = !plugin.models.is_empty() || talks(&plugin);
            let useless = plugin.id == crate::plugins::IMAGE_EDIT && !editor.is_ready();
            if action.output != Output::Data && !useless {
                if ai { &mut with_models } else { &mut rows }.push(row);
            }
            actions.push((Arc::clone(&plugin), place));
        }
    }
    ACTIONS.with(|all| *all.borrow_mut() = actions);
    ui.set_plugin_actions(ModelRc::new(VecModel::from(rows)));
    ui.set_ai_actions(ModelRc::new(VecModel::from(with_models)));
    ui.set_straighten_flatten_offered(with_models_on);
    ui.set_straighten_flatten_ready(flattener().is_some());
    ui.set_redeye_automatic_ready(eye_finder().is_some());
    ui.set_subject_offered(subject_finder().is_some());
    // (Later: this may be called while the state is in use.)
    let _ = slint::invoke_from_event_loop(|| editors::window().iter().for_each(assistant::show));
    other
}

/// Tells the running one to stop; false: there is none.
pub fn cancel() -> bool {
    RUNNING.with(|running| {
        let running = running.borrow();
        running.iter().for_each(|stop| stop.store(true, Ordering::Relaxed));
        running.is_some()
    })
}

/// At the end of the program.
pub fn end() {
    cancel();
    assistant::stop();
    cloud::stop();
    image_editor::end();
    image_editor::stop_setup();
    ollama::end();
    secret::stop();
    models::end();
    stop_loading();
    crate::plugins::end_kept(|_| false);
    crate::documents::end();
}

pub fn shown_image(st: &AppState) -> Option<Arc<image::DynamicImage>> {
    match &st.edit {
        Some(edit) => Some(edit.history.current_arc()),
        None => Some(Arc::clone(&st.shown.as_ref()?.loaded.image)),
    }
}

/// The image as it was edited, if it was.
pub fn shown_image_of(edit: Option<&EditState>) -> Option<Arc<image::DynamicImage>> {
    edit.map(|edit| edit.history.current_arc())
}

fn has_alpha(st: &mut AppState) -> bool {
    shown_image(st).is_some_and(|image| image.color().has_alpha())
}

/// Whether a file of this kind can be see-through.
pub fn keeps_alpha(file: &Path) -> bool {
    let ending = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    ["png", "webp", "tif", "tiff", "ico"].contains(&ending.as_str())
}

fn run(ui: &MainWindow, plugin: &Arc<Plugin>, place: usize) {
    let input = plugin.actions[place].input;
    if input != Input::Path {
        if !ui.get_is_picture() || with_state(|st| st.waiting.is_some()) {
            return;
        }
        // What is set in the panels and not yet applied belongs to the image.
        tone::settle(ui);
    }
    let image = with_state(|st| shown_image(st)).filter(|_| input != Input::Path);
    let before = image.clone();
    start(ui, plugin, place, image, |ui, title, result| done(ui, title, before, result));
}

/// What a plugin gave, and how it was done, with the seconds that it took.
pub type Outcome = Result<(Answer, Option<(Used, f32)>), Problem>;

/// Runs an action in the background, with a note over the image that can stop it; `then` gets its title and the result. False:
/// it was not started.
pub fn start(
    ui: &MainWindow,
    plugin: &Arc<Plugin>,
    place: usize,
    image: Option<Arc<image::DynamicImage>>,
    then: impl FnOnce(&MainWindow, &str, Outcome) + Send + 'static,
) -> bool {
    let where_to = with_state(|st| match plugin.id.as_str() {
        crate::plugins::IMAGE_EDIT => st.settings.image_editor.place.clone(),
        _ => String::new(),
    });
    let Some(worker) = cloud::worker(Arc::clone(plugin), &where_to) else {
        cloud::missing(ui);
        return false;
    };
    let action = plugin.actions[place].clone();
    let shape = with_state(|st| st.shape_in_use());
    let job = with_state(|st| Job {
        set: told_first(plugin, st),
        action: action.id.clone(),
        image,
        part: st.selection.filter(|_| action.input == Input::Selection).map(Area::from),
        path: current_file(st).map(|path| std::path::absolute(&path).unwrap_or(path)).unwrap_or_default(),
    });
    if job.image.is_none() && job.path.as_os_str().is_empty() {
        return false;
    }
    // ("Remove an object…": without the sign that a panel opens.)
    let title = crate::plugins::in_language(&action.labels, &action.label, &shown_language());
    let started = std::time::Instant::now();
    let work = move |progress: &Arc<Progress>| {
        let answer = crate::plugins::run(&worker, &job, progress)?;
        let used = progress.used.lock().ok().and_then(|mut used| used.take());
        let answer = match (answer, &job.image, job.part) {
            // The changed part goes back to its place.
            (Answer::Image(new), Some(image), Some(part))
                if (new.width(), new.height()) == (part.w, part.h) =>
            {
                Answer::Image(crate::plugins::put_back(image, part, &shape, &new))
            }
            (answer, ..) => answer,
        };
        Ok((answer, used.map(|used| (used, started.elapsed().as_secs_f32()))))
    };
    in_background(ui, title.trim_end_matches('…'), work, then)
}

/// What a plugin is told before an action: where its models are, and what calculates.
fn told_first(plugin: &Plugin, st: &AppState) -> Vec<(&'static str, String)> {
    if plugin.id == crate::plugins::IMAGE_EDIT {
        let mut set = st.settings.image_editor.told();
        set.push(("wish", st.clear.as_ref().map(|edit| edit.wish.clone()).unwrap_or_default()));
        return set;
    }
    if plugin.models.is_empty() {
        return Vec::new();
    }
    let folder = models::folder_now(st).join(&plugin.id);
    let device = if st.settings.models_on_processor { "processor" } else { "graphics" };
    vec![("models", folder.display().to_string()), ("device", device.into())]
}

/// Longer work with a note over the image that says how far it is and can stop it; one at a time. False: it was not started.
pub fn in_background<T: Send + 'static>(
    ui: &MainWindow,
    title: &str,
    work: impl FnOnce(&Arc<Progress>) -> Result<T, Problem> + Send + 'static,
    then: impl FnOnce(&MainWindow, &str, Result<T, Problem>) + Send + 'static,
) -> bool {
    if RUNNING.with(|running| running.borrow().is_some()) {
        ui.set_info_note(tr(ui).invoke_plugin_one_at_a_time());
        return false;
    }
    let stop = Arc::new(AtomicBool::new(false));
    RUNNING.with(|running| *running.borrow_mut() = Some(Arc::clone(&stop)));
    let title = title.to_string();
    show_progress(ui, &title, 0, 0);
    let started = std::time::Instant::now();
    let percent = std::sync::atomic::AtomicI32::new(0);
    let shown = title.clone();
    let report = move |part: f32| {
        let now = (part * 100.0) as i32;
        // (Only what is seen: a fast one tells it thousands of times.)
        if percent.swap(now, Ordering::Relaxed) != now {
            let shown = shown.clone();
            let left = seconds_left(started.elapsed().as_secs_f32(), part);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = editors::window().filter(|_| RUNNING.with(|r| r.borrow().is_some())) {
                    show_progress(&ui, &shown, now, left);
                }
            });
        }
    };
    let progress = Arc::new(Progress {
        report: Box::new(report),
        cancelled: stop,
        used: Default::default(),
        other: None,
    });
    in_thread(
        ui,
        move || work(&progress),
        move |ui, result| {
            RUNNING.with(|running| *running.borrow_mut() = None);
            ui.set_plugin_note(SharedString::new());
            then(ui, &title, result);
        },
    );
    true
}

/// The action that flattens a page, if its model is here.
pub fn flattener() -> Option<(Arc<Plugin>, usize)> {
    ready_action(FLATTEN)
}

/// The same for the one that finds eyes.
pub fn eye_finder() -> Option<(Arc<Plugin>, usize)> {
    ready_action(FIND_EYES)
}

/// The same for the one that finds what the picture shows.
pub fn subject_finder() -> Option<(Arc<Plugin>, usize)> {
    ready_action(SELECT_SUBJECT)
}

fn ready_action(id: &str) -> Option<(Arc<Plugin>, usize)> {
    let is_it = |(plugin, place): &&(Arc<Plugin>, usize)| plugin.actions[*place].id == id;
    ACTIONS.with(|all| all.borrow().iter().find(is_it).cloned())
}

/// The plugin that writes descriptions, if it is switched on.
pub fn assistant() -> Option<Arc<Plugin>> {
    switched_on(crate::plugins::ASSISTANT)
}

/// The same for the one that changes a painted part.
pub fn image_editor() -> Option<Arc<Plugin>> {
    switched_on(crate::plugins::IMAGE_EDIT)
}

/// The same for the one that encrypts and hides.
pub fn secret() -> Option<Arc<Plugin>> {
    switched_on(crate::plugins::SECRET)
}

pub fn switched_on(id: &str) -> Option<Arc<Plugin>> {
    let is_it = |(plugin, _): &&(Arc<Plugin>, usize)| plugin.id == id;
    ACTIONS.with(|all| all.borrow().iter().find(is_it).map(|(plugin, _)| Arc::clone(plugin)))
}

/// Reads the text of a picture; not on the UI thread.
pub type Reader = Box<dyn Fn(image::RgbaImage, &Progress) -> Result<String, Problem> + Send>;

/// The action that reads text, if its plugin is switched on and its model is here.
pub fn text_reader() -> Option<Reader> {
    let is_reader = |(plugin, place): &&(Arc<Plugin>, usize)| plugin.actions[*place].id == READ_TEXT;
    let (plugin, _) = ACTIONS.with(|all| all.borrow().iter().find(is_reader).cloned())?;
    let set = with_state(|st| told_first(&plugin, st));
    Some(Box::new(move |picture, progress| {
        let image = Some(Arc::new(image::DynamicImage::ImageRgba8(picture)));
        let (set, action) = (set.clone(), READ_TEXT.to_string());
        match crate::plugins::run(
            &plugin,
            &Job { set, action, image, part: None, path: PathBuf::new() },
            progress,
        )? {
            Answer::Text(text) => Ok(text),
            _ => Ok(String::new()),
        }
    }))
}

/// From how long the first part took; 0: not known yet, or soon.
fn seconds_left(elapsed: f32, part: f32) -> i32 {
    let left = elapsed / part.max(0.001) * (1.0 - part);
    if elapsed < 2.0 || left < 5.0 {
        0
    } else {
        left as i32
    }
}

fn show_progress(ui: &MainWindow, title: &str, percent: i32, left: i32) {
    ui.set_plugin_note(tr(ui).invoke_plugin_running(title.into(), percent, left));
}

/// "Done", with where and how long it was calculated if the plugin has said so.
pub fn done_note(ui: &MainWindow, title: &str, used: Option<(Used, f32)>) -> SharedString {
    let Some((used, seconds)) = used else { return tr(ui).invoke_plugin_done(title.into()) };
    let mut seconds = format!("{seconds:.1}");
    if ["hu", "de"].contains(&shown_language().as_str()) {
        seconds = seconds.replace('.', ",");
    }
    // (No card at all is no fault that has to be told.)
    let why = if used.why == NO_CARD { String::new() } else { used.why };
    tr(ui).invoke_plugin_done_on(title.into(), used.graphics, seconds.into(), why.into())
}

fn done(ui: &MainWindow, title: &str, before: Option<Arc<image::DynamicImage>>, outcome: Outcome) {
    let t = tr(ui);
    match outcome {
        Ok((Answer::Image(picture), used)) => {
            // Still the image it was made from? Otherwise the result must not take the place of another one.
            let same = !ui.get_modal()
                && with_state(|st| {
                    let now = shown_image(st).filter(|_| st.waiting.is_none());
                    now.zip(before).is_some_and(|(now, before)| Arc::ptr_eq(&now, &before))
                });
            if same {
                let see_through = picture.color().has_alpha() && !with_state(has_alpha);
                edit(ui, |history| history.push(EditOp::Replace(Arc::new(picture))));
                let mut note = done_note(ui, title, used);
                // Saved as JPEG it would get a background again.
                if see_through && with_state(|st| current_file(st).is_some_and(|file| !keeps_alpha(&file))) {
                    note = format!("{note}  {}", t.invoke_plugin_see_through()).into();
                }
                ui.set_info_note(note);
            } else {
                ui.set_info_note(t.invoke_plugin_new_window(title.into()));
                video::in_new_window(ui, picture.into_rgba8());
            }
        }
        Ok((Answer::Text(text), _)) if text.trim().is_empty() => {
            ui.set_info_note(t.invoke_plugin_no_text(title.into()));
        }
        Ok((Answer::Text(text), _)) => show_text(ui, title, &text),
        Ok((Answer::Data(_) | Answer::Nothing, _)) => ui.set_info_note(t.invoke_plugin_done(title.into())),
        Err(problem) => tell(ui, title, problem),
    }
}

/// Why there is no result.
pub fn tell(ui: &MainWindow, title: &str, problem: Problem) {
    let t = tr(ui);
    match problem {
        Problem::Cancelled => ui.set_info_note(t.invoke_plugin_cancelled(title.into())),
        Problem::TooLarge(w, h) => ui.set_info_text(t.invoke_plugin_too_large(w as i32, h as i32)),
        Problem::Memory(gigabytes) => {
            ui.set_info_text(t.invoke_plugin_memory(title.into(), gigabytes.into()));
        }
        Problem::Ended => ui.set_info_text(t.invoke_plugin_ended(title.into())),
        Problem::Said(why) => ui.set_info_text(t.invoke_plugin_failed(title.into(), why.into())),
    }
}

pub fn dress() {
    TEXT_WINDOW.with_borrow(|window| window.iter().for_each(skins::dress));
}

/// A window with a text to read and copy.
pub fn show_text(ui: &MainWindow, title: &str, text: &str) {
    if TEXT_WINDOW.with(|cell| cell.borrow().is_none()) {
        match TextWindow::new() {
            Ok(window) => {
                crate::theme::name_window(window.window(), "text");
                skins::dress(&window);
                let weak = window.as_weak();
                window.on_copy(move || {
                    if weak.upgrade().is_some() {
                        let _ = TEXT.with_borrow(|text| with_state(|st| st.clipboard.copy_text(text)));
                    }
                });
                window.on_save(save_text);
                let weak = window.as_weak();
                window.on_closed(move || {
                    assistant::text_is_gone();
                    if let Some(window) = weak.upgrade() {
                        let _ = window.hide();
                    }
                });
                window.on_translate(|| {
                    let text = TEXT.with_borrow(String::clone);
                    if editors::window().is_some_and(|ui| assistant::translate(&ui, &text)) {
                        ORIGINAL.set(text);
                    }
                });
                window.on_original(|| {
                    assistant::text_is_gone();
                    let text = ORIGINAL.take();
                    put_text(&text);
                });
                TEXT_WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
            }
            Err(err) => return eprintln!("exoimageviewer: cannot open the window with the text: {err}"),
        }
    }
    TEXT_WINDOW.with(|cell| {
        if let Some(window) = cell.borrow().as_ref() {
            window.set_heading(title.into());
            assistant::text_is_gone();
            ORIGINAL.set(String::new());
            window.set_translate_offered(self::assistant().is_some());
            window.set_translate_place(with_state(|st| st.settings.assistant.place.as_str().into()));
            dialogs::show_centred(ui, window, (560.0, 360.0));
        }
    });
    put_text(text);
}

/// A text in the open window; "Copy" and "Save as…" take it, too.
fn put_text(text: &str) {
    TEXT_WINDOW.with(|cell| {
        if let Some(window) = cell.borrow().as_ref() {
            let end = text.char_indices().nth(LONGEST_SHOWN).map(|(place, _)| place);
            window.set_text(text[..end.unwrap_or(text.len())].into());
            window.set_cut(end.is_some());
            window.set_translated(ORIGINAL.with_borrow(|original| !original.is_empty()));
            window.set_translating(false);
            window.set_translate_state(SharedString::new());
        }
    });
    TEXT.set(text.to_string());
}

/// How far the translation is, or (`done`) the whole of it; an empty text then means that there is none, and `state` says why.
pub fn show_translation(text: &str, done: bool, state: SharedString) {
    // (Another text was put into the window meanwhile.)
    if ORIGINAL.with_borrow(String::is_empty) {
        return;
    }
    if done {
        let text = if text.is_empty() { ORIGINAL.take() } else { text.to_string() };
        put_text(&text);
    }
    TEXT_WINDOW.with(|cell| {
        if let Some(window) = cell.borrow().as_ref() {
            window.set_translate_state(state);
            window.set_translating(!done);
            if !done && !text.is_empty() {
                window.set_text(text.into());
            }
        }
    });
}

/// "Save as…" in the text window: beside the file it is from.
fn save_text() {
    let Some(ui) = editors::window() else { return };
    let mut dialog =
        dialogs::file_dialog().set_title(tr(&ui).invoke_save_as_title().as_str()).add_filter("TXT", &["txt"]);
    if let Some(file) = with_state(|st| current_file(st)) {
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        dialog = dialog.set_file_name(format!("{name}.txt"));
        if let Some(folder) = file.parent() {
            dialog = dialog.set_directory(folder);
        }
    }
    let Some(mut target) = dialog.save_file() else { return };
    if target.extension().is_none() {
        target.set_extension("txt");
    }
    let shown: SharedString = file_name(&target).into();
    match TEXT.with_borrow(|text| crate::image_io::write_atomic(&target, text.as_bytes())) {
        Ok(()) => ui.set_info_note(tr(&ui).invoke_saved_note(shown, false)),
        Err(err) => ui.set_info_text(tr(&ui).invoke_save_failed(shown, err.to_string().into())),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The tab of the settings

pub fn connect_settings(window: &SettingsWindow) {
    window.on_open_plugin_folder(|| {
        if let Some(folder) = crate::plugins::own_folder() {
            if std::fs::create_dir_all(&folder).is_ok() {
                let _ = with_state(|st| st.platform.open_url(&folder.display().to_string()));
            }
        }
    });
    let weak = window.as_weak();
    window.on_look_for_plugins(move || {
        if let Some(window) = weak.upgrade() {
            // What was switched just now stays.
            let switched = chosen(&window);
            fill_settings(&window, &switched);
        }
    });
    window.on_plugin_load(|id| load_plugin(&id));
    window.on_plugin_stop(stop_loading);
    window.on_plugin_remove(|id| remove_plugin(&id));
    let weak = window.as_weak();
    window.on_plugins_switched(move || {
        if let Some(window) = weak.upgrade() {
            show_pages(&window);
        }
    });
    let weak = window.as_weak();
    window.on_plugin_search(move |text| {
        let Some(window) = weak.upgrade() else { return };
        let (rows, text) = (window.get_plugins(), text.trim().to_lowercase());
        for place in 0..rows.row_count() {
            if let Some(mut row) = rows.row_data(place) {
                let hidden =
                    !format!("{} {} {}", row.name, row.id, row.offers).to_lowercase().contains(&text);
                if row.hidden != hidden {
                    row.hidden = hidden;
                    rows.set_row_data(place, row);
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Plugins that are loaded down on request (src/downloads.rs)

#[derive(Clone)]
struct Load {
    id: &'static str,
    percent: i32,
    stop: Arc<AtomicBool>,
}

thread_local! {
    static LOAD: RefCell<Option<Load>> = const { RefCell::new(None) };
    /// What went wrong the last time.
    static NOT_LOADED: RefCell<Option<(&'static str, String)>> = const { RefCell::new(None) };
}

/// What the rows say about loading: (the size if there is something to load, how far it is or -1, what went wrong).
/// `program`: the one that is there.
fn load_of(id: &str, program: Option<&Path>) -> (String, i32, String) {
    let offer = crate::downloads::offers().into_iter().find(|offer| offer.id == id);
    let wanted =
        offer.filter(|offer| program.is_none_or(|program| crate::downloads::is_other(offer, program)));
    let size = wanted.map(|offer| models::format_size(offer.file.load_size())).unwrap_or_default();
    let percent =
        LOAD.with_borrow(|load| load.as_ref().filter(|load| load.id == id).map_or(-1, |load| load.percent));
    let problem =
        NOT_LOADED.with_borrow(|last| last.iter().find(|(last, _)| *last == id).map(|(_, why)| why.clone()));
    (size, percent, problem.unwrap_or_default())
}

fn load_plugin(id: &str) {
    let offer = crate::downloads::offers().into_iter().find(|offer| offer.id == id);
    let (Some(offer), Some(ui)) = (offer, editors::window()) else { return };
    if LOAD.with_borrow(Option::is_some) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    LOAD.set(Some(Load { id: offer.id, percent: 0, stop: Arc::clone(&stop) }));
    NOT_LOADED.set(None);
    refill();
    let work = move || {
        let shown = std::cell::Cell::new(0);
        let report = |loaded: u64| {
            let percent = (loaded * 100 / offer.file.load_size().max(1)) as i32;
            if shown.replace(percent) != percent {
                let _ = slint::invoke_from_event_loop(move || {
                    LOAD.with_borrow_mut(|load| load.iter_mut().for_each(|load| load.percent = percent));
                    refill();
                });
            }
        };
        // (The one that is there may run.)
        crate::documents::stop(offer.id);
        (offer.id, crate::downloads::load(&offer, &report, &stop))
    };
    in_thread(&ui, work, |ui, (id, result)| {
        LOAD.set(None);
        NOT_LOADED.set(result.err().filter(|why| why != crate::models::STOPPED).map(|why| (id, why)));
        came_or_went(ui);
    });
}

fn remove_plugin(id: &str) {
    let known = crate::plugins::all().into_iter().find(|found| found.own && found.id == id);
    let program = known.and_then(|found| found.plugin.ok()).and_then(|plugin| plugin.path().ok());
    let (Some(program), true) = (program, id == crate::plugins::TEXTS) else { return };
    crate::documents::stop(id);
    NOT_LOADED.set(crate::downloads::remove(&program).err().map(|why| (crate::plugins::TEXTS, why)));
    if let Some(ui) = editors::window() {
        came_or_went(&ui);
    }
}

/// Other files can be opened now: they come into the folder, or go.
fn came_or_went(ui: &MainWindow) {
    if offer(ui) {
        with_state(|st| {
            if let Some(folder) = st.folder.as_mut() {
                let _ = folder.refresh();
            }
            strip::follow(ui, st);
        });
    }
    refill();
}

/// The settings show how it stands now, if they are open; what was switched there stays.
fn refill() {
    SETTINGS_WINDOW.with(|cell| {
        if let Some(window) = cell.borrow().as_ref() {
            let switched = chosen(window);
            fill_settings(window, &switched);
        }
    });
}

/// At the end of the program.
pub fn stop_loading() {
    LOAD.with_borrow(|load| load.iter().for_each(|load| load.stop.store(true, Ordering::Relaxed)));
}

/// A page for every plugin that is switched on; the one that is open stays, also when it was just switched off.
fn show_pages(window: &SettingsWindow) {
    let page = window.get_page();
    let pages: Vec<PageEntry> = (100..)
        .zip(window.get_plugins().iter())
        .filter(|(number, row)| (row.on && row.problem.is_empty()) || *number == page)
        .map(|(number, row)| PageEntry { title: row.name, page: number })
        .collect();
    // (Not anew if nothing has changed: the row under the mouse would be another one.)
    if pages != window.get_plugin_pages().iter().collect::<Vec<_>>() {
        window.set_plugin_pages(ModelRc::new(VecModel::from(pages)));
    }
}

pub fn fill_settings(window: &SettingsWindow, switched: &Switched) {
    let language = shown_language();
    let row = |found: crate::plugins::Found| {
        let (switched_on, own) = (found.is_on(switched), found.own);
        let id = SharedString::from(found.id.as_str());
        let program = found.plugin.as_ref().ok().and_then(|plugin| plugin.path().ok());
        let program = program.filter(|program| own && crate::downloads::was_loaded(program));
        let removable = program.is_some();
        // (One that came with the program gets newer together with it.)
        let (size, percent, not_loaded) = match &program {
            Some(program) => load_of(&found.id, Some(program)),
            None => (String::new(), -1, String::new()),
        };
        let load = LoadRow { there: true, removable, size: size.into(), percent, problem: not_loaded.into() };
        match found.plugin {
            Ok(plugin) => PluginRow {
                id,
                name: crate::plugins::in_language(&plugin.names, &plugin.name, &language).into(),
                version: plugin.version.as_str().into(),
                library: plugin.kind == Kind::Library,
                problem: SharedString::new(),
                on: switched_on,
                own,
                offers: plugin
                    .actions
                    .iter()
                    .map(|action| crate::plugins::in_language(&action.labels, &action.label, &language))
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into(),
                hidden: false,
                load,
            },
            Err(problem) => PluginRow {
                name: id.clone(),
                id,
                version: SharedString::new(),
                library: false,
                problem: if problem == crate::plugins::OLDER {
                    window.global::<Tr>().invoke_plugin_older()
                } else {
                    problem.into()
                },
                on: switched_on,
                own,
                offers: SharedString::new(),
                hidden: false,
                load,
            },
        }
    };
    let mut rows: Vec<PluginRow> = crate::plugins::all().into_iter().map(row).collect();
    // Those that can be loaded come last: the others keep their places.
    for offer in crate::downloads::offers() {
        if rows.iter().any(|row| row.id == offer.id) {
            continue;
        }
        let Some(plugin) = crate::downloads::described(&offer) else { continue };
        let (size, percent, problem) = load_of(offer.id, None);
        rows.push(PluginRow {
            id: offer.id.into(),
            name: crate::plugins::in_language(&plugin.names, &plugin.name, &language).into(),
            own: true,
            load: LoadRow {
                there: false,
                removable: false,
                size: size.into(),
                percent,
                problem: problem.into(),
            },
            ..PluginRow::default()
        });
    }
    let chosen = window.get_chosen_plugin().clamp(0, rows.len().max(1) as i32 - 1);
    window.set_plugins(ModelRc::new(VecModel::from(rows)));
    window.set_chosen_plugin(chosen);
    let folder = crate::plugins::own_folder().map(|folder| folder.display().to_string());
    window.set_plugin_folder(folder.unwrap_or_default().into());
    let (folder, common, processor) = with_state(|st| {
        let common = crate::shared_models::folder(&st.settings.common_models);
        (models::folder_now(st), common, st.settings.models_on_processor)
    });
    window.set_models_folder(folder.display().to_string().into());
    window.set_common_models(common.map(|common| common.display().to_string()).unwrap_or_default().into());
    window.set_models_device(i32::from(processor));
    cloud::fill(window);
    models::fill(window);
    if window.get_page() >= 100 + window.get_plugins().row_count() as i32 {
        window.invoke_show_plugins();
    }
    window.invoke_page_of_plugin();
}

fn chosen(window: &SettingsWindow) -> Switched {
    let rows: Vec<PluginRow> = window.get_plugins().iter().collect();
    let ids = |own: bool, on: bool| {
        rows.iter()
            .filter(|row| row.load.there && row.own == own && row.on == on)
            .map(|row| row.id.to_string())
            .collect()
    };
    Switched { on: ids(false, true), off: ids(true, false) }
}

/// "OK" in the settings. True: videos can be played now and could not before, or the other way round.
pub fn take_settings(ui: &MainWindow, window: &SettingsWindow) -> bool {
    let Switched { on, off } = chosen(window);
    crate::plugins::end_kept(|id| on.iter().any(|on| on == id));
    models::take_folder(window);
    assistant::take(window);
    ollama::take(window);
    image_editor::take(window);
    with_state(|st| (st.settings.plugins, st.settings.plugins_off) = (on, off));
    offer(ui)
}
