// The plugins in the window (task 44): their actions in the "Tools" menu, the tab of the settings, and one that is
// running, with its progress and a way to stop it. Finding and running them: src/plugins.rs.

use super::*;
use crate::plugins::{Answer, Input, Job, Kind, Plugin, Problem, Progress, Switched, Used};
use std::sync::atomic::{AtomicBool, Ordering};

/// The reason that the plugin for images gives if there is no graphics card (plugins/image-ai/engine.rs).
const NO_CARD: &str = "no graphics card found";

thread_local! {
    /// The actions of the menu: the plugin and the place of the action in it.
    static ACTIONS: RefCell<Vec<(Arc<Plugin>, usize)>> = const { RefCell::new(Vec::new()) };
    /// The one that runs; true: it shall stop.
    static RUNNING: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    static TEXT_WINDOW: RefCell<Option<TextWindow>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow) {
    offer(ui);
    let weak = ui.as_weak();
    ui.on_run_plugin(move |index| {
        let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) else { return };
        if let Some((plugin, action)) = ACTIONS.with(|all| all.borrow().get(index as usize).cloned()) {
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
fn show_settings(ui: &MainWindow, id: &str) {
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
    let other = crate::video::use_plugin(on.iter().find(|plugin| plugin.player.is_some()));
    if other {
        with_state(video::forget_player);
        strip::forget_all();
    }
    ui.set_video_available(crate::video::is_available());
    // Those with models have a menu of their own under "Image"; there only what can be done with the models that are here.
    ui.set_ai_offered(on.iter().any(|plugin| !plugin.models.is_empty() && plugin.models_offered()));
    let language = shown_language();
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
            let row = PluginAction {
                title: crate::plugins::in_language(&action.labels, &action.label, &language).into(),
                file: action.input == Input::Path,
                index: actions.len() as i32,
            };
            if plugin.models.is_empty() { &mut rows } else { &mut with_models }.push(row);
            actions.push((Arc::clone(&plugin), place));
        }
    }
    ACTIONS.with(|all| *all.borrow_mut() = actions);
    ui.set_plugin_actions(ModelRc::new(VecModel::from(rows)));
    ui.set_ai_actions(ModelRc::new(VecModel::from(with_models)));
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
    models::end();
    crate::plugins::end_kept(|_| false);
}

pub fn shown_image(st: &AppState) -> Option<Arc<image::DynamicImage>> {
    match &st.edit {
        Some(edit) => Some(edit.history.current_arc()),
        None => Some(Arc::clone(&st.shown.as_ref()?.loaded.image)),
    }
}

fn has_alpha(st: &mut AppState) -> bool {
    shown_image(st).is_some_and(|image| image.color().has_alpha())
}

/// Whether a file of this kind can be see-through.
fn keeps_alpha(file: &Path) -> bool {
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
    if RUNNING.with(|running| running.borrow().is_some()) {
        ui.set_info_note(tr(ui).invoke_plugin_one_at_a_time());
        return false;
    }
    let action = plugin.actions[place].clone();
    let mut set = Vec::new();
    if !plugin.models.is_empty() {
        set.push(("models", crate::video::bytes_of(&models::folder_of(plugin))));
        let processor = with_state(|st| st.settings.models_on_processor);
        set.push(("device", if processor { b"processor".to_vec() } else { b"graphics".to_vec() }));
    }
    let job = with_state(|st| Job {
        set,
        action: action.id.clone(),
        image,
        part: st.selection.filter(|_| action.input == Input::Selection),
        path: current_file(st).map(|path| std::path::absolute(&path).unwrap_or(path)).unwrap_or_default(),
    });
    if job.image.is_none() && job.path.as_os_str().is_empty() {
        return false;
    }
    let stop = Arc::new(AtomicBool::new(false));
    RUNNING.with(|running| *running.borrow_mut() = Some(Arc::clone(&stop)));
    // ("Remove an object…": without the sign that a panel opens.)
    let title = crate::plugins::in_language(&action.labels, &action.label, &shown_language());
    let title = title.trim_end_matches('…').to_string();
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
    let progress = Progress { report: Box::new(report), cancelled: stop, used: Default::default() };
    let plugin = Arc::clone(plugin);
    in_thread(
        ui,
        move || {
            let answer = crate::plugins::run(&plugin, &job, &progress)?;
            let used = progress.used.into_inner().unwrap_or_default();
            let answer = match (answer, &job.image, job.part) {
                // The changed part goes back to its place.
                (Answer::Image(new), Some(image), Some(part))
                    if (new.width(), new.height()) == (part.w, part.h) =>
                {
                    Answer::Image(crate::plugins::put_back(image, part, &new))
                }
                (answer, ..) => answer,
            };
            Ok((answer, used.map(|used| (used, started.elapsed().as_secs_f32()))))
        },
        move |ui, result| {
            RUNNING.with(|running| *running.borrow_mut() = None);
            ui.set_plugin_note(SharedString::new());
            then(ui, &title, result);
        },
    );
    true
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
        Ok((Answer::Nothing, _)) => ui.set_info_note(t.invoke_plugin_done(title.into())),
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

/// A window with a text to read and copy.
fn show_text(ui: &MainWindow, title: &str, text: &str) {
    if TEXT_WINDOW.with(|cell| cell.borrow().is_none()) {
        match TextWindow::new() {
            Ok(window) => {
                crate::theme::name_window(window.window(), "text");
                theme_new_window(&window.global::<Theme>());
                let weak = window.as_weak();
                window.on_copy(move || {
                    if let Some(window) = weak.upgrade() {
                        let _ = with_state(|st| st.clipboard.copy_text(&window.get_text()));
                    }
                });
                let weak = window.as_weak();
                window.on_closed(move || {
                    if let Some(window) = weak.upgrade() {
                        let _ = window.hide();
                    }
                });
                TEXT_WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
            }
            Err(err) => return eprintln!("exoimageviewer: cannot open the window with the text: {err}"),
        }
    }
    TEXT_WINDOW.with(|cell| {
        if let Some(window) = cell.borrow().as_ref() {
            window.set_heading(title.into());
            window.set_text(text.into());
            dialogs::show_centred(ui, window, (560.0, 360.0));
        }
    });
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
            },
            Err(problem) => PluginRow {
                name: id.clone(),
                id,
                version: SharedString::new(),
                library: false,
                problem: problem.into(),
                on: switched_on,
                own,
                offers: SharedString::new(),
                hidden: false,
            },
        }
    };
    let rows: Vec<PluginRow> = crate::plugins::all().into_iter().map(row).collect();
    let chosen = window.get_chosen_plugin().clamp(0, rows.len().max(1) as i32 - 1);
    window.set_plugins(ModelRc::new(VecModel::from(rows)));
    window.set_chosen_plugin(chosen);
    let folder = crate::plugins::own_folder().map(|folder| folder.display().to_string());
    window.set_plugin_folder(folder.unwrap_or_default().into());
    let (setting, processor) =
        with_state(|st| (st.settings.models_folder.clone(), st.settings.models_on_processor));
    window.set_models_folder(crate::models::folder(&setting).display().to_string().into());
    window.set_models_device(i32::from(processor));
    models::fill(window);
    if window.get_page() >= 100 + window.get_plugins().row_count() as i32 {
        window.invoke_show_plugins();
    }
    window.invoke_page_of_plugin();
}

fn chosen(window: &SettingsWindow) -> Switched {
    let rows: Vec<PluginRow> = window.get_plugins().iter().collect();
    let ids = |own: bool, on: bool| {
        rows.iter().filter(|row| row.own == own && row.on == on).map(|row| row.id.to_string()).collect()
    };
    Switched { on: ids(false, true), off: ids(true, false) }
}

/// "OK" in the settings. True: videos can be played now and could not before, or the other way round.
pub fn take_settings(ui: &MainWindow, window: &SettingsWindow) -> bool {
    let Switched { on, off } = chosen(window);
    crate::plugins::end_kept(|id| on.iter().any(|on| on == id));
    models::take_folder(window);
    with_state(|st| (st.settings.plugins, st.settings.plugins_off) = (on, off));
    offer(ui)
}
