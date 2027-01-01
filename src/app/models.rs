// The models of the plugins in the window (task 50): the list in Settings → Plugins, loading them down one after the other
// in the background, removing them. Finding and loading the files: src/models.rs.

use super::*;
use crate::models::{Model, STOPPED};
use crate::plugins::Plugin;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, PartialEq)]
struct Key {
    plugin: String,
    model: String,
}

#[derive(Default)]
struct Loads {
    waiting: VecDeque<(Arc<Plugin>, Key)>,
    /// The one that is loaded, how far it is (0 to 100), and the sign to stop.
    now: Option<(Key, i32, Arc<AtomicBool>)>,
    /// What went wrong, until the next try.
    failed: Vec<(Key, String)>,
}

thread_local! {
    static LOADS: RefCell<Loads> = RefCell::default();
    /// The plugin whose models the settings show, and those of its list in the same order.
    static SHOWN: RefCell<Option<Arc<Plugin>>> = const { RefCell::new(None) };
}

/// The states of a row, as in `ModelRow`.
const MISSING: i32 = 0;
const THERE: i32 = 1;
const LOADING: i32 = 2;
const WAITING: i32 = 3;

/// Where the models of this plugin are.
pub fn folder_of(plugin: &Plugin) -> PathBuf {
    crate::models::of_plugin(&with_state(|st| folder_now(st)), &plugin.id)
}

/// The folder for all models as it is set now.
pub fn folder_now(st: &AppState) -> PathBuf {
    let common = crate::shared_models::folder(&st.settings.common_models);
    crate::models::folder(&st.settings.models_folder, common)
}

pub fn connect_settings(window: &SettingsWindow) {
    let weak = window.as_weak();
    window.on_plugin_chosen(move || {
        if let Some(window) = weak.upgrade() {
            fill(&window);
        }
    });
    let weak = window.as_weak();
    window.on_models_folder_edited(move || {
        if let Some(window) = weak.upgrade() {
            take_folder(&window);
            fill(&window);
        }
    });
    let weak = window.as_weak();
    window.on_models_usual(move || {
        if let Some(window) = weak.upgrade() {
            window.set_models_folder(crate::models::usual_folder().display().to_string().into());
            window.invoke_models_folder_edited();
        }
    });
    window.on_model_load(|index| {
        if let Some((plugin, model)) = row(index) {
            let key = Key { plugin: plugin.id.clone(), model: model.id.clone() };
            LOADS.with_borrow_mut(|loads| {
                loads.failed.retain(|(failed, _)| *failed != key);
                loads.waiting.push_back((plugin, key));
            });
            next();
        }
    });
    window.on_model_stop(|index| {
        if let Some((plugin, model)) = row(index) {
            let key = Key { plugin: plugin.id.clone(), model: model.id };
            LOADS.with_borrow_mut(|loads| {
                loads.waiting.retain(|(_, waiting)| *waiting != key);
                if let Some((_, _, stop)) = loads.now.as_ref().filter(|(now, ..)| *now == key) {
                    stop.store(true, Ordering::Relaxed);
                }
            });
            show();
        }
    });
    window.on_model_remove(|index| {
        if let Some((plugin, model)) = row(index) {
            // It may hold the file open.
            crate::plugins::end_kept(|id| id != plugin.id);
            if let Err(err) = model.remove(&folder_of(&plugin)) {
                let key = Key { plugin: plugin.id.clone(), model: model.id };
                LOADS.with_borrow_mut(|loads| loads.failed.push((key, err.to_string())));
            }
            changed();
        }
    });
    window.on_model_page(|index| {
        if let Some((_, model)) = row(index).filter(|(_, model)| model.page.starts_with("https://")) {
            let _ = with_state(|st| st.platform.open_url(&model.page));
        }
    });
}

fn row(index: i32) -> Option<(Arc<Plugin>, Model)> {
    let plugin = SHOWN.with_borrow(Clone::clone)?;
    let model = plugin.models.get(usize::try_from(index).ok()?)?.clone();
    Some((plugin, model))
}

/// The folder and the device count at once: a model that is loaded now has to go to the right place.
pub fn take_folder(window: &SettingsWindow) {
    let typed = window.get_models_folder();
    let folder = crate::models::setting_for(&typed);
    let typed = crate::settings::expand_home(&typed);
    let common = crate::shared_models::setting_for(&window.get_common_models());
    let moved = with_state(|st| {
        let before = folder_now(st);
        // (The usual folder stays "the usual one" as long as nobody changes it.)
        if before != typed {
            st.settings.models_folder = folder;
        }
        st.settings.common_models = common;
        st.settings.models_on_processor = window.get_models_device() == 1;
        let now = folder_now(st);
        (now != before && before == typed).then_some(now)
    });
    // Another common folder: the usual place has moved with it.
    if let Some(folder) = moved {
        window.set_models_folder(folder.display().to_string().into());
    }
}

/// The list of the chosen plugin.
pub fn fill(window: &SettingsWindow) {
    use slint::Model as _;
    let id = window.get_plugins().row_data(window.get_chosen_plugin().max(0) as usize).map(|row| row.id);
    let found = crate::plugins::all().into_iter().find(|found| Some(found.id.as_str()) == id.as_deref());
    let plugin = found.and_then(|found| found.plugin.ok()).filter(|plugin| !plugin.models.is_empty());
    let language = shown_language();
    let rows = plugin.as_ref().map(|plugin| rows(plugin, &language)).unwrap_or_default();
    SHOWN.set(plugin.map(Arc::new));
    window.set_models(ModelRc::new(VecModel::from(rows)));
}

fn rows(plugin: &Plugin, language: &str) -> Vec<ModelRow> {
    let folder = folder_of(plugin);
    let offered = plugin.models_offered();
    LOADS.with_borrow(|loads| {
        let one = |model: &Model| {
            let key = Key { plugin: plugin.id.clone(), model: model.id.clone() };
            let now = loads.now.as_ref().filter(|(now, ..)| *now == key);
            let state = if now.is_some() {
                LOADING
            } else if loads.waiting.iter().any(|(_, waiting)| *waiting == key) {
                WAITING
            } else if model.is_there(&folder) {
                THERE
            } else {
                MISSING
            };
            let failed = loads.failed.iter().find(|(failed, _)| *failed == key);
            ModelRow {
                name: crate::plugins::in_language(&model.names, &model.name, language).into(),
                size: format_size(model.load_size()).into(),
                license: model.license.as_str().into(),
                has_page: !model.page.is_empty(),
                offered,
                state,
                percent: now.map_or(0, |(_, percent, _)| *percent),
                problem: failed.map(|(_, why)| why.as_str()).unwrap_or_default().into(),
            }
        };
        plugin.models.iter().map(one).collect()
    })
}

pub fn format_size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes < 10.0 {
        format!("{megabytes:.1} MB")
    } else {
        format!("{megabytes:.0} MB")
    }
}

/// The settings window shows how it stands now, if it is there.
fn show() {
    SETTINGS_WINDOW.with(|cell| cell.borrow().iter().for_each(fill));
}

/// Files have come or gone: also the menu.
fn changed() {
    if let Some(ui) = editors::window() {
        plugins::offer(&ui);
    }
    show();
}

/// Starts the next one that waits, if none is running.
fn next() {
    let started = LOADS.with_borrow_mut(|loads| {
        if loads.now.is_some() {
            return None;
        }
        let (plugin, key) = loads.waiting.pop_front()?;
        let stop = Arc::new(AtomicBool::new(false));
        loads.now = Some((key.clone(), 0, Arc::clone(&stop)));
        Some((plugin, key, stop))
    });
    show();
    let (Some((plugin, key, stop)), Some(ui)) = (started, editors::window()) else { return };
    let folder = folder_of(&plugin);
    let told = std::sync::atomic::AtomicI32::new(0);
    in_thread(
        &ui,
        move || {
            let report = |loaded: u64, all: u64| {
                let percent = (loaded * 100 / all.max(1)) as i32;
                if told.swap(percent, Ordering::Relaxed) != percent {
                    let _ = slint::invoke_from_event_loop(move || {
                        LOADS.with_borrow_mut(|loads| {
                            loads.now.iter_mut().for_each(|(_, shown, _)| *shown = percent);
                        });
                        show();
                    });
                }
            };
            let needed = plugin.models.iter().filter(|model| model.id == key.model || model.engine);
            let result = crate::models::load(&needed.collect::<Vec<_>>(), &folder, &report, &stop);
            (key, result)
        },
        |_, (key, result)| {
            LOADS.with_borrow_mut(|loads| {
                loads.now = None;
                if let Err(why) = result.as_ref().map_err(|why| why.clone()) {
                    if why != STOPPED {
                        loads.failed.push((key, why));
                    }
                }
            });
            changed();
            next();
        },
    );
}

/// At the end of the program.
pub fn end() {
    LOADS.with_borrow_mut(|loads| {
        loads.waiting.clear();
        loads.now.iter().for_each(|(_, _, stop)| stop.store(true, Ordering::Relaxed));
    });
}
