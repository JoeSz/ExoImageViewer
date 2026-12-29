// The models of a plugin (round 4, task 50): files that are too large to come with the program. plugin.toml names them; they
// are loaded down only when the user presses the button, checked, and kept in one folder for all plugins: which one is said here. The
// rest: crates/exoimage-core/src/plugins/models.rs, and the window's part app/models.rs.

use std::path::{Path, PathBuf};

pub use exoimage_core::plugins::models::{load, Model};
pub use exoimage_core::setup::download::{load_file, ModelFile, Part, STOPPED};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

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
