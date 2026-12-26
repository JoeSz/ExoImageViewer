// Texts about a picture from a language model: a plugin of the kind "program" (docs/plugins.md). It talks to a server with a
// model (Ollama, LM Studio, Lemonade; Claude, OpenAI), and never goes farther than the user has allowed (net.rs).
//
// Besides the lines that every plugin knows it says
//   "step" what model     what begins now: "picture", "load", "describe", "translate"
//   "place" where         where the server is: "here", "network"
//   "piece" text          the description as far as it is written
//   "notes" JSON          the description in English, before it is translated: it is not lost if that fails

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod describe;
mod keys;
mod net;
mod picture;
mod server;
#[path = "../../src/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod talk;

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use serde_json::json;

use describe::Wish;
use net::Place;
use server::{Kind, Model, Server, KNOWN, NO_KEY, SERVICES};
use shared_memory::SharedMemory;

/// The answer of `Talk::check` when the user has stopped it.
const STOPPED: &str = "stopped";

fn main() {
    // Read on a thread of its own, so "cancel" is seen during the work.
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            if sender.send(fields(&String::from_utf8_lossy(&line))).is_err() {
                return;
            }
        }
        // The viewer is gone: a request may still wait for its answer.
        std::process::exit(0);
    });
    let mut set: HashMap<String, String> = HashMap::new();
    while let Ok(line) = lines.recv() {
        match line.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["set", name, value] => {
                set.insert(name.to_string(), value.to_string());
            }
            ["run", action, memory, width, height, channels, ..] => {
                let size = [width, height, channels].map(|number| number.parse::<u32>().unwrap_or(0));
                let work = Work { set: &set, lines: &lines, been: Cell::new(Place::Here) };
                let result = match *action {
                    "servers" => Ok(work.servers()),
                    "key" => keys::write(work.get("server"), work.get("key").trim()).map(|()| String::new()),
                    "describe" => work.describe(memory, size),
                    "question" => work.question(memory, size),
                    "name" => work.name(memory, size),
                    "translate-text" => work.translate_text(),
                    _ => Err("unknown action".into()),
                };
                match result {
                    Ok(text) => {
                        say(&["text", &text]);
                        say(&["done"]);
                    }
                    Err(why) if why == STOPPED => say(&["cancelled"]),
                    Err(why) => say(&["failed", &why]),
                }
            }
            _ => {}
        }
    }
}

struct Work<'a> {
    set: &'a HashMap<String, String>,
    lines: &'a Receiver<Vec<String>>,
    /// The farthest place that has got something so far.
    been: Cell<Place>,
}

impl Work<'_> {
    fn get(&self, name: &str) -> &str {
        self.set.get(name).map(String::as_str).unwrap_or_default()
    }

    /// How far it may go. (Without a word: only this computer.)
    fn farthest(&self) -> Place {
        match self.get("farthest") {
            "network" => Place::Network,
            "internet" => Place::Internet,
            _ => Place::Here,
        }
    }

    /// An error if the user has stopped it.
    fn check(&self) -> Result<(), String> {
        match self.lines.try_recv() {
            Ok(line) if line.first().is_some_and(|word| word == "cancel") => Err(STOPPED.into()),
            Err(TryRecvError::Disconnected) => Err(STOPPED.into()),
            _ => Ok(()),
        }
    }

    /// Which servers run, and what their models can do.
    fn servers(&self) -> String {
        let own = self.get("server").to_string();
        let services: &[_] = if self.farthest() == Place::Internet { &SERVICES } else { &[] };
        let mut all: Vec<(String, String, Kind)> = KNOWN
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
        json!(found).to_string()
    }

    /// The picture as a file for the model, and how many pixels it has.
    fn picture(&self, memory: &str, [width, height, channels]: [u32; 3]) -> Result<(Vec<u8>, usize), String> {
        say(&["step", "picture", ""]);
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
        say(&["place", self.been.get().name()]);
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

    fn describe(&self, memory: &str, size: [u32; 3]) -> Result<String, String> {
        let (file, pixels) = self.picture(memory, size)?;
        let (server, models) = self.server()?;
        let eyes = self.model(&server, &models, self.get("model"))?;
        let (first, words) = self.languages();
        let wish = Wish { pixels, language: first, prompt: self.get("prompt") };
        let mut notes =
            self.watched("describe", eyes, |tell| describe::describe(&server, eyes, &file, &wish, tell))?;
        if let Some(words) = words {
            say(&["notes", &notes.json().to_string()]);
            let (words, language) = (self.model(&server, &models, words)?, self.get("language"));
            notes = self.watched("translate", words, |tell| {
                describe::translate(&server, words, &notes, language, tell)
            })?;
        }
        Ok(notes.json().to_string())
    }

    fn question(&self, memory: &str, size: [u32; 3]) -> Result<String, String> {
        let question = self.get("question");
        self.about_picture("answer", memory, size, |server, model, picture, language, tell| {
            talk::answer(server, model, picture, question, language, tell)
        })
    }

    fn name(&self, memory: &str, size: [u32; 3]) -> Result<String, String> {
        self.about_picture("name", memory, size, talk::name)
    }

    /// Plain text about the picture, translated if there is a translator.
    fn about_picture(
        &self,
        what: &str,
        memory: &str,
        size: [u32; 3],
        ask: impl FnOnce(&Server, &Model, (&[u8], usize), &str, describe::Tell) -> Result<String, String>,
    ) -> Result<String, String> {
        let (file, pixels) = self.picture(memory, size)?;
        let (server, models) = self.server()?;
        let eyes = self.model(&server, &models, self.get("model"))?;
        let (first, words) = self.languages();
        let text = self.watched(what, eyes, |tell| ask(&server, eyes, (&file, pixels), first, tell))?;
        let Some(words) = words else { return Ok(text) };
        say(&["notes", &text]);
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

    /// Tells the viewer how one request goes on.
    fn watched<T>(
        &self,
        what: &str,
        model: &Model,
        work: impl FnOnce(describe::Tell) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut loaded = false;
        let mut told = Instant::now();
        say(&["step", "load", &model.name]);
        work(&mut |text| {
            if !loaded {
                loaded = true;
                say(&["step", what, &model.name]);
            }
            // Not more often than it can be read.
            if told.elapsed() > Duration::from_millis(120) {
                told = Instant::now();
                say(&["piece", text]);
            }
            self.check()
        })
    }
}

/// Asked for its key only if it is not on this computer: the store of the system may want a password.
fn server_at(kind: Kind, url: &str, farthest: Place) -> Result<Server, String> {
    let server = Server::new(kind, url, farthest)?;
    let key = if server.place == Place::Here { None } else { keys::read(url) };
    Ok(server.with_key(key))
}

fn kind_of(name: &str) -> Kind {
    match name {
        "openai" => Kind::OpenAi,
        "claude" => Kind::Claude,
        _ => Kind::Ollama,
    }
}

fn say(fields: &[&str]) {
    let escaped =
        |field: &&str| field.replace('\\', "\\\\").replace('\t', "\\t").replace(['\n', '\r'], "\\n");
    let line = fields.iter().map(escaped).collect::<Vec<_>>().join("\t") + "\n";
    let mut out = std::io::stdout().lock();
    if out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err() {
        // The viewer is gone.
        std::process::exit(0);
    }
}

fn fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut signs = line.trim_end_matches('\r').chars();
    while let Some(sign) = signs.next() {
        let sign = match sign {
            '\t' => {
                fields.push(String::new());
                continue;
            }
            '\\' => match signs.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some(other) => other,
                None => break,
            },
            sign => sign,
        };
        if let Some(field) = fields.last_mut() {
            field.push(sign);
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_was_sent_away_does_not_come_back() {
        let (set, (_sender, lines)) = (HashMap::new(), channel());
        let work = Work { set: &set, lines: &lines, been: Cell::new(Place::Here) };
        let server = Server::new(Kind::Ollama, "http://127.0.0.1:9", Place::Here).unwrap();
        let model = |name: &str, cloud: &str| Model { cloud: cloud.into(), ..server::tests::model(name) };
        let models = [model("eyes", "ollama.com"), model("words", "")];
        work.model(&server, &models, "words").unwrap();
        assert_eq!(work.been.get(), Place::Here);
        work.model(&server, &models, "eyes").unwrap();
        work.model(&server, &models, "words").unwrap();
        assert_eq!(work.been.get(), Place::Internet);
    }
}
