// Ollama with a model that understands pictures, set up with one question on the page of the AI assistant, started when it is
// needed, and ended with the viewer. The work itself: crates/exoimage-core/src/setup/ollama.rs (the browser has it, too).

use super::*;
use crate::assistant::AssistantSettings;
use exoimage_core::setup::computer::{self, Card};
use exoimage_core::setup::download::STOPPED;
use exoimage_core::setup::ollama::{self, Step, ADDRESS, OFFERS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

thread_local! {
    /// Set to true: the setup, or the loading of a model, ends.
    static WORKS: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

// How far it is: `state` in ui/set_up.slint.
const NOT_POSSIBLE: i32 = 0;
const OFFERED: i32 = 1;
const ASKED: i32 = 2;
const BUSY: i32 = 3;
const THERE: i32 = 4;

/// The beginning of the reason when it could not be started. (The words for it: `assistant::reason`.)
pub const NOT_STARTED: &str = "ollama: ";

/// Where the user wants the program, else beside the common folder for models, or beside the viewer.
fn folder_of(settings: &AssistantSettings, common: &str) -> PathBuf {
    if settings.program_folder.is_empty() {
        crate::shared_models::beside(crate::shared_models::folder(common).as_deref(), "ollama")
    } else {
        crate::settings::expand_home(&settings.program_folder)
    }
}

fn models_of(settings: &AssistantSettings, folder: &Path) -> PathBuf {
    if settings.models_folder.is_empty() {
        ollama::usual_models(folder)
    } else {
        crate::settings::expand_home(&settings.models_folder)
    }
}

fn folders() -> (PathBuf, PathBuf) {
    let (settings, common) =
        with_state(|st| (st.settings.assistant.clone(), st.settings.common_models.clone()));
    let folder = folder_of(&settings, &common);
    let models = models_of(&settings, &folder);
    (folder, models)
}

/// The one that was set up here, if it shall run for this work. The answer is for `start`, on another thread.
pub fn needed(settings: &AssistantSettings) -> Option<(PathBuf, PathBuf)> {
    let ours = settings.server.is_empty() || settings.server == ADDRESS;
    let (folder, models) = folders();
    (ours && settings.starts_by_itself && ollama::is_there(&folder)).then_some((folder, models))
}

/// Waits until it answers; nothing if one runs already. Not on the UI thread.
pub fn start(needed: &Option<(PathBuf, PathBuf)>) -> Result<(), String> {
    match needed {
        Some((folder, models)) => {
            ollama::make_sure(folder, models).map_err(|why| format!("{NOT_STARTED}{why}"))
        }
        None => Ok(()),
    }
}

/// At the end of the viewer: what has come so far stays, and the next time it goes on.
pub fn end() {
    stop();
    ollama::end();
}

fn stop() {
    WORKS.with_borrow(|stop| stop.iter().for_each(|stop| stop.store(true, Ordering::Relaxed)));
}

fn show(window: &SettingsWindow) {
    window.set_ollama_setup(if WORKS.with_borrow(Option::is_some) {
        BUSY
    } else if ollama::is_there(&folders().0) {
        THERE
    } else if ollama::is_possible() {
        OFFERED
    } else {
        NOT_POSSIBLE
    });
}

/// When the settings open.
pub fn fill(window: &SettingsWindow) {
    window.set_ollama_by_itself(with_state(|st| st.settings.assistant.starts_by_itself));
    window.set_ollama_problem(SharedString::new());
    window.set_ollama_folder(folders().0.display().to_string().into());
    show(window);
}

/// "OK" in the settings.
pub fn take(window: &SettingsWindow) {
    let by_itself = window.get_ollama_by_itself();
    with_state(|st| st.settings.assistant.starts_by_itself = by_itself);
}

/// The question: what, how large, and where.
fn ask(window: &SettingsWindow) {
    let (folder, models) = folders();
    window.set_ollama_folder(folder.display().to_string().into());
    window.set_ollama_models(models.display().to_string().into());
    window.set_ollama_problem(SharedString::new());
    window.set_ollama_choice(i32::from(computer::card() == Card::None));
    show_sizes(window);
    window.set_ollama_setup(ASKED);
}

/// (Not the texts of the folders: somebody may be typing.)
fn show_sizes(window: &SettingsWindow) {
    let (card, (folder, models)) = (computer::card(), folders());
    let choices = OFFERS.iter().map(|offer| Some(offer.model)).chain([None]);
    let sizes: Vec<_> = choices.map(|model| ollama::sizes(card, &folder, &models, model)).collect();
    let numbers = |of: fn(&ollama::Sizes) -> u64| -> ModelRc<i32> {
        ModelRc::new(VecModel::from(
            sizes.iter().map(|one| image_editor::gigabytes(of(one))).collect::<Vec<_>>(),
        ))
    };
    window.set_ollama_download(numbers(|sizes| sizes.download));
    window.set_ollama_room(numbers(|sizes| sizes.room));
    // (They may lie on different disks: the fuller one counts. Unknown: the user is not kept from it.)
    let free = computer::free_room(&folder).into_iter().chain(computer::free_room(&models)).min();
    window.set_ollama_free(free.map_or(i32::MAX, |free| (free / 1_000_000_000) as i32));
    window.set_ollama_no_card(card == Card::None);
}

/// The two folders in the question were changed. (The usual ones are not written down: they follow the other settings.)
fn take_folders(window: &SettingsWindow) {
    let kept = |typed: SharedString, usual: PathBuf| {
        let typed = typed.trim();
        if typed.is_empty() || crate::settings::expand_home(typed) == usual {
            String::new()
        } else {
            typed.to_string()
        }
    };
    let common = with_state(|st| st.settings.common_models.clone());
    let program = kept(window.get_ollama_folder(), folder_of(&AssistantSettings::default(), &common));
    with_state(|st| st.settings.assistant.program_folder = program);
    let models = kept(window.get_ollama_models(), ollama::usual_models(&folders().0));
    with_state(|st| st.settings.assistant.models_folder = models);
    show_sizes(window);
}

/// Runs the work with the bar in the settings; `then` gets what went wrong ("": the user has stopped it).
fn busy(
    window: &SettingsWindow,
    work: impl FnOnce(ollama::Report, &AtomicBool) -> Result<(), String> + Send + 'static,
    then: impl FnOnce(&MainWindow) + Send + 'static,
) {
    let Some(ui) = editors::window().filter(|_| WORKS.with_borrow(Option::is_none)) else { return };
    let stop = Arc::new(AtomicBool::new(false));
    WORKS.set(Some(Arc::clone(&stop)));
    window.set_ollama_step(0);
    window.set_ollama_share(0.0);
    window.set_ollama_stopping(false);
    window.set_ollama_problem(SharedString::new());
    window.set_ollama_setup(BUSY);
    let told = Mutex::new((0, -1));
    let work = move || {
        let report = move |step: Step, loaded: u64, all: u64| {
            let number = match step {
                Step::Program => 1,
                Step::Model => 2,
                Step::First => 3,
            };
            let now = (number, (loaded * 1000 / all.max(1)) as i32);
            // (Only what is seen.)
            if told.lock().is_ok_and(|mut told| std::mem::replace(&mut *told, now) != now) {
                let _ = slint::invoke_from_event_loop(move || {
                    SETTINGS_WINDOW.with_borrow(|window| {
                        if let Some(window) = window {
                            window.set_ollama_step(now.0);
                            window.set_ollama_share(now.1 as f32 / 1000.0);
                        }
                    });
                });
            }
        };
        work(&report, &stop)
    };
    in_thread(&ui, work, move |ui, result| {
        WORKS.set(None);
        let why = match &result {
            Err(why) if why != STOPPED => tr(ui).invoke_ollama_failed(why.into()),
            _ => SharedString::new(),
        };
        if result.is_ok() {
            then(ui);
        }
        let window = SETTINGS_WINDOW.with_borrow(|window| window.as_ref().map(ComponentHandle::as_weak));
        match window.and_then(|window| window.upgrade()) {
            Some(window) => {
                show(&window);
                window.set_ollama_problem(why);
                if result.is_ok() {
                    window.invoke_assistant_look(true);
                }
            }
            None if !why.is_empty() => ui.set_info_text(why),
            None => {}
        }
    });
}

/// The user has said yes: everything from here on goes by itself.
fn set_up(window: &SettingsWindow) {
    let model = OFFERS.get(window.get_ollama_choice().max(0) as usize).map(|offer| offer.model);
    let (folder, models) = folders();
    busy(
        window,
        move |report, stop| ollama::run(&folder, computer::card(), &models, model, report, stop),
        move |ui| {
            choose(model);
            ui.set_info_note(tr(ui).invoke_ollama_done());
        },
    );
}

/// What was set up is chosen, also if the settings were closed meanwhile.
fn choose(model: Option<&str>) {
    with_state(|st| {
        let settings = &mut st.settings.assistant;
        settings.server = ADDRESS.into();
        settings.place = crate::assistant::REACHES[0].into();
        if let Some(model) = model {
            (settings.model, settings.translator) = (model.into(), String::new());
        }
        if let Err(err) = st.settings.save() {
            eprintln!("exoimageviewer: could not save the settings: {err:#}");
        }
    });
}

/// Another model, by its name on ollama.com, into the Ollama that runs.
fn load_model(window: &SettingsWindow, name: &str) {
    let (name, server) = (name.trim().to_lowercase(), window.get_assistant_server_url().to_string());
    if !ollama::is_name(&name) {
        if let Some(ui) = editors::window() {
            window.set_ollama_problem(tr(&ui).invoke_ollama_no_name(name.into()));
        }
        return;
    }
    busy(
        window,
        move |report, stop| {
            ollama::pull(&server, &name, &|loaded, all| report(Step::Model, loaded, all), stop)
        },
        |_| (),
    );
}

pub fn connect_settings(window: &SettingsWindow) {
    let on = |act: fn(&SettingsWindow)| {
        let weak = window.as_weak();
        move || weak.upgrade().iter().for_each(act)
    };
    window.on_ollama_ask(on(ask));
    window.on_ollama_go(on(set_up));
    window.on_ollama_refuse(on(show));
    window.on_ollama_folders_edited(on(take_folders));
    window.on_ollama_halt(on(|window| {
        window.set_ollama_stopping(true);
        stop();
    }));
    // (The question before it stands in the window.)
    window.on_ollama_remove(on(|window| {
        if let Err(err) = ollama::remove(&folders().0) {
            window.set_ollama_problem(err.to_string().into());
        }
        show(window);
        window.invoke_assistant_look(true);
    }));
    let weak = window.as_weak();
    window.on_ollama_load_model(move |name| {
        if let Some(window) = weak.upgrade() {
            load_model(&window, &name);
        }
    });
    let weak = window.as_weak();
    window.on_ollama_browse(move |of_models| {
        let Some(window) = weak.upgrade() else { return };
        let now = if of_models { window.get_ollama_models() } else { window.get_ollama_folder() };
        let now = crate::settings::expand_home(&now);
        let dialog = dialogs::file_dialog();
        let dialog = match now.ancestors().find(|folder| folder.is_dir()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        };
        let Some(folder) = dialog.pick_folder() else { return };
        let folder = SharedString::from(folder.display().to_string());
        if of_models {
            window.set_ollama_models(folder)
        } else {
            window.set_ollama_folder(folder)
        }
        take_folders(&window);
    });
}
