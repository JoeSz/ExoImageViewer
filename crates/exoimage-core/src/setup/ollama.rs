//! Ollama with a model that understands pictures: loaded, unpacked into a folder of its own, started, and the model loaded by it.
//! Nothing of the system is changed; its keys and caches lie in that folder, too. An Ollama that is there already is never
//! touched: from it only a model may be wanted (`pull`).
//!
//! How a program uses it:
//!  1. `answers(ADDRESS)`: one runs already. `is_there(folder)`: it was set up here. Else `is_possible()`: offer it.
//!  2. The question: `OFFERS` (the models that are recommended), `sizes`, `computer::free_room`, `usual_models`.
//!  3. `run` on a thread of its own; `report` says how far it is, `stop` ends it (what has come stays, the next time it goes on).
//!  4. Later, whenever it is needed: `make_sure`. What it has started ends with `end`, at the end of the program.

use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::computer::{home, Card};
use super::download::{load_onward, unzip, ModelFile, STOPPED};
use super::running::{answers, Started};

/// Where it answers.
pub const ADDRESS: &str = "http://127.0.0.1:11434";
/// The version that this was tried with.
const VERSION: &str = "0.40.26";

/// A model that is recommended; every other one of ollama.com can be loaded, too.
pub struct Offer {
    pub model: &'static str,
    /// In bytes.
    pub size: u64,
}

/// Both see pictures. The first one describes better and wants a graphics card with 8 GB; the second one is smaller and faster.
pub const OFFERS: [Offer; 2] =
    [Offer { model: "qwen3.5:9b", size: 6_550_825_373 }, Offer { model: "qwen3.5:4b", size: 3_324_173_757 }];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Ollama is loaded and unpacked.
    Program,
    Model,
    /// The model is started for the first time: with a new graphics card the driver translates programs for it, once.
    First,
}

/// In bytes: what is loaded down, and the room that it takes while that is done.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    pub download: u64,
    pub room: u64,
}

/// The archives for this computer. The second one: only what an AMD card needs.
fn packages(card: Card) -> Vec<ModelFile> {
    let file = |name: &str, size, sha256: &str| ModelFile {
        system: String::new(),
        name: name.into(),
        address: format!("https://github.com/ollama/ollama/releases/download/v{VERSION}/{name}"),
        size,
        sha256: sha256.into(),
        part: None,
    };
    let (own, amd) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => (
            file(
                "ollama-linux-amd64.tar.zst",
                1_757_318_934,
                "af4d3fd9162092b20626fcf1c28903d45fffe4b32a58a10343121467122a802d",
            ),
            Some(file(
                "ollama-linux-amd64-rocm.tar.zst",
                1_089_350_042,
                "989e254f25f70c16662db7b0119b919900c4b1a693c8bc83de38e0fcf935ea30",
            )),
        ),
        ("linux", "aarch64") => (
            file(
                "ollama-linux-arm64.tar.zst",
                1_822_722_683,
                "9be76f2e6c315b9d60b4a4bdcf6620e91bb742ab238f0daffb71a4c8e110aaaa",
            ),
            None,
        ),
        ("windows", "x86_64") => (
            file(
                "ollama-windows-amd64.zip",
                1_812_044_673,
                "29af00634c3e9122d0c48bc4973b96b5a1fd62ce359b0a25043c36c522bfc891",
            ),
            Some(file(
                "ollama-windows-amd64-rocm.zip",
                344_537_155,
                "8a02edbdb748f02c37d19e489bc9d2f014ef67a8461f40952a4076be0599ade6",
            )),
        ),
        ("macos", _) => (
            file(
                "ollama-darwin.tgz",
                199_141_603,
                "9398294c675959cbe0e01aa87682dc01efd36a38d307eaa7ce1ba4bae040ab3c",
            ),
            None,
        ),
        _ => return Vec::new(),
    };
    std::iter::once(own).chain(amd.filter(|_| card == Card::Amd)).collect()
}

/// About what is unpacked.
fn unpacked(card: Card) -> u64 {
    match card {
        Card::Nvidia => 2_900_000_000,
        Card::Amd => 3_600_000_000,
        Card::Apple => 700_000_000,
        Card::None => 300_000_000,
    }
}

/// It can be set up on this system.
pub fn is_possible() -> bool {
    !packages(Card::None).is_empty()
}

fn app(folder: &Path) -> PathBuf {
    folder.join("app")
}

fn program(folder: &Path) -> PathBuf {
    app(folder).join(if cfg!(windows) {
        "ollama.exe"
    } else if cfg!(target_os = "macos") {
        "ollama"
    } else {
        "bin/ollama"
    })
}

/// Written when all of the program is there.
fn mark(folder: &Path) -> PathBuf {
    folder.join("set-up-by-exoimage.txt")
}

fn about(card: Card) -> String {
    let names: Vec<String> = packages(card).into_iter().map(|file| file.name).collect();
    format!("Ollama {VERSION}: {}\n", names.join(", "))
}

/// It was set up in this folder, by the viewer or by the browser.
pub fn is_there(folder: &Path) -> bool {
    mark(folder).is_file() && program(folder).is_file()
}

/// Where the models go if nothing else is said: where an Ollama of the user has them already, else into the folder itself.
pub fn usual_models(folder: &Path) -> PathBuf {
    let told = std::env::var_os("OLLAMA_MODELS").map(PathBuf::from).filter(|told| told.is_absolute());
    let own = home().map(|home| home.join(".ollama").join("models"));
    told.into_iter().chain(own).find(|models| models.is_dir()).unwrap_or_else(|| folder.join("models"))
}

/// "qwen3.5:9b", "somebody/model:tag": what Ollama itself takes; nothing with a place in the internet of its own.
pub fn is_name(model: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    let (name, tag) = model.split_once(':').unwrap_or((model, "latest"));
    plain(tag) && name.split('/').count() <= 2 && name.split('/').all(plain)
}

/// This model lies in the folder. (Ollama keeps a list of its files for each.)
pub fn has_model(models: &Path, model: &str) -> bool {
    let (name, tag) = model.split_once(':').unwrap_or((model, "latest"));
    let name = if name.contains('/') { name.to_string() } else { format!("library/{name}") };
    is_name(model)
        && ["manifests", "manifests-v2"]
            .iter()
            .any(|list| models.join(list).join("registry.ollama.ai").join(&name).join(tag).is_file())
}

/// For the question. `model`: with this one, if it is one of the offers and not there yet.
pub fn sizes(card: Card, folder: &Path, models: &Path, model: Option<&str>) -> Sizes {
    let offer = |name: &str| OFFERS.iter().find(|offer| offer.model == name);
    let model = model.filter(|name| !has_model(models, name)).and_then(offer).map_or(0, |offer| offer.size);
    if is_there(folder) {
        return Sizes { download: model, room: model };
    }
    let archives: u64 = packages(card).iter().map(|file| file.size).sum();
    // (The archives go when they are unpacked, before the model comes.)
    Sizes { download: archives + model, room: unpacked(card) + archives.max(model) }
}

/// Says the step, and how many bytes of how many.
pub type Report<'a> = &'a dyn Fn(Step, u64, u64);

/// All of it: the program, and this model (None: without one). What is there already stays; after an interruption it goes on.
/// Afterwards it runs. Waits: not on the thread of the window. The answer `STOPPED`: the user has stopped it.
pub fn run(
    folder: &Path,
    card: Card,
    models: &Path,
    model: Option<&str>,
    report: Report,
    stop: &AtomicBool,
) -> Result<(), String> {
    let ready = std::fs::read_to_string(mark(folder)).is_ok_and(|text| text == about(card));
    if !(ready && is_there(folder)) {
        // (An older one of ours may run: its files are replaced.)
        end();
        load_program(folder, card, report, stop)?;
    }
    make_sure(folder, models)?;
    match model {
        Some(model) => {
            if !has_model(models, model) {
                pull(ADDRESS, model, &|loaded, all| report(Step::Model, loaded, all), stop)?;
            }
            begin(ADDRESS, model, report, stop)
        }
        None => Ok(()),
    }
}

/// How long the first start usually takes at most, and how long it is waited for it.
const FIRST: Duration = Duration::from_secs(180);
const LONGEST_FIRST: Duration = Duration::from_secs(900);

/// Lets Ollama load the model once, so that nobody waits for that with the first picture. What is wrong with the graphics card is
/// seen here, too.
fn begin(address: &str, model: &str, report: Report, stop: &AtomicBool) -> Result<(), String> {
    let (sender, done) = std::sync::mpsc::channel();
    // (A question without words: it only loads the model.)
    let (address, body) =
        (format!("{address}/api/generate"), json!({ "model": model, "stream": false }).to_string());
    std::thread::spawn(move || {
        let answer =
            agent(LONGEST_FIRST).post(&address).header("Content-Type", "application/json").send(body);
        let text =
            answer.and_then(|answer| answer.into_body().read_to_string()).map_err(|err| err.to_string());
        let _ = sender.send(text);
    });
    let began = Instant::now();
    loop {
        report(Step::First, began.elapsed().min(FIRST).as_millis() as u64, FIRST.as_millis() as u64);
        match done.recv_timeout(Duration::from_millis(300)) {
            Ok(text) => {
                let said: Value = serde_json::from_str(&text?).unwrap_or_default();
                let why = said["error"].as_str().map(|why| why.chars().take(300).collect());
                return why.map_or(Ok(()), Err);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if stop.load(Ordering::Relaxed) => {
                return Err(STOPPED.into());
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Err("it does not answer".into()),
        }
    }
}

/// `patience`: so long nothing may come.
fn agent(patience: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        // (It is on this computer or in the own network.)
        .proxy(None)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_recv_response(Some(patience))
        .timeout_per_read(Some(patience))
        .build()
        .into()
}

fn load_program(folder: &Path, card: Card, report: Report, stop: &AtomicBool) -> Result<(), String> {
    let files = packages(card);
    if files.is_empty() {
        return Err("not for this system".into());
    }
    let (work, app) = (folder.join("setup"), app(folder));
    let said = |err: std::io::Error| err.to_string();
    std::fs::create_dir_all(&work).map_err(|err| format!("{}: {err}", work.display()))?;
    let all = files.iter().map(|file| file.size).sum();
    let mut before = 0;
    for file in &files {
        if !file.is_there(&work) {
            load_onward(file, &work, &|loaded| report(Step::Program, before + loaded, all), stop)?;
        }
        before += file.size;
    }
    if app.is_dir() {
        std::fs::remove_dir_all(&app).map_err(said)?;
    }
    for file in &files {
        unpack(&work.join(&file.name), &app, card == Card::Nvidia, stop)?;
    }
    if !program(folder).is_file() {
        return Err(program(folder).display().to_string());
    }
    std::fs::write(mark(folder), about(card)).map_err(said)?;
    // Everything in it was only for this.
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

/// The place of a file of an archive in our folder; None: not wanted. Only plain names, and without 2.5 GB for cards that are
/// not there.
fn place(inside: &Path, nvidia: bool) -> Option<PathBuf> {
    let mut place = PathBuf::new();
    for part in inside.components() {
        match part {
            Component::Normal(part) => {
                let name = part.to_string_lossy();
                if !nvidia && (name.starts_with("cuda_") || name.starts_with("mlx_cuda")) {
                    return None;
                }
                place.push(part);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!place.as_os_str().is_empty()).then_some(place)
}

fn unpack(archive: &Path, to: &Path, nvidia: bool, stop: &AtomicBool) -> Result<(), String> {
    let said = |err: std::io::Error| err.to_string();
    let file = std::fs::File::open(archive).map_err(said)?;
    let ends = |ending: &str| archive.extension().is_some_and(|own| own == ending);
    if ends("zip") {
        return unzip(file, to, &|path| place(Path::new(path), nvidia)).map(|_| ());
    }
    let input = BufReader::new(file);
    let input: Box<dyn Read> = if ends("zst") {
        Box::new(zstd::stream::read::Decoder::with_buffer(input).map_err(said)?)
    } else {
        Box::new(flate2::read::GzDecoder::new(input))
    };
    std::fs::create_dir_all(to).map_err(said)?;
    for entry in tar::Archive::new(input).entries().map_err(said)? {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let mut entry = entry.map_err(said)?;
        let Some(place) = place(&entry.path().map_err(said)?, nvidia).map(|place| to.join(place)) else {
            continue;
        };
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            std::fs::create_dir_all(&place).map_err(said)?;
            continue;
        }
        if let Some(folder) = place.parent() {
            std::fs::create_dir_all(folder).map_err(said)?;
        }
        if kind.is_file() {
            entry.unpack(&place).map_err(said)?;
        } else if kind.is_symlink() {
            // Libraries have several names: "libx.so.1 -> ./libx.so.1.2". Only to a file beside it, never out of the folder. (Nothing is
            // left out silently: with one name missing the graphics card would not be used.)
            let target = entry.link_name().map_err(said)?.unwrap_or_default();
            let parts: Vec<_> = target.components().filter(|part| *part != Component::CurDir).collect();
            let [Component::Normal(beside)] = parts[..] else {
                return Err(format!("archive: {} -> {}", place.display(), target.display()));
            };
            #[cfg(unix)]
            {
                let _ = std::fs::remove_file(&place);
                std::os::unix::fs::symlink(beside, &place).map_err(said)?;
            }
            // (The archives for Windows have none.)
            #[cfg(not(unix))]
            let _ = beside;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Running it

/// The one that was started here.
static STARTED: Mutex<Option<Started>> = Mutex::new(None);

fn started() -> std::sync::MutexGuard<'static, Option<Started>> {
    STARTED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long it may take until it answers.
const PATIENCE: Duration = Duration::from_secs(40);

fn command(folder: &Path, models: &Path) -> Command {
    let mut command = Command::new(program(folder));
    command
        .arg("serve")
        .env("OLLAMA_HOST", ADDRESS.trim_start_matches("http://"))
        .env("OLLAMA_MODELS", models)
        // Nothing goes from here to a model in the internet.
        .env("OLLAMA_NO_CLOUD", "1")
        // (AMD: a part of its package is missing for the RX 9000 cards; without it another part does that work. Seen with 0.40.19, and
        // 0.40.26 has the same files.)
        .env("ROCBLAS_USE_HIPBLASLT", "0")
        // Its keys and caches stay in its folder.
        .env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }, folder.join("home"))
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    command
}

/// Somebody answers at `ADDRESS`; if not, the one in `folder` is started, and it is waited for it. It ends with `end`. Waits: not
/// on the thread of the window.
pub fn make_sure(folder: &Path, models: &Path) -> Result<(), String> {
    // (Held until it answers: two that need it at the same moment start only one.)
    let mut now = started();
    if answers(ADDRESS) {
        return Ok(());
    }
    if !is_there(folder) {
        return Err("not set up".into());
    }
    now.take().into_iter().for_each(Started::stop);
    for needed in [models, &folder.join("home")] {
        std::fs::create_dir_all(needed).map_err(|err| format!("{}: {err}", needed.display()))?;
    }
    let mut new = Started::new(command(folder, models))?;
    let began = Instant::now();
    while !answers(ADDRESS) {
        if let Some(why) = new.failed() {
            return Err(why);
        }
        if began.elapsed() > PATIENCE {
            new.stop();
            return Err("it does not answer".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    *now = Some(new);
    Ok(())
}

/// Ends what was started here; the Ollama of the user goes on.
pub fn end() {
    started().take().into_iter().for_each(Started::stop);
}

/// All of the folder goes, with models that lie in it. Only one that was made here.
pub fn remove(folder: &Path) -> std::io::Result<()> {
    if !mark(folder).is_file() {
        return Err(std::io::Error::other(folder.display().to_string()));
    }
    end();
    std::fs::remove_dir_all(folder)
}

/// Lets an Ollama load this model; what has come stays there if it is stopped. `report`: how many bytes of how many (it gets to
/// know the files one after the other). Waits: not on the thread of the window.
pub fn pull(address: &str, model: &str, report: &dyn Fn(u64, u64), stop: &AtomicBool) -> Result<(), String> {
    if !is_name(model) {
        return Err(format!("no name of a model: {model}"));
    }
    let known = OFFERS.iter().find(|offer| offer.model == model).map_or(0, |offer| offer.size);
    let request = agent(Duration::from_secs(120)).post(format!("{}/api/pull", address.trim_end_matches('/')));
    let request = request.header("Content-Type", "application/json");
    let answer =
        request.send(json!({ "model": model, "stream": true }).to_string()).map_err(|err| err.to_string())?;
    let mut parts: Vec<(String, u64, u64)> = Vec::new();
    for line in BufReader::new(answer.into_body().into_reader()).lines() {
        // (Leaving the line is what tells Ollama to stop.)
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let said: Value = serde_json::from_str(&line.map_err(|err| err.to_string())?).unwrap_or_default();
        if let Some(why) = said["error"].as_str() {
            return Err(why.chars().take(300).collect());
        }
        if said["status"] == "success" {
            return Ok(());
        }
        let Some((digest, total)) = said["digest"].as_str().zip(said["total"].as_u64()) else { continue };
        let done = said["completed"].as_u64().unwrap_or(0);
        match parts.iter_mut().find(|(of, ..)| of == digest) {
            Some(part) => part.1 = done,
            None => parts.push((digest.into(), done, total)),
        }
        let sum = |which: fn(&(String, u64, u64)) -> u64| parts.iter().map(which).sum::<u64>();
        report(sum(|part| part.1), sum(|part| part.2).max(known));
    }
    Err("Ollama ended without an answer".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;
    use std::io::Write;

    #[test]
    fn names_of_models() {
        for good in ["qwen3.5:9b", "gemma4", "somebody/model-x:latest"] {
            assert!(is_name(good), "{good}");
        }
        for bad in ["", "a b", "../x", "a/b/c", "hf.co/a/b:x", "a:", ":x", "a:..", "https://x"] {
            assert!(!is_name(bad), "{bad}");
        }
        let models = temp_dir("ollama-models");
        let list = models.join("manifests/registry.ollama.ai/library/qwen3.5");
        std::fs::create_dir_all(&list).unwrap();
        std::fs::write(list.join("9b"), "{}").unwrap();
        assert!(has_model(&models, "qwen3.5:9b") && !has_model(&models, "qwen3.5:4b"));
        // Nothing is loaded twice.
        let folder = models.join("program");
        let with = |model| sizes(Card::Nvidia, &folder, &models, model);
        assert_eq!(with(Some("qwen3.5:9b")), with(None));
        assert_eq!(with(Some("qwen3.5:4b")).download, with(None).download + OFFERS[1].size);
    }

    #[test]
    fn what_is_taken_out_of_an_archive() {
        let taken = |path: &str, nvidia| place(Path::new(path), nvidia);
        assert_eq!(taken("./bin/ollama", false), Some("bin/ollama".into()));
        assert_eq!(taken("lib/ollama/cuda_v13/libggml-cuda.so", false), None);
        assert!(taken("lib/ollama/cuda_v13/libggml-cuda.so", true).is_some());
        assert_eq!((taken("../x", true), taken("/etc/x", true), taken("./", true)), (None, None, None));

        let folder = temp_dir("ollama-unpack");
        let pack = |bad: bool| {
            let mut pack = tar::Builder::new(zstd::stream::write::Encoder::new(Vec::new(), 1).unwrap());
            let mut add = |name: &str, content: &[u8], link: Option<&str>| {
                let mut head = tar::Header::new_gnu();
                head.set_size(content.len() as u64);
                head.set_mode(0o755);
                match link {
                    Some(link) => {
                        head.set_entry_type(tar::EntryType::Symlink);
                        pack.append_link(&mut head, name, link).unwrap();
                    }
                    None => pack.append_data(&mut head, name, content).unwrap(),
                }
            };
            add("bin/ollama", b"program", None);
            add("lib/ollama/libx.so.1.2", b"library", None);
            add("lib/ollama/libx.so.1", b"", Some("libx.so.1.2"));
            add("lib/ollama/libx.so", b"", Some("./libx.so.1"));
            if bad {
                add("lib/ollama/bad", b"", Some("../../../outside"));
            }
            pack.into_inner().unwrap().finish().unwrap()
        };
        let archive = folder.join("a.tar.zst");
        std::fs::write(&archive, pack(false)).unwrap();
        let to = folder.join("app");
        unpack(&archive, &to, false, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(to.join("bin/ollama")).unwrap(), b"program");
        #[cfg(unix)]
        for name in ["libx.so.1", "libx.so"] {
            assert_eq!(std::fs::read(to.join("lib/ollama").join(name)).unwrap(), b"library", "{name}");
        }
        assert_eq!(unpack(&archive, &to, false, &AtomicBool::new(true)), Err(STOPPED.into()));
        // Out of the folder: refused, not left out.
        std::fs::write(&archive, pack(true)).unwrap();
        assert!(
            unpack(&archive, &to, false, &AtomicBool::new(false)).is_err_and(|why| why.contains("outside"))
        );
        assert!(to.join("lib/ollama/bad").symlink_metadata().is_err());
    }

    #[test]
    fn only_its_own_folder_is_removed_and_started() {
        let folder = temp_dir("ollama-remove");
        std::fs::write(folder.join("a"), "x").unwrap();
        assert!(remove(&folder).is_err() && folder.join("a").is_file());
        std::fs::write(mark(&folder), "x").unwrap();
        assert!(!is_there(&folder), "the program is missing");
        remove(&folder).unwrap();
        assert!(!folder.exists());
        let command = command(Path::new("/a"), Path::new("/m"));
        let set = |name: &str| command.get_envs().find(|(of, _)| *of == name).and_then(|(_, value)| value);
        assert_eq!(set("OLLAMA_HOST"), Some("127.0.0.1:11434".as_ref()));
        assert_eq!((set("OLLAMA_MODELS"), set("OLLAMA_NO_CLOUD")), (Some("/m".as_ref()), Some("1".as_ref())));
    }

    /// An Ollama that says these lines.
    fn says(lines: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 4096]);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    lines.len()
                );
                let _ = stream.write_all((head + lines).as_bytes());
            }
        });
        address
    }

    #[test]
    fn a_model_is_loaded_by_ollama() {
        let go = AtomicBool::new(false);
        let last = std::cell::Cell::new((0, 0));
        let report = |loaded, all| last.set((loaded, all));
        let good = says(concat!(
            "{\"status\":\"pulling manifest\"}\n",
            "{\"status\":\"pulling a\",\"digest\":\"a\",\"total\":100}\n",
            "{\"status\":\"pulling a\",\"digest\":\"a\",\"total\":100,\"completed\":100}\n",
            "{\"status\":\"pulling b\",\"digest\":\"b\",\"total\":50,\"completed\":20}\n",
            "{\"status\":\"verifying sha256 digest\"}\n{\"status\":\"success\"}\n",
        ));
        assert_eq!(pull(&good, "small:1b", &report, &go), Ok(()));
        assert_eq!(last.get(), (120, 150));
        assert_eq!(pull(&good, "qwen3.5:4b", &report, &go), Ok(()));
        assert_eq!(last.get(), (120, OFFERS[1].size), "the whole of it is known before");
        assert_eq!(pull(&good, "small:1b", &report, &AtomicBool::new(true)), Err(STOPPED.into()));
        let bad = says("{\"error\":\"pull model manifest: file does not exist\"}\n");
        assert_eq!(pull(&bad, "x", &report, &go), Err("pull model manifest: file does not exist".into()));
        assert_eq!(pull(&says("{}\n"), "x", &report, &go), Err("Ollama ended without an answer".into()));
    }

    #[test]
    fn the_first_start() {
        let go = AtomicBool::new(false);
        let last = std::cell::Cell::new(None);
        let report = |step, _, _| last.set(Some(step));
        assert_eq!(begin(&says("{\"done\":true}"), "x", &report, &go), Ok(()));
        assert_eq!(last.get(), Some(Step::First));
        let bad = says("{\"error\":\"CUDA error: out of memory\"}");
        assert_eq!(begin(&bad, "x", &report, &go), Err("CUDA error: out of memory".into()));
        // Nobody answers, and the user does not want to wait.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", silent.local_addr().unwrap());
        assert_eq!(begin(&address, "x", &report, &AtomicBool::new(true)), Err(STOPPED.into()));
    }

    /// The real thing, by hand: EXOIMAGE_OLLAMA = an empty folder.
    #[test]
    #[ignore = "loads gigabytes"]
    fn everything_is_set_up() {
        let folder = PathBuf::from(std::env::var_os("EXOIMAGE_OLLAMA").unwrap());
        let models = folder.join("models");
        let model = std::env::var("EXOIMAGE_OLLAMA_MODEL").unwrap_or_else(|_| OFFERS[1].model.into());
        let (last, began) = (std::cell::Cell::new((Step::Program, -1)), Instant::now());
        let report = |step, loaded: u64, all: u64| {
            let now = (step, (loaded * 10 / all.max(1)) as i32);
            if last.replace(now) != now {
                eprintln!("{:4} s  {step:?} {} %", began.elapsed().as_secs(), now.1 * 10);
            }
        };
        let card = super::super::computer::card();
        run(&folder, card, &models, Some(&model), &report, &AtomicBool::new(false)).unwrap();
        assert!(is_there(&folder) && has_model(&models, &model) && answers(ADDRESS));
        end();
        assert!(!answers(ADDRESS));
        eprintln!(
            "{} bytes in all, {:?}",
            super::super::computer::size_of(&folder),
            sizes(card, &folder, &models, None)
        );
    }
}
