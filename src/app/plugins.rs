// The plugins in the window (task 44): their actions in the "Tools" menu, the tab of the settings, and one that is
// running, with its progress and a way to stop it. Finding and running them: src/plugins.rs.

use super::*;
use crate::plugins::{Answer, Input, Job, Kind, Plugin, Problem, Progress, Switched};
use std::sync::atomic::{AtomicBool, Ordering};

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
            run(&ui, &plugin, action);
        }
    });
    ui.on_cancel_plugin(|| {
        cancel();
    });
    ui.on_manage_plugins(action(ui, |ui| {
        open_settings(ui);
        SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_plugins()));
    }));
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
    let mut actions = Vec::new();
    let mut rows = Vec::new();
    for plugin in on.into_iter().map(Arc::new) {
        for (place, action) in plugin.actions.iter().enumerate() {
            rows.push(PluginAction {
                title: action.label.as_str().into(),
                file: action.input == Input::Path,
            });
            actions.push((Arc::clone(&plugin), place));
        }
    }
    ACTIONS.with(|all| *all.borrow_mut() = actions);
    ui.set_plugin_actions(ModelRc::new(VecModel::from(rows)));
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
    crate::plugins::end_kept(|_| false);
}

fn shown_image(st: &AppState) -> Option<Arc<image::DynamicImage>> {
    match &st.edit {
        Some(edit) => Some(edit.history.current_arc()),
        None => Some(Arc::clone(&st.shown.as_ref()?.loaded.image)),
    }
}

fn run(ui: &MainWindow, plugin: &Arc<Plugin>, place: usize) {
    if RUNNING.with(|running| running.borrow().is_some()) {
        ui.set_info_note(tr(ui).invoke_plugin_one_at_a_time());
        return;
    }
    let action = plugin.actions[place].clone();
    if action.input != Input::Path {
        if !ui.get_is_picture() || with_state(|st| st.waiting.is_some()) {
            return;
        }
        // What is set in the panels and not yet applied belongs to the image.
        tone::settle(ui);
    }
    let job = with_state(|st| Job {
        action: action.id.clone(),
        image: if action.input == Input::Path { None } else { shown_image(st) },
        part: st.selection.filter(|_| action.input == Input::Selection),
        path: current_file(st).map(|path| std::path::absolute(&path).unwrap_or(path)).unwrap_or_default(),
    });
    if job.image.is_none() && job.path.as_os_str().is_empty() {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    RUNNING.with(|running| *running.borrow_mut() = Some(Arc::clone(&stop)));
    let title = action.label;
    show_progress(ui, &title, 0);
    let percent = std::sync::atomic::AtomicI32::new(0);
    let shown = title.clone();
    let report = move |part: f32| {
        let now = (part * 100.0) as i32;
        // (Only what is seen: a fast one tells it thousands of times.)
        if percent.swap(now, Ordering::Relaxed) != now {
            let shown = shown.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = editors::window().filter(|_| RUNNING.with(|r| r.borrow().is_some())) {
                    show_progress(&ui, &shown, now);
                }
            });
        }
    };
    let progress = Progress { report: Box::new(report), cancelled: stop };
    let plugin = Arc::clone(plugin);
    let before = job.image.clone();
    in_thread(
        ui,
        move || {
            let answer = crate::plugins::run(&plugin, &job, &progress)?;
            Ok(match (answer, &job.image, job.part) {
                // The changed part goes back to its place.
                (Answer::Image(new), Some(image), Some(part))
                    if (new.width(), new.height()) == (part.w, part.h) =>
                {
                    Answer::Image(crate::plugins::put_back(image, part, &new))
                }
                (answer, ..) => answer,
            })
        },
        move |ui, answer| {
            RUNNING.with(|running| *running.borrow_mut() = None);
            ui.set_plugin_note(SharedString::new());
            done(ui, &title, before, answer);
        },
    );
}

fn show_progress(ui: &MainWindow, title: &str, percent: i32) {
    ui.set_plugin_note(tr(ui).invoke_plugin_running(title.into(), percent));
}

fn done(
    ui: &MainWindow,
    title: &str,
    before: Option<Arc<image::DynamicImage>>,
    answer: Result<Answer, Problem>,
) {
    let t = tr(ui);
    match answer {
        Ok(Answer::Image(picture)) => {
            // Still the image it was made from? Otherwise the result must not take the place of another one.
            let same = !ui.get_modal()
                && with_state(|st| {
                    let now = shown_image(st).filter(|_| st.waiting.is_none());
                    now.zip(before).is_some_and(|(now, before)| Arc::ptr_eq(&now, &before))
                });
            if same {
                edit(ui, |history| history.push(EditOp::Replace(Arc::new(picture))));
                ui.set_info_note(t.invoke_plugin_done(title.into()));
            } else {
                ui.set_info_note(t.invoke_plugin_new_window(title.into()));
                video::in_new_window(ui, picture.into_rgba8());
            }
        }
        Ok(Answer::Text(text)) => show_text(ui, title, &text),
        Ok(Answer::Nothing) => ui.set_info_note(t.invoke_plugin_done(title.into())),
        Err(Problem::Cancelled) => ui.set_info_note(t.invoke_plugin_cancelled(title.into())),
        Err(Problem::TooLarge(w, h)) => ui.set_info_text(t.invoke_plugin_too_large(w as i32, h as i32)),
        Err(Problem::Ended) => ui.set_info_text(t.invoke_plugin_ended(title.into())),
        Err(Problem::Said(why)) => ui.set_info_text(t.invoke_plugin_failed(title.into(), why.into())),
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
}

pub fn fill_settings(window: &SettingsWindow, switched: &Switched) {
    let row = |found: crate::plugins::Found| {
        let (switched_on, own) = (found.is_on(switched), found.own);
        let id = SharedString::from(found.id.as_str());
        match found.plugin {
            Ok(plugin) => PluginRow {
                id,
                name: plugin.name.as_str().into(),
                version: plugin.version.as_str().into(),
                library: plugin.kind == Kind::Library,
                problem: SharedString::new(),
                on: switched_on,
                own,
            },
            Err(problem) => PluginRow {
                name: id.clone(),
                id,
                version: SharedString::new(),
                library: false,
                problem: problem.into(),
                on: switched_on,
                own,
            },
        }
    };
    let rows: Vec<PluginRow> = crate::plugins::all().into_iter().map(row).collect();
    window.set_plugins(ModelRc::new(VecModel::from(rows)));
    let folder = crate::plugins::own_folder().map(|folder| folder.display().to_string());
    window.set_plugin_folder(folder.unwrap_or_default().into());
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
    with_state(|st| (st.settings.plugins, st.settings.plugins_off) = (on, off));
    offer(ui)
}
