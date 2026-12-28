// Title, description and tags of a picture. As tried out by the owner with his script photo-describe: the model that sees the
// picture writes in English, where it is best, and another one translates that.

use serde_json::{json, Value};

use super::server::{Model, Question, Server};

/// The description is cut after so many characters; asked for are two thirds, so that a model that writes more has room.
const LONGEST: usize = 1500;
const LONGEST_TITLE: usize = 80;
const MOST_TAGS: usize = 15;

const SYSTEM: &str = "You are a careful assistant that catalogues a private family photo library. Describe only what is clearly \
visible. Be factual and neutral, and never guess the names of people. Answer only with the requested JSON object, without any \
other text.";

/// Asked if the user has written nothing else. (The settings of the viewer show it, too.)
const PROMPT: &str = include_str!("prompt.txt");

const TRANSLATE: &str = "You are a professional English to {lang} translator. Your goal is to accurately convey the meaning and \
nuances of the original English text while adhering to {lang} grammar, vocabulary, and cultural sensitivities. Translate the \
\"title\", the \"description\" and every one of the \"tags\" (short search keywords, lowercase, singular) into {lang}. Produce \
only the JSON object with these three fields, without any additional explanations or commentary. Please translate the following \
English JSON into {lang}:


";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notes {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
}

impl Notes {
    pub fn json(&self) -> Value {
        json!({ "title": self.title, "description": self.description, "tags": self.tags })
    }
}

/// The name that a model understands best.
pub fn language(code: &str) -> &str {
    match code {
        "hu" => "Hungarian",
        "de" => "German",
        _ => "English",
    }
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string" },
            "description": { "type": "string" },
            "tags": { "type": "array", "items": { "type": "string" } },
        },
        "required": ["title", "description", "tags"],
        "additionalProperties": false,
    })
}

/// How the work goes on: a piece of the description as it is written. An error stops it.
pub type Tell<'a> = &'a mut dyn FnMut(&str) -> Result<(), String>;

/// How a picture is described.
pub struct Wish<'a> {
    /// Of the picture, all together.
    pub pixels: usize,
    /// "en", "hu", "de".
    pub language: &'a str,
    /// The request in the user's own words; "": the usual one.
    pub prompt: &'a str,
}

pub fn describe(
    server: &Server,
    model: &Model,
    picture: &[u8],
    wish: &Wish,
    tell: Tell,
) -> Result<Notes, String> {
    let prompt = if wish.prompt.trim().is_empty() { PROMPT } else { wish.prompt };
    let text = prompt
        .replace("{lang}", language(wish.language))
        .replace("{length}", &(LONGEST * 2 / 3).to_string())
        .replace("{tags}", &MOST_TAGS.to_string());
    // A picture becomes about one token for 28 x 28 pixels (Qwen, Gemma); together with the request and the answer.
    let seen = wish.pixels / (28 * 28);
    let answer = 1500;
    let context = (seen + 1500 + answer).next_multiple_of(4096).clamp(8192, 65536);
    let question = Question {
        model,
        system: SYSTEM,
        text: &text,
        picture: Some(picture),
        schema: Some(schema()),
        temperature: 0.1,
        context,
        answer,
    };
    asked(server, &question, tell)
}

pub fn translate(
    server: &Server,
    model: &Model,
    notes: &Notes,
    code: &str,
    tell: Tell,
) -> Result<Notes, String> {
    let text = TRANSLATE.replace("{lang}", language(code)) + &notes.json().to_string();
    let question = Question {
        model,
        system: "",
        text: &text,
        picture: None,
        schema: Some(schema()),
        temperature: 0.0,
        context: 8192,
        answer: 2000,
    };
    asked(server, &question, tell)
}

fn asked(server: &Server, question: &Question, tell: Tell) -> Result<Notes, String> {
    let mut said = String::new();
    server.ask(question, &mut |piece| {
        said.push_str(piece);
        tell(&written_so_far(&said))
    })?;
    read(&said).ok_or_else(|| "the answer has no title, description or tags".into())
}

/// The answer as a whole; some models write something around it.
fn read(said: &str) -> Option<Notes> {
    let start = said.find('{')?;
    let end = said.rfind('}').filter(|end| *end > start)?;
    let answer: Value = serde_json::from_str(&said[start..=end]).ok()?;
    let text = |name: &str| answer[name].as_str().map(str::trim).unwrap_or_default().to_string();
    let mut tags: Vec<String> = Vec::new();
    for tag in answer["tags"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        // (No levels and no lists: these signs have a meaning in the fields of a photo.)
        let tag = tag.replace(['/', '|', ',', ';', '\n'], " ").trim().trim_start_matches('#').to_lowercase();
        if !tag.is_empty() && tag.chars().count() <= 40 && !tags.contains(&tag) && tags.len() < MOST_TAGS {
            tags.push(tag);
        }
    }
    let title = shortened(text("title").trim_end_matches('.'), LONGEST_TITLE);
    let notes = Notes { title, description: shortened(&text("description"), LONGEST), tags };
    (notes != Notes::default()).then_some(notes)
}

/// Cut after the last whole sentence, or word.
fn shortened(text: &str, most: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(most) else { return text.to_string() };
    let part = &text[..end];
    let sentence = part.rfind(['.', '!', '?']).filter(|at| *at > end / 2);
    match (sentence, part.rfind(' ')) {
        (Some(at), _) => part[..=at].to_string(),
        (None, Some(at)) => format!("{}…", &part[..at]),
        (None, None) => part.to_string(),
    }
}

/// The description in an answer that is not complete yet.
fn written_so_far(said: &str) -> String {
    let Some(start) = said.find("\"description\"") else { return String::new() };
    let rest = &said[start + "\"description\"".len()..];
    let Some(open) = rest.find('"') else { return String::new() };
    let mut text = String::new();
    let mut signs = rest[open + 1..].chars();
    while let Some(sign) = signs.next() {
        match sign {
            '"' => break,
            '\\' => match signs.next() {
                Some('n' | 't' | 'r') => text.push(' '),
                Some('u') => {
                    let code: String = signs.by_ref().take(4).collect();
                    text.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                Some(other) => text.push(other),
                None => break,
            },
            sign => text.push(sign),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::super::net::Place;
    use super::super::server::tests::{model, serve};
    use super::super::server::Kind;
    use super::*;

    /// Answers of Ollama in two pieces.
    fn answer(text: &str) -> String {
        let half = text.char_indices().nth(text.chars().count() / 2).unwrap().0;
        let line = |text: &str, done: bool| {
            json!({ "message": { "content": text }, "done": done }).to_string() + "\n"
        };
        line(&text[..half], false) + &line(&text[half..], true)
    }

    #[test]
    fn described_in_english_then_translated() {
        let english = r##"{"title":"Lake at dawn.","description":"Fog lies over the lake.","tags":["Lake","fog","lake","#boat"]}"##;
        let hungarian =
            r#"{"title":"Tó hajnalban","description":"Köd ül a tó fölött.","tags":["tó","köd","csónak"]}"#;
        let (url, asked) = serve(vec![("/api/chat", answer(english)), ("/api/chat", answer(hungarian))]);
        let server = Server::new(Kind::Ollama, &url, Place::Here).unwrap();
        let mut seen = Vec::new();
        let mut tell = |text: &str| {
            seen.push(text.to_string());
            Ok(())
        };
        let wish = Wish { pixels: 2048 * 2048, language: "en", prompt: "" };
        let notes = describe(&server, &model("eyes"), b"jpg", &wish, &mut tell).unwrap();
        assert_eq!((notes.title.as_str(), notes.tags.join(" ")), ("Lake at dawn", "lake fog boat".into()));
        let new = translate(&server, &model("words"), &notes, "hu", &mut tell).unwrap();
        assert_eq!((new.title.as_str(), new.tags.join(" ")), ("Tó hajnalban", "tó köd csónak".into()));
        assert!(seen.contains(&"Fog lies over the lake.".to_string()), "{seen:?}");
        let own = Wish { prompt: "In {lang}, please.", ..wish };
        describe(&server, &model("eyes"), b"jpg", &own, &mut |_| Ok(())).unwrap();
        let asked = asked.lock().unwrap();
        assert_eq!(asked[2].1["messages"][1]["content"], "In English, please.");
        // 2048 pixels x 2048 are 5350 tokens: more than the usual context.
        assert_eq!(
            (&asked[0].1["options"]["num_ctx"], &asked[0].1["model"]),
            (&json!(12288), &json!("eyes"))
        );
        let text = asked[1].1["messages"][0]["content"].as_str().unwrap();
        assert!(text.contains("into Hungarian") && text.contains("Fog lies over"), "{text}");
        assert!(asked[1].1["messages"][0].get("images").is_none(), "the picture is not needed for that");
    }

    #[test]
    fn answers_are_read_and_cleaned() {
        let around = "Sure! ```json\n{\"title\":\"A\",\"description\":\"\",\"tags\":[]}\n```";
        assert_eq!(read(around).unwrap().title, "A");
        assert_eq!(read("no answer"), None);
        assert_eq!(read("{\"title\":\"\",\"description\":\"\",\"tags\":[]}"), None);
        let tags = read("{\"tags\":[\"a/b\",\"c, d\",\"  \"]}").unwrap().tags;
        assert_eq!(tags, ["a b", "c  d"]);
        assert_eq!(shortened("One two. Three four", 12), "One two.");
        assert_eq!(shortened("őőő űűű ééé", 9), "őőő űűű…");
    }

    #[test]
    fn what_is_written_is_seen_at_once() {
        for (said, text) in [
            ("{\"title\":\"A\"", ""),
            ("{\"title\":\"A\",\"description\": \"Fog o", "Fog o"),
            ("{\"description\":\"a \\\"b\\\" \\u00e1\\n", "a \"b\" á "),
            ("{\"description\":\"done\",\"tags\":[\"x", "done"),
            ("{\"description\":\"a\\", "a"),
        ] {
            assert_eq!(written_so_far(said), text, "{said}");
        }
    }
}
