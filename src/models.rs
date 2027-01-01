// The models of a plugin (round 4, task 50): files that are too large to come with the program. plugin.toml names them; they
// are loaded down only when the user presses the button, checked, and kept in one folder for all plugins: which one is said here. The
// rest: crates/exoimage-core/src/plugins/models.rs, and the window's part app/models.rs.

use std::path::{Path, PathBuf};

pub use exoimage_core::plugins::models::{load, Model};
pub use exoimage_core::setup::download::{load_file, ModelFile, Part, STOPPED};

/// The folder for all models: the one of the settings, else "models" with the data of the program. A relative one belongs to the folder
/// of the data: so all of it can be carried to another computer.
/// `common`: the folder of all AI programs, if there is one; it is the usual place then.
pub fn folder(setting: &str, common: Option<PathBuf>) -> PathBuf {
    // (Our own models may have been left where they were: then that place counts for all.)
    let known = crate::storage::data(crate::storage::MODELS);
    let known = known.parent().filter(|_| is_filled(&known)).map(Path::to_path_buf);
    folder_in(setting, &home(), known, &crate::storage::old_homes(), common)
}

fn folder_in(
    setting: &str,
    home: &Path,
    known: Option<PathBuf>,
    old: &[PathBuf],
    common: Option<PathBuf>,
) -> PathBuf {
    let usual = home.join("models");
    if setting.trim().is_empty() {
        // (What is loaded already is not loaded again, wherever it lies.)
        let common = common.map(|common| crate::shared_models::of_this_program(&common));
        return known.or_else(|| is_filled(&usual).then(|| usual.clone())).or(common).unwrap_or(usual);
    }
    // (An absolute one stays as it is.)
    let setting = crate::settings::expand_home(setting);
    let here = home.join(&setting);
    if setting.is_absolute() || here.exists() {
        return here;
    }
    old.iter().map(|old| old.join(&setting)).find(|folder| is_filled(folder)).unwrap_or(here)
}

fn is_filled(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut files| files.next().is_some())
}

/// The models of one plugin in `folder`. Up to version 0.49 the folder for all models was elsewhere, and only our own models come
/// along by name: what others have there, and ComfyUI, is used where it is.
pub fn of_plugin(folder: &Path, id: &str) -> PathBuf {
    of_plugin_in(folder, id, &home(), &crate::storage::old_homes())
}

fn of_plugin_in(folder: &Path, id: &str, home: &Path, old: &[PathBuf]) -> PathBuf {
    let here = folder.join(id);
    if here.exists() {
        return here;
    }
    // (The common folder of all AI programs is not in the home; before there was one, the models lay in "models", too.)
    let inside = folder.strip_prefix(home).unwrap_or(Path::new("models"));
    old.iter().map(|old| old.join(inside).join(id)).find(|folder| is_filled(folder)).unwrap_or(here)
}

fn home() -> PathBuf {
    crate::storage::data_home()
}

/// The usual one.
pub fn usual_folder() -> PathBuf {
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
        let (ai, none) = (Some(home.join("ai")), &[][..]);
        // Nothing chosen: with the data of the program, unless there is a common folder or something is there already.
        assert_eq!(folder_in(" ", &home, None, none, None), home.join("models"));
        assert_eq!(folder_in("", &home, None, none, ai.clone()), home.join("ai/exoimageviewer"));
        assert_eq!(folder_in("", &home, Some(home.join("left")), none, ai.clone()), home.join("left"));
        assert_eq!(folder_in("models", &home, None, none, ai.clone()), home.join("models"));
        std::fs::create_dir_all(home.join("models/image-ai")).unwrap();
        assert_eq!(folder_in("", &home, None, none, ai), home.join("models"));
        let beside = home.join("data").join("models");
        assert_eq!(setting_in(&beside.display().to_string(), &home), "data/models");
        assert_eq!(folder_in("data/models", &home, None, none, None), beside);
        // Somewhere else it stays as it was typed, and the folder of the program itself is no folder for models.
        let other = std::env::temp_dir().join("models-elsewhere").display().to_string();
        assert_eq!(setting_in(&other, &home), other);
        assert_eq!(folder_in(&other, &home, None, none, None), PathBuf::from(&other));
        assert_eq!(setting_in(&home.display().to_string(), &home), home.display().to_string());
    }

    #[test]
    fn what_was_left_at_the_old_place_is_found() {
        let (home, old) = (temp_dir("models-new"), temp_dir("models-old"));
        let all = [old.join("nothing"), old.clone()];
        let comfyui = old.join("models/ai-image-edit/comfyui");
        std::fs::create_dir_all(&comfyui).unwrap();
        std::fs::create_dir_all(old.join("large/one")).unwrap();
        let models = home.join("models");
        assert_eq!(of_plugin_in(&models, "ai-image-edit", &home, &all).join("comfyui"), comfyui);
        // Also when there is a common folder of all AI programs now.
        assert_eq!(of_plugin_in(&old.join("ai"), "ai-image-edit", &home, &all).join("comfyui"), comfyui);
        // A new one goes to the new place, and there it counts.
        assert_eq!(of_plugin_in(&models, "other", &home, &all), models.join("other"));
        std::fs::create_dir_all(models.join("ai-image-edit")).unwrap();
        assert_eq!(of_plugin_in(&models, "ai-image-edit", &home, &all), models.join("ai-image-edit"));
        // A folder that the user has named, relative to the old place.
        assert_eq!(folder_in("large", &home, None, &all, None), old.join("large"));
    }
}
