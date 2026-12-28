// The API keys of services in the internet, and the sign-in with ChatGPT: they lie in the store of the system (KDE Wallet or
// GNOME's keyring, Windows Credential Manager, macOS Keychain). They are in no file, no log and no error text, and the viewer cannot
// ask for them.

use keyring::{Entry, Error};
use ureq::http::Uri;

const PROGRAM: &str = "ExoImageViewer";

/// Windows takes no more than 1280 signs in one entry: longer ones are cut into pieces.
const PIECE: usize = 1000;
const MOST_PIECES: usize = 32;

/// One key for each server: by its name, not by the whole address.
fn host(url: &str) -> Result<String, String> {
    let uri: Uri = url.parse().map_err(|_| "unknown address".to_string())?;
    Ok(uri.host().ok_or("unknown address")?.to_string())
}

fn entry(name: &str) -> Result<Entry, String> {
    Entry::new(PROGRAM, name).map_err(why)
}

pub fn read(url: &str) -> Option<String> {
    entry(&host(url).ok()?).ok()?.get_password().ok().filter(|key| !key.is_empty())
}

/// An empty key removes the old one.
pub fn write(url: &str, key: &str) -> Result<(), String> {
    put(&host(url)?, key)
}

fn put(name: &str, text: &str) -> Result<(), String> {
    let entry = entry(name)?;
    if !text.is_empty() {
        return entry.set_password(text).map_err(why);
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

/// Where the sign-in is kept. (The tests have another one.)
pub trait Keeps {
    /// None: there is nothing.
    fn get(&self) -> Result<Option<String>, String>;
    /// An empty text removes it.
    fn set(&self, text: &str) -> Result<(), String>;
}

/// The store of the system.
pub struct Store;

fn name_of(piece: usize) -> String {
    format!("ChatGPT {}", piece + 1)
}

impl Keeps for Store {
    fn get(&self) -> Result<Option<String>, String> {
        let mut whole = String::new();
        for piece in 0..MOST_PIECES {
            match entry(&name_of(piece))?.get_password() {
                Ok(text) => whole += &text,
                Err(Error::NoEntry) => break,
                Err(err) => return Err(why(err)),
            }
            if whole.len() < (piece + 1) * PIECE {
                break;
            }
        }
        Ok((!whole.is_empty()).then_some(whole))
    }

    fn set(&self, text: &str) -> Result<(), String> {
        let pieces = pieces(text);
        if pieces.len() >= MOST_PIECES {
            return Err("no store: too long".into());
        }
        for (place, piece) in pieces.iter().enumerate() {
            put(&name_of(place), piece)?;
        }
        // What is left of a longer one. (The first gap is the end.)
        for place in pieces.len()..MOST_PIECES {
            if matches!(entry(&name_of(place))?.get_password(), Err(Error::NoEntry)) {
                break;
            }
            put(&name_of(place), "")?;
        }
        Ok(())
    }
}

/// (Only plain signs are kept there, so any place is a good one to cut.)
fn pieces(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (piece, more) = rest.split_at_checked(PIECE).unwrap_or((rest, ""));
        pieces.push(piece);
        rest = more;
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_ones_in_pieces() {
        assert!(pieces("").is_empty());
        let long = "abc".repeat(700);
        assert_eq!(pieces(&long).iter().map(|piece| piece.len()).collect::<Vec<_>>(), [1000, 1000, 100]);
        assert_eq!(pieces(&long).concat(), long);
        assert_eq!(host("https://api.openai.com/v1").as_deref(), Ok("api.openai.com"));
    }
}
