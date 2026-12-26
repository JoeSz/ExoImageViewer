// Plugins of this project that do not come with the program, because they are large: they are loaded down when the user
// presses the button in Settings → Plugins. Such a plugin has its usual place, "plugins/NAME" with its plugin.toml, which comes
// with the program; what was loaded lies in the folder "downloaded" in there.
//
// The file belongs to the same release as this program: its size and sum are built in (tools/plugin-zip.sh), so nothing else
// can come. A program that was built without them does not offer it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::models::{ModelFile, Part};

/// The folder in that of the plugin.
const FOLDER: &str = "downloaded";

/// "text-documents-linux-x86_64.zip: where the program begins in it, its packed size, its size, its sum".
const TEXT_DOCUMENTS: Option<&str> = option_env!("EXOIMAGEVIEWER_TEXT_DOCUMENTS");

/// A plugin that can be loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub id: &'static str,
    /// Its plugin.toml, which comes with this program.
    pub description: &'static str,
    /// The program of the plugin inside the .zip of the release.
    pub file: ModelFile,
}

/// Where the loaded part of this plugin goes: beside the settings, because it can always be written there. (Usually that is the
/// folder of the program, so it is the one with plugin.toml; not for an AppImage, which is only one file.)
fn folder_for(id: &str) -> Option<PathBuf> {
    Some(crate::plugins::own_folder()?.join(id).join(FOLDER))
}

/// Where the loaded part of a plugin may be. `plugin`: its folder.
pub fn folders_of(plugin: &Path, id: &str) -> Vec<PathBuf> {
    std::iter::once(plugin.join(FOLDER)).chain(folder_for(id)).collect()
}

/// This program was loaded, it did not come with the viewer.
pub fn was_loaded(program: &Path) -> bool {
    program.parent().and_then(Path::file_name).is_some_and(|folder| folder == FOLDER)
}

pub fn offers() -> Vec<Offer> {
    let built = TEXT_DOCUMENTS.zip(crate::update::repository());
    built.and_then(|(said, project)| offer(said, project)).into_iter().collect()
}

fn offer(said: &str, project: &str) -> Option<Offer> {
    let words: Vec<&str> = said.split_whitespace().collect();
    let [archive, at, packed, size, sum] = words[..] else { return None };
    let id = crate::plugins::TEXTS;
    let file = ModelFile {
        system: String::new(),
        name: format!("{id}{}", std::env::consts::EXE_SUFFIX),
        address: format!("{project}/releases/download/v{}/{archive}", env!("CARGO_PKG_VERSION")),
        size: size.parse().ok()?,
        sha256: sum.to_string(),
        part: Some(Part { at: at.parse().ok()?, size: packed.parse().ok()? }),
    };
    let plain = archive.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (plain && sum.len() == 64).then_some(Offer {
        id,
        description: include_str!("../plugins/text-documents/plugin.toml"),
        file,
    })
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
    load_into(offer, &folder_for(offer.id).ok_or("no folder")?, report, stop)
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
        let mut wanted = offer(&said, "https://github.com/a/b").unwrap();
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            wanted.file.address,
            format!("https://github.com/a/b/releases/download/v{version}/text-documents.zip")
        );
        wanted.file.address = crate::models::tests::serve(archive, true);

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
            assert_eq!(offer(said, "https://github.com/a/b"), None, "{said}");
        }
        assert!(offer(&format!("a.zip 1 2 3 {sum}"), "https://github.com/a/b").is_some());
    }
}
