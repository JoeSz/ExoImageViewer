// The models of a plugin (round 4, task 50): files that are too large to come with the program. plugin.toml names them; they
// are loaded down only when the user presses the button, checked, and kept in one folder for all plugins. The window's part
// is app/models.rs.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::Deserialize;

/// No model is larger.
const LARGEST: u64 = 20 << 30;
pub use exoimage_core::setup::download::{load_file, ModelFile, Part, STOPPED};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{serve, temp_dir};
    use std::io::Write;

    fn file(name: &str, address: String, content: &[u8]) -> ModelFile {
        let sum = ring::digest::digest(&ring::digest::SHA256, content);
        let sha256 = sum.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        let size = content.len() as u64;
        ModelFile { system: String::new(), name: name.into(), address, size, sha256, part: None }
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
