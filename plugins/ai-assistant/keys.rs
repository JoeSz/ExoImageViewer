// The API keys of services in the internet: they lie in the store of the system (KDE Wallet or GNOME's keyring, Windows
// Credential Manager, macOS Keychain). They are in no file, no log and no error text, and the viewer cannot ask for them.

use keyring::{Entry, Error};
use ureq::http::Uri;

const PROGRAM: &str = "ExoImageViewer";

/// One key for each server: by its name, not by the whole address.
fn entry(url: &str) -> Result<Entry, String> {
    let uri: Uri = url.parse().map_err(|_| "unknown address".to_string())?;
    let host = uri.host().ok_or("unknown address")?;
    Entry::new(PROGRAM, host).map_err(why)
}

pub fn read(url: &str) -> Option<String> {
    entry(url).ok()?.get_password().ok().filter(|key| !key.is_empty())
}

/// An empty key removes the old one.
pub fn write(url: &str, key: &str) -> Result<(), String> {
    let entry = entry(url)?;
    if !key.is_empty() {
        return entry.set_password(key).map_err(why);
    }
    match entry.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(err) => Err(why(err)),
    }
}

/// (The viewer knows this beginning: src/app/assistant.rs.)
fn why(err: Error) -> String {
    format!("no store: {err}")
}
