// What this plugin can reach: this computer and the own network, whatever the settings say. It knows no service in the internet
// and has no key for one. (The plugin "cloud-services" has another file in this place.)

use super::net::Place;

/// Nothing farther than this is ever connected.
pub const MOST: Place = Place::Network;

/// Name and address of the programs that are looked for.
pub const LOOKED_FOR: &[(&str, &str)] = &[
    ("Lemonade", "http://127.0.0.1:13305/v1"),
    ("stable-diffusion.cpp", "http://127.0.0.1:8368/v1"),
    ("ComfyUI", "http://127.0.0.1:8188"),
    ("Comfy Desktop", "http://127.0.0.1:8000"),
    ("Automatic1111 / Forge", "http://127.0.0.1:7860"),
];

pub const SERVICES: &[(&str, &str)] = &[];

pub fn key_for(_url: &str) -> Result<Option<String>, String> {
    Ok(None)
}
