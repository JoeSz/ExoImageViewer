// Answers in plain text: a question about a picture, a name for its file, the translation of a text.

use super::describe::{language, Tell};
use super::server::{Model, Question, Server};

const ANSWER: &str = "You answer questions about a picture. Say only what can be seen in it or follows from it, and say so when \
you are not sure. Never guess the names of people. Answer in {lang}, in plain sentences without any formatting, as short as the \
question allows.";

const NAME: &str = "Suggest a file name for this picture in {lang}: 3 to 6 words that name the main subject and, if it can be seen, \
the place or the event, as somebody would write it who wants to find the picture again. No date, no file ending, no punctuation, \
no quotation marks. Answer only with the name.";

const TRANSLATE: &str = "You are a professional translator into {lang}. Your goal is to accurately convey the meaning and nuances \
of the original text while adhering to {lang} grammar, vocabulary, and cultural sensitivities. Keep the line breaks; numbers, \
names and addresses stay as they are. A part that is already in {lang} stays as it is. Produce only the {lang} translation, \
without any additional explanations or commentary. Please translate the following text into {lang}:


";

/// So many characters are translated in one go: that fits into the usual context together with the answer.
const LONGEST_PIECE: usize = 3000;

pub fn answer(
    server: &Server,
    model: &Model,
    picture: (&[u8], usize),
    question: &str,
    code: &str,
    tell: Tell,
) -> Result<String, String> {
    let system = ANSWER.replace("{lang}", language(code));
    about_picture(server, model, picture, &system, question, tell)
}

pub fn name(
    server: &Server,
    model: &Model,
    picture: (&[u8], usize),
    code: &str,
    tell: Tell,
) -> Result<String, String> {
    let text = NAME.replace("{lang}", language(code));
    let name = about_picture(server, model, picture, "", &text, tell)?;
    // (Some give several, or the reason below it.)
    let first = name.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    Ok(first.trim_matches(['"', '\'', '„', '“', '”', '.', '*', '`']).to_string())
}

fn about_picture(
    server: &Server,
    model: &Model,
    (file, pixels): (&[u8], usize),
    system: &str,
    text: &str,
    tell: Tell,
) -> Result<String, String> {
    let answer = 1500;
    let context =
        (pixels / (28 * 28) + text.len() / 3 + 1000 + answer).next_multiple_of(4096).clamp(8192, 65536);
    let question = Question {
        model,
        system,
        text,
        picture: Some(file),
        schema: None,
        temperature: 0.1,
        context,
        answer,
    };
    plain(server, &question, "", tell)
}

pub fn translate(
    server: &Server,
    model: &Model,
    text: &str,
    code: &str,
    tell: Tell,
) -> Result<String, String> {
    let mut done = String::new();
    for piece in pieces(text) {
        if piece.trim().is_empty() {
            done.push_str(piece);
            continue;
        }
        let asked = TRANSLATE.replace("{lang}", language(code)) + piece.trim_end();
        let question = Question {
            model,
            system: "",
            text: &asked,
            picture: None,
            schema: None,
            temperature: 0.0,
            context: 8192,
            answer: 4000,
        };
        let new = plain(server, &question, &done, tell)?;
        done.push_str(&new);
        // The empty lines between two pieces belong to no translation.
        done.push_str(&piece[piece.trim_end().len()..]);
    }
    Ok(done)
}

/// `before`: what is there already, for showing it.
fn plain(server: &Server, question: &Question, before: &str, tell: Tell) -> Result<String, String> {
    let mut said = String::new();
    server.ask(question, &mut |piece| {
        said.push_str(piece);
        tell(&format!("{before}{}", said.trim_start()))
    })?;
    let said = said.trim();
    if said.is_empty() {
        return Err("the model has said nothing".into());
    }
    Ok(said.to_string())
}

/// Cut between paragraphs, else between lines, sentences or words; together they are the whole text.
fn pieces(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some((most, _)) = rest.char_indices().nth(LONGEST_PIECE) {
        let part = &rest[..most];
        let after = |sign: &str| part.rfind(sign).map(|at| at + sign.len()).filter(|at| *at > most / 3);
        let end = after("\n\n").or(after("\n")).or(after(". ")).or(after(" ")).unwrap_or(most);
        pieces.push(&rest[..end]);
        rest = &rest[end..];
    }
    pieces.push(rest);
    pieces
}

#[cfg(test)]
mod tests {
    use super::super::net::Place;
    use super::super::server::tests::{model, serve};
    use super::super::server::Kind;
    use super::*;
    use serde_json::json;

    fn says(text: &str) -> (&'static str, String) {
        ("/api/chat", json!({ "message": { "content": text }, "done": true }).to_string())
    }

    #[test]
    fn a_question_and_a_name() {
        let (url, asked) =
            serve(vec![says(" A heron.\n"), says("\n\"Heron at the lake.\"\nBecause of the bird.")]);
        let server = Server::new(Kind::Ollama, &url, Place::Here).unwrap();
        let picture = (&b"jpg"[..], 1000);
        let eyes = model("eyes");
        assert_eq!(answer(&server, &eyes, picture, "Mi ez?", "hu", &mut |_| Ok(())).unwrap(), "A heron.");
        assert_eq!(name(&server, &eyes, picture, "en", &mut |_| Ok(())).unwrap(), "Heron at the lake");
        let asked = asked.lock().unwrap();
        assert!(asked[0].1.get("format").is_none(), "plain text");
        assert_eq!(asked[0].1["messages"][1]["content"], "Mi ez?");
        assert!(asked[0].1["messages"][0]["content"].as_str().unwrap().contains("in Hungarian"));
    }

    #[test]
    fn a_long_text_is_translated_piece_by_piece() {
        let long = format!("{}\n\n{}", "One. ".repeat(500).trim_end(), "Two. ".repeat(300).trim_end());
        assert_eq!(pieces(&long).concat(), long);
        assert_eq!(pieces(&long).len(), 2);
        assert!(pieces(&"ő".repeat(7001)).iter().all(|piece| piece.chars().count() <= LONGEST_PIECE));
        let (url, asked) = serve(vec![says("Egy."), says("Kettő.")]);
        let server = Server::new(Kind::Ollama, &url, Place::Here).unwrap();
        let mut seen = String::new();
        let mut tell = |text: &str| {
            seen = text.to_string();
            Ok(())
        };
        assert_eq!(translate(&server, &model("words"), &long, "hu", &mut tell).unwrap(), "Egy.\n\nKettő.");
        assert_eq!(seen, "Egy.\n\nKettő.");
        assert_eq!(asked.lock().unwrap().len(), 2);
    }
}
