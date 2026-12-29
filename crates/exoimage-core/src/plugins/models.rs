// The models of a plugin: files that are too large to come with it. plugin.toml names them; they are loaded down only when the user
// presses the button, and checked. Where they are kept is a matter of the program.

use std::path::{Component, Path};
use std::sync::atomic::AtomicBool;

use serde::Deserialize;

use crate::setup::download::{load_file, ModelFile};

/// No model is larger.
const LARGEST: u64 = 20 << 30;

/// `[[model]]`
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    /// The name in other languages.
    #[serde(default)]
    pub names: super::Names,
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
    use crate::setup::download::{Part, STOPPED};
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
}
