// Plugins of this project that do not come with the program, because they are large: they are loaded down when the user
// presses the button in Settings → Plugins, and lie in a folder of their own, "plugins/downloaded".
//
// The file belongs to the same release as this program: its size and sum are built in (tools/plugin-zip.sh), so nothing else
// can come. A program that was built without them does not offer it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::models::{ModelFile, Part};

/// The folder in that of the user's plugins.
pub const FOLDER: &str = "downloaded";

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

/// Where loaded plugins are.
pub fn folder() -> Option<PathBuf> {
    Some(crate::plugins::own_folder()?.join(FOLDER))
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

/// It is another version than this one that is there. (Always the one that belongs to this program.)
pub fn is_newer(offer: &Offer, version: &str) -> bool {
    described(offer).is_some_and(|plugin| plugin.version != version)
}

/// Loads it into its folder in `into`, also over an older one. Waits: not on the UI thread; its program must not run.
pub fn load(offer: &Offer, into: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<(), String> {
    let folder = into.join(offer.id);
    let said = |err: std::io::Error| format!("{}: {err}", folder.display());
    crate::models::load_file(&offer.file, &folder, report, stop)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let all = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(folder.join(&offer.file.name), all).map_err(said)?;
    }
    // It comes last: with it the folder is a plugin.
    std::fs::write(folder.join("plugin.toml"), offer.description).map_err(said)
}

/// Removes a loaded one again. Its program must not run.
pub fn remove(id: &str) -> Result<(), String> {
    remove_from(&folder().ok_or("no folder")?, id)
}

fn remove_from(downloaded: &Path, id: &str) -> Result<(), String> {
    let folder = downloaded.join(id);
    let said = |err: std::io::Error| format!("{}: {err}", folder.display());
    // Only what was loaded; the folder stays if the user has put something else into it.
    std::fs::remove_file(folder.join("plugin.toml")).map_err(said)?;
    std::fs::remove_file(folder.join(format!("{id}{}", std::env::consts::EXE_SUFFIX))).map_err(said)?;
    let _ = std::fs::remove_dir(&folder);
    let _ = std::fs::remove_dir(downloaded);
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

        let downloaded = temp_dir("downloads").join(FOLDER);
        let stop = AtomicBool::new(false);
        load(&wanted, &downloaded, &|_| {}, &stop).unwrap();
        let folder = downloaded.join(wanted.id);
        let program = folder.join(&wanted.file.name);
        assert_eq!(std::fs::read(&program).unwrap(), content);
        let found = crate::plugins::read(&folder).unwrap();
        assert!(!is_newer(&wanted, &found.version) && is_newer(&wanted, "0.9"));
        assert_eq!((found.id.as_str(), found.path().unwrap()), (crate::plugins::TEXTS, program));
        // Another content than the one that was built in: the one that is there stays.
        wanted.file.sha256 = "0".repeat(64);
        assert!(load(&wanted, &downloaded, &|_| {}, &stop).is_err());
        assert!(crate::plugins::read(&folder).is_ok());
        remove_from(&downloaded, wanted.id).unwrap();
        assert!(!downloaded.exists());
        assert!(remove_from(&downloaded, wanted.id).is_err());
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
