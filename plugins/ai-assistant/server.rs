// The servers that run models: Ollama in its own language (only there the size of the context can be said), LM Studio, Lemonade
// and all others in that of OpenAI.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use serde_json::{json, Value};

use crate::net::{agent, place_of_server, Place, FAR};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ollama,
    OpenAi,
}

/// Name, address and language of those that are looked for.
pub const KNOWN: [(&str, &str, Kind); 3] = [
    ("Ollama", "http://127.0.0.1:11434", Kind::Ollama),
    ("LM Studio", "http://127.0.0.1:1234/v1", Kind::OpenAi),
    ("Lemonade", "http://127.0.0.1:13305/v1", Kind::OpenAi),
];

const CONNECT: Duration = Duration::from_secs(3);
/// Loading a model of 20 GB from a slow disk.
const ANSWER: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub name: String,
    /// It understands pictures; None: the server does not say.
    pub sees: Option<bool>,
    /// Where it really runs if that is somewhere else than the server.
    pub cloud: String,
}

pub struct Server {
    pub kind: Kind,
    /// Without a slash at the end.
    pub url: String,
    pub place: Place,
    farthest: Place,
}

/// What a model is asked.
pub struct Question<'a> {
    pub model: &'a Model,
    pub system: &'a str,
    pub text: &'a str,
    /// A JPEG file.
    pub picture: Option<&'a [u8]>,
    /// The form of the answer (JSON schema); it has this name.
    pub schema: Value,
    pub temperature: f64,
    /// Tokens: all together, and those of the answer.
    pub context: usize,
    pub answer: usize,
}

impl Server {
    /// `farthest`: farther servers, and models in a cloud, are refused.
    pub fn new(kind: Kind, url: &str, farthest: Place) -> Result<Server, String> {
        let url = url.trim().trim_end_matches('/').to_string();
        let place = place_of_server(&url).ok_or_else(|| format!("unknown address: {url}"))?;
        if place > farthest {
            return Err(FAR.into());
        }
        Ok(Server { kind, url, place, farthest })
    }

    fn agent(&self, answer: Duration) -> ureq::Agent {
        agent(self.farthest, CONNECT, answer)
    }

    fn get(&self, url: &str) -> Result<Value, String> {
        let answer = self.agent(Duration::from_secs(10)).get(url).call().map_err(|err| err.to_string())?;
        read(answer)
    }

    fn post(
        &self,
        url: &str,
        body: &Value,
        wait: Duration,
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let request = self.agent(wait).post(url).header("Content-Type", "application/json");
        request.send(body.to_string()).map_err(|err| err.to_string())
    }

    pub fn models(&self) -> Result<Vec<Model>, String> {
        match self.kind {
            Kind::Ollama => {
                let list = self.get(&format!("{}/api/tags", self.url))?;
                let all = list["models"].as_array().cloned().unwrap_or_default();
                Ok(all.iter().filter_map(|model| self.ollama_model(model)).collect())
            }
            Kind::OpenAi => {
                let list = self.get(&format!("{}/models", self.url))?;
                // LM Studio says only in its own language what a model can do.
                let root = self.url.trim_end_matches("/v1").trim_end_matches("/api");
                let own = self.get(&format!("{root}/api/v0/models")).unwrap_or_default();
                let all = list["data"].as_array().cloned().unwrap_or_default();
                Ok(all.iter().filter_map(|model| openai_model(model, &own)).collect())
            }
        }
    }

    /// Older versions do not say in the list what a model can do.
    fn ollama_model(&self, listed: &Value) -> Option<Model> {
        let name = listed["name"].as_str()?.to_string();
        let asked;
        let mut about = listed;
        if !listed["capabilities"].is_array() {
            let url = format!("{}/api/show", self.url);
            let answer = self.post(&url, &json!({ "model": name }), Duration::from_secs(10));
            asked = answer.and_then(read).unwrap_or_default();
            about = &asked;
        }
        let can = |what: &str| {
            let all = about["capabilities"].as_array()?;
            Some(all.iter().any(|one| one == what))
        };
        let cloud = [&listed["remote_host"], &about["remote_host"]].into_iter().find_map(Value::as_str);
        // (The name says it, too: better too careful.)
        let named = name.ends_with(":cloud") || name.ends_with("-cloud");
        let cloud =
            cloud.filter(|host| !host.is_empty()).or(named.then_some("ollama.com")).unwrap_or_default();
        Some(Model { sees: can("vision"), cloud: cloud.to_string(), name })
    }

    /// Asks, and gives every piece of the answer as it comes; the first one means that the model is there.
    pub fn ask(
        &self,
        question: &Question,
        piece: &mut dyn FnMut(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        if !question.model.cloud.is_empty() && self.farthest < Place::Internet {
            return Err(FAR.into());
        }
        let (url, body) = match self.kind {
            Kind::Ollama => (format!("{}/api/chat", self.url), ollama_question(question)),
            Kind::OpenAi => (format!("{}/chat/completions", self.url), openai_question(question)),
        };
        let answer = self.post(&url, &body, ANSWER)?;
        if !answer.status().is_success() {
            return Err(read(answer).err().unwrap_or_default());
        }
        let mut complete = false;
        for line in BufReader::new(answer.into_body().into_reader()).lines() {
            let line = line.map_err(|err| err.to_string())?;
            let line = line.trim();
            let line = line.strip_prefix("data:").map_or(line, str::trim);
            if line == "[DONE]" {
                complete = true;
                break;
            }
            // (Empty lines, and signs of life such as ": waiting".)
            let Ok(said) = serde_json::from_str::<Value>(line) else { continue };
            if let Some(why) = error_of(&said) {
                return Err(why);
            }
            let choice = &said["choices"][0];
            let text = said["message"]["content"].as_str().or(choice["delta"]["content"].as_str());
            piece(text.unwrap_or_default())?;
            let reason = said["done_reason"].as_str().or(choice["finish_reason"].as_str());
            if reason == Some("length") {
                return Err(TOO_LONG.into());
            }
            if said["done"] == true || reason.is_some() {
                complete = true;
                break;
            }
        }
        if complete {
            Ok(())
        } else {
            Err("the server ended without an answer".into())
        }
    }
}

/// The room for the answer was used up.
pub const TOO_LONG: &str = "the answer became too long";

fn error_of(said: &Value) -> Option<String> {
    let error = said.get("error")?;
    let text = error["message"].as_str().or(error.as_str())?;
    Some(text.chars().take(300).collect())
}

/// The whole answer; for an error what the server says about it.
fn read(answer: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
    let status = answer.status();
    let text = answer.into_body().read_to_string().map_err(|err| err.to_string())?;
    let said: Value = serde_json::from_str(&text).unwrap_or_default();
    if status.is_success() {
        return Ok(said);
    }
    Err(error_of(&said).unwrap_or_else(|| format!("HTTP {}", status.as_u16())))
}

fn openai_model(listed: &Value, lm_studio: &Value) -> Option<Model> {
    let name = listed["id"].as_str()?.to_string();
    let own = lm_studio["data"].as_array().into_iter().flatten().find(|model| model["id"] == name.as_str());
    let kind = own.and_then(|model| model["type"].as_str());
    let labels = listed["labels"].as_array();
    let labelled = |what: &str| labels.map(|all| all.iter().any(|label| label == what));
    // Models that give no text (LM Studio "embeddings"; Lemonade "image", "tts" ...).
    let other = labels.is_some_and(|all| {
        let not_text =
            ["embeddings", "embedding", "reranking", "image", "tts", "transcription", "video", "3d"];
        !all.iter().any(|label| label == "chat")
            && all.iter().filter_map(Value::as_str).any(|label| not_text.contains(&label))
    });
    if other || kind == Some("embeddings") {
        return None;
    }
    Some(Model {
        sees: kind.map(|kind| kind == "vlm").or(labelled("vision")),
        cloud: listed["cloud_provider"].as_str().unwrap_or_default().to_string(),
        name,
    })
}

fn encoded(picture: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(picture)
}

fn ollama_question(question: &Question) -> Value {
    let mut user = json!({ "role": "user", "content": question.text });
    if let Some(picture) = question.picture {
        user["images"] = json!([encoded(picture)]);
    }
    let mut messages = vec![user];
    if !question.system.is_empty() {
        messages.insert(0, json!({ "role": "system", "content": question.system }));
    }
    json!({
        "model": question.model.name,
        "stream": true,
        // (Otherwise the room for the answer goes into thinking. Always said: not every model tells that it thinks.)
        "think": false,
        "keep_alive": "5m",
        "format": question.schema,
        "options": {
            "temperature": question.temperature,
            "num_ctx": question.context,
            "num_predict": question.answer,
        },
        "messages": messages,
    })
}

fn openai_question(question: &Question) -> Value {
    let mut content = vec![json!({ "type": "text", "text": question.text })];
    if let Some(picture) = question.picture {
        let url = format!("data:image/jpeg;base64,{}", encoded(picture));
        content.push(json!({ "type": "image_url", "image_url": { "url": url } }));
    }
    let mut messages = vec![json!({ "role": "user", "content": content })];
    if !question.system.is_empty() {
        messages.insert(0, json!({ "role": "system", "content": question.system }));
    }
    let form = json!({ "name": "answer", "strict": true, "schema": question.schema });
    json!({
        "model": question.model.name,
        "stream": true,
        "temperature": question.temperature,
        "max_tokens": question.answer,
        "response_format": { "type": "json_schema", "json_schema": form },
        "messages": messages,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// The paths and the contents of the requests.
    type Asked = Arc<Mutex<Vec<(String, Value)>>>;

    /// A server that answers by the path, and remembers what it was asked.
    pub fn serve(answers: Vec<(&'static str, String)>) -> (String, Asked) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        std::thread::spawn(move || {
            let mut answers = answers;
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let (mut request, mut block) = (Vec::new(), [0; 65536]);
                let (head, length) = loop {
                    let count = stream.read(&mut block).unwrap();
                    request.extend_from_slice(&block[..count]);
                    if let Some(end) = request.windows(4).position(|four| four == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&request[..end]).to_string();
                        let length = head.to_lowercase().lines().find_map(|line| {
                            line.strip_prefix("content-length:")?.trim().parse::<usize>().ok()
                        });
                        break (head, end + 4 + length.unwrap_or(0));
                    }
                };
                while request.len() < length {
                    let count = stream.read(&mut block).unwrap();
                    request.extend_from_slice(&block[..count]);
                }
                let path = head.split_whitespace().nth(1).unwrap_or_default().to_string();
                let start = head.len() + 4;
                let body = serde_json::from_slice(&request[start..]).unwrap_or_default();
                seen.lock().unwrap().push((path.clone(), body));
                // The first one that fits; asked again, the next one.
                let found = answers.iter().position(|(of, _)| *of == path);
                let more = found.is_some_and(|at| answers[at + 1..].iter().any(|(of, _)| *of == path));
                let answer = match found {
                    Some(at) if more => Some(answers.remove(at).1),
                    Some(at) => Some(answers[at].1.clone()),
                    None => None,
                };
                let (status, body) =
                    answer.map_or(("404 Not Found", "{}".to_string()), |body| ("200 OK", body));
                let length = body.len();
                let head =
                    format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes()));
            }
        });
        (url, asked)
    }

    pub fn model(name: &str) -> Model {
        Model { name: name.into(), sees: Some(true), cloud: String::new() }
    }

    fn question(model: &Model) -> Question<'_> {
        Question {
            model,
            system: "be kind",
            text: "what is it?",
            picture: Some(b"jpg"),
            schema: json!({ "type": "object" }),
            temperature: 0.1,
            context: 8192,
            answer: 500,
        }
    }

    fn told(server: &Server, model: &Model) -> Result<String, String> {
        let mut all = String::new();
        server.ask(&question(model), &mut |piece| {
            all.push_str(piece);
            Ok(())
        })?;
        Ok(all)
    }

    #[test]
    fn ollama_says_what_its_models_can_do_and_where_they_run() {
        let list = json!({ "models": [
            { "name": "qwen3.5:9b", "capabilities": ["completion", "vision", "thinking"] },
            { "name": "text:4b", "capabilities": ["completion"] },
            { "name": "big:cloud", "capabilities": ["vision"], "remote_host": "https://ollama.com:443" },
            { "name": "old:1b" },
        ]});
        let show = json!({ "capabilities": ["vision"] });
        let (url, _) = serve(vec![("/api/tags", list.to_string()), ("/api/show", show.to_string())]);
        let models = Server::new(Kind::Ollama, &format!("{url}/"), Place::Here).unwrap().models().unwrap();
        let seen: Vec<_> = models.iter().map(|m| (m.name.as_str(), m.sees, m.cloud.as_str())).collect();
        assert_eq!(
            seen,
            [
                ("qwen3.5:9b", Some(true), ""),
                ("text:4b", Some(false), ""),
                ("big:cloud", Some(true), "https://ollama.com:443"),
                ("old:1b", Some(true), ""),
            ]
        );
    }

    #[test]
    fn lemonade_and_lm_studio_say_it_too() {
        let list = json!({ "data": [
            { "id": "seeing", "labels": ["chat", "vision"] },
            { "id": "far", "labels": ["chat", "vision"], "cloud_provider": "somebody" },
            { "id": "painter", "labels": ["image"] },
            { "id": "talker", "labels": ["chat"] },
        ]});
        let (url, _) = serve(vec![("/v1/models", list.to_string())]);
        let models = Server::new(Kind::OpenAi, &format!("{url}/v1"), Place::Here).unwrap().models().unwrap();
        let seen: Vec<_> = models.iter().map(|m| (m.name.as_str(), m.sees, m.cloud.as_str())).collect();
        assert_eq!(
            seen,
            [("seeing", Some(true), ""), ("far", Some(true), "somebody"), ("talker", Some(false), "")]
        );

        let own = json!({ "data": [{ "id": "a", "type": "vlm" }, { "id": "b", "type": "llm" }, { "id": "c", "type": "embeddings" }] });
        let list = json!({ "data": [{ "id": "a" }, { "id": "b" }, { "id": "c" }, { "id": "d" }] });
        let (url, _) = serve(vec![("/v1/models", list.to_string()), ("/api/v0/models", own.to_string())]);
        let models = Server::new(Kind::OpenAi, &format!("{url}/v1"), Place::Here).unwrap().models().unwrap();
        let seen: Vec<_> = models.iter().map(|m| (m.name.as_str(), m.sees)).collect();
        assert_eq!(seen, [("a", Some(true)), ("b", Some(false)), ("d", None)]);
    }

    #[test]
    fn both_languages_answer_piece_by_piece() {
        let lines = "{\"message\":{\"content\":\"Good \"}}\n{\"message\":{\"content\":\"day\"},\"done\":true,\"done_reason\":\"stop\"}\n";
        let (url, asked) = serve(vec![("/api/chat", lines.into())]);
        let server = Server::new(Kind::Ollama, &url, Place::Here).unwrap();
        assert_eq!(told(&server, &model("m")).unwrap(), "Good day");
        let (_, body) = asked.lock().unwrap()[0].clone();
        assert_eq!((&body["think"], &body["options"]["num_ctx"]), (&json!(false), &json!(8192)));
        assert_eq!(body["messages"][1]["images"][0], "anBn");

        let lines = "data: {\"choices\":[{\"delta\":{\"content\":\"Good \"}}]}\n\n: waiting\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"day\"}}]}\n\ndata: [DONE]\n\n";
        let (url, asked) = serve(vec![("/v1/chat/completions", lines.into())]);
        let server = Server::new(Kind::OpenAi, &format!("{url}/v1"), Place::Here).unwrap();
        assert_eq!(told(&server, &model("m")).unwrap(), "Good day");
        let (_, body) = asked.lock().unwrap()[0].clone();
        assert_eq!(body["messages"][1]["content"][1]["image_url"]["url"], "data:image/jpeg;base64,anBn");
    }

    #[test]
    fn what_goes_wrong_is_said() {
        let cut = "{\"message\":{\"content\":\"a\"},\"done\":true,\"done_reason\":\"length\"}\n";
        for (answer, why) in [
            (cut, TOO_LONG),
            ("{\"error\":\"model 'm' not found\"}\n", "model 'm' not found"),
            ("{\"message\":{\"content\":\"a\"}}\n", "the server ended without an answer"),
        ] {
            let (url, _) = serve(vec![("/api/chat", answer.into())]);
            let server = Server::new(Kind::Ollama, &url, Place::Here).unwrap();
            assert_eq!(told(&server, &model("m")).unwrap_err(), why);
        }
    }

    #[test]
    fn a_model_in_a_cloud_is_refused_even_behind_a_local_address() {
        let (url, asked) = serve(vec![("/api/chat", String::new())]);
        let far = Model { cloud: "https://ollama.com".into(), ..model("big:cloud") };
        let server = Server::new(Kind::Ollama, &url, Place::Network).unwrap();
        assert_eq!(told(&server, &far).unwrap_err(), FAR);
        assert!(asked.lock().unwrap().is_empty(), "nothing was sent");
        assert_eq!(
            Server::new(Kind::OpenAi, "http://203.0.113.7/v1", Place::Network).err().as_deref(),
            Some(FAR)
        );
    }
}
