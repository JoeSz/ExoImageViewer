// The work on one order of the viewer. Two plugins do it: "ai-assistant" with the models on this computer and in the own network,
// and "cloud-services" with those in the internet. What each of them may reach stands in its own module `limits`.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::describe::{self, Wish};
use super::document::{self, Task};
use super::limits::{key_for, LOOKED_FOR, MOST, SERVICES};
use super::messages::{say, ActionNews, ActionOrder, Shared};
use super::net::{self, Place};
use super::server::{Kind, Model, Server, NO_KEY};
use super::shared_memory::SharedMemory;
use super::{picture, talk};

/// The answer of `Work::check` when the user has stopped it.
const STOPPED: &str = "stopped";

/// Does it, and says what came out.
pub fn run(
    action: &str,
    picture: Option<&Shared>,
    settings: &BTreeMap<String, String>,
    orders: &Receiver<ActionOrder>,
) {
    let work = Work { set: settings, orders, been: Cell::new(Place::Here) };
    let result = match action {
        "servers" => Ok(work.servers()),
        "describe" => work.describe(picture),
        "question" => work.question(picture).map(Value::from),
        "name" => work.name(picture).map(Value::from),
        "translate-text" => work.translate_text().map(Value::from),
        "document" => work.document().map(Value::from),
        _ => Err("unknown action".into()),
    };
    match result {
        Ok(result) => {
            say(&match result {
                Value::String(text) => ActionNews::Text { text },
                data => ActionNews::Data { data },
            });
            say(&ActionNews::Done);
        }
        Err(why) if why == STOPPED => say(&ActionNews::Cancelled),
        Err(reason) => say(&ActionNews::Failed { reason, gigabytes: None }),
    }
}

/// The next step, and the model that does it.
fn begins(step: &str, model: &str) {
    say(&json!({ "type": "step", "step": step, "model": model }));
}

struct Work<'a> {
    set: &'a BTreeMap<String, String>,
    orders: &'a Receiver<ActionOrder>,
    /// The farthest place that has got something so far.
    been: Cell<Place>,
}

impl Work<'_> {
    fn get(&self, name: &str) -> &str {
        self.set.get(name).map(String::as_str).unwrap_or_default()
    }

    /// How far it may go: as the user has allowed, and never farther than this plugin can. (Without a word: only this computer.)
    fn farthest(&self) -> Place {
        let allowed = match self.get("farthest") {
            "network" => Place::Network,
            "internet" => Place::Internet,
            _ => Place::Here,
        };
        allowed.min(MOST)
    }

    /// An error if the user has stopped it.
    fn check(&self) -> Result<(), String> {
        match self.orders.try_recv() {
            Ok(ActionOrder::Cancel) => Err(STOPPED.into()),
            Err(TryRecvError::Disconnected) => Err(STOPPED.into()),
            _ => Ok(()),
        }
    }

    /// Which servers run, and what their models can do.
    fn servers(&self) -> Value {
        let own = self.get("server").to_string();
        let services: &[_] = if self.farthest() == Place::Internet { SERVICES } else { &[] };
        let mut all: Vec<(String, String, Kind)> = LOOKED_FOR
            .iter()
            .chain(services)
            .map(|(name, url, kind)| (name.to_string(), url.to_string(), *kind))
            .collect();
        if !own.is_empty() && !all.iter().any(|(_, url, _)| *url == own) {
            all.push((String::new(), own, kind_of(self.get("kind"))));
        }
        let farthest = self.farthest();
        let look = |(name, url, kind): &(String, String, Kind)| {
            let place = net::place_of_server(url).map_or("unknown", Place::name);
            let server = server_at(*kind, url, farthest);
            let has_key = server.as_ref().is_ok_and(|server| server.has_key());
            let service = services.iter().any(|(_, of, _)| of == url);
            let found = server.and_then(|server| {
                if service && !has_key {
                    return Err(NO_KEY.into());
                }
                server.models()
            });
            let (models, problem) = match found {
                Ok(models) => (models, String::new()),
                Err(why) => (Vec::new(), why),
            };
            let models: Vec<_> = models
                .iter()
                .map(|model| json!({ "name": model.name, "sees": model.sees, "cloud": model.cloud }))
                .collect();
            json!({ "name": name, "url": url, "place": place, "key": has_key, "models": models, "problem": problem })
        };
        // All at the same time: one that does not run may let us wait.
        let found: Vec<_> = std::thread::scope(|scope| {
            let started: Vec<_> = all.iter().map(|server| scope.spawn(move || look(server))).collect();
            started.into_iter().filter_map(|thread| thread.join().ok()).collect()
        });
        json!(found)
    }

    /// The picture as a file for the model, and how many pixels it has.
    fn picture(&self, picture: Option<&Shared>) -> Result<(Vec<u8>, usize), String> {
        let Shared { memory, width, height, channels } = picture.ok_or("no picture")?;
        let (width, height, channels) = (*width, *height, *channels);
        begins("picture", "");
        let length =
            (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(channels as usize));
        let length = length.filter(|_| matches!(channels, 3 | 4)).ok_or("the size of the picture")?;
        let given = SharedMemory::open(memory, length).map_err(|err| err.to_string())?;
        let side = self.get("side").parse().unwrap_or(2048);
        // SAFETY: the viewer writes there before "run" and never after it.
        let bytes = unsafe { given.bytes(0, length) };
        let file = picture::file_of(bytes, width, height, channels as usize, side)?;
        self.check()?;
        Ok(file)
    }

    /// The server, and the models that it has now. (Asked anew every time: a model of this name could be one in a cloud by now.)
    fn server(&self) -> Result<(Server, Vec<Model>), String> {
        let server = server_at(kind_of(self.get("kind")), self.get("server"), self.farthest())?;
        let models = server.models().map_err(|why| format!("no answer: {why}"))?;
        Ok((server, models))
    }

    /// Finds a model and tells where it runs. (A server on this computer may pass it on.)
    fn model<'a>(&self, server: &Server, models: &'a [Model], name: &str) -> Result<&'a Model, String> {
        let found = models.iter().find(|model| model.name == name);
        let model = found.ok_or_else(|| format!("model not found: {name}"))?;
        let place = if model.cloud.is_empty() { server.place } else { Place::Internet };
        // (A translator on this computer does not bring the picture back.)
        self.been.set(self.been.get().max(place));
        say(&json!({ "type": "place", "place": self.been.get().name() }));
        Ok(model)
    }

    /// The language in which the first model writes, and the translator if one is needed. (Without one the first model writes in
    /// the language itself.)
    fn languages(&self) -> (&str, Option<&str>) {
        let (language, words) = (self.get("language"), self.get("translator"));
        if words.is_empty() || language == "en" {
            (language, None)
        } else {
            ("en", Some(words))
        }
    }

    fn describe(&self, picture: Option<&Shared>) -> Result<Value, String> {
        let (file, pixels) = self.picture(picture)?;
        let (server, models) = self.server()?;
        let eyes = self.model(&server, &models, self.get("model"))?;
        let (first, words) = self.languages();
        let wish = Wish { pixels, language: first, prompt: self.get("prompt") };
        let mut notes =
            self.watched("describe", eyes, |tell| describe::describe(&server, eyes, &file, &wish, tell))?;
        if let Some(words) = words {
            say(&json!({ "type": "notes", "notes": notes.json() }));
            let (words, language) = (self.model(&server, &models, words)?, self.get("language"));
            notes = self.watched("translate", words, |tell| {
                describe::translate(&server, words, &notes, language, tell)
            })?;
        }
        Ok(notes.json())
    }

    fn question(&self, picture: Option<&Shared>) -> Result<String, String> {
        let question = self.get("question");
        self.about_picture("answer", picture, |server, model, picture, language, tell| {
            talk::answer(server, model, picture, question, language, tell)
        })
    }

    fn name(&self, picture: Option<&Shared>) -> Result<String, String> {
        self.about_picture("name", picture, talk::name)
    }

    /// Plain text about the picture, translated if there is a translator.
    fn about_picture(
        &self,
        what: &str,
        picture: Option<&Shared>,
        ask: impl FnOnce(&Server, &Model, (&[u8], usize), &str, describe::Tell) -> Result<String, String>,
    ) -> Result<String, String> {
        let (file, pixels) = self.picture(picture)?;
        let (server, models) = self.server()?;
        let eyes = self.model(&server, &models, self.get("model"))?;
        let (first, words) = self.languages();
        let text = self.watched(what, eyes, |tell| ask(&server, eyes, (&file, pixels), first, tell))?;
        let Some(words) = words else { return Ok(text) };
        say(&json!({ "type": "notes", "notes": text }));
        let words = self.model(&server, &models, words)?;
        self.watched("translate", words, |tell| {
            talk::translate(&server, words, &text, self.get("language"), tell)
        })
    }

    fn translate_text(&self) -> Result<String, String> {
        let (server, models) = self.server()?;
        let words =
            if self.get("translator").is_empty() { self.get("model") } else { self.get("translator") };
        let words = self.model(&server, &models, words)?;
        let (text, language) = (self.get("text"), self.get("language"));
        self.watched("translate", words, |tell| talk::translate(&server, words, text, language, tell))
    }

    /// A document, as the text of its pages. The one that is good with words reads it, and writes in the language itself.
    fn document(&self) -> Result<String, String> {
        let pages: Vec<document::Page> =
            serde_json::from_str(self.get("pages")).map_err(|_| "the pages of the document")?;
        let question = self.get("question");
        let task = match self.get("task") {
            "summary" => Task::Summary,
            "question" => Task::Question(question),
            "table" => Task::Table(question),
            _ => return Err("unknown task".into()),
        };
        let (server, models) = self.server()?;
        let words =
            if self.get("translator").is_empty() { self.get("model") } else { self.get("translator") };
        let words = self.model(&server, &models, words)?;
        self.watched("document", words, |tell| {
            let mut step = |part, of| say(&json!({ "type": "part", "part": part, "of": of }));
            document::read(&server, words, &pages, task, self.get("language"), &mut step, tell)
        })
    }

    /// Tells the viewer how one request goes on.
    fn watched<T>(
        &self,
        what: &str,
        model: &Model,
        work: impl FnOnce(describe::Tell) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut loaded = false;
        let mut told = Instant::now();
        begins("load", &model.name);
        work(&mut |text| {
            if !loaded {
                loaded = true;
                begins(what, &model.name);
            }
            // Not more often than it can be read.
            if told.elapsed() > Duration::from_millis(120) {
                told = Instant::now();
                say(&json!({ "type": "piece", "text": text }));
            }
            self.check()
        })
    }
}

/// Asked for its key only if it is not on this computer: the store of the system may want a password.
fn server_at(kind: Kind, url: &str, farthest: Place) -> Result<Server, String> {
    let server = Server::new(kind, url, farthest)?;
    let key = if server.place == Place::Here { None } else { key_for(url)? };
    Ok(server.with_key(key))
}

fn kind_of(name: &str) -> Kind {
    match name {
        "openai" => Kind::OpenAi,
        "responses" => Kind::Responses,
        _ => Kind::Ollama,
    }
}
