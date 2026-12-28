// The model that changes a painted part of the picture: what the user has chosen. The work is done by the plugin
// (plugins/ai-image-edit); its page in the settings: src/app/image_editor.rs.

use serde::{Deserialize, Serialize};

use crate::assistant::REACHES;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageEditorSettings {
    /// The address of the server; "": none is chosen yet.
    pub server: String,
    pub model: String,
    /// How far a picture may go: "here", "network" (the own one), "internet".
    pub reach: String,
    /// Where the chosen model runs: the same three.
    pub place: String,
    /// The file that starts the program with the model; "": the user does it.
    pub starter: String,
    /// Start it without asking when the panel opens.
    pub starts_by_itself: bool,
    /// Where ComfyUI is set up, and where the models for it go; "": the usual places (src/app/image_editor.rs).
    pub program_folder: String,
    pub models_folder: String,
}

impl Default for ImageEditorSettings {
    fn default() -> Self {
        let nothing = String::new;
        ImageEditorSettings {
            server: nothing(),
            model: nothing(),
            reach: REACHES[0].into(),
            place: nothing(),
            starter: nothing(),
            starts_by_itself: false,
            program_folder: nothing(),
            models_folder: nothing(),
        }
    }
}

impl ImageEditorSettings {
    /// Something is chosen: only then it is in the menu.
    pub fn is_ready(&self) -> bool {
        !self.server.is_empty() && !self.model.is_empty()
    }

    /// What the plugin is told.
    pub fn told(&self) -> Vec<(&'static str, String)> {
        vec![
            ("of", "editor".into()),
            ("farthest", self.reach.clone()),
            ("server", self.server.clone()),
            ("model", self.model.clone()),
        ]
    }

    /// The chosen server is farther away than what is allowed now.
    pub fn forget_the_far_one(&mut self) {
        let how_far = |place: &str| REACHES.iter().position(|one| *one == place).unwrap_or(0);
        if how_far(&self.place) > how_far(&self.reach) {
            // Only what was chosen with that server; all else stays as the user has set it.
            (self.server, self.model, self.place) = Default::default();
        }
    }
}

/// Where ComfyUI answers if nothing else is said.
pub const COMFY: &str = "http://127.0.0.1:8188";
/// Where the programs with models answer on this computer.
pub const HERE: [&str; 5] = [
    "http://127.0.0.1:13305/v1",
    "http://127.0.0.1:8368/v1",
    COMFY,
    // Comfy Desktop, the program with its own window.
    "http://127.0.0.1:8000",
    "http://127.0.0.1:7860",
];

/// One of those that the plugins look for by themselves (`limits` in plugins/ai-image-edit and plugins/cloud-services).
pub fn is_known(url: &str) -> bool {
    url.is_empty() || url == "https://api.openai.com/v1" || HERE.contains(&url)
}

/// What was typed as an address: "192.168.1.20:13305". All of these servers have their part of the address in common.
pub fn address(typed: &str) -> String {
    let address = crate::assistant::address(typed);
    let path =
        address.split_once("://").map_or("", |(_, rest)| rest.split_once('/').map_or("", |(_, path)| path));
    if path.is_empty() {
        format!("{address}/v1")
    } else {
        address
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_typed_and_what_is_allowed() {
        assert_eq!(address("192.168.1.20:13305 "), "http://192.168.1.20:13305/v1");
        assert_eq!(address("https://example.com/v1/openai/"), "https://example.com/v1/openai");
        let mut far = ImageEditorSettings {
            server: "https://api.openai.com/v1".into(),
            model: "m".into(),
            reach: "internet".into(),
            place: "internet".into(),
            starter: "/opt/ComfyUI/main.py".into(),
            starts_by_itself: true,
            ..Default::default()
        };
        far.forget_the_far_one();
        assert!(far.is_ready());
        far.reach = "network".into();
        far.forget_the_far_one();
        assert!(!far.is_ready() && far.reach == "network" && !far.starter.is_empty());
    }
}
