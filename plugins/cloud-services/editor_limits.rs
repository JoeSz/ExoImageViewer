// The service that changes pictures. (In the plugin "ai-image-edit" another file stands in this place. The ChatGPT plan is not
// here: it does not draw for other programs.)

use super::net::Place;

pub const MOST: Place = Place::Internet;

/// Programs on this computer are the work of the other plugin.
pub const LOOKED_FOR: &[(&str, &str)] = &[];

/// Only asked if the user has allowed that, and has given a key.
pub const SERVICES: &[(&str, &str)] = &[("OpenAI", "https://api.openai.com/v1")];

pub fn key_for(url: &str) -> Result<Option<String>, String> {
    Ok(crate::keys::read(url))
}
