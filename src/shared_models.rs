// The common folder of all AI programs on this computer ("~/.ai/models"): every model is there once, and all of them use it.
// Below it each has its own place: "comfyui" with the folders that ComfyUI knows, "exoimageviewer" for the models of our plugins.

use std::path::{Path, PathBuf};

/// The setting when the user does not want one although it was found.
const NONE: &str = "-";

/// `setting`: "" = the one that is found by itself.
pub fn folder(setting: &str) -> Option<PathBuf> {
    match setting.trim() {
        "" => found(),
        NONE => None,
        typed => Some(crate::settings::expand_home(typed)),
    }
}

/// What scripts have set, or the usual place; only if it is there.
fn found() -> Option<PathBuf> {
    let told = std::env::var_os("AI_MODELS").map(PathBuf::from);
    let usual = directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".ai").join("models"));
    [told, usual].into_iter().flatten().find(|folder| folder.is_absolute() && folder.is_dir())
}

/// What the settings keep for this text of the field.
pub fn setting_for(typed: &str) -> String {
    setting_in(typed, found().as_deref())
}

fn setting_in(typed: &str, found: Option<&Path>) -> String {
    let typed = typed.trim();
    match found {
        Some(_) if typed.is_empty() => NONE.into(),
        Some(found) if crate::settings::expand_home(typed) == found => String::new(),
        _ => typed.into(),
    }
}

/// The usual place of a program that is set up for the user: beside this common folder if it is that of "~/.ai", else beside the viewer.
/// Never in it: people save their models, and a program has many thousand files.
pub fn beside(common: Option<&Path>, program: &str) -> PathBuf {
    let own = common
        .and_then(Path::parent)
        .filter(|parent| parent.file_name().is_some_and(|name| name == ".ai"))
        .map(Path::to_path_buf);
    let home = || crate::models::beside_the_program().parent().map(Path::to_path_buf).unwrap_or_default();
    own.unwrap_or_else(home).join(program)
}

/// Where ComfyUI has its models in there.
pub fn of_comfyui(common: &Path) -> PathBuf {
    common.join("comfyui")
}

/// Where the models of our plugins are.
pub fn of_this_program(common: &Path) -> PathBuf {
    common.join("exoimageviewer")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_programs_are_put() {
        assert_eq!(beside(Some(Path::new("/home/a/.ai/models")), "ollama"), Path::new("/home/a/.ai/ollama"));
        let viewer = crate::models::beside_the_program().with_file_name("ollama");
        assert_eq!(beside(Some(Path::new("/data/models")), "ollama"), viewer);
        assert_eq!(beside(None, "ollama"), viewer);
    }

    #[test]
    fn what_is_kept() {
        let there = std::env::temp_dir().join("ai-models-there");
        let other = std::env::temp_dir().join("ai-models-other").display().to_string();
        // Found by itself: nothing is written down, so it follows if the folder moves.
        assert_eq!(setting_in(&there.display().to_string(), Some(&there)), "");
        assert_eq!(setting_in("  ", Some(&there)), "-");
        assert_eq!(setting_in("", None), "");
        assert_eq!(setting_in(&other, Some(&there)), other);
        assert_eq!(folder(&other), Some(PathBuf::from(&other)));
        assert_eq!(folder("-"), None);
    }
}
