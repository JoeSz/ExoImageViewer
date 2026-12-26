// Title, description and tags from a language model (the plugin "ai-assistant"): the button and the visible steps in the
// "Description" card, and the page of the settings. What is chosen and calculated without a window: src/assistant.rs.

use super::*;
use crate::assistant::{
    begin, choose, finish, seconds_left, Server, Step, Written, NO_TRANSLATOR, PROMPT, REACHES, SIDES,
};
use crate::plugins::{Answer, Job, Plugin, Problem, Progress};
use crate::{AssistantStep, AssistantView};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// The one that works now; only one at a time.
struct Work {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    steps: Vec<Step>,
    /// "here", "network"
    place: String,
    server: String,
    text: String,
    /// In English, before the translation.
    english: Option<Written>,
    _clock: slint::Timer,
}

thread_local! {
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
    /// What was written about a picture and is not saved yet.
    static READY: RefCell<HashMap<PathBuf, Written>> = RefCell::default();
    /// What went wrong the last time, and with which picture.
    static PROBLEM: RefCell<Option<(PathBuf, String)>> = const { RefCell::new(None) };
    static FOUND: RefCell<Vec<Server>> = const { RefCell::new(Vec::new()) };
}

pub fn connect(ui: &MainWindow) {
    ui.on_assistant_start(when_free(ui, start));
    ui.on_assistant_look(when_free(ui, look));
    ui.on_assistant_stop(stop);
    ui.on_assistant_settings(action(ui, |ui| plugins::show_settings(ui, crate::plugins::ASSISTANT)));
}

/// Tells the one that works to stop.
pub fn stop() {
    WORK.with_borrow(|work| work.iter().for_each(|work| work.stop.store(true, Ordering::Relaxed)));
}

/// The notes of this picture were saved: what was written for it is not needed any more.
pub fn saved(path: &Path) {
    READY.with_borrow_mut(|ready| ready.remove(path));
}

/// The state of the card for the picture that is shown.
pub fn show(ui: &MainWindow) {
    let shown = with_state(|st| st.info_path.clone()).unwrap_or_default();
    let mut view = AssistantView {
        offered: plugins::assistant().is_some(),
        ready: READY.with_borrow(|ready| ready.contains_key(&shown)),
        // Before anything is sent: where it would go.
        place: with_state(|st| st.settings.assistant.place.as_str().into()),
        server: with_state(|st| host_of(&st.settings.assistant.server)).into(),
        ..Default::default()
    };
    PROBLEM.with_borrow(|problem| {
        if let Some((_, why)) = problem.as_ref().filter(|(path, _)| *path == shown) {
            view.problem = why.as_str().into();
        }
    });
    WORK.with_borrow(|work| {
        let Some(work) = work else { return };
        view.works = work.path == shown;
        view.busy = !view.works;
        view.place = work.place.as_str().into();
        view.server = host_of(&work.server).into();
        view.text = work.text.as_str().into();
        view.left = seconds_left(&work.steps).map(seconds).unwrap_or_default();
        let step = |step: &Step| AssistantStep {
            name: step.name.as_str().into(),
            model: step.model.as_str().into(),
            state: if step.took.is_some() { 2 } else { i32::from(step.started.is_some()) },
            time: step.started.map(|_| seconds(step.seconds())).unwrap_or_default(),
            usual: step.usual.filter(|_| step.took.is_none()).map(seconds).unwrap_or_default(),
        };
        let steps: Vec<_> = work.steps.iter().map(step).collect();
        ui.set_assistant_steps(ModelRc::new(VecModel::from(steps)));
    });
    ui.set_assistant(view);
}

/// "api.anthropic.com"
fn host_of(url: &str) -> String {
    url.split("://").last().and_then(|rest| rest.split(['/', ':']).next()).unwrap_or_default().to_string()
}

/// "4 s", "1:20"
fn seconds(seconds: f32) -> SharedString {
    let whole = seconds.round() as u32;
    if whole >= 60 {
        format!("{}:{:02}", whole / 60, whole % 60).into()
    } else {
        format!("{whole} s").into()
    }
}

pub fn start(ui: &MainWindow) {
    let Some(plugin) = plugins::assistant() else { return };
    if !ui.get_show_sidebar() || ui.get_sidebar_tab() != 0 {
        ui.set_show_sidebar(true);
        ui.set_sidebar_tab(0);
        ui.invoke_sidebar_tab_chosen();
    }
    if WORK.with_borrow(Option::is_some) {
        ui.set_info_note(tr(ui).invoke_assistant_one_at_a_time());
        return;
    }
    if !ui.get_notes_shown() || !ui.get_notes_editable() {
        ui.set_info_note(tr(ui).invoke_assistant_no_notes());
        return;
    }
    let (path, image, settings) = with_state(|st| {
        let image = plugins::shown_image(st).filter(|_| st.pdf.is_none() && st.waiting.is_none());
        (st.info_path.clone(), image, st.settings.assistant.clone())
    });
    let (Some(path), Some(image)) = (path, image) else { return };
    let language = shown_language();
    let stop = Arc::new(AtomicBool::new(false));
    let clock = slint::Timer::default();
    clock.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(500), || {
        editors::window().iter().for_each(show);
    });
    PROBLEM.set(None);
    let mut work = Work {
        path,
        stop: Arc::clone(&stop),
        steps: Vec::new(),
        place: String::new(),
        server: String::new(),
        text: String::new(),
        english: None,
        _clock: clock,
    };
    let known = !settings.model.is_empty();
    set_steps(&mut work, &settings, &language, known);
    WORK.set(Some(work));
    show(ui);

    let task = move || {
        let mut settings = settings;
        let progress = Progress {
            report: Box::new(|_| ()),
            cancelled: stop,
            used: Default::default(),
            other: Some(Box::new(|line| {
                let line: Vec<String> = line.iter().map(|part| part.to_string()).collect();
                let _ = slint::invoke_from_event_loop(move || told(&line));
            })),
        };
        if !known {
            let servers = Server::all(&ask(&plugin, "servers", settings.told(&language), None, &progress)?);
            if !choose(&mut settings, &servers) {
                return Err(Problem::Said(NONE_FOUND.into()));
            }
            let (chosen, language) = (settings.clone(), language.clone());
            let _ = slint::invoke_from_event_loop(move || {
                WORK.with_borrow_mut(|work| {
                    work.iter_mut().for_each(|work| set_steps(work, &chosen, &language, true));
                });
                with_state(|st| st.settings.assistant = chosen);
            });
        }
        ask(&plugin, "describe", settings.told(&language), Some(image), &progress)
    };
    in_thread(ui, task, done);
}

/// The plugin found no server with a model that understands pictures.
const NONE_FOUND: &str = "none found";

fn ask(
    plugin: &Plugin,
    action: &str,
    set: Vec<(&'static str, Vec<u8>)>,
    image: Option<Arc<image::DynamicImage>>,
    progress: &Progress,
) -> Result<String, Problem> {
    let job = Job { set, action: action.into(), image, part: None, path: PathBuf::new() };
    match crate::plugins::run(plugin, &job, progress)? {
        Answer::Text(text) => Ok(text),
        _ => Err(Problem::Ended),
    }
}

/// `known`: the model is chosen; otherwise the first step is to look for one.
fn set_steps(work: &mut Work, settings: &crate::assistant::AssistantSettings, language: &str, known: bool) {
    let mut steps = if known { settings.steps(language) } else { Vec::new() };
    if !known {
        let mut search = settings.steps("en").remove(0);
        search.name = "search".into();
        search.started = Some(std::time::Instant::now());
        steps.push(search);
    }
    work.steps = steps;
    work.server = settings.server.clone();
}

/// A line of the plugin beyond the usual ones.
fn told(line: &[String]) {
    WORK.with_borrow_mut(|work| {
        let Some(work) = work else { return };
        match line.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["step", name, model] => {
                begin(&mut work.steps, name, model);
                work.text.clear();
            }
            ["place", place] => {
                work.place = place.to_string();
                with_state(|st| st.settings.assistant.place = place.to_string());
            }
            ["piece", text] => work.text = text.to_string(),
            ["notes", json] => work.english = Written::read(json),
            _ => {}
        }
    });
    editors::window().iter().for_each(show);
}

fn done(ui: &MainWindow, result: Result<String, Problem>) {
    let Some(mut work) = WORK.take() else { return };
    let t = tr(ui);
    let written = match result {
        Ok(json) => {
            finish(&mut work.steps);
            with_state(|st| st.settings.assistant.remember(&work.steps));
            Written::read(&json)
        }
        Err(problem) => {
            let why = reason(ui, problem);
            match (&work.english, why.is_empty()) {
                // The description is there, only the translation is missing.
                (Some(_), _) => ui.set_info_text(t.invoke_assistant_not_translated(why)),
                (None, true) => ui.set_info_note(t.invoke_assistant_stopped()),
                (None, false) => PROBLEM.set(Some((work.path.clone(), why.to_string()))),
            }
            work.english.take()
        }
    };
    if let Some(written) = written {
        READY.with_borrow_mut(|ready| ready.insert(work.path.clone(), written));
        let here = with_state(|st| st.info_path.as_ref() == Some(&work.path));
        if here && !ui.get_modal() && !ui.get_notes_editing() {
            look(ui);
        } else {
            ui.set_info_note(t.invoke_assistant_ready(file_name(&work.path).into()));
        }
    }
    show(ui);
}

/// In the user's language; "": the user has stopped it.
fn reason(ui: &MainWindow, problem: Problem) -> SharedString {
    let t = tr(ui);
    match problem {
        Problem::Cancelled => SharedString::new(),
        Problem::Said(why) if why == "not allowed: not encrypted" => t.invoke_assistant_not_encrypted(),
        Problem::Said(why) if why.starts_with("not allowed: ") => t.invoke_assistant_too_far(),
        Problem::Said(why) if why.ends_with("wrong key") => t.invoke_assistant_wrong_key(),
        Problem::Said(why) if why.starts_with("no store: ") => {
            t.invoke_assistant_no_store(why.trim_start_matches("no store: ").into())
        }
        Problem::Said(why) if why == NONE_FOUND || why.starts_with("no answer: ") => {
            t.invoke_assistant_no_server()
        }
        Problem::Said(why) => match why.strip_prefix("model not found: ") {
            Some(model) => t.invoke_assistant_no_model(model.into()),
            None => t.invoke_assistant_failed(why.as_str().into()),
        },
        _ => t.invoke_assistant_failed("ai-assistant".into()),
    }
}

/// Puts what was written into the fields; the user reads it and saves.
fn look(ui: &MainWindow) {
    let path = with_state(|st| st.info_path.clone()).unwrap_or_default();
    if let Some(written) = READY.with_borrow(|ready| ready.get(&path).cloned()) {
        notes::edit_with(ui, &written);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The page of the settings

const LANGUAGES: [&str; 4] = ["", "hu", "de", "en"];

pub fn connect_settings(window: &SettingsWindow) {
    let weak = window.as_weak();
    window.on_assistant_look(move |again| {
        if let Some(window) = weak.upgrade().filter(|window| again || window.get_assistant_state() == 0) {
            look_for_servers(&window);
        }
    });
    let weak = window.as_weak();
    window.on_assistant_server_chosen(move || {
        if let Some(window) = weak.upgrade() {
            let server = FOUND.with_borrow(|all| all.get(window.get_assistant_server() as usize).cloned());
            if let Some(server) = server {
                let (eyes, words) = server.advice().unwrap_or_default();
                fill_models(&window, &server, &eyes, &words);
            }
        }
    });
    let weak = window.as_weak();
    window.on_assistant_key(move |key| {
        if let Some(window) = weak.upgrade() {
            keep_key(&window, &key);
        }
    });
    let weak = window.as_weak();
    window.on_assistant_usual_prompt(move || {
        if let Some(window) = weak.upgrade() {
            window.set_assistant_prompt(PROMPT.trim_end().into());
        }
    });
}

/// When the settings open: nothing is asked before the page of the assistant is seen.
pub fn fill(window: &SettingsWindow) {
    let settings = with_state(|st| st.settings.assistant.clone());
    let place = |all: &[&str], one: &str| all.iter().position(|other| *other == one).unwrap_or(0) as i32;
    window.set_assistant_state(0);
    window.set_assistant_language(place(&LANGUAGES, &settings.language));
    window.set_assistant_side(SIDES.iter().position(|side| *side == settings.side).unwrap_or(1) as i32);
    window.set_assistant_reach(place(&REACHES, &settings.reach));
    window.set_assistant_address(if crate::assistant::is_known(&settings.server) {
        SharedString::new()
    } else {
        settings.server.as_str().into()
    });
    let prompt = if settings.prompt.is_empty() { PROMPT.trim_end() } else { &settings.prompt };
    window.set_assistant_prompt(prompt.into());
}

fn reach_of(window: &SettingsWindow) -> String {
    REACHES[window.get_assistant_reach().clamp(0, 2) as usize].into()
}

/// Gives the key to the plugin, which puts it into the store of the system; "" takes it out again. It is kept nowhere here.
fn keep_key(window: &SettingsWindow, key: &str) {
    let (Some(plugin), Some(ui)) = (plugins::assistant(), editors::window()) else { return };
    let settings = crate::assistant::AssistantSettings {
        server: window.get_assistant_server_url().to_string(),
        reach: reach_of(window),
        ..Default::default()
    };
    let mut set = settings.told("en");
    set.push(("key", key.trim().as_bytes().to_vec()));
    let work = move || {
        let progress = Progress {
            report: Box::new(|_| ()),
            cancelled: Arc::default(),
            used: Default::default(),
            other: None,
        };
        match ask(&plugin, "key", set, None, &progress) {
            Ok(_) => Ok(()),
            Err(problem) => Err(problem),
        }
    };
    in_thread(&ui, work, |ui, result| {
        SETTINGS_WINDOW.with(|cell| {
            let cell = cell.borrow();
            let Some(window) = cell.as_ref() else { return };
            match result {
                Ok(()) => look_for_servers(window),
                Err(problem) => window.set_assistant_problem(reason(ui, problem)),
            }
        });
    });
}

/// 0 = not yet, 1 = looking, 2 = these are there, 3 = there is none.
fn look_for_servers(window: &SettingsWindow) {
    let (Some(plugin), Some(ui)) = (plugins::assistant(), editors::window()) else { return };
    if window.get_assistant_state() == 1 {
        return;
    }
    window.set_assistant_state(1);
    let mut settings = with_state(|st| st.settings.assistant.clone());
    settings.reach = reach_of(window);
    let typed = window.get_assistant_address().trim().to_string();
    if !typed.is_empty() {
        settings.server = crate::assistant::address(&typed);
    }
    // The one that is chosen in the window stays chosen.
    let seen = window.get_assistant_server_url();
    let asked = if typed.is_empty() && !seen.is_empty() { seen.to_string() } else { settings.server.clone() };
    let work = move || {
        let progress = Progress {
            report: Box::new(|_| ()),
            cancelled: Arc::default(),
            used: Default::default(),
            other: None,
        };
        ask(&plugin, "servers", settings.told("en"), None, &progress)
    };
    in_thread(&ui, work, move |ui, answer| {
        SETTINGS_WINDOW.with(|cell| {
            let cell = cell.borrow();
            let Some(window) = cell.as_ref() else { return };
            let all = answer.map(|json| Server::all(&json)).unwrap_or_default();
            // What was typed is there to say what is wrong with it.
            let wrong = all
                .iter()
                .find(|server| !typed.is_empty() && server.url == asked && !server.problem.is_empty());
            let why = wrong.map(|server| reason(ui, Problem::Said(server.problem.clone())));
            window.set_assistant_problem(why.unwrap_or_default());
            // A service without a key is shown, too: there is the field for it.
            let usable = |server: &Server| {
                server.problem.is_empty()
                    || server.problem == "no key"
                    || server.problem.ends_with("wrong key")
            };
            let there: Vec<Server> = all.into_iter().filter(usable).collect();
            show_servers(window, there, &asked);
        });
    });
}

fn show_servers(window: &SettingsWindow, servers: Vec<Server>, wanted: &str) {
    let settings = with_state(|st| st.settings.assistant.clone());
    let text = |text: String| SharedString::from(text);
    let names = servers.iter().map(|server| {
        let name = if server.name.is_empty() {
            server.url.clone()
        } else {
            format!("{} ({})", server.name, server.url)
        };
        text(name)
    });
    window.set_assistant_servers(ModelRc::new(VecModel::from(names.collect::<Vec<_>>())));
    // The one that is chosen, else the first with a model that understands pictures.
    let place = servers.iter().position(|server| server.url == wanted);
    let place = place.or(servers.iter().position(|server| server.advice().is_some())).unwrap_or(0);
    window.set_assistant_server(place as i32);
    window.set_assistant_state(if servers.is_empty() { 3 } else { 2 });
    if let Some(server) = servers.get(place) {
        let (mut eyes, mut words) = server.advice().unwrap_or_default();
        if server.url == settings.server && !settings.model.is_empty() {
            (eyes, words) = (settings.model.clone(), settings.translator.clone());
        }
        fill_models(window, server, &eyes, &words);
    }
    FOUND.set(servers);
}

fn fill_models(window: &SettingsWindow, server: &Server, eyes: &str, words: &str) {
    let far = reach_of(window) == "internet";
    let names = |seeing: bool| -> Vec<SharedString> {
        server.usable(seeing, far).iter().map(|model| model.name.as_str().into()).collect()
    };
    let place = |all: &[SharedString], name: &str| all.iter().position(|one| one == name);
    let seeing = names(true);
    window.set_assistant_model(place(&seeing, eyes).map_or(-1, |place| place as i32));
    window.set_assistant_models(ModelRc::new(VecModel::from(seeing)));
    // First "the same model" and "none".
    let t = window.global::<Tr>();
    let mut translators = vec![t.invoke_assistant_same_model(), t.invoke_assistant_no_translator()];
    translators.extend(names(false));
    let words = if words == NO_TRANSLATOR { 1 } else { place(&translators, words).unwrap_or(0) };
    window.set_assistant_translators(ModelRc::new(VecModel::from(translators)));
    window.set_assistant_translator(words as i32);
    window.set_assistant_place(server.place.as_str().into());
    window.set_assistant_server_url(server.url.as_str().into());
    let hidden = server.models.iter().filter(|model| !far && !model.cloud.is_empty()).count();
    window.set_assistant_in_cloud(hidden as i32);
    window.set_assistant_has_key(server.key);
    let why = editors::window().filter(|_| !matches!(server.problem.as_str(), "" | "no key"));
    if let Some(ui) = why {
        window.set_assistant_problem(reason(&ui, Problem::Said(server.problem.clone())));
    }
}

/// "OK" in the settings.
pub fn take(window: &SettingsWindow) {
    let text_at = |all: ModelRc<SharedString>, place: i32| all.iter().nth(usize::try_from(place).ok()?);
    let server = FOUND.with_borrow(|all| all.get(window.get_assistant_server() as usize).cloned());
    let looked = window.get_assistant_state() == 2;
    let model = text_at(window.get_assistant_models(), window.get_assistant_model());
    let translator = match window.get_assistant_translator() {
        0 => String::new(),
        1 => NO_TRANSLATOR.to_string(),
        place => text_at(window.get_assistant_translators(), place).unwrap_or_default().to_string(),
    };
    let prompt = window.get_assistant_prompt().trim().to_string();
    with_state(|st| {
        let settings = &mut st.settings.assistant;
        settings.language = LANGUAGES[window.get_assistant_language().clamp(0, 3) as usize].into();
        settings.side = SIDES[window.get_assistant_side().clamp(0, 3) as usize];
        settings.reach = reach_of(window);
        settings.prompt = if prompt == PROMPT.trim() { String::new() } else { prompt };
        // (Only what was seen: a server that does not run now stays chosen.)
        if let (true, Some(server), Some(model)) = (looked, server, model) {
            let cloud = server.models.iter().any(|one| one.name == model.as_str() && !one.cloud.is_empty());
            settings.place = if cloud { "internet".into() } else { server.place };
            (settings.server, settings.model, settings.translator) =
                (server.url, model.to_string(), translator);
        }
        settings.forget_the_far_one();
    });
}
