// Title, description and tags from a language model: what the user has chosen, which servers and models there are, and how
// long it usually takes. The work is done by the plugin (plugins/ai-assistant); the card: src/app/assistant.rs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::image_io::{clean_tag, shown_tag, Notes};

/// The usual request; the user may write another one.
pub const PROMPT: &str = include_str!("../plugins/ai-assistant/prompt.txt");

/// The longer side of the picture for the model; 0: as it is.
pub const SIDES: [u32; 4] = [1024, 2048, 4096, 0];

/// Models that did well with photos and with translating, the best first. Only used until the user has chosen.
const EYES: [&str; 4] = ["qwen3.5:9b", "qwen3-vl:8b", "gemma4:12b", "gemma4:e4b"];
const WORDS: [&str; 2] = ["qwen3.6:35b-a3b", "translategemma:12b"];

/// How far a picture may go, the nearest first.
pub const REACHES: [&str; 3] = ["here", "network", "internet"];

/// The address that stands for the ChatGPT plan of the user (plugins/cloud-services/sign_in.rs); with a key it is another one.
pub const CHATGPT: &str = "https://api.openai.com/v1/responses";

/// Instead of the name of a translator: the model writes in the language itself.
pub const NO_TRANSLATOR: &str = "-";

/// The parent of the tags that a model has given.
const TAGS: &str = "AI/";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantSettings {
    /// The address of the server; "": look for one.
    pub server: String,
    pub model: String,
    /// "": the same model; "-": none is needed, it writes in the language itself.
    pub translator: String,
    /// "": that of the program.
    pub language: String,
    pub side: u32,
    /// How far a picture may go: "here", "network" (the own one), "internet".
    pub reach: String,
    /// Where the chosen model runs, as the plugin has seen it: the same three.
    pub place: String,
    /// "": the usual one.
    pub prompt: String,
    /// How long the steps took with a model.
    pub seconds: BTreeMap<String, f32>,
    /// Where Ollama is set up, and where its models lie; "": the usual places (src/app/ollama.rs).
    pub program_folder: String,
    pub models_folder: String,
    /// The Ollama that was set up here is started when it is needed.
    pub starts_by_itself: bool,
}

impl Default for AssistantSettings {
    fn default() -> Self {
        AssistantSettings {
            server: String::new(),
            model: String::new(),
            translator: String::new(),
            language: String::new(),
            side: 2048,
            reach: REACHES[0].into(),
            place: String::new(),
            prompt: String::new(),
            seconds: BTreeMap::new(),
            program_folder: String::new(),
            models_folder: String::new(),
            starts_by_itself: true,
        }
    }
}

impl AssistantSettings {
    /// What the plugin is told first. `language`: that of the program.
    pub fn told(&self, language: &str) -> Vec<(&'static str, String)> {
        let translator = match self.translator.as_str() {
            "" => &self.model,
            NO_TRANSLATOR => "",
            other => other,
        };
        let text = str::to_string;
        vec![
            ("farthest", text(&self.reach)),
            ("server", text(&self.server)),
            ("kind", kind_of(&self.server).into()),
            ("model", text(&self.model)),
            ("translator", text(translator)),
            ("language", text(self.language_or(language))),
            ("side", self.side.to_string()),
            ("prompt", text(&self.prompt)),
        ]
    }

    /// The chosen model is farther away than what is allowed now: next time one is looked for again.
    pub fn forget_the_far_one(&mut self) {
        let how_far = |place: &str| REACHES.iter().position(|one| *one == place).unwrap_or(0);
        if how_far(&self.place) > how_far(&self.reach) {
            let nothing = AssistantSettings::default();
            (self.server, self.model) = (nothing.server, nothing.model);
            (self.translator, self.place) = (nothing.translator, nothing.place);
        }
    }

    pub fn language_or<'a>(&'a self, language: &'a str) -> &'a str {
        if self.language.is_empty() {
            language
        } else {
            &self.language
        }
    }

    /// The steps that will come, with the model of each. `what`: "describe", "answer", "name" for a picture, "translate" for a
    /// text, "document".
    pub fn steps(&self, language: &str, what: &str) -> Vec<Step> {
        let words =
            if ["", NO_TRANSLATOR].contains(&&*self.translator) { &self.model } else { &self.translator };
        let mut steps = Vec::new();
        if what == "translate" || what == "document" {
            steps.extend([Step::new("load", words), Step::new(what, words)]);
        } else {
            steps.extend([
                Step::new("picture", ""),
                Step::new("load", &self.model),
                Step::new(what, &self.model),
            ]);
        }
        if !["translate", "document"].contains(&what)
            && self.translator != NO_TRANSLATOR
            && self.language_or(language) != "en"
        {
            steps.extend([Step::new("load", words), Step::new("translate", words)]);
        }
        for step in &mut steps {
            step.usual = self.seconds.get(&step.key()).copied();
        }
        steps
    }

    /// Keeps how long the finished steps took; the last ones count more. (With a document that depends on its length.)
    pub fn remember(&mut self, steps: &[Step]) {
        for step in
            steps.iter().filter(|step| !step.model.is_empty() && !["load", "document"].contains(&&*step.name))
        {
            if let Some(took) = step.took {
                let old = self.seconds.get(&step.key()).copied().unwrap_or(took);
                self.seconds.insert(step.key(), ((old * 0.5 + took * 0.5) * 10.0).round() / 10.0);
            }
        }
    }
}

/// One of those that the plugins look for by themselves (`limits` in plugins/ai-assistant and plugins/cloud-services).
pub fn is_known(url: &str) -> bool {
    let known = [
        "http://127.0.0.1:11434",
        "http://127.0.0.1:1234/v1",
        "http://127.0.0.1:13305/v1",
        "https://api.openai.com/v1",
        CHATGPT,
    ];
    url.is_empty() || known.contains(&url)
}

/// What was typed as an address of a server: "192.168.1.20:11434".
pub fn address(typed: &str) -> String {
    let typed = typed.trim().trim_end_matches('/');
    if typed.contains("://") {
        typed.to_string()
    } else {
        format!("http://{typed}")
    }
}

/// The language that a server speaks.
fn kind_of(url: &str) -> &'static str {
    if url.ends_with("/responses") {
        "responses"
    } else if url.contains("/v1") {
        "openai"
    } else {
        "ollama"
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// "picture", "load", "describe", "translate"
    pub name: String,
    pub model: String,
    pub usual: Option<f32>,
    pub started: Option<std::time::Instant>,
    /// In seconds, when it is done.
    pub took: Option<f32>,
}

impl Step {
    fn new(name: &str, model: &str) -> Step {
        Step { name: name.into(), model: model.into(), usual: None, started: None, took: None }
    }

    fn key(&self) -> String {
        format!("{} {}", self.name, self.model)
    }

    pub fn seconds(&self) -> f32 {
        self.took.or(self.started.map(|start| start.elapsed().as_secs_f32())).unwrap_or(0.0)
    }
}

/// The plugin begins with this one: those before it are done.
pub fn begin(steps: &mut [Step], name: &str, model: &str) {
    let next =
        steps.iter().position(|step| step.started.is_none() && step.name == name && step.model == model);
    let Some(next) = next else { return };
    finish(&mut steps[..next]);
    steps[next].started = Some(std::time::Instant::now());
}

pub fn finish(steps: &mut [Step]) {
    for step in steps.iter_mut().filter(|step| step.started.is_some() && step.took.is_none()) {
        step.took = Some(step.seconds());
    }
}

/// How long it will still take, from the times before; None: not known.
pub fn seconds_left(steps: &[Step]) -> Option<f32> {
    let mut left = 0.0;
    for step in steps.iter().filter(|step| {
        step.took.is_none() && matches!(&*step.name, "describe" | "answer" | "name" | "translate")
    }) {
        left += (step.usual? - step.seconds()).max(0.0);
    }
    Some(left)
}

/// What the plugin found.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Server {
    pub name: String,
    pub url: String,
    /// "here", "network", "internet", "unknown"
    pub place: String,
    /// A key for it is in the store of the system.
    pub key: bool,
    pub models: Vec<Model>,
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Model {
    pub name: String,
    /// None: the server does not say whether it understands pictures.
    pub sees: Option<bool>,
    /// Not empty: it runs in the internet, also if the server is here.
    pub cloud: String,
}

impl Server {
    pub fn all(json: &str) -> Vec<Server> {
        serde_json::from_str(json).unwrap_or_default()
    }

    /// Those that can be asked: `far`: also in a cloud. `seeing`: only those that may understand pictures.
    pub fn usable(&self, seeing: bool, far: bool) -> Vec<&Model> {
        let fits = |model: &&Model| (far || model.cloud.is_empty()) && (!seeing || model.sees != Some(false));
        self.models.iter().filter(fits).collect()
    }

    /// The best models of this server for looking and for translating ("": the same one).
    pub fn advice(&self) -> Option<(String, String)> {
        // (One in a cloud is only taken if the user chooses it.)
        let seeing = self.usable(true, false);
        let known = EYES.iter().find_map(|name| seeing.iter().find(|model| model.name == *name));
        let sure = || seeing.iter().find(|model| model.sees == Some(true));
        // (This list has only what is meant to be chosen, the best first.)
        let first = || seeing.first().filter(|_| self.url == CHATGPT);
        let eyes = known.or_else(sure).or_else(first)?.name.clone();
        if self.place == "internet" {
            // Those write in every language.
            return Some((eyes, NO_TRANSLATOR.into()));
        }
        let all = self.usable(false, false);
        let words = WORDS.iter().find(|name| all.iter().any(|model| model.name == **name));
        Some((eyes, words.map(|name| name.to_string()).unwrap_or_default()))
    }
}

/// What two plugins have found, as one list: `far` looks in the internet, and knows an address that the user has typed, too.
pub fn together(near: Vec<Server>, far: Vec<Server>) -> Vec<Server> {
    let mut all = near;
    for server in far {
        match all.iter_mut().find(|other| other.url == server.url) {
            Some(other) if !other.problem.is_empty() => *other = server,
            Some(_) => {}
            None => all.push(server),
        }
    }
    all
}

/// Fills in what the user has not chosen yet; false: there is no server with a model that understands pictures.
pub fn choose(settings: &mut AssistantSettings, servers: &[Server]) -> bool {
    if !settings.model.is_empty() {
        return true;
    }
    // (Never one in the internet by itself.)
    let wanted = |server: &&Server| {
        server.place != "internet" && (settings.server.is_empty() || server.url == settings.server)
    };
    let found = servers.iter().filter(wanted).find_map(|server| Some((server, server.advice()?)));
    let Some((server, (eyes, words))) = found else { return false };
    settings.server = server.url.clone();
    settings.place = server.place.clone();
    settings.model = eyes;
    if settings.translator.is_empty() {
        settings.translator = words;
    }
    true
}

/// A name for the file of a picture: the day it was taken, so that the order stays, and the words of the model without what no
/// system takes in a name.
pub fn file_name_of(words: &str, taken: &str, old: &std::path::Path) -> String {
    let allowed = |sign: char| if sign.is_control() || "/\\:*?\"<>|".contains(sign) { ' ' } else { sign };
    let words: String = words.chars().map(allowed).collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut name: String = words.trim_matches(['.', ' ']).chars().take(80).collect();
    let day = taken.get(..10).filter(|day| crate::image_io::moved(day, 0).is_some());
    if let Some(day) = day.filter(|day| !name.starts_with(day)) {
        name = format!("{day} {name}");
    }
    let name = name.trim_end_matches(['.', ' ']);
    match old.extension() {
        Some(ending) => format!("{name}.{}", ending.to_string_lossy()),
        None => name.to_string(),
    }
}

/// What a model wrote about a picture.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Written {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
}

impl Written {
    pub fn read(json: &str) -> Option<Written> {
        serde_json::from_str(json).ok()
    }

    /// The notes of the picture with this in the empty fields, and what else it says about those that were not empty: title and
    /// description.
    pub fn beside(&self, old: &Notes) -> (Notes, [String; 2]) {
        let mut new = old.clone();
        let mut other = [String::new(), String::new()];
        for ((field, text), other) in
            [(&mut new.title, &self.title), (&mut new.description, &self.description)]
                .into_iter()
                .zip(&mut other)
        {
            if field.trim().is_empty() {
                *field = text.clone();
            } else if field != text {
                *other = text.clone();
            }
        }
        for tag in &self.tags {
            let tag = clean_tag(&format!("{TAGS}{tag}"));
            let shown = shown_tag(&tag).to_lowercase();
            if !new.tags.iter().any(|old| shown_tag(old).to_lowercase() == shown) {
                new.tags.push(tag);
            }
        }
        (new, other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(name: &str, sees: Option<bool>, cloud: &str) -> Model {
        Model { name: name.into(), sees, cloud: cloud.into() }
    }

    fn server(url: &str, models: Vec<Model>) -> Server {
        Server {
            name: String::new(),
            url: url.into(),
            place: "here".into(),
            key: false,
            models,
            problem: String::new(),
        }
    }

    #[test]
    fn the_first_choice_sees_pictures_and_is_not_in_a_cloud() {
        let ollama = server(
            "http://127.0.0.1:11434",
            vec![
                model("big:cloud", Some(true), "ollama.com"),
                model("words:4b", Some(false), ""),
                model("some-vl", Some(true), ""),
            ],
        );
        let mut settings = AssistantSettings::default();
        assert!(!choose(&mut settings, &[server("a", vec![model("words", Some(false), "")])]));
        assert!(choose(&mut settings, &[server("a", vec![]), ollama.clone()]));
        assert_eq!((settings.model.as_str(), settings.translator.as_str()), ("some-vl", ""));
        assert_eq!(settings.server, ollama.url);

        let mut with_known = ollama;
        with_known
            .models
            .extend([model("qwen3.5:9b", Some(true), ""), model("qwen3.6:35b-a3b", Some(true), "")]);
        assert_eq!(with_known.advice(), Some(("qwen3.5:9b".into(), "qwen3.6:35b-a3b".into())));
        // What was chosen stays.
        assert!(choose(&mut settings, &[with_known]));
        assert_eq!(settings.model, "some-vl");
    }

    #[test]
    fn a_service_in_the_internet_is_never_the_first_choice() {
        let mut plan = server(CHATGPT, vec![model("gpt-a", None, ""), model("gpt-b", None, "")]);
        plan.place = "internet".into();
        let mut settings = AssistantSettings { reach: "internet".into(), ..Default::default() };
        assert!(!choose(&mut settings, &[plan.clone()]));
        assert_eq!(plan.advice(), Some(("gpt-a".into(), NO_TRANSLATOR.into())));
        // Allowed no more: it is forgotten.
        (settings.server, settings.model, settings.place) = (plan.url.clone(), "x".into(), "internet".into());
        settings.forget_the_far_one();
        assert_eq!(settings.model, "x");
        settings.reach = "network".into();
        settings.forget_the_far_one();
        assert_eq!((settings.model.as_str(), settings.server.as_str()), ("", ""));
        // Without a word: only this computer.
        assert!(AssistantSettings::default().told("hu").contains(&("farthest", "here".into())));
    }

    #[test]
    fn two_lists_become_one() {
        let with = |url: &str, problem: &str, name: &str| Server {
            problem: problem.into(),
            name: name.into(),
            ..server(url, Vec::new())
        };
        // The one for this computer may not reach the address that was typed; both know the other one.
        let near =
            vec![with("a", "", "near"), with("https://x", "not allowed: outside of this computer", "near")];
        let far =
            vec![with("https://openai", "no key", "far"), with("https://x", "", "far"), with("a", "", "far")];
        let all = together(near, far);
        let seen: Vec<_> = all.iter().map(|one| (one.url.as_str(), one.name.as_str())).collect();
        assert_eq!(seen, [("a", "near"), ("https://x", "far"), ("https://openai", "far")]);
    }

    #[test]
    fn the_steps_and_their_times() {
        let mut settings =
            AssistantSettings { model: "a".into(), translator: "b".into(), ..Default::default() };
        let names = |steps: &[Step]| steps.iter().map(|s| s.key()).collect::<Vec<_>>().join(", ");
        assert_eq!(
            names(&settings.steps("hu", "describe")),
            "picture , load a, describe a, load b, translate b"
        );
        assert_eq!(names(&settings.steps("en", "describe")), "picture , load a, describe a");
        let text = names(&settings.steps("hu", "translate"));
        assert_eq!(text, "load b, translate b");
        let mut steps = settings.steps("hu", "describe");
        assert_eq!(seconds_left(&steps), None, "never done before");
        begin(&mut steps, "picture", "");
        begin(&mut steps, "load", "a");
        begin(&mut steps, "describe", "a");
        assert!(steps[0].took.is_some() && steps[1].took.is_some() && steps[2].took.is_none());
        begin(&mut steps, "load", "b");
        begin(&mut steps, "translate", "b");
        finish(&mut steps);
        (steps[2].took, steps[4].took) = (Some(8.0), Some(12.0));
        settings.remember(&steps);
        assert_eq!(settings.seconds.keys().cloned().collect::<Vec<_>>(), ["describe a", "translate b"]);
        assert_eq!(seconds_left(&settings.steps("hu", "describe")), Some(20.0));
        settings.translator = NO_TRANSLATOR.into();
        assert_eq!(settings.steps("hu", "describe").len(), 3);
        // One model for both.
        settings.translator = String::new();
        let told = settings.told("hu");
        assert!(told.contains(&("translator", "a".into())) && told.contains(&("farthest", "here".into())));
    }

    #[test]
    fn names_for_files() {
        let old = std::path::Path::new("/a/IMG_1234.JPG");
        assert_eq!(
            file_name_of("Köd a tó: reggel?", "2024-08-17 06:42:10", old),
            "2024-08-17 Köd a tó reggel.JPG"
        );
        assert_eq!(file_name_of(" ../x\ty. ", "", old), "x y.JPG");
        assert_eq!(file_name_of("2024-08-17 tó", "2024-08-17 06:42:10", old), "2024-08-17 tó.JPG");
        assert_eq!(file_name_of(&"ő".repeat(200), "nonsense", std::path::Path::new("x")).chars().count(), 80);
    }

    #[test]
    fn typed_addresses() {
        assert_eq!(address(" 192.168.1.20:11434/ "), "http://192.168.1.20:11434");
        assert_eq!(address("http://box:1234/v1"), "http://box:1234/v1");
        assert_eq!((kind_of("http://box:1234/v1"), kind_of("http://box:11434")), ("openai", "ollama"));
        assert_eq!((kind_of(CHATGPT), is_known(CHATGPT)), ("responses", true));
        assert!(is_known("") && is_known("http://127.0.0.1:1234/v1") && !is_known("http://box"));
    }

    #[test]
    fn what_the_user_wrote_stays() {
        let written =
            Written { title: "T".into(), description: "D".into(), tags: vec!["lake".into(), "Fog".into()] };
        let old = Notes { title: "Mine".into(), tags: vec!["fog".into()], ..Default::default() };
        let (new, other) = written.beside(&old);
        assert_eq!((new.title.as_str(), new.description.as_str()), ("Mine", "D"));
        assert_eq!(other, ["T".to_string(), String::new()]);
        assert_eq!(new.tags, ["fog", "AI/lake"]);
    }
}
