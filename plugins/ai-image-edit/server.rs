//! The programs with a model that draws: Lemonade, the server of stable-diffusion.cpp, and all others that speak like OpenAI
//! (`/v1/images/edits`: a form with the picture, the mask and the text; the answer is a picture in base64). ComfyUI works in
//! another way (comfy.rs), and is known by its answer to `/system_stats`.

use std::io::Cursor;
use std::time::Duration;

use base64::prelude::{Engine, BASE64_STANDARD};
use image::{ImageFormat, RgbImage};
use serde_json::{json, Value};

use crate::comfy;
use crate::net::{agent, place_of_server, Place, FAR, OPEN};
use crate::part::{mask_file, Piece};

/// Those that are looked for on this computer.
pub const KNOWN: [(&str, &str); 3] = [
    ("Lemonade", "http://127.0.0.1:13305/v1"),
    ("stable-diffusion.cpp", "http://127.0.0.1:8368/v1"),
    ("ComfyUI", "http://127.0.0.1:8188"),
];
/// A service in the internet: only asked if the user has allowed that, and has given a key.
pub const SERVICE: (&str, &str) = ("OpenAI", "https://api.openai.com/v1");

const CONNECT: Duration = Duration::from_secs(3);
/// Loading the model from a slow disk, then drawing without a graphics card.
const ANSWER: Duration = Duration::from_secs(1800);
/// The largest answer that is read.
const LONGEST: u64 = 200 << 20;
/// For short questions, and for stopping.
const SOON: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct Server {
    /// Without a slash at the end.
    pub url: String,
    pub place: Place,
    farthest: Place,
    key: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub name: String,
    /// The server says that it can change pictures; None: the server does not say anything.
    pub edits: Option<bool>,
}

impl Server {
    pub fn new(url: &str, farthest: Place) -> Result<Server, String> {
        let url = url.trim().trim_end_matches('/').to_string();
        let place = place_of_server(&url).ok_or_else(|| format!("unknown address: {url}"))?;
        if place > farthest {
            return Err(FAR.into());
        }
        if place == Place::Internet && !url.starts_with("https://") {
            return Err(OPEN.into());
        }
        Ok(Server { url, place, farthest, key: None })
    }

    pub fn with_key(self, key: Option<String>) -> Server {
        Server { key, ..self }
    }

    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }

    fn signed<B>(&self, request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        match &self.key {
            Some(key) => request.header("Authorization", format!("Bearer {key}")),
            None => request,
        }
    }

    /// Error texts of a server may repeat the key, or a part of it.
    fn without_key(&self, why: String) -> String {
        match &self.key {
            Some(_) if why.contains("API key") || why.contains("api-key") || why.starts_with("HTTP 401") => {
                "wrong key".into()
            }
            Some(key) => why.replace(key.as_str(), "…"),
            None => why,
        }
    }

    /// The address without the part that belongs to those like OpenAI.
    fn root(&self) -> &str {
        self.url.strip_suffix("/v1").unwrap_or(&self.url)
    }

    /// A question to ComfyUI.
    fn ask(&self, path: &str) -> Result<Value, String> {
        let request = agent(self.farthest, CONNECT, SOON).get(format!("{}/api/{path}", self.root()));
        read(self.signed(request).call().map_err(|err| err.to_string())?).map_err(|why| self.without_key(why))
    }

    /// An order for it.
    fn tell(&self, path: &str, what: &Value, soon: Duration) -> Result<Value, String> {
        let request = agent(self.farthest, soon, soon).post(format!("{}/api/{path}", self.root()));
        let request = self.signed(request).header("Content-Type", "application/json");
        read(request.send(what.to_string()).map_err(|err| err.to_string())?)
            .map_err(|why| self.without_key(why))
    }

    fn is_comfy(&self) -> bool {
        let says = |about: Value| about["system"]["comfyui_version"].is_string();
        self.url != SERVICE.1 && self.ask("system_stats").is_ok_and(says)
    }

    fn comfy_edit(&self, model: &str, piece: &Piece, wish: &str) -> Result<RgbImage, String> {
        let parts = comfy::parts(model, &self.ask("models/text_encoders")?, &self.ask("models/vae")?)?;
        let mut file = Cursor::new(Vec::new());
        comfy::with_mask(piece).write_to(&mut file, ImageFormat::Png).map_err(|err| err.to_string())?;
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        // (Something else is drawn every time.)
        let seed = time.map_or(1, |time| time.as_micros() as u64);
        let mut form = Form::new();
        form.text("type", "temp");
        form.text("overwrite", "true");
        form.file("image", &format!("exoimageviewer-{seed}.png"), &file.into_inner());
        let (kind, body) = form.finish();
        let request = agent(self.farthest, CONNECT, ANSWER).post(format!("{}/api/upload/image", self.root()));
        let request = self.signed(request).header("Content-Type", kind);
        let sent = read(request.send(&body[..]).map_err(|err| err.to_string())?)?;
        let picture = sent["name"].as_str().ok_or("the picture was not taken")?;

        let graph = comfy::graph(&parts, picture, piece.picture.dimensions(), wish, seed);
        let order = self.tell("prompt", &json!({ "prompt": graph }), SOON)?;
        let id = order["prompt_id"].as_str().ok_or("the answer makes no sense")?.to_string();
        comfy::running(Some((self.clone(), id.clone())));
        let drawn = comfy::wait(&id, || self.ask(&format!("history/{id}")));
        comfy::running(None);
        let drawn = drawn?;

        let part = |name: &str| drawn[name].as_str().unwrap_or_default().to_string();
        let request = agent(self.farthest, CONNECT, ANSWER).get(format!("{}/api/view", self.root()));
        let request = ["filename", "subfolder", "type"]
            .into_iter()
            .fold(self.signed(request), |request, name| request.query(name, part(name)));
        let answer = request.call().map_err(|err| err.to_string())?;
        if !answer.status().is_success() {
            return Err(format!("HTTP {}", answer.status().as_u16()));
        }
        let bytes = answer.into_body().into_with_config().limit(LONGEST).read_to_vec();
        let picture = decode(bytes.map_err(|err| err.to_string())?);
        // What was wished does not stay in the list of ComfyUI.
        let _ = self.tell("history", &json!({ "delete": [id] }), SOON);
        picture
    }

    /// Ends what runs in ComfyUI for this order, or waits there; nothing else.
    pub fn stop(&self, id: &str) {
        let soon = Duration::from_secs(1);
        let _ = self.tell("queue", &json!({ "delete": [id] }), soon);
        let _ = self.tell("interrupt", &json!({ "prompt_id": id }), soon);
    }

    pub fn models(&self) -> Result<Vec<Model>, String> {
        if self.is_comfy() {
            let names = comfy::usable(&self.ask("models/diffusion_models")?);
            if names.is_empty() {
                return Err("no model for this in ComfyUI".into());
            }
            return Ok(names.into_iter().map(|name| Model { name, edits: Some(true) }).collect());
        }
        let request = self.signed(
            agent(self.farthest, CONNECT, Duration::from_secs(10)).get(format!("{}/models", self.url)),
        );
        let answer = request.call().map_err(|err| err.to_string())?;
        let list = read(answer).map_err(|why| self.without_key(why))?;
        Ok(models_in(&list))
    }

    /// The piece as the model has drawn it.
    pub fn edit(&self, model: &str, piece: &Piece, wish: &str) -> Result<RgbImage, String> {
        if self.is_comfy() {
            return self.comfy_edit(model, piece, wish);
        }
        let (width, height) = piece.picture.dimensions();
        let file = |write: &dyn Fn(&mut Cursor<Vec<u8>>) -> image::ImageResult<()>| {
            let mut file = Cursor::new(Vec::new());
            write(&mut file).map(|()| file.into_inner()).map_err(|err| err.to_string())
        };
        let picture = file(&|to| piece.picture.write_to(to, ImageFormat::Png))?;
        let mask = file(&|to| mask_file(&piece.mask).write_to(to, ImageFormat::Png))?;
        let size = format!("{width}x{height}");
        let mut form = Form::new();
        form.text("model", model);
        form.text("prompt", wish);
        form.text("size", &size);
        form.text("n", "1");
        if self.place != Place::Internet {
            // (OpenAI always answers like this, and refuses to be told.)
            form.text("response_format", "b64_json");
        }
        form.file("image", "image.png", &picture);
        form.file("mask", "mask.png", &mask);
        let (kind, body) = form.finish();
        let request = agent(self.farthest, CONNECT, ANSWER).post(format!("{}/images/edits", self.url));
        let answer = self
            .signed(request)
            .header("Content-Type", kind)
            .send(&body[..])
            .map_err(|err| err.to_string())?;
        let answer = read(answer).map_err(|why| self.without_key(why))?;
        let drawn = answer["data"][0]["b64_json"].as_str().ok_or("the server has sent no picture")?;
        let drawn = BASE64_STANDARD
            .decode(drawn.rsplit(',').next().unwrap_or(drawn))
            .map_err(|err| err.to_string())?;
        decode(drawn)
    }
}

fn decode(file: Vec<u8>) -> Result<RgbImage, String> {
    let mut reader =
        image::ImageReader::new(Cursor::new(file)).with_guessed_format().map_err(|err| err.to_string())?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(8192), Some(8192));
    reader.limits(limits);
    reader.decode().map(|picture| picture.into_rgb8()).map_err(|err| err.to_string())
}

fn read(answer: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
    let status = answer.status();
    let text = answer
        .into_body()
        .into_with_config()
        .limit(LONGEST)
        .read_to_string()
        .map_err(|err| err.to_string())?;
    let value: Option<Value> = serde_json::from_str(&text).ok();
    if status.is_success() {
        return value.ok_or_else(|| "the answer makes no sense".into());
    }
    let why = value.as_ref().and_then(|value| {
        let error = &value["error"];
        let text = error["message"].as_str().or(error.as_str()).or(value["message"].as_str());
        comfy::refused(value).or(text.map(str::to_string))
    });
    Err(format!("HTTP {}{}", status.as_u16(), why.map(|why| format!(": {why}")).unwrap_or_default()))
}

/// Lemonade tells by labels what a model can do. Those that only talk are left out if a server tells it.
fn models_in(list: &Value) -> Vec<Model> {
    let model = |entry: &Value| {
        let name = entry["id"].as_str()?.to_string();
        let edits = entry["labels"]
            .as_array()
            .map(|labels| labels.iter().any(|label| *label == "edit" || *label == "image"));
        Some(Model { name, edits })
    };
    let all = list["data"].as_array().into_iter().flatten().filter_map(model);
    all.filter(|model| model.edits != Some(false)).collect()
}

/// A form with files, as a browser sends it.
struct Form {
    border: String,
    body: Vec<u8>,
}

impl Form {
    fn new() -> Form {
        let mut random = [0u8; 16];
        // (It only must not stand in a picture: the time is enough.)
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        random.copy_from_slice(&now.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835).to_le_bytes());
        let border = random.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        Form { border: format!("----form{border}"), body: Vec::new() }
    }

    fn part(&mut self, about: &str, content: &[u8]) {
        self.body
            .extend(format!("--{}\r\nContent-Disposition: form-data; {about}\r\n\r\n", self.border).bytes());
        self.body.extend_from_slice(content);
        self.body.extend(b"\r\n");
    }

    fn text(&mut self, name: &str, value: &str) {
        self.part(&format!("name=\"{name}\""), value.as_bytes());
    }

    fn file(&mut self, name: &str, file: &str, content: &[u8]) {
        self.part(&format!("name=\"{name}\"; filename=\"{file}\"\r\nContent-Type: image/png"), content);
    }

    /// The value of "Content-Type", and the body.
    fn finish(mut self) -> (String, Vec<u8>) {
        self.body.extend(format!("--{}--\r\n", self.border).bytes());
        (format!("multipart/form-data; boundary={}", self.border), self.body)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    /// A server that gives this answer to every request; what it was asked.
    pub fn serve(status: &'static str, answer: String) -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let (mut all, mut block) = (Vec::new(), [0; 65536]);
                loop {
                    let count = stream.read(&mut block).unwrap_or(0);
                    all.extend_from_slice(&block[..count]);
                    let head = all.windows(4).position(|four| four == b"\r\n\r\n");
                    let text = String::from_utf8_lossy(&all[..head.unwrap_or(0)]).to_lowercase();
                    let length = text
                        .split("content-length: ")
                        .nth(1)
                        .and_then(|rest| rest.lines().next()?.parse().ok())
                        .unwrap_or(0);
                    if count == 0 || head.is_some_and(|head| all.len() >= head + 4 + length) {
                        break;
                    }
                }
                seen.lock().unwrap().push(all);
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                );
                let _ = stream.write_all((head + &answer).as_bytes());
            }
        });
        (url, asked)
    }

    fn piece() -> Piece {
        let mask = image::GrayImage::from_fn(64, 48, |x, _| image::Luma([if x < 20 { 255 } else { 0 }]));
        Piece { place: (0, 0, 64, 48), picture: RgbImage::from_pixel(64, 48, image::Rgb([9, 8, 7])), mask }
    }

    pub fn answer_with(picture: &RgbImage) -> String {
        let mut file = Cursor::new(Vec::new());
        picture.write_to(&mut file, ImageFormat::Png).unwrap();
        serde_json::json!({ "data": [{ "b64_json": BASE64_STANDARD.encode(file.into_inner()) }] }).to_string()
    }

    #[test]
    fn picture_mask_and_text_go_and_a_picture_comes() {
        let red = RgbImage::from_pixel(64, 48, image::Rgb([200, 0, 0]));
        let (url, asked) = serve("200 OK", answer_with(&red));
        let server = Server::new(&url, Place::Here).unwrap();
        assert_eq!(server.edit("flux", &piece(), "piros csónak").unwrap(), red);
        let asked = asked.lock().unwrap();
        assert!(asked[0].starts_with(b"GET /api/system_stats"), "first: is it ComfyUI?");
        let text = String::from_utf8_lossy(&asked[1]);
        assert!(text.starts_with("POST /v1/images/edits HTTP/1.1"));
        for part in [
            "name=\"model\"\r\n\r\nflux",
            "name=\"prompt\"\r\n\r\npiros csónak",
            "name=\"size\"\r\n\r\n64x48",
            "name=\"image\"; filename=\"image.png\"\r\nContent-Type: image/png\r\n\r\n",
            "name=\"mask\"; filename",
        ] {
            assert!(text.contains(part), "{part}");
        }
    }

    #[test]
    fn errors_and_models() {
        let (url, _) = serve("500 Error", r#"{"error":{"message":"no such model"}}"#.into());
        let server = Server::new(&url, Place::Here).unwrap();
        assert_eq!(server.edit("x", &piece(), "y"), Err("HTTP 500: no such model".into()));
        let (url, _) = serve("401 No", r#"{"error":{"message":"bad API key sk-12"}}"#.into());
        let server = Server::new(&url, Place::Here).unwrap().with_key(Some("sk-12".into()));
        assert_eq!(server.models(), Err("wrong key".into()));
        assert_eq!(Server::new("http://8.8.8.8/v1", Place::Network).err(), Some(FAR.to_string()));
        let list = serde_json::json!({ "data": [
            { "id": "Flux-2-Klein-4B", "labels": ["image", "edit"] }, { "id": "Qwen", "labels": ["vision"] }, { "id": "sd-cpp-local" }
        ] });
        let names: Vec<_> = models_in(&list).into_iter().map(|model| (model.name, model.edits)).collect();
        assert_eq!(names, [("Flux-2-Klein-4B".to_string(), Some(true)), ("sd-cpp-local".to_string(), None)]);
    }
}
