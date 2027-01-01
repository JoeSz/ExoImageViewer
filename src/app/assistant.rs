// Title, description and tags from a language model (the plugin "ai-assistant"): the button and the visible steps in the
// "Description" card, and the page of the settings. What is chosen and calculated without a window: src/assistant.rs.

use super::*;
use crate::assistant::{
    begin, choose, finish, seconds_left, Server, Step, Written, CHATGPT, NO_TRANSLATOR, PROMPT, REACHES,
    SIDES,
};
use crate::plugins::{Answer, Job, Plugin, Problem, Progress};
use crate::{AssistantStep, AssistantView};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// What a model is asked for.
#[derive(Debug, Clone, PartialEq)]
enum Purpose {
    /// Title, description and tags, for the "Description" card.
    Describe,
    Question(String),
    /// A name for the file, for the dialog.
    Name,
    /// The translation of the text in the text window.
    Text,
    /// Something about a document, for its own window (document_ai.rs).
    Document,
}

impl Purpose {
    /// As ui/assistant.slint knows it.
    fn key(&self) -> &'static str {
        match self {
            Purpose::Describe => "describe",
            Purpose::Question(_) => "question",
            Purpose::Name => "name",
            Purpose::Text => "text",
            Purpose::Document => "document",
        }
    }

    /// The action of the plugin, and its step.
    fn action(&self) -> (&'static str, &'static str) {
        match self {
            Purpose::Describe => ("describe", "describe"),
            Purpose::Question(_) => ("question", "answer"),
            Purpose::Name => ("name", "name"),
            Purpose::Text => ("translate-text", "translate"),
            Purpose::Document => ("document", "document"),
        }
    }
}

/// The one that works now; only one at a time.
struct Work {
    purpose: Purpose,
    path: PathBuf,
    stop: Arc<AtomicBool>,
    steps: Vec<Step>,
    /// "here", "network"
    place: String,
    server: String,
    text: String,
    /// Which part of a long document is read, and how many there are.
    part: (usize, usize),
    /// In English, before the translation.
    english: Option<String>,
    _clock: slint::Timer,
}

thread_local! {
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
    /// What was written about a picture and is not saved yet.
    static READY: RefCell<HashMap<PathBuf, Written>> = RefCell::default();
    /// What went wrong the last time, and with which picture.
    static PROBLEM: RefCell<Option<(PathBuf, &'static str, String)>> = const { RefCell::new(None) };
    /// The last question about a picture, and the answer.
    static ANSWERS: RefCell<HashMap<PathBuf, (String, String)>> = RefCell::default();
    static FOUND: RefCell<Vec<Server>> = const { RefCell::new(Vec::new()) };
}

pub fn connect(ui: &MainWindow) {
    ui.on_assistant_start(when_free(ui, describe));
    ui.on_assistant_look(when_free(ui, look));
    ui.on_assistant_explain(when_free(ui, explain));
    ui.on_open_document_ai(when_free(ui, document_ai::open));
    ui.on_assistant_stop(stop);
    ui.on_assistant_question_open(when_free(ui, open_question));
    let weak = ui.as_weak();
    ui.on_assistant_ask(move |question| {
        let question = question.trim().to_string();
        if let Some(ui) = weak.upgrade().filter(|ui| !question.is_empty() && !ui.get_modal()) {
            start(&ui, Purpose::Question(question));
        }
    });
    ui.on_assistant_answer_copy(action(ui, |ui| {
        let answer = ui.get_assistant_answer();
        let _ = with_state(|st| st.clipboard.copy_text(&answer));
        ui.set_info_note(tr(ui).invoke_value_copied(answer));
    }));
    ui.on_assistant_answer_keep(when_free(ui, |ui| {
        notes::add_to_description(ui, &ui.get_assistant_answer())
    }));
    ui.on_assistant_name(action(ui, name));
    let weak = ui.as_weak();
    ui.on_assistant_name_end(move || {
        // The dialog was closed: nobody waits for the name any more.
        stop_if(|purpose| *purpose == Purpose::Name);
        if let Some(ui) = weak.upgrade() {
            ui.set_assistant_name_state(SharedString::new());
        }
    });
    ui.on_assistant_use(cloud::show_use);
    ui.on_assistant_settings(action(ui, |ui| options::open_plugin(ui, crate::plugins::ASSISTANT)));
}

/// Tells the one that works to stop.
pub fn stop() {
    WORK.with_borrow(|work| work.iter().for_each(|work| work.stop.store(true, Ordering::Relaxed)));
}

fn stop_if(which: impl Fn(&Purpose) -> bool) {
    WORK.with_borrow(|work| {
        work.iter()
            .filter(|work| which(&work.purpose))
            .for_each(|work| work.stop.store(true, Ordering::Relaxed));
    });
}

pub fn stop_document() {
    stop_if(|purpose| *purpose == Purpose::Document);
}

/// The text window shows another text, or none.
pub fn text_is_gone() {
    stop_if(|purpose| *purpose == Purpose::Text);
}

/// The notes of this picture were saved: what was written for it is not needed any more.
pub fn saved(path: &Path) {
    READY.with_borrow_mut(|ready| ready.remove(path));
}

/// The state of the card for the picture that is shown.
pub fn show(ui: &MainWindow) {
    let shown = with_state(|st| st.info_path.clone()).unwrap_or_default();
    let server = with_state(|st| st.settings.assistant.server.clone());
    let mut view = AssistantView {
        offered: plugins::assistant().is_some(),
        ready: READY.with_borrow(|ready| ready.contains_key(&shown)),
        // Before anything is sent: where it would go.
        place: with_state(|st| st.settings.assistant.place.as_str().into()),
        server: shown_server(ui, &server),
        plan: server == CHATGPT,
        ..Default::default()
    };
    PROBLEM.with_borrow(|problem| {
        if let Some((_, purpose, why)) = problem.as_ref().filter(|(path, ..)| *path == shown) {
            (view.problem, view.purpose) = (why.as_str().into(), (*purpose).into());
        }
    });
    WORK.with_borrow(|work| {
        let Some(work) = work else { return };
        view.purpose = work.purpose.key().into();
        view.works = work.path == shown && matches!(work.purpose, Purpose::Describe | Purpose::Question(_));
        view.busy = !view.works;
        view.place = work.place.as_str().into();
        view.server = shown_server(ui, &work.server);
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
        // The dialog and the text window have only one line for it.
        let now = steps.iter().find(|step| step.state == 1);
        let line = now
            .map(|step| tr(ui).invoke_assistant_step(step.name.clone(), step.time.clone()))
            .unwrap_or_default();
        match work.purpose {
            Purpose::Name => ui.set_assistant_name_state(line),
            Purpose::Text => plugins::show_translation(&work.text, false, line),
            Purpose::Document => document_ai::show_state(line, work.part, &work.text, &work.place),
            _ => {}
        }
        ui.set_assistant_steps(ModelRc::new(VecModel::from(steps)));
    });
    let answer = ANSWERS.with_borrow(|answers| answers.get(&shown).cloned()).unwrap_or_default();
    ui.set_assistant_asked(answer.0.into());
    ui.set_assistant_answer(answer.1.into());
    ui.set_assistant(view);
}

fn shown_server(ui: &MainWindow, url: &str) -> SharedString {
    if url == CHATGPT {
        tr(ui).invoke_cloud_plan()
    } else {
        host_of(url).into()
    }
}

/// "api.openai.com"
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

/// The panel with the cards.
fn open_sidebar(ui: &MainWindow) {
    if !ui.get_show_sidebar() || ui.get_sidebar_tab() != 0 {
        ui.set_show_sidebar(true);
        ui.set_sidebar_tab(0);
        ui.invoke_sidebar_tab_chosen();
    }
}

/// The two in the menu "AI".
pub fn from_menu(ui: &MainWindow, action: &str) {
    if action == "question" {
        open_question(ui);
    } else {
        describe(ui);
    }
}

fn describe(ui: &MainWindow) {
    open_sidebar(ui);
    if !ui.get_notes_shown() || !ui.get_notes_editable() {
        ui.set_info_note(tr(ui).invoke_assistant_no_notes());
        return;
    }
    start(ui, Purpose::Describe);
}

fn open_question(ui: &MainWindow) {
    open_sidebar(ui);
    // (Anew, so that the field gets the keyboard.)
    ui.set_assistant_asking(false);
    ui.set_assistant_asking(true);
}

/// A name for the file, into the field of the dialog. A picture with a title has one already.
fn name(ui: &MainWindow) {
    let Some(path) = with_state(|st| current_file(st)) else { return };
    let title = crate::sealed::read_notes(&path).title;
    let from_title = name_for(&path, &title);
    if !title.is_empty() && ui.get_rename_text() != from_title.as_str() {
        ui.set_rename_text(from_title.into());
        ui.set_assistant_name_state(tr(ui).invoke_assistant_name_from_title());
        return;
    }
    start(ui, Purpose::Name);
}

fn name_for(path: &Path, words: &str) -> String {
    let details = crate::image_io::read_details(path).unwrap_or_default();
    let taken = details.iter().find(|field| field.key == "taken").map(|field| field.text.as_str());
    match crate::sealed::name_inside(path) {
        // (Both endings stay: "photo.jpg.age".)
        Some(inside) => crate::assistant::file_name_of(words, "", &inside) + ".age",
        None => crate::assistant::file_name_of(words, taken.unwrap_or_default(), path),
    }
}

/// Translates the text of the text window; false: another one works.
pub fn translate(ui: &MainWindow, text: &str) -> bool {
    start_with(ui, Purpose::Text, PathBuf::new(), None, vec![("text", text.to_string())])
}

/// Something about the pages of a document; false: another one works.
pub fn read_document(ui: &MainWindow, more: Vec<(&'static str, String)>) -> bool {
    start_with(ui, Purpose::Document, PathBuf::new(), None, more)
}

/// What is on a screenshot (or on the selected part of it), and what to do about it: a question that is ready made.
pub fn explain(ui: &MainWindow) {
    open_question(ui);
    let question = tr(ui).invoke_explain_question();
    ui.set_assistant_question(question.clone());
    start(ui, Purpose::Question(question.into()));
}

fn start(ui: &MainWindow, purpose: Purpose) {
    let (path, image) = with_state(|st| {
        let image = plugins::shown_image(st).filter(|_| st.pdf.is_none() && st.waiting.is_none());
        // A question can be about the selected part only.
        let part = st.selection.filter(|_| matches!(purpose, Purpose::Question(_)));
        let image = match (image, part) {
            (Some(image), Some(sel)) => Some(Arc::new(image.crop_imm(sel.x, sel.y, sel.w, sel.h))),
            (image, _) => image,
        };
        (current_file(st), image)
    });
    let (Some(path), Some(image)) = (path, image) else { return };
    let more = match &purpose {
        Purpose::Question(question) => vec![("question", question.clone())],
        _ => Vec::new(),
    };
    start_with(ui, purpose, path, Some(image), more);
}

fn start_with(
    ui: &MainWindow,
    purpose: Purpose,
    path: PathBuf,
    image: Option<Arc<image::DynamicImage>>,
    more: Vec<(&'static str, String)>,
) -> bool {
    let Some(plugin) = plugins::assistant() else { return false };
    let place = with_state(|st| st.settings.assistant.place.clone());
    let Some(plugin) = cloud::worker(plugin, &place) else {
        cloud::missing(ui);
        return false;
    };
    if WORK.with_borrow(Option::is_some) {
        ui.set_info_note(tr(ui).invoke_assistant_one_at_a_time());
        return false;
    }
    let settings = with_state(|st| st.settings.assistant.clone());
    let language = shown_language();
    let stop = Arc::new(AtomicBool::new(false));
    let clock = slint::Timer::default();
    clock.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(500), || {
        editors::window().iter().for_each(show);
    });
    PROBLEM.set(None);
    let (action, _) = purpose.action();
    let mut work = Work {
        purpose,
        path,
        stop: Arc::clone(&stop),
        steps: Vec::new(),
        place: String::new(),
        server: String::new(),
        text: String::new(),
        part: (0, 0),
        english: None,
        _clock: clock,
    };
    let known = !settings.model.is_empty();
    set_steps(&mut work, &settings, &language, known);
    WORK.set(Some(work));
    show(ui);

    let ours = ollama::needed(&settings);
    let task = move || {
        ollama::start(&ours).map_err(Problem::Said)?;
        let mut settings = settings;
        let progress = Progress {
            report: Box::new(|_| ()),
            cancelled: stop,
            used: Default::default(),
            other: Some(Box::new(|said| {
                if let Ok(said) = serde_json::from_value::<Said>(said.clone()) {
                    let _ = slint::invoke_from_event_loop(move || told(said));
                }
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
        let mut set = settings.told(&language);
        set.extend(more);
        ask(&plugin, action, set, image, &progress)
    };
    in_thread(ui, task, done);
    true
}

/// The plugin found no server with a model that understands pictures.
const NONE_FOUND: &str = "none found";

fn ask(
    plugin: &Plugin,
    action: &str,
    set: Vec<(&'static str, String)>,
    image: Option<Arc<image::DynamicImage>>,
    progress: &Progress,
) -> Result<String, Problem> {
    let job = Job { set, action: action.into(), image, part: None, path: PathBuf::new() };
    match crate::plugins::run(plugin, &job, progress)? {
        Answer::Text(text) => Ok(text),
        Answer::Data(data) => Ok(data.to_string()),
        _ => Err(Problem::Ended),
    }
}

/// `known`: the model is chosen; otherwise the first step is to look for one.
fn set_steps(work: &mut Work, settings: &crate::assistant::AssistantSettings, language: &str, known: bool) {
    let (_, what) = work.purpose.action();
    let mut steps = if known { settings.steps(language, what) } else { Vec::new() };
    if !known {
        let mut search = settings.steps("en", "describe").remove(0);
        search.name = "search".into();
        search.started = Some(std::time::Instant::now());
        steps.push(search);
    }
    work.steps = steps;
    work.server = settings.server.clone();
}

/// What this plugin says beyond the usual messages (plugins/ai-assistant/main.rs).
#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum Said {
    /// What begins now, and the model that does it.
    Step {
        step: String,
        model: String,
    },
    /// Where it is done: "here", "network", "internet".
    Place {
        place: String,
    },
    /// The text as far as it is written.
    Piece {
        text: String,
    },
    Part {
        part: usize,
        of: usize,
    },
    /// The whole one, before it is translated.
    Notes {
        notes: serde_json::Value,
    },
}

fn told(said: Said) {
    WORK.with_borrow_mut(|work| {
        let Some(work) = work else { return };
        match said {
            Said::Step { step, model } => {
                begin(&mut work.steps, &step, &model);
                work.text.clear();
            }
            Said::Place { place } => {
                work.place = place.clone();
                // (With the plugin for the internet it stays that one, also if a step was done nearer.)
                with_state(|st| {
                    if st.settings.assistant.place != "internet" {
                        st.settings.assistant.place = place;
                    }
                });
            }
            Said::Piece { text } => work.text = text,
            Said::Part { part, of } => work.part = (part, of),
            Said::Notes { notes: serde_json::Value::String(text) } => work.english = Some(text),
            Said::Notes { notes } => work.english = Some(notes.to_string()),
        }
    });
    editors::window().iter().for_each(show);
}

fn done(ui: &MainWindow, result: Result<String, Problem>) {
    let Some(mut work) = WORK.take() else { return };
    let t = tr(ui);
    let said = match result {
        Ok(said) => {
            finish(&mut work.steps);
            with_state(|st| st.settings.assistant.remember(&work.steps));
            Some(said)
        }
        Err(problem) => {
            let why = reason(ui, problem);
            match (&work.english, why.is_empty(), &work.purpose) {
                // It is there, only the translation is missing.
                (Some(_), ..) => ui.set_info_text(t.invoke_assistant_not_translated(why)),
                (None, true, Purpose::Describe | Purpose::Question(_)) => {
                    ui.set_info_note(t.invoke_assistant_stopped());
                }
                (None, _, Purpose::Name) => ui.set_assistant_name_state(why),
                (None, _, Purpose::Text) => plugins::show_translation("", true, why),
                (None, _, Purpose::Document) => document_ai::done(ui, Err(why)),
                (None, false, purpose) => {
                    PROBLEM.set(Some((work.path.clone(), purpose.key(), why.to_string())));
                }
            }
            work.english.take()
        }
    };
    if let Some(said) = said {
        match work.purpose {
            Purpose::Describe => described(ui, &work.path, &said),
            Purpose::Question(question) => {
                ANSWERS.with_borrow_mut(|answers| answers.insert(work.path.clone(), (question, said)));
                if with_state(|st| current_file(st).as_ref() != Some(&work.path)) {
                    ui.set_info_note(t.invoke_assistant_answered(file_name(&work.path).into()));
                }
            }
            Purpose::Name => {
                // Still the same dialog?
                if ui.get_rename_open() && with_state(|st| current_file(st).as_ref() == Some(&work.path)) {
                    ui.set_rename_text(name_for(&work.path, &said).into());
                    ui.set_assistant_name_state(SharedString::new());
                }
            }
            Purpose::Text => plugins::show_translation(&said, true, SharedString::new()),
            Purpose::Document => document_ai::done(ui, Ok(said)),
        }
    }
    show(ui);
}

fn described(ui: &MainWindow, path: &Path, json: &str) {
    let Some(written) = Written::read(json) else { return };
    READY.with_borrow_mut(|ready| ready.insert(path.to_path_buf(), written));
    let here = with_state(|st| st.info_path.as_deref() == Some(path));
    if here && !ui.get_modal() && !ui.get_notes_editing() {
        look(ui);
    } else {
        ui.set_info_note(tr(ui).invoke_assistant_ready(file_name(path).into()));
    }
}

/// So the reasons begin that have to do with the ChatGPT plan (plugins/ai-assistant/server.rs).
const OF_PLAN: &str = "chatgpt: ";

/// In the user's language; "": the user has stopped it.
pub fn reason(ui: &MainWindow, problem: Problem) -> SharedString {
    let t = tr(ui);
    match problem {
        Problem::Cancelled => SharedString::new(),
        Problem::Said(why) if why == "not allowed: not encrypted" => t.invoke_assistant_not_encrypted(),
        Problem::Said(why) if why.starts_with("not allowed: ") => t.invoke_assistant_too_far(),
        Problem::Said(why) if why.starts_with(ollama::NOT_STARTED) => {
            t.invoke_ollama_not_started(why.trim_start_matches(ollama::NOT_STARTED).into())
        }
        Problem::Said(why) if why.contains(OF_PLAN) => {
            // ("no answer: " may stand before it.)
            let code = why.split(OF_PLAN).last().unwrap_or_default();
            t.invoke_cloud_problem(code.trim_start_matches("subscription_sharing_").into())
        }
        Problem::Said(why) if why.ends_with("wrong key") => t.invoke_assistant_wrong_key(),
        Problem::Said(why) if why.starts_with("no store: ") => {
            t.invoke_assistant_no_store(why.trim_start_matches("no store: ").into())
        }
        Problem::Said(why) if why == NONE_FOUND || why.starts_with("no answer: ") => {
            t.invoke_assistant_no_server()
        }
        Problem::Said(why) if why.starts_with("too long: ") => {
            document_ai::too_long(why.trim_start_matches("too long: ")).unwrap_or_default()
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
    window.set_cloud_new(false);
    let place = |all: &[&str], one: &str| all.iter().position(|other| *other == one).unwrap_or(0) as i32;
    window.set_assistant_state(0);
    window.set_assistant_place(settings.place.as_str().into());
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

fn keep_key(window: &SettingsWindow, key: &str) {
    cloud::keep_key(&window.get_assistant_server_url(), key, |ui, result| {
        SETTINGS_WINDOW.with_borrow(|window| {
            let Some(window) = window else { return };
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
    let far = cloud::plugin();
    let ours = ollama::needed(&with_state(|st| st.settings.assistant.clone()));
    let work = move || {
        // (If it does not start, it is not in the list.)
        let _ = ollama::start(&ours);
        cloud::servers(&plugin, far.as_deref(), settings.told("en"))
    };
    in_thread(&ui, work, move |ui, all| {
        SETTINGS_WINDOW.with(|cell| {
            let cell = cell.borrow();
            let Some(window) = cell.as_ref() else { return };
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
                    || server.problem.starts_with(OF_PLAN)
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
    window.set_ollama_runs(false);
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
    let clouds = |seeing| server.usable(seeing, far).into_iter().map(|model| !model.cloud.is_empty());
    window.set_assistant_models_far(ModelRc::new(VecModel::from_iter(clouds(true))));
    // (The first two are no models.)
    let translators = [false; 2].into_iter().chain(clouds(false));
    window.set_assistant_translators_far(ModelRc::new(VecModel::from_iter(translators)));
    window.set_assistant_server_url(server.url.as_str().into());
    // (The others have "/v1" in their address.)
    window.set_ollama_runs(server.place != "internet" && !server.url.contains("/v1"));
    let hidden = server.models.iter().filter(|model| !far && !model.cloud.is_empty()).count();
    window.set_assistant_in_cloud(hidden as i32);
    // (Signed in, but something is wrong with the plan: then the button is for signing out.)
    let plan = server.url == CHATGPT;
    window.set_assistant_plan(plan);
    window.set_assistant_has_key(server.key || plan && server.problem.contains("no-plan"));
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
            let cloud =
                |name: &str| server.models.iter().any(|one| one.name == name && !one.cloud.is_empty());
            let cloud = cloud(&model) || cloud(&translator);
            settings.place = if cloud { "internet".into() } else { server.place };
            (settings.server, settings.model, settings.translator) =
                (server.url, model.to_string(), translator);
        }
        settings.forget_the_far_one();
    });
}
