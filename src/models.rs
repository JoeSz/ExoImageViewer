// The models of a plugin (round 4, task 50): files that are too large to come with the program. plugin.toml names them; they
// are loaded down only when the user presses the button, checked, and kept in one folder for all plugins. The window's part
// is app/models.rs.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;

const USER_AGENT: &str = concat!("ExoImageViewer/", env!("CARGO_PKG_VERSION"), " (desktop image viewer)");
/// No model is larger.
const LARGEST: u64 = 20 << 30;
/// The answer of `load` when the user has stopped it.
pub const STOPPED: &str = "stopped";

/// `[[model]]`
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    /// The name in other languages.
    #[serde(default)]
    pub names: super::plugins::Names,
    #[serde(default)]
    pub license: String,
    /// Where it comes from, to read about it.
    #[serde(default)]
    pub page: String,
    /// What runs the models: every action needs it, so it is loaded together with the first of them.
    #[serde(default)]
    pub engine: bool,
    #[serde(rename = "file")]
    pub files: Vec<ModelFile>,
}

/// `[[model.file]]`
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ModelFile {
    /// Only for this one ("linux-x86_64", "windows-x86_64", "macos-aarch64"); "": for all.
    #[serde(default)]
    pub system: String,
    /// Its place in the folder of the plugin's models.
    pub name: String,
    pub address: String,
    /// Of the finished file.
    pub size: u64,
    pub sha256: String,
    /// It is one file inside a .zip: only this part of the archive is loaded.
    pub part: Option<Part>,
}

/// Where the compressed bytes (deflate) of the file lie in the archive.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Part {
    pub at: u64,
    pub size: u64,
}

impl ModelFile {
    /// What goes over the network.
    pub fn load_size(&self) -> u64 {
        self.part.map_or(self.size, |part| part.size)
    }

    pub fn is_there(&self, folder: &Path) -> bool {
        std::fs::metadata(folder.join(&self.name)).is_ok_and(|meta| meta.is_file() && meta.len() == self.size)
    }
}

impl Model {
    /// The files for this computer.
    fn files(&self) -> impl Iterator<Item = &ModelFile> {
        let here = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        self.files.iter().filter(move |file| file.system.is_empty() || file.system == here)
    }

    /// There are files of it for this kind of computer.
    pub fn is_offered(&self) -> bool {
        self.files().next().is_some()
    }

    /// `folder`: of this plugin's models.
    pub fn is_there(&self, folder: &Path) -> bool {
        self.is_offered() && self.files().all(|file| file.is_there(folder))
    }

    /// The bytes to load for all of it.
    pub fn load_size(&self) -> u64 {
        self.files().map(ModelFile::load_size).sum()
    }

    /// What is wrong with the description.
    pub fn check(&self) -> Result<(), String> {
        for file in &self.files {
            let plain = |part: Component| matches!(part, Component::Normal(_));
            let good = !file.name.is_empty()
                && Path::new(&file.name).components().all(plain)
                && file.address.starts_with("https://")
                && file.sha256.len() == 64
                && (1..=LARGEST).contains(&file.size)
                && file.part.is_none_or(|part| part.size <= LARGEST && part.at <= LARGEST);
            if !good {
                return Err(format!("[[model.file]] \"{}\"", file.name));
            }
        }
        Ok(())
    }

    /// Removes its files, and folders that are empty then.
    pub fn remove(&self, folder: &Path) -> std::io::Result<()> {
        for file in self.files() {
            let place = folder.join(&file.name);
            match std::fs::remove_file(&place) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
                _ => {}
            }
            let inside = |dir: &&Path| dir.starts_with(folder);
            for dir in place.ancestors().skip(1).take_while(inside) {
                // (Fails if something is in it.)
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
            }
        }
        Ok(())
    }
}

/// The folder for all models: the one of the settings, else "models" beside the program (or where the settings are, if nothing
/// can be written there). A relative one belongs to the folder of the program: so all of it can be carried to another computer.
/// `common`: the folder of all AI programs, if there is one; it is the usual place then.
pub fn folder(setting: &str, common: Option<PathBuf>) -> PathBuf {
    folder_in(setting, &home(), earlier(), common)
}

fn folder_in(setting: &str, home: &Path, earlier: Option<PathBuf>, common: Option<PathBuf>) -> PathBuf {
    if setting.trim().is_empty() {
        let usual = home.join("models");
        // Versions 0.16 to 0.19 had another usual folder: what was loaded there is still used.
        let filled =
            |folder: &PathBuf| std::fs::read_dir(folder).is_ok_and(|mut files| files.next().is_some());
        if filled(&usual) {
            return usual;
        }
        // (What is loaded already is not loaded again, wherever it lies.)
        let common = common.map(|common| crate::shared_models::of_this_program(&common));
        return earlier.filter(filled).or(common).unwrap_or(usual);
    }
    // (An absolute one stays as it is.)
    home.join(crate::settings::expand_home(setting))
}

fn home() -> PathBuf {
    crate::settings::Settings::path().parent().map(Path::to_path_buf).unwrap_or_default()
}

fn earlier() -> Option<PathBuf> {
    let name = if cfg!(target_os = "linux") { "exoimageviewer" } else { "ExoImageViewer" };
    Some(directories::BaseDirs::new()?.data_local_dir().join(name).join("models"))
}

/// The one beside the program.
pub fn beside_the_program() -> PathBuf {
    home().join("models")
}

/// What the settings keep for this folder: only the last part if it is inside the folder of the program.
pub fn setting_for(folder: &str) -> String {
    setting_in(folder, &home())
}

fn setting_in(folder: &str, home: &Path) -> String {
    let folder = folder.trim();
    let inside = crate::settings::expand_home(folder);
    match inside.strip_prefix(home) {
        Ok(rest) if !home.as_os_str().is_empty() && rest.components().next().is_some() => {
            // (Written with "/" on every system: the same settings may be read on another one.)
            let parts = rest.components().map(|part| part.as_os_str().to_string_lossy().into_owned());
            parts.collect::<Vec<_>>().join("/")
        }
        _ => folder.to_string(),
    }
}

/// Loads what is missing of these models. `report`: how many bytes of how many. Waits: not on the UI thread.
pub fn load(
    models: &[&Model],
    folder: &Path,
    report: &dyn Fn(u64, u64),
    stop: &AtomicBool,
) -> Result<(), String> {
    let missing: Vec<&ModelFile> =
        models.iter().flat_map(|model| model.files()).filter(|file| !file.is_there(folder)).collect();
    let all = missing.iter().map(|file| file.load_size()).sum();
    let mut before = 0;
    for file in missing {
        load_file(file, folder, &|loaded| report(before + loaded, all), stop)?;
        before += file.load_size();
    }
    Ok(())
}

/// One file, also one that belongs to no model. `report`: the bytes that came. Waits: not on the UI thread.
pub fn load_file(
    file: &ModelFile,
    folder: &Path,
    report: &dyn Fn(u64),
    stop: &AtomicBool,
) -> Result<(), String> {
    let place = folder.join(&file.name);
    let said = |err: std::io::Error| format!("{}: {err}", place.display());
    if let Some(dir) = place.parent() {
        std::fs::create_dir_all(dir).map_err(said)?;
    }
    // Under another name until it is complete and checked.
    let mut name = place.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let trial = place.with_file_name(name);
    let result =
        fetch(file, &trial, report, stop).and_then(|()| std::fs::rename(&trial, &place).map_err(said));
    if result.is_err() {
        let _ = std::fs::remove_file(&trial);
    }
    result
}

/// How often a very large file is tried again when the connection breaks, as long as something has come in between.
const TRIES: u32 = 5;

/// Like `load_file`, for very large ones that are not inside an archive: what has come stays when it is interrupted, and the
/// next time it goes on from there. Waits: not on the UI thread.
pub fn load_onward(
    file: &ModelFile,
    folder: &Path,
    report: &dyn Fn(u64),
    stop: &AtomicBool,
) -> Result<(), String> {
    let place = folder.join(&file.name);
    let said = |err: std::io::Error| format!("{}: {err}", place.display());
    if let Some(dir) = place.parent() {
        std::fs::create_dir_all(dir).map_err(said)?;
    }
    let mut name = place.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let trial = place.with_file_name(name);
    let there = || std::fs::metadata(&trial).map_or(0, |about| about.len());
    let mut tries = 0;
    while there() != file.size {
        let before = there();
        if let Err(why) = go_on(file, &trial, report, stop) {
            tries = if there() > before { 1 } else { tries + 1 };
            if why == STOPPED || tries >= TRIES {
                return Err(why);
            }
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 10 } else { 3000 }));
        }
    }
    if sum_of(&trial, report, stop)? != file.sha256.to_ascii_lowercase() {
        let _ = std::fs::remove_file(&trial);
        return Err("SHA-256".into());
    }
    std::fs::rename(&trial, &place).map_err(said)
}

/// Adds what is missing at the end of this file.
fn go_on(file: &ModelFile, trial: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<(), String> {
    let mut output = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(trial)
        .map_err(|err| format!("{}: {err}", trial.display()))?;
    let mut there = output.metadata().map_err(|err| err.to_string())?.len();
    let mut request = agent().get(&file.address).header("User-Agent", USER_AGENT);
    if (1..file.size).contains(&there) {
        request = request.header("Range", format!("bytes={there}-"));
    }
    let answer = request.call().map_err(|err| err.to_string())?;
    if answer.status() != 206 {
        // From the beginning: the server does not know parts, or what is there is too much.
        output.set_len(0).map_err(|err| err.to_string())?;
        there = 0;
    }
    let mut body = answer.into_body().into_with_config().limit(u64::MAX).reader().take(file.size - there);
    let mut block = vec![0; 1 << 16];
    while !stop.load(Ordering::Relaxed) {
        let read = body.read(&mut block).map_err(|err| err.to_string())?;
        if read == 0 {
            output.sync_all().map_err(|err| err.to_string())?;
            return if there == file.size { Ok(()) } else { Err("the connection has ended".into()) };
        }
        output.write_all(&block[..read]).map_err(|err| format!("{}: {err}", trial.display()))?;
        there += read as u64;
        report(there);
    }
    Err(STOPPED.into())
}

fn sum_of(path: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<String, String> {
    let mut input = std::fs::File::open(path).map_err(|err| err.to_string())?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let (mut block, mut all) = (vec![0; 1 << 20], 0);
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let read = input.read(&mut block).map_err(|err| err.to_string())?;
        if read == 0 {
            break;
        }
        sum.update(&block[..read]);
        all += read as u64;
    }
    report(all);
    Ok(sum.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Counts what goes through it, and ends when the user stops.
struct Counted<'a, R> {
    inner: R,
    loaded: u64,
    report: &'a dyn Fn(u64),
    stop: &'a AtomicBool,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other(STOPPED));
        }
        let read = self.inner.read(buffer)?;
        self.loaded += read as u64;
        (self.report)(self.loaded);
        Ok(read)
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        // (No data for so long: the connection is gone.)
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_global(Some(Duration::from_secs(6 * 3600)))
        .build()
        .into()
}

fn fetch(file: &ModelFile, target: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<(), String> {
    let mut request = agent().get(&file.address).header("User-Agent", USER_AGENT);
    if let Some(part) = file.part {
        request = request.header("Range", format!("bytes={}-{}", part.at, part.at + part.size - 1));
    }
    let answer = request.call().map_err(|err| err.to_string())?;
    let whole = file.part.is_some() && answer.status() != 206;
    let mut body = answer.into_body().into_with_config().limit(u64::MAX).reader();
    let said = |err: std::io::Error| {
        let text = err.to_string();
        if text.contains(STOPPED) {
            STOPPED.to_string()
        } else {
            text
        }
    };
    if let Some(part) = file.part.filter(|_| whole) {
        // A server that does not know parts: what comes before is thrown away.
        std::io::copy(&mut (&mut body).take(part.at), &mut std::io::sink()).map_err(said)?;
    }
    let input = Counted { inner: body.take(file.load_size()), loaded: 0, report, stop };
    // One byte more than expected is noticed, not written for ever.
    let mut content: Box<dyn Read> = match file.part {
        Some(_) => Box::new(flate2::read::DeflateDecoder::new(input).take(file.size + 1)),
        None => Box::new(input),
    };
    let mut output = std::fs::File::create(target).map_err(|err| format!("{}: {err}", target.display()))?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let (mut block, mut written) = (vec![0; 1 << 16], 0);
    loop {
        let read = content.read(&mut block).map_err(said)?;
        if read == 0 {
            break;
        }
        output.write_all(&block[..read]).map_err(said)?;
        sum.update(&block[..read]);
        written += read as u64;
    }
    output.sync_all().map_err(said)?;
    let sum: String = sum.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    if written != file.size || !sum.eq_ignore_ascii_case(&file.sha256) {
        return Err("SHA-256".into());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    /// A small server that knows parts, or not.
    pub(crate) fn serve(content: Vec<u8>, parts: bool) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = [0; 4096];
                let length = stream.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
                let range =
                    request.lines().find_map(|line| line.strip_prefix("range: bytes=")?.split_once('-'));
                let range = range.filter(|_| parts).map(|(from, to)| {
                    // ("100-": from there to the end.)
                    (
                        from.parse::<usize>().unwrap(),
                        to.trim().parse::<usize>().map_or(content.len(), |to| to + 1),
                    )
                });
                let (status, bytes) = match range {
                    Some((from, to)) => ("206 Partial Content", &content[from..to]),
                    None => ("200 OK", &content[..]),
                };
                let length = bytes.len();
                let head =
                    format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(bytes));
            }
        });
        address
    }

    fn sum(content: &[u8]) -> String {
        let sum = ring::digest::digest(&ring::digest::SHA256, content);
        sum.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn file(name: &str, address: String, content: &[u8]) -> ModelFile {
        let size = content.len() as u64;
        ModelFile {
            system: String::new(),
            name: name.into(),
            address,
            size,
            sha256: sum(content),
            part: None,
        }
    }

    fn model(files: Vec<ModelFile>) -> Model {
        let (id, name) = ("m".to_string(), "M".to_string());
        Model {
            id,
            name,
            names: Default::default(),
            license: String::new(),
            page: String::new(),
            engine: false,
            files,
        }
    }

    #[test]
    fn a_model_is_loaded_checked_and_removed() {
        let folder = temp_dir("models");
        let content = "0123456789".repeat(30_000).into_bytes();
        let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        packed.write_all(&content).unwrap();
        let packed = packed.finish().unwrap();
        let archive = [&b"before"[..], &packed, b"after"].concat();
        let part = Some(Part { at: 6, size: packed.len() as u64 });
        let other = ModelFile { system: "another-computer".into(), ..file("no", "x".into(), b"") };
        let model = model(vec![
            file("a.onnx", serve(content.clone(), true), &content),
            ModelFile { part, ..file("engine/b.so", serve(archive.clone(), true), &content) },
            ModelFile { part, ..file("engine/c.so", serve(archive, false), &content) },
            other,
        ]);
        assert!(model.is_offered() && !model.is_there(&folder));
        assert_eq!(model.load_size(), content.len() as u64 + 2 * packed.len() as u64);
        let (stop, last) = (AtomicBool::new(false), std::cell::Cell::new((0, 0)));
        load(&[&model], &folder, &|loaded, all| last.set((loaded, all)), &stop).unwrap();
        assert!(model.is_there(&folder));
        assert_eq!(last.get(), (model.load_size(), model.load_size()));
        for name in ["a.onnx", "engine/b.so", "engine/c.so"] {
            assert_eq!(std::fs::read(folder.join(name)).unwrap(), content, "{name}");
        }
        // Nothing is loaded twice; what is not ours stays.
        load(&[&model], &folder, &|_, _| panic!("loaded again"), &stop).unwrap();
        std::fs::write(folder.join("own.txt"), "x").unwrap();
        model.remove(&folder).unwrap();
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn a_wrong_one_leaves_nothing_behind() {
        let folder = temp_dir("models-wrong");
        let content = vec![7; 200_000];
        let good = || file("a", serve(content.clone(), true), &content);
        let try_it = |file: ModelFile, stop: bool| {
            let result = load(&[&model(vec![file])], &folder, &|_, _| {}, &AtomicBool::new(stop));
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
            result
        };
        assert_eq!(try_it(ModelFile { sha256: "0".repeat(64), ..good() }, false), Err("SHA-256".into()));
        assert_eq!(try_it(ModelFile { size: 100, ..good() }, false), Err("SHA-256".into()));
        assert!(try_it(ModelFile { size: 300_000, ..good() }, false).is_err());
        assert_eq!(try_it(good(), true), Err(STOPPED.into()));
    }

    #[test]
    fn a_large_one_goes_on_where_it_was() {
        let folder = temp_dir("models-onward");
        let content = "0123456789".repeat(30_000).into_bytes();
        let (go, halt) = (AtomicBool::new(false), AtomicBool::new(true));
        for parts in [true, false] {
            let file = file("big", serve(content.clone(), parts), &content);
            // Stopped at once: the beginning that was there before stays.
            std::fs::write(folder.join("big.part"), &content[..100_000]).unwrap();
            assert_eq!(load_onward(&file, &folder, &|_| (), &halt), Err(STOPPED.into()));
            let first = std::cell::Cell::new(0);
            let report = |loaded| first.set(if first.get() == 0 { loaded } else { first.get() });
            std::fs::write(folder.join("big.part"), &content[..100_000]).unwrap();
            load_onward(&file, &folder, &report, &go).unwrap();
            assert_eq!(first.get() > 100_000, parts);
            assert_eq!(std::fs::read(folder.join("big")).unwrap(), content);
            std::fs::remove_file(folder.join("big")).unwrap();
        }
        // A wrong beginning is noticed, and does not stay.
        std::fs::write(folder.join("big.part"), vec![1; 100]).unwrap();
        let file = file("big", serve(content.clone(), true), &content);
        assert_eq!(load_onward(&file, &folder, &|_| (), &go), Err("SHA-256".into()));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn only_a_clean_description_is_taken() {
        let good = file("a/b.onnx", "https://example.org/b".into(), b"x");
        assert!(model(vec![good.clone()]).check().is_ok());
        for bad in [
            ModelFile { name: "../b".into(), ..good.clone() },
            ModelFile { name: "/b".into(), ..good.clone() },
            ModelFile { address: "http://example.org/b".into(), ..good.clone() },
            ModelFile { sha256: "12".into(), ..good.clone() },
            ModelFile { size: 0, ..good },
        ] {
            assert!(model(vec![bad]).check().is_err());
        }
    }

    #[test]
    fn the_folder_can_be_carried_along() {
        let home = temp_dir("models-home");
        let earlier = home.join("earlier");
        // Nothing chosen: beside the program, unless an earlier version has put something elsewhere.
        assert_eq!(folder_in(" ", &home, Some(earlier.clone()), None), home.join("models"));
        std::fs::create_dir_all(earlier.join("image-ai")).unwrap();
        assert_eq!(folder_in("", &home, Some(earlier.clone()), Some(home.join("ai"))), earlier);
        assert_eq!(
            folder_in("models", &home, Some(earlier.clone()), Some(home.join("ai"))),
            home.join("models")
        );
        assert_eq!(folder_in("", &home, None, Some(home.join("ai"))), home.join("ai/exoimageviewer"));
        std::fs::create_dir_all(home.join("models/image-ai")).unwrap();
        assert_eq!(folder_in("", &home, Some(earlier), Some(home.join("ai"))), home.join("models"));
        let beside = home.join("data").join("models");
        assert_eq!(setting_in(&beside.display().to_string(), &home), "data/models");
        assert_eq!(folder_in("data/models", &home, None, None), beside);
        // Somewhere else it stays as it was typed, and the folder of the program itself is no folder for models.
        let other = std::env::temp_dir().join("models-elsewhere").display().to_string();
        assert_eq!(setting_in(&other, &home), other);
        assert_eq!(folder_in(&other, &home, None, None), PathBuf::from(&other));
        assert_eq!(setting_in(&home.display().to_string(), &home), home.display().to_string());
    }
}
