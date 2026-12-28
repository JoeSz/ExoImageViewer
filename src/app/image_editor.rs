// The page of the AI image editor in the settings: which program and which model, and how far a picture may go. What is chosen:
// src/image_editor.rs; the panel with the brush: clear.rs.

use super::*;
use crate::assistant::{Server, REACHES};
use crate::comfy_setup::{self, Card, Step};
use crate::model_program::{self, Started};
use crate::plugins::{Answer, Job, Problem, Progress};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

thread_local! {
    static FOUND: RefCell<Vec<Server>> = const { RefCell::new(Vec::new()) };
    /// The program that was started here; it ends with the viewer.
    static STARTED: RefCell<Option<Started>> = const { RefCell::new(None) };
    /// Looks whether the program runs, as long as the panel is open.
    static WATCH: slint::Timer = slint::Timer::default();
    /// Waits in the settings for what was started there.
    static WAIT: slint::Timer = slint::Timer::default();
    static LOOKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Set to true: the setup ends.
    static SETUP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    /// The program was started by itself for this panel already; if it fails, not again.
    static TRIED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Where the model was just loaded to, for a ComfyUI that was there before.
    static LOADED: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
}

// How far the setup is: `editor-setup` in settings_window.slint.
const NOT_POSSIBLE: i32 = 0;
const OFFERED: i32 = 1;
const ASKED: i32 = 2;
const WORKS: i32 = 3;
const THERE: i32 = 4;

/// Where ComfyUI is put: where the user wants it, else with the models of the plugins.
fn setup_folder() -> Option<PathBuf> {
    let chosen = with_state(|st| st.settings.image_editor.program_folder.clone());
    if !chosen.is_empty() {
        return Some(crate::settings::expand_home(&chosen));
    }
    usual_setup_folder()
}

/// Beside the common folder for models, never in it: it is a program of many thousand files, and people save their models.
fn usual_setup_folder() -> Option<PathBuf> {
    // (Version 0.41 put it there.)
    let earlier = models::folder_of(&*plugins::image_editor()?).join("comfyui");
    let common = with_state(|st| crate::shared_models::folder(&st.settings.common_models));
    if comfy_setup::is_there(&earlier) || common.is_none() {
        return Some(earlier);
    }
    let own = common
        .as_deref()
        .and_then(Path::parent)
        .filter(|parent| parent.file_name().is_some_and(|name| name == ".ai"));
    let beside = crate::models::beside_the_program();
    own.or(beside.parent()).map(|folder| folder.join("comfyui"))
}

/// The two folders in the question were changed. (The usual ones are not written down: they follow the other settings.)
fn take_folders(window: &SettingsWindow) {
    let (program, models) = (window.get_editor_setup_folder(), window.get_editor_setup_models());
    let typed = |text: &SharedString| crate::settings::expand_home(text.trim());
    let kept = |text: &SharedString, usual: Option<PathBuf>| {
        if text.trim().is_empty() || usual == Some(typed(text)) {
            String::new()
        } else {
            text.trim().to_string()
        }
    };
    let program = kept(&program, usual_setup_folder());
    with_state(|st| st.settings.image_editor.program_folder = program);
    let usual = setup_folder().map(|folder| usual_models(window, &folder));
    let models = kept(&models, usual);
    with_state(|st| st.settings.image_editor.models_folder = models);
    show_sizes(window);
}

/// Where the model goes: into the common folder of all AI programs, to the user's own ComfyUI, or to the one that is set up here.
fn models_for_comfy(window: &SettingsWindow, folder: &Path) -> PathBuf {
    let chosen = with_state(|st| st.settings.image_editor.models_folder.clone());
    if chosen.is_empty() {
        usual_models(window, folder)
    } else {
        crate::settings::expand_home(&chosen)
    }
}

fn usual_models(window: &SettingsWindow, folder: &Path) -> PathBuf {
    if let Some(common) = with_state(|st| crate::shared_models::folder(&st.settings.common_models)) {
        return crate::shared_models::of_comfyui(&common);
    }
    let starter = PathBuf::from(window.get_editor_starter().trim());
    match starter.parent() {
        Some(own) if window.get_editor_setup_only_model() && starter.ends_with("main.py") => {
            own.join("models")
        }
        _ => comfy_setup::own_models(folder),
    }
}

fn show_setup(window: &SettingsWindow) {
    if SETUP.with_borrow(Option::is_some) {
        window.set_editor_setup(WORKS);
        return;
    }
    window.set_editor_setup(match setup_folder() {
        // ComfyUI runs, only the model is missing.
        Some(_) if window.get_editor_setup_only_model() => OFFERED,
        Some(folder) if comfy_setup::is_there(&folder) => THERE,
        Some(_) if comfy_setup::is_possible() => OFFERED,
        _ => NOT_POSSIBLE,
    });
}

fn gigabytes(bytes: u64) -> i32 {
    bytes.div_ceil(1_000_000_000) as i32
}

/// The question: what, how large, and where.
fn ask_for_setup(window: &SettingsWindow) {
    let Some(folder) = setup_folder() else { return };
    let models = models_for_comfy(window, &folder);
    window.set_editor_setup_folder(folder.display().to_string().into());
    window.set_editor_setup_models(models.display().to_string().into());
    window.set_editor_problem(SharedString::new());
    show_sizes(window);
    window.set_editor_setup(ASKED);
}

/// How much that is, and the room that is left there. (Not the texts of the folders: somebody may be typing.)
fn show_sizes(window: &SettingsWindow) {
    let Some(folder) = setup_folder() else { return };
    let card = comfy_setup::card();
    let models = models_for_comfy(window, &folder);
    let only = comfy_setup::model_size(&models);
    let (mut all, program) = (comfy_setup::sizes(card, Some(&models)), comfy_setup::sizes(card, None));
    let only_model = window.get_editor_setup_only_model();
    if only_model {
        all = comfy_setup::Sizes { download: only, room: only };
        window.set_editor_setup_choice(0);
    }
    // (They may lie on different disks: the fuller one counts.)
    let free = comfy_setup::free_room(&folder).into_iter().chain(comfy_setup::free_room(&models)).min();
    window.set_editor_setup_card(match card {
        Card::Nvidia => "NVIDIA".into(),
        Card::Amd => "AMD".into(),
        Card::Apple => "Apple".into(),
        Card::None => SharedString::new(),
    });
    window.set_editor_setup_download(ModelRc::from([gigabytes(all.download), gigabytes(program.download)]));
    window.set_editor_setup_room(ModelRc::from([gigabytes(all.room), gigabytes(program.room)]));
    // (Unknown: the user is not kept from it.)
    window.set_editor_setup_free(free.map_or(i32::MAX, |free| (free / 1_000_000_000) as i32));
}

/// The user has said yes: everything from here on goes by itself.
fn set_up(window: &SettingsWindow) {
    let (Some(folder), Some(ui)) = (setup_folder(), editors::window()) else { return };
    if SETUP.with_borrow(Option::is_some) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    SETUP.set(Some(Arc::clone(&stop)));
    window.set_editor_setup_step(0);
    window.set_editor_setup_share(0.0);
    window.set_editor_setup_stopping(false);
    window.set_editor_setup(WORKS);
    let with_model = window.get_editor_setup_choice() == 0;
    let only_model = window.get_editor_setup_only_model();
    let models = models_for_comfy(window, &folder);
    let told = Mutex::new((0, -1));
    let work = move || {
        let report = move |step: Step, loaded: u64, all: u64| {
            let step = match step {
                Step::Program => 1,
                Step::Packages => 2,
                Step::Model => 3,
            };
            let now = (step, (loaded * 1000 / all.max(1)) as i32);
            if told.lock().is_ok_and(|mut told| std::mem::replace(&mut *told, now) != now) {
                let _ = slint::invoke_from_event_loop(move || {
                    SETTINGS_WINDOW.with_borrow(|window| {
                        if let Some(window) = window {
                            window.set_editor_setup_step(now.0);
                            window.set_editor_setup_share(now.1 as f32 / 1000.0);
                        }
                    });
                });
            }
        };
        let result = if only_model {
            comfy_setup::load_model(&models, &report, &stop)
        } else {
            comfy_setup::run(&folder, comfy_setup::card(), &models, with_model, &report, &stop)
        };
        (folder, models, result)
    };
    in_thread(&ui, work, move |ui, (folder, models, result)| {
        SETUP.set(None);
        let failed = result.err();
        if failed.is_none() && !only_model {
            use_it(ui, &folder, with_model);
        }
        let why = failed.filter(|why| why != crate::models::STOPPED);
        let text = why.map(|why| tr(ui).invoke_editor_setup_failed(why.into())).unwrap_or_default();
        SETTINGS_WINDOW.with_borrow(|window| match window {
            Some(window) => {
                show_setup(window);
                let done = only_model && text.is_empty();
                window.set_editor_problem(text);
                if done {
                    // If it is not in the list now, ComfyUI does not read that folder.
                    LOADED.set(Some(models));
                    look(window);
                    return;
                }
                if window.get_editor_setup() == THERE {
                    window.set_editor_starter(comfy_setup::starter(&folder).display().to_string().into());
                    start_in_settings(window);
                }
            }
            None if !text.is_empty() => ui.set_info_text(text),
            None => {}
        });
    });
}

/// What was set up is chosen, also if the settings were closed meanwhile.
fn use_it(ui: &MainWindow, folder: &Path, with_model: bool) {
    with_state(|st| {
        let settings = &mut st.settings.image_editor;
        settings.starter = comfy_setup::starter(folder).display().to_string();
        settings.server = crate::image_editor::COMFY.into();
        settings.place = REACHES[0].into();
        if with_model {
            settings.model = comfy_setup::MODEL.into();
        }
        if let Err(err) = st.settings.save() {
            eprintln!("exoimageviewer: could not save the settings: {err:#}");
        }
    });
    plugins::offer(ui);
    ui.set_info_note(tr(ui).invoke_editor_setup_done());
}

fn connect_setup(window: &SettingsWindow) {
    let on = |act: fn(&SettingsWindow)| {
        let weak = window.as_weak();
        move || weak.upgrade().iter().for_each(act)
    };
    window.on_editor_setup_ask(on(ask_for_setup));
    window.on_editor_setup_go(on(set_up));
    window.on_editor_setup_refuse(on(show_setup));
    window.on_editor_setup_folders_edited(on(take_folders));
    let weak = window.as_weak();
    window.on_editor_setup_browse(move |of_models| {
        let Some(window) = weak.upgrade() else { return };
        let now = if of_models { window.get_editor_setup_models() } else { window.get_editor_setup_folder() };
        let now = crate::settings::expand_home(&now);
        let dialog = dialogs::file_dialog();
        let dialog = match now.ancestors().find(|folder| folder.is_dir()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        };
        let Some(folder) = dialog.pick_folder() else { return };
        let folder = SharedString::from(folder.display().to_string());
        if of_models {
            window.set_editor_setup_models(folder)
        } else {
            window.set_editor_setup_folder(folder)
        }
        take_folders(&window);
    });
    window.on_editor_setup_halt(on(|window| {
        window.set_editor_setup_stopping(true);
        stop_setup();
    }));
    // (The question before it stands in the window.)
    window.on_editor_setup_remove(on(|window| {
        end();
        let Some(folder) = setup_folder() else { return };
        let own = comfy_setup::starter(&folder).display().to_string();
        if let Err(err) = comfy_setup::remove(&folder) {
            window.set_editor_problem(err.to_string().into());
        } else if window.get_editor_starter() == own.as_str() {
            window.set_editor_starter(SharedString::new());
            with_state(|st| {
                let settings = &mut st.settings.image_editor;
                (settings.starter, settings.server, settings.model) = Default::default();
            });
            window.set_editor_state(0);
            look(window);
        }
        show_setup(window);
    }));
}

/// How often it is looked whether the program runs.
const PAUSE: Duration = Duration::from_millis(1500);

// What the panel knows about the program: `clear-server` in main.slint.
const RUNS: i32 = 1;
const CANNOT_START: i32 = 2;
const CAN_START: i32 = 3;
const STARTS: i32 = 4;

/// The panel is open: does the program run?
pub fn watch(ui: &MainWindow) {
    ui.set_clear_server(0);
    TRIED.set(false);
    look_whether_it_runs(ui);
    let weak = ui.as_weak();
    WATCH.with(|timer| {
        timer.start(slint::TimerMode::Repeated, PAUSE, move || match weak.upgrade() {
            Some(ui) if ui.get_clear_open() && ui.get_clear_changes() => {
                // (While it draws it may be too busy to answer.)
                if !ui.get_clear_busy() {
                    look_whether_it_runs(&ui);
                }
            }
            _ => WATCH.with(slint::Timer::stop),
        });
    });
}

fn look_whether_it_runs(ui: &MainWindow) {
    let settings = with_state(|st| st.settings.image_editor.clone());
    if settings.place == "internet" {
        ui.set_clear_server(RUNS);
        return;
    }
    if LOOKS.replace(true) {
        return;
    }
    in_thread(
        ui,
        move || model_program::answers(&settings.server),
        |ui, runs| {
            LOOKS.set(false);
            if runs {
                ui.set_clear_server(RUNS);
                return;
            }
            let can = with_state(|st| !st.settings.image_editor.starter.is_empty());
            let otherwise = if can { CAN_START } else { CANNOT_START };
            match why_it_ended() {
                Some(Some(why)) => {
                    ui.set_info_text(tr(ui).invoke_editor_not_started(why.into()));
                    ui.set_clear_server(otherwise);
                }
                Some(None) => ui.set_clear_server(STARTS),
                None => {
                    ui.set_clear_server(otherwise);
                    let wanted = with_state(|st| st.settings.image_editor.starts_by_itself);
                    if can && wanted && !TRIED.replace(true) {
                        serve(ui);
                    }
                }
            }
        },
    );
}

/// None: nothing was started here. Some(None): it still runs. Some(Some(why)): it has ended with an error.
fn why_it_ended() -> Option<Option<String>> {
    STARTED.with_borrow_mut(|started| {
        let why = started.as_mut()?.failed();
        if why.is_some() {
            *started = None;
        }
        Some(why)
    })
}

fn start(file: &str, address: &str) -> Result<(), String> {
    end();
    let started = Started::new(file, address)?;
    STARTED.set(Some(started));
    Ok(())
}

/// The button in the panel, when the program does not run: starts it, or shows where to set that up.
pub fn serve(ui: &MainWindow) {
    if ui.get_clear_server() != CAN_START {
        ui.invoke_plugin_settings(crate::plugins::IMAGE_EDIT.into());
        return;
    }
    let settings = with_state(|st| st.settings.image_editor.clone());
    match start(&settings.starter, &settings.server) {
        Ok(()) => ui.set_clear_server(STARTS),
        Err(why) => ui.set_info_text(tr(ui).invoke_editor_not_started(why.into())),
    }
}

/// At the end of the viewer. What the user has started stays.
pub fn end() {
    STARTED.take().into_iter().for_each(Started::stop);
}

/// At the end of the viewer: what has come so far stays, and the next time it goes on.
pub fn stop_setup() {
    SETUP.with_borrow(|stop| stop.iter().for_each(|stop| stop.store(true, Ordering::Relaxed)));
}

/// The button in the settings: starts it, and shows its models as soon as it answers.
fn start_in_settings(window: &SettingsWindow) {
    let typed = window.get_editor_address().trim().to_string();
    let address = if typed.is_empty() {
        with_state(|st| st.settings.image_editor.server.clone())
    } else {
        crate::image_editor::address(&typed)
    };
    window.set_editor_problem(SharedString::new());
    let failed = |window: &SettingsWindow, why: String| {
        window.set_editor_starting(false);
        if let Some(ui) = editors::window() {
            window.set_editor_problem(tr(&ui).invoke_editor_not_started(why.into()));
        }
    };
    if let Err(why) = start(window.get_editor_starter().trim(), &address) {
        failed(window, why);
        return;
    }
    window.set_editor_starting(true);
    let weak = window.as_weak();
    WAIT.with(|timer| {
        timer.start(slint::TimerMode::Repeated, PAUSE, move || {
            let stop = || WAIT.with(slint::Timer::stop);
            let (Some(window), Some(ui)) =
                (weak.upgrade().filter(|w| w.get_editor_starting()), editors::window())
            else {
                return stop();
            };
            if let Some(Some(why)) = why_it_ended() {
                stop();
                return failed(&window, why);
            }
            if LOOKS.replace(true) {
                return;
            }
            let address = address.clone();
            let somewhere = move || {
                model_program::answers(&address)
                    || crate::image_editor::HERE.iter().any(|one| model_program::answers(one))
            };
            in_thread(&ui, somewhere, |_, runs| {
                LOOKS.set(false);
                SETTINGS_WINDOW.with_borrow(|window| {
                    if let Some(window) =
                        window.as_ref().filter(|window| runs && window.get_editor_starting())
                    {
                        window.set_editor_starting(false);
                        look(window);
                    }
                });
            });
        });
    });
}

pub fn connect_settings(window: &SettingsWindow) {
    connect_start(window);
    connect_setup(window);
    let weak = window.as_weak();
    window.on_editor_look(move |again| {
        if let Some(window) = weak.upgrade().filter(|window| again || window.get_editor_state() == 0) {
            look(&window);
        }
    });
    let weak = window.as_weak();
    window.on_editor_server_chosen(move || {
        if let Some(window) = weak.upgrade() {
            let server = FOUND.with_borrow(|all| all.get(window.get_editor_server() as usize).cloned());
            server.iter().for_each(|server| show_server(&window, server, ""));
        }
    });
    let weak = window.as_weak();
    window.on_editor_key(move |key| {
        if let Some(window) = weak.upgrade() {
            keep_key(&window, &key);
        }
    });
}

fn connect_start(window: &SettingsWindow) {
    let weak = window.as_weak();
    window.on_editor_browse(move || {
        let Some(window) = weak.upgrade() else { return };
        let mut dialog = dialogs::file_dialog();
        let now = PathBuf::from(window.get_editor_starter().as_str());
        if let Some(folder) = now.parent().filter(|folder| folder.is_dir()) {
            dialog = dialog.set_directory(folder);
        }
        if let Some(file) = dialog.pick_file() {
            window.set_editor_starter(file.display().to_string().into());
        }
    });
    let weak = window.as_weak();
    window.on_editor_start(move || {
        if let Some(window) = weak.upgrade() {
            start_in_settings(&window);
        }
    });
    window.on_editor_page(|page| {
        let _ = with_state(|st| st.platform.open_url(&page));
    });
}

/// When the settings open: nothing is asked before the page is seen.
pub fn fill(window: &SettingsWindow) {
    let settings = with_state(|st| st.settings.image_editor.clone());
    window.set_editor_state(0);
    window.set_editor_starting(false);
    window.set_editor_starter(settings.starter.as_str().into());
    window.set_editor_starts_by_itself(settings.starts_by_itself);
    show_setup(window);
    window.set_editor_reach(REACHES.iter().position(|reach| *reach == settings.reach).unwrap_or(0) as i32);
    let known = crate::image_editor::is_known(&settings.server);
    window.set_editor_address(if known { SharedString::new() } else { settings.server.as_str().into() });
}

fn reach_of(window: &SettingsWindow) -> String {
    REACHES[window.get_editor_reach().clamp(0, 2) as usize].into()
}

/// Asks the plugin on a thread of its own; `then` gets the answer with the window, if that is still there.
fn ask(
    action: &'static str,
    set: Vec<(&'static str, String)>,
    then: impl FnOnce(&SettingsWindow, Result<serde_json::Value, String>) + Send + 'static,
) {
    let (Some(plugin), Some(ui)) = (plugins::image_editor(), editors::window()) else { return };
    let work = move || {
        let job = Job { action: action.into(), image: None, part: None, path: PathBuf::new(), set };
        let progress = Progress {
            report: Box::new(|_| ()),
            cancelled: Arc::default(),
            used: Mutex::default(),
            other: None,
        };
        match crate::plugins::run(&plugin, &job, &progress) {
            Ok(Answer::Data(data)) => Ok(data),
            Ok(_) => Ok(serde_json::Value::Null),
            Err(Problem::Said(why)) => Err(why),
            Err(other) => Err(format!("{other:?}")),
        }
    };
    in_thread(&ui, work, move |_, answer| {
        SETTINGS_WINDOW.with_borrow(|window| {
            if let Some(window) = window {
                then(window, answer);
            }
        });
    });
}

/// In the user's language.
fn reason(why: &str) -> SharedString {
    let Some(ui) = editors::window() else { return why.into() };
    problem(&ui, Problem::Said(why.to_string()))
}

/// Why nothing was drawn. (Most words are those of the assistant.)
pub fn problem(ui: &MainWindow, problem: Problem) -> SharedString {
    match problem {
        Problem::Said(why) if why.contains("refused") || why.contains("timeout: connect") => {
            tr(ui).invoke_editor_not_running()
        }
        Problem::Said(why) if why.starts_with("missing in ComfyUI: ") => {
            tr(ui).invoke_editor_missing(why.trim_start_matches("missing in ComfyUI: ").into())
        }
        Problem::Said(why) if why == "no interface" => tr(ui).invoke_editor_no_interface(),
        Problem::Said(why) if why.starts_with("no model for this in ComfyUI") => {
            tr(ui).invoke_editor_no_model()
        }
        problem => assistant::reason(ui, problem),
    }
}

/// Gives the key to the plugin, which puts it into the store of the system; "" takes it out again. It is kept nowhere here.
fn keep_key(window: &SettingsWindow, key: &str) {
    let set = vec![
        ("server", window.get_editor_server_url().to_string()),
        ("farthest", reach_of(window)),
        ("key", key.trim().to_string()),
    ];
    ask("key", set, |window, answer| match answer {
        Ok(_) => look(window),
        Err(why) => window.set_editor_problem(reason(&why)),
    });
}

/// 0 = not yet, 1 = looking, 2 = these are there, 3 = there is none.
fn look(window: &SettingsWindow) {
    if window.get_editor_state() == 1 {
        return;
    }
    window.set_editor_state(1);
    let settings = with_state(|st| st.settings.image_editor.clone());
    let typed = window.get_editor_address().trim().to_string();
    // The one that is chosen in the window stays chosen.
    let seen = window.get_editor_server_url().to_string();
    let asked = match (typed.is_empty(), seen.is_empty()) {
        (false, _) => crate::image_editor::address(&typed),
        (true, false) => seen,
        _ => settings.server.clone(),
    };
    let set = vec![("server", asked.clone()), ("farthest", reach_of(window))];
    ask("servers", set, move |window, answer| {
        let all = answer.map(|list| Server::all(&list.to_string())).unwrap_or_default();
        // What was typed is there to say what is wrong with it.
        let wrong =
            all.iter().find(|server| !typed.is_empty() && server.url == asked && !server.problem.is_empty());
        window.set_editor_problem(wrong.map(|server| reason(&server.problem)).unwrap_or_default());
        // A ComfyUI that runs, but has no model for this: the model alone is offered.
        let lacks = all.iter().any(|server| server.problem.starts_with("no model for this in ComfyUI"));
        window.set_editor_setup_only_model(lacks && !all.iter().any(|server| server.problem.is_empty()));
        if let (true, Some(folder), Some(ui)) = (lacks, LOADED.take(), editors::window()) {
            let text = tr(&ui).invoke_editor_does_not_read(folder.display().to_string().into());
            window.set_editor_problem(text);
        }
        show_setup(window);
        // A service without a key is shown, too: there is the field for it.
        let usable = |server: &Server| {
            matches!(server.problem.as_str(), "" | "no key") || server.problem.ends_with("wrong key")
        };
        let there: Vec<Server> = all.into_iter().filter(usable).collect();
        let name = |server: &Server| match server.name.as_str() {
            "" => SharedString::from(server.url.as_str()),
            name => format!("{name} ({})", server.url).into(),
        };
        window.set_editor_servers(ModelRc::new(VecModel::from(there.iter().map(name).collect::<Vec<_>>())));
        let place = there.iter().position(|server| server.url == asked).unwrap_or(0);
        window.set_editor_server(place as i32);
        window.set_editor_state(if there.is_empty() { 3 } else { 2 });
        if let Some(server) = there.get(place) {
            let model = if server.url == settings.server { settings.model.as_str() } else { "" };
            show_server(window, server, model);
        }
        FOUND.set(there);
    });
}

fn show_server(window: &SettingsWindow, server: &Server, model: &str) {
    let names: Vec<SharedString> = server.models.iter().map(|model| model.name.as_str().into()).collect();
    // First those of which the server says that they are for this.
    let sure = server.models.iter().position(|model| model.sees == Some(true));
    let place = names.iter().position(|name| name == model).or(sure).unwrap_or(0);
    window.set_editor_model(if names.is_empty() { -1 } else { place as i32 });
    window.set_editor_models(ModelRc::new(VecModel::from(names)));
    window.set_editor_place(server.place.as_str().into());
    window.set_editor_server_url(server.url.as_str().into());
    window.set_editor_has_key(server.key);
    if !matches!(server.problem.as_str(), "" | "no key") {
        window.set_editor_problem(reason(&server.problem));
    }
}

/// "OK" in the settings.
pub fn take(window: &SettingsWindow) {
    let server = FOUND.with_borrow(|all| all.get(window.get_editor_server() as usize).cloned());
    let model = usize::try_from(window.get_editor_model())
        .ok()
        .and_then(|at| window.get_editor_models().row_data(at));
    with_state(|st| {
        let settings = &mut st.settings.image_editor;
        settings.reach = reach_of(window);
        settings.starter = window.get_editor_starter().trim().to_string();
        settings.starts_by_itself = window.get_editor_starts_by_itself();
        // (Only what was seen: a server that does not run now stays chosen.)
        if let (2, Some(server), Some(model)) = (window.get_editor_state(), server, model) {
            (settings.server, settings.place, settings.model) = (server.url, server.place, model.to_string());
        }
        settings.forget_the_far_one();
    });
}
