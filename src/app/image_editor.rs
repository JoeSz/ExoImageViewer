// The page of the AI image editor in the settings: which program and which model, and how far a picture may go. What is chosen:
// src/image_editor.rs; the panel with the brush: clear.rs.

use super::*;
use crate::assistant::{Server, REACHES};
use crate::plugins::{Answer, Job, Problem, Progress};
use std::sync::Mutex;

thread_local! {
    static FOUND: RefCell<Vec<Server>> = const { RefCell::new(Vec::new()) };
}

pub fn connect_settings(window: &SettingsWindow) {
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

/// When the settings open: nothing is asked before the page is seen.
pub fn fill(window: &SettingsWindow) {
    let settings = with_state(|st| st.settings.image_editor.clone());
    window.set_editor_state(0);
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
        // (Only what was seen: a server that does not run now stays chosen.)
        if let (2, Some(server), Some(model)) = (window.get_editor_state(), server, model) {
            (settings.server, settings.place, settings.model) = (server.url, server.place, model.to_string());
        }
        settings.forget_the_far_one();
    });
}
