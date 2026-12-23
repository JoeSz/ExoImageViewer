// "Save as" through the XDG desktop portal (Linux): the system's own save dialog (KDE: the Dolphin-like dialog)
// with extra drop-down lists ("choices") in it, so JPEG quality, PNG compression and WebP mode are picked in the same
// dialog as the file name. Where no portal answers, the caller falls back to rfd and its own options panel.

// Only Linux has the portal: elsewhere the types stay unused (the caller falls back to rfd).
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(target_os = "linux")]
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One drop-down list in the dialog: id, label, (value, label) pairs, preselected value.
pub struct Choice {
    pub id: &'static str,
    pub label: String,
    pub options: Vec<(String, String)>,
    pub default: String,
}

pub struct SaveAnswer {
    pub path: PathBuf,
    /// Chosen value per choice id.
    pub choices: Vec<(String, String)>,
}

/// A choice as the portal wants it: id, label, (value, label) pairs, preselected value.
#[cfg(target_os = "linux")]
type PortalChoice = (String, String, Vec<(String, String)>, String);

/// The desktop shows its programs for this file and starts the chosen one. Err(()): no portal.
#[cfg(target_os = "linux")]
pub fn open_with(path: &Path) -> Result<(), ()> {
    use zbus::zvariant::{Fd, Value};

    let file = std::fs::File::open(path).map_err(|_| ())?;
    let conn = zbus::blocking::Connection::session().map_err(|_| ())?;
    let options = HashMap::from([("ask", Value::from(true)), ("writable", Value::from(true))]);
    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.OpenURI"),
        "OpenFile",
        &("", Fd::from(&file), options),
    )
    .map(|_| ())
    .map_err(|_| ())
}

/// Ok(None): the user cancelled. Err(()): no portal (the caller uses its fallback).
#[cfg(target_os = "linux")]
pub fn save_file(
    title: &str,
    current_name: &str,
    folder: Option<&Path>,
    filters: &[(&str, &[&str])],
    choices: &[Choice],
) -> Result<Option<SaveAnswer>, ()> {
    use std::sync::atomic::{AtomicU32, Ordering};
    use zbus::zvariant::{OwnedValue, Value};

    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let conn = zbus::blocking::Connection::session().map_err(|_| ())?;
    let token = format!("exoimageviewer{}_{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed));
    let sender = conn.unique_name().ok_or(())?.trim_start_matches(':').replace('.', "_");
    let request_path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    // Listen before asking, so the answer cannot be missed.
    let request = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        request_path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .map_err(|_| ())?;
    let mut responses = request.receive_signal("Response").map_err(|_| ())?;

    let filter_list: Vec<(String, Vec<(u32, String)>)> = filters
        .iter()
        .map(|(name, exts)| (name.to_string(), exts.iter().map(|e| (0u32, format!("*.{e}"))).collect()))
        .collect();
    let choice_list: Vec<PortalChoice> = choices
        .iter()
        .map(|c| (c.id.to_string(), c.label.clone(), c.options.clone(), c.default.clone()))
        .collect();
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("current_name", Value::from(current_name));
    options.insert("filters", Value::from(filter_list));
    if !choice_list.is_empty() {
        options.insert("choices", Value::from(choice_list));
    }
    if let Some(folder) = folder {
        // A byte string with a closing zero.
        let mut bytes = folder.as_os_str().as_encoded_bytes().to_vec();
        bytes.push(0);
        options.insert("current_folder", Value::from(bytes));
    }
    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.FileChooser"),
        "SaveFile",
        &("", title, options),
    )
    .map_err(|_| ())?;

    let message = responses.next().ok_or(())?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize().map_err(|_| ())?;
    if code != 0 {
        return Ok(None); // 1 = cancelled, 2 = ended otherwise
    }
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    let Some(path) = uris.first().and_then(|uri| file_uri_to_path(uri)) else { return Ok(None) };
    let chosen: Vec<(String, String)> = results
        .get("choices")
        .and_then(|v| Vec::<(String, String)>::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    Ok(Some(SaveAnswer { path, choices: chosen }))
}

#[cfg(not(target_os = "linux"))]
pub fn save_file(
    _title: &str,
    _current_name: &str,
    _folder: Option<&Path>,
    _filters: &[(&str, &[&str])],
    _choices: &[Choice],
) -> Result<Option<SaveAnswer>, ()> {
    Err(())
}

/// Screenshot through the desktop portal (Linux desktops other than KDE). `interactive`: the desktop lets the user
/// choose an area / window first. The portal saves a PNG and gives its address; it is read (and left there: some
/// desktops keep it in the user's Pictures folder on purpose).
#[cfg(target_os = "linux")]
pub const NO_SCREENSHOTS: &str = "screenshot portal: ";

#[cfg(target_os = "linux")]
pub fn screenshot(interactive: bool) -> Result<image::RgbaImage, String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    use zbus::zvariant::{OwnedValue, Value};

    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
    let token = format!("exoshot{}_{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed));
    let sender = conn.unique_name().ok_or("no bus name")?.trim_start_matches(':').replace('.', "_");
    let request = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        format!("/org/freedesktop/portal/desktop/request/{sender}/{token}"),
        "org.freedesktop.portal.Request",
    )
    .map_err(|e| e.to_string())?;
    let mut responses = request.receive_signal("Response").map_err(|e| e.to_string())?;
    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("interactive", Value::from(interactive));
    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Screenshot"),
        "Screenshot",
        &("", options),
    )
    .map_err(|e| format!("{NO_SCREENSHOTS}{e}"))?;
    let message = responses.next().ok_or("no answer from the screenshot portal")?;
    let (code, results): (u32, HashMap<String, OwnedValue>) =
        message.body().deserialize().map_err(|e| e.to_string())?;
    match code {
        0 => {}
        1 => return Err(crate::screenshot::CANCELLED.into()),
        _ => return Err("no screenshot taken".into()),
    }
    let uri = results
        .get("uri")
        .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
        .ok_or("the portal gave no file")?;
    let path = file_uri_to_path(&uri).ok_or("the portal gave no local file")?;
    image::open(&path).map(|img| img.to_rgba8()).map_err(|e| e.to_string())
}

/// "file:///home/user/a%20b.jpg" -> /home/user/a b.jpg
fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

/// A desktop notification, for a start without window and terminal (a shortcut) that has something to say.
#[cfg(target_os = "linux")]
pub fn notify(text: &str) {
    let hints: HashMap<&str, zbus::zvariant::Value> = HashMap::new();
    let actions: Vec<&str> = Vec::new();
    let _ = zbus::blocking::Connection::session().and_then(|conn| {
        conn.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            // program, replaces, icon, title, text, buttons, hints, time (-1 = as usual)
            &("ExoImageViewer", 0u32, "exoimageviewer", "ExoImageViewer", text, actions, hints, -1i32),
        )
    });
}

#[cfg(not(target_os = "linux"))]
pub fn notify(_text: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_decoding() {
        assert_eq!(
            file_uri_to_path("file:///home/user/a%20b%C3%A9.jpg"),
            Some(PathBuf::from("/home/user/a bé.jpg"))
        );
        assert_eq!(file_uri_to_path("file:///x/100%25.png"), Some(PathBuf::from("/x/100%.png")));
        assert_eq!(file_uri_to_path("https://x/y"), None);
    }
}
