// Models in the internet. They have a plugin of their own ("cloud-services"), and only that one can go there: it does
// the work of the AI assistant and of the AI image editor for such models. Here: who does a work, the lists of both, the keys, and
// signing in with ChatGPT.

use super::*;
use crate::assistant::Server;
use crate::plugins::{Answer, Job, Plugin, Problem, Progress};
use std::sync::atomic::{AtomicBool, Ordering};

/// The only place where somebody signs in.
const SIGN_IN_PAGE: &str = "https://auth.openai.com/";
/// Where the user sees how much of the plan is used.
const USE_PAGE: &str = "https://chatgpt.com/settings/usage";

thread_local! {
    /// Somebody signs in; true: it shall stop.
    static SIGNS_IN: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// The plugin, if it is there and switched on.
pub fn plugin() -> Option<Arc<Plugin>> {
    plugins::switched_on(crate::plugins::CLOUD)
}

/// Who does the work of `near` with a model at this place. None: that would be the plugin for the internet, but it is switched off.
pub fn worker(near: Arc<Plugin>, place: &str) -> Option<Arc<Plugin>> {
    if place == "internet" {
        plugin()
    } else {
        Some(near)
    }
}

/// Nothing was sent: says what is missing, and shows where it is switched on.
pub fn missing(ui: &MainWindow) {
    ui.set_info_text(tr(ui).invoke_cloud_missing());
    ui.invoke_manage_plugins();
}

pub fn quiet() -> Progress {
    Progress { report: Box::new(|_| ()), cancelled: Arc::default(), used: Default::default(), other: None }
}

fn data(
    plugin: &Plugin,
    action: &str,
    set: Vec<(&'static str, String)>,
    progress: &Progress,
) -> Result<serde_json::Value, Problem> {
    let job = Job { action: action.into(), image: None, part: None, path: PathBuf::new(), set };
    match crate::plugins::run(plugin, &job, progress)? {
        Answer::Data(data) => Ok(data),
        _ => Ok(serde_json::Value::Null),
    }
}

/// Which servers there are: near ones, and those in the internet if that is allowed ("farthest" in `set`). Waits: not on the UI
/// thread. `far`: the plugin for the internet.
pub fn servers(near: &Plugin, far: Option<&Plugin>, set: Vec<(&'static str, String)>) -> Vec<Server> {
    let far = far.filter(|_| set.contains(&("farthest", "internet".into())));
    let ask = |plugin: &Plugin| {
        let answer = data(plugin, "servers", set.clone(), &quiet());
        answer.map(|list| Server::all(&list.to_string())).unwrap_or_default()
    };
    std::thread::scope(|scope| {
        let far = far.map(|plugin| scope.spawn(|| ask(plugin)));
        let near = ask(near);
        let far = far.and_then(|thread| thread.join().ok()).unwrap_or_default();
        crate::assistant::together(near, far)
    })
}

/// Gives the key to the plugin, which puts it into the store of the system; "" takes it out again. It is kept nowhere here.
pub fn keep_key(
    server: &str,
    key: &str,
    then: impl FnOnce(&MainWindow, Result<(), Problem>) + Send + 'static,
) {
    let (Some(plugin), Some(ui)) = (plugin(), editors::window()) else { return };
    let set = vec![("server", server.to_string()), ("key", key.trim().to_string())];
    in_thread(&ui, move || data(&plugin, "key", set, &quiet()).map(|_| ()), then);
}

// ---------------------------------------------------------------------------------------------------------------
// The settings: both pages show the same account

pub fn connect_settings(window: &SettingsWindow) {
    let weak = window.as_weak();
    window.on_cloud_sign_in(move || weak.upgrade().iter().for_each(sign_in));
    let weak = window.as_weak();
    window.on_cloud_sign_out(move || weak.upgrade().iter().for_each(sign_out));
    window.on_cloud_stop(stop);
    window.on_cloud_use(show_use);
}

/// The plugin has come or gone, or the settings were opened.
pub fn fill(window: &SettingsWindow) {
    window.set_cloud_there(plugin().is_some());
    window.set_cloud_signs_in(SIGNS_IN.with_borrow(Option::is_some));
}

/// How much of the plan is used: a page of OpenAI.
pub fn show_use() {
    let _ = with_state(|st| st.platform.open_url(USE_PAGE));
}

/// Nobody waits for the browser any more; also at the end of the program.
pub fn stop() {
    SIGNS_IN.with_borrow(|stop| stop.iter().for_each(|stop| stop.store(true, Ordering::Relaxed)));
}

fn sign_in(window: &SettingsWindow) {
    let (Some(plugin), Some(ui)) = (plugin(), editors::window()) else { return };
    if SIGNS_IN.with_borrow(Option::is_some) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    SIGNS_IN.set(Some(Arc::clone(&stop)));
    window.set_cloud_signs_in(true);
    window.set_cloud_new(false);
    window.set_assistant_problem(SharedString::new());
    let t = tr(&ui);
    let set = vec![
        ("page-done", t.invoke_cloud_page_done().to_string()),
        ("page-failed", t.invoke_cloud_page_failed().to_string()),
    ];
    let work = move || {
        let open = |said: &serde_json::Value| {
            // (The plugin says where; only this one place is opened.)
            let address = said["address"].as_str().filter(|_| said["type"] == "open");
            if let Some(address) = address.filter(|address| address.starts_with(SIGN_IN_PAGE)) {
                let address = address.to_string();
                let _ = slint::invoke_from_event_loop(move || {
                    let _ = with_state(|st| st.platform.open_url(&address));
                });
            }
        };
        data(&plugin, "sign-in", set, &Progress { cancelled: stop, other: Some(Box::new(open)), ..quiet() })
    };
    in_thread(&ui, work, |ui, result| {
        SIGNS_IN.set(None);
        in_settings(|window| {
            window.set_cloud_signs_in(false);
            match result {
                Ok(allowed) => {
                    window.set_cloud_new(allowed == true);
                    // (Without the plan the list says so.)
                    window.invoke_assistant_look(true);
                }
                Err(problem) => window.set_assistant_problem(assistant::reason(ui, problem)),
            }
        });
    });
}

fn sign_out(window: &SettingsWindow) {
    let (Some(plugin), Some(ui)) = (plugin(), editors::window()) else { return };
    window.set_cloud_new(false);
    in_thread(
        &ui,
        move || data(&plugin, "sign-out", Vec::new(), &quiet()),
        |ui, result| {
            in_settings(|window| {
                window.invoke_assistant_look(true);
                match result {
                    Ok(confirmed) if confirmed == true => {}
                    Ok(_) => ui.set_info_text(tr(ui).invoke_cloud_not_confirmed()),
                    Err(problem) => window.set_assistant_problem(assistant::reason(ui, problem)),
                }
            });
        },
    );
}

/// (Later than now: the callbacks of the window may use the cell themselves.)
fn in_settings(act: impl FnOnce(&SettingsWindow)) {
    let window = SETTINGS_WINDOW.with_borrow(|window| window.as_ref().map(ComponentHandle::as_weak));
    if let Some(window) = window.and_then(|window| window.upgrade()) {
        act(&window);
    }
}
