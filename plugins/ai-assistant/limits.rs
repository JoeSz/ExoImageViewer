// What this plugin can reach: this computer and the own network, whatever the settings say. It knows no service in the internet
// and has no key for one. (The plugin "cloud-services" has another file in this place.)

use super::net::Place;
use super::server::Kind;

/// Nothing farther than this is ever connected.
pub const MOST: Place = Place::Network;

/// Name, address and language of the programs that are looked for.
pub const LOOKED_FOR: &[(&str, &str, Kind)] = &[
    ("Ollama", "http://127.0.0.1:11434", Kind::Ollama),
    ("LM Studio", "http://127.0.0.1:1234/v1", Kind::OpenAi),
    ("Lemonade", "http://127.0.0.1:13305/v1", Kind::OpenAi),
];

pub const SERVICES: &[(&str, &str, Kind)] = &[];

pub fn key_for(_url: &str) -> Result<Option<String>, String> {
    Ok(None)
}
