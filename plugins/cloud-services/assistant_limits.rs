// The services for texts, and how they know the user. (In the plugin "ai-assistant" another file stands in this place.)

use super::net::Place;
use super::server::Kind;

pub const MOST: Place = Place::Internet;

/// Programs on this computer are the work of the other plugin.
pub const LOOKED_FOR: &[(&str, &str, Kind)] = &[];

/// Only asked if the user has allowed that, and has given a key or has signed in.
pub const SERVICES: &[(&str, &str, Kind)] = &[
    ("OpenAI", "https://api.openai.com/v1", Kind::OpenAi),
    ("ChatGPT", crate::sign_in::PLAN_ADDRESS, Kind::Responses),
];

pub fn key_for(url: &str) -> Result<Option<String>, String> {
    if url == crate::sign_in::PLAN_ADDRESS {
        crate::sign_in::token(&crate::sign_in::Places::usual(), &crate::keys::Store)
    } else {
        Ok(crate::keys::read(url))
    }
}
