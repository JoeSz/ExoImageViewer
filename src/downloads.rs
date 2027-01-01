// Plugins of this project that do not come with the program, because they are large: they are loaded down when the user
// presses the button in Settings → Plugins. Such a plugin has its usual place, "plugins/NAME" with its plugin.toml, which comes
// with the program; what was loaded lies in a folder "downloaded" with the data of the program.
//
// The file belongs to the same release as this program: its size and sum are built in (tools/plugin-zip.sh), so nothing else
// can come. A program that was built without them does not offer it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::models::{ModelFile, Part};

/// The name of the folder with what was loaded.
const FOLDER: &str = "downloaded";

/// Each with its plugin.toml, and with "text-documents-linux-x86_64.zip: where the program begins in it, its packed size, its
/// size, its sum".
const ALL: [(&str, &str, Option<&str>); 1] = [(
    crate::plugins::TEXTS,
    include_str!("../plugins/text-documents/plugin.toml"),
    option_env!("EXOIMAGEVIEWER_TEXT_DOCUMENTS"),
)];

/// A plugin that does not come with the program.
pub fn is_one(id: &str) -> bool {
    ALL.iter().any(|(of, ..)| *of == id)
}

/// A plugin that can be loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub id: &'static str,
    /// Its plugin.toml, which comes with this program.
    pub description: &'static str,
    /// The program of the plugin inside the .zip of the release.
    pub file: ModelFile,
}

/// Where the loaded part of this plugin goes: to the data of the program, because it can always be written there.
fn folder_for(id: &str) -> PathBuf {
    crate::storage::data("plugins").join(id).join(FOLDER)
}

/// Where the loaded part of a plugin may be: the newest place first. Up to version 0.49 it was in the folder of the plugin (`plugin`), or
/// in that of the user's own plugins.
pub fn folders_of(plugin: &Path, id: &str) -> Vec<PathBuf> {
    let own = crate::plugins::own_folder().map(|own| own.join(id).join(FOLDER));
    [folder_for(id), plugin.join(FOLDER)].into_iter().chain(own).collect()
}

/// This program was loaded, it did not come with the viewer.
pub fn was_loaded(program: &Path) -> bool {
    program.parent().and_then(Path::file_name).is_some_and(|folder| folder == FOLDER)
}

pub fn offers() -> Vec<Offer> {
    let Some(project) = crate::update::repository() else { return Vec::new() };
    ALL.iter().filter_map(|(id, description, said)| offer(id, description, (*said)?, project)).collect()
}

fn offer(id: &'static str, description: &'static str, said: &str, project: &str) -> Option<Offer> {
    let words: Vec<&str> = said.split_whitespace().collect();
    let [archive, at, packed, size, sum] = words[..] else { return None };
    let file = ModelFile {
        system: String::new(),
        name: format!("{id}{}", std::env::consts::EXE_SUFFIX),
        address: format!("{project}/releases/download/v{}/{archive}", env!("CARGO_PKG_VERSION")),
        size: size.parse().ok()?,
        sha256: sum.to_string(),
        part: Some(Part { at: at.parse().ok()?, size: packed.parse().ok()? }),
    };
    let plain = archive.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (plain && sum.len() == 64).then_some(Offer { id, description, file })
}

/// Its name and version, as plugin.toml says them.
pub fn described(offer: &Offer) -> Option<crate::plugins::Plugin> {
    toml::from_str(offer.description).ok()
}

/// The program that is there is another one than the one that belongs to this viewer.
pub fn is_other(offer: &Offer, program: &Path) -> bool {
    std::fs::metadata(program).is_ok_and(|meta| meta.len() != offer.file.size)
}

/// Loads it into its place, also over an older one. Waits: not on the UI thread; its program must not run.
pub fn load(offer: &Offer, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<(), String> {
    load_into(offer, &folder_for(offer.id), report, stop)
}

fn load_into(offer: &Offer, folder: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<(), String> {
    crate::models::load_file(&offer.file, folder, report, stop)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let program = folder.join(&offer.file.name);
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .map_err(|err| format!("{}: {err}", program.display()))?;
    }
    Ok(())
}

/// Removes a loaded program again. It must not run.
pub fn remove(program: &Path) -> Result<(), String> {
    if !was_loaded(program) {
        return Err(program.display().to_string());
    }
    std::fs::remove_file(program).map_err(|err| format!("{}: {err}", program.display()))?;
    // The folders stay if something else is in them.
    for folder in program.ancestors().skip(1).take(2) {
        if std::fs::remove_dir(folder).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;
    use std::io::Write;

    fn texts(said: &str) -> Option<Offer> {
        let (id, description, _) = ALL[0];
        offer(id, description, said, "https://github.com/a/b")
    }

    #[test]
    fn a_plugin_is_loaded_and_removed() {
        let content = b"#!/bin/sh\necho a plugin\n".repeat(50);
        let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        packed.write_all(&content).unwrap();
        let packed = packed.finish().unwrap();
        let archive = [&b"the head of the archive"[..], &packed, b"the rest"].concat();
        let sum = ring::digest::digest(&ring::digest::SHA256, &content);
        let sum: String = sum.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        let said = format!("text-documents.zip 23 {} {} {sum}", packed.len(), content.len());
        let mut wanted = texts(&said).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            wanted.file.address,
            format!("https://github.com/a/b/releases/download/v{version}/text-documents.zip")
        );
        wanted.file.address = crate::test_fixtures::serve(archive, true);

        let plugin = temp_dir("downloads").join(wanted.id);
        let folder = plugin.join(FOLDER);
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("plugin.toml"), wanted.description).unwrap();
        assert!(crate::plugins::read(&plugin).is_err(), "not loaded yet");
        let stop = AtomicBool::new(false);
        load_into(&wanted, &folder, &|_| {}, &stop).unwrap();
        let program = folder.join(&wanted.file.name);
        assert_eq!(std::fs::read(&program).unwrap(), content);
        let found = crate::plugins::read(&plugin).unwrap();
        assert_eq!((found.id.as_str(), found.path().unwrap()), (crate::plugins::TEXTS, program.clone()));
        assert!(was_loaded(&program) && !is_other(&wanted, &program));
        // Another content than the one that was built in: the one that is there stays.
        wanted.file.sha256 = "0".repeat(64);
        assert!(load_into(&wanted, &folder, &|_| {}, &stop).is_err());
        assert_eq!(std::fs::read(&program).unwrap(), content);
        std::fs::write(&program, "older").unwrap();
        assert!(is_other(&wanted, &program));
        // Only the loaded part goes: the plugin can be loaded again.
        remove(&program).unwrap();
        assert!(!folder.exists() && plugin.join("plugin.toml").is_file());
        assert!(remove(&program).is_err() && remove(&plugin.join("plugin.toml")).is_err());
    }

    #[test]
    fn nonsense_is_no_offer() {
        let sum = "a".repeat(64);
        for said in ["", "a.zip 1 2 3", &format!("../a.zip 1 2 3 {sum}"), &format!("a.zip x 2 3 {sum}")] {
            assert_eq!(texts(said), None, "{said}");
        }
        assert!(texts(&format!("a.zip 1 2 3 {sum}")).is_some());
        for (id, description, _) in ALL {
            let plugin: crate::plugins::Plugin = toml::from_str(description).unwrap();
            assert!(plugin.file == id && is_one(id), "{id}");
        }
    }
}
