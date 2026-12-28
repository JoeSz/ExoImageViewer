// Changing a painted part of a picture as the user says: a plugin of the kind "program" (docs/plugins.md). The model runs in
// another program (Lemonade, stable-diffusion.cpp, ComfyUI, Forge ...) or at a service; it gets only the surroundings of the painted part
// (part.rs), and never goes farther than the user has allowed (net.rs, the same as in the AI assistant).
//
// The settings of an order: server, farthest ("here", "network", "internet"), model, wish (what shall be there), key.

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod comfy;
#[path = "../ai-assistant/keys.rs"]
mod keys;
#[path = "../../src/messages.rs"]
#[allow(dead_code)]
mod messages;
#[path = "../ai-assistant/net.rs"]
mod net;
mod part;
mod server;
#[path = "../../src/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod webui;

use std::collections::BTreeMap;
use std::io::BufRead;
use std::sync::mpsc::{channel, Receiver};

use serde_json::{json, Value};

use messages::{say, unpack, ActionNews, ActionOrder, Shared};
use net::Place;
use part::Marked;
use server::{Server, KNOWN, SERVICE};
use shared_memory::SharedMemory;

fn main() {
    let (sender, orders) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            match unpack(&line) {
                // (Not all can be told to stop. With the others this program ends, and what comes is not read.)
                Some(ActionOrder::Cancel) => {
                    comfy::to_stop().iter().for_each(|(server, id)| server.stop(id));
                    say(&ActionNews::Cancelled);
                    std::process::exit(0);
                }
                Some(order) => {
                    let _ = sender.send(order);
                }
                None => {}
            }
        }
        // The viewer is gone.
        comfy::to_stop().iter().for_each(|(server, id)| server.stop(id));
        std::process::exit(0);
    });
    while let Ok(order) = orders.recv() {
        let ActionOrder::Run { action, picture, settings, .. } = order else { continue };
        let get = |name: &str| settings.get(name).map(String::as_str).unwrap_or_default();
        let result = match action.as_str() {
            "servers" => Ok(Some(servers(&settings))),
            "key" => keys::write(get("server"), get("key").trim()).map(|()| Some(json!(""))),
            "change" => change(&settings, picture.as_ref(), &orders).map(|()| None),
            _ => Err("unknown action".into()),
        };
        match result {
            Ok(data) => {
                data.into_iter().for_each(|data| say(&ActionNews::Data { data }));
                say(&ActionNews::Done);
            }
            Err(reason) => say(&ActionNews::Failed { reason, gigabytes: None }),
        }
    }
}

/// How far it may go. (Without a word: only this computer.)
fn farthest(settings: &BTreeMap<String, String>) -> Place {
    match settings.get("farthest").map(String::as_str) {
        Some("network") => Place::Network,
        Some("internet") => Place::Internet,
        _ => Place::Here,
    }
}

/// Asked for its key only if it is not on this computer: the store of the system may want a password.
fn server_at(url: &str, farthest: Place) -> Result<Server, String> {
    let server = Server::new(url, farthest)?;
    let key = if server.place == Place::Here { None } else { keys::read(url) };
    Ok(server.with_key(key))
}

/// Which servers run, and their models. (In the form of the AI assistant: the viewer reads both in the same way.)
fn servers(settings: &BTreeMap<String, String>) -> Value {
    let far = farthest(settings);
    let own = settings.get("server").map(String::as_str).unwrap_or_default();
    let service = (far == Place::Internet).then_some(SERVICE);
    let mut all: Vec<(&str, &str)> = KNOWN.into_iter().chain(service).collect();
    if !own.is_empty() && !all.iter().any(|(_, url)| *url == own) {
        all.push(("", own));
    }
    let look = |(name, url): (&str, &str)| {
        let place = net::place_of_server(url).map_or("unknown", Place::name);
        let server = server_at(url, far);
        let key = server.as_ref().is_ok_and(Server::has_key);
        let found = server.and_then(|server| {
            if url == SERVICE.1 && !key {
                return Err("no key".into());
            }
            server.models()
        });
        let (models, problem) = match found {
            Ok(models) => (models, String::new()),
            Err(why) => (Vec::new(), why),
        };
        let models: Vec<_> = models
            .iter()
            .map(|model| json!({ "name": model.name, "sees": model.edits, "cloud": "" }))
            .collect();
        json!({ "name": name, "url": url, "place": place, "key": key, "models": models, "problem": problem })
    };
    // All at the same time: one that does not run may let us wait.
    let found: Vec<_> = std::thread::scope(|scope| {
        let started: Vec<_> = all.iter().map(|server| scope.spawn(move || look(*server))).collect();
        started.into_iter().filter_map(|thread| thread.join().ok()).collect()
    });
    json!(found)
}

fn change(
    settings: &BTreeMap<String, String>,
    picture: Option<&Shared>,
    orders: &Receiver<ActionOrder>,
) -> Result<(), String> {
    let get = |name: &str| settings.get(name).map(String::as_str).unwrap_or_default();
    let wish = get("wish").trim();
    if wish.is_empty() {
        return Err("no wish".into());
    }
    let Shared { memory, width, height, channels } = picture.ok_or("no picture")?;
    let (width, height, channels) = (*width, *height, *channels);
    let length = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(channels as usize));
    let length = length.filter(|_| matches!(channels, 3 | 4)).ok_or("the size of the picture")?;
    let given = SharedMemory::open(memory, length).map_err(|err| err.to_string())?;
    // SAFETY: the viewer writes there before "run" and never after it.
    let bytes = unsafe { given.bytes(0, length) };
    let marked = Marked::new(bytes, width, height, channels as usize).ok_or("the size of the picture")?;
    let piece = marked.piece().ok_or("nothing is painted")?;
    let server = server_at(get("server"), farthest(settings))?;
    let drawn = server.edit(get("model"), &piece, wish)?;
    let done = marked.with(&piece, &drawn);

    say(&ActionNews::Image { width, height, channels: 3 });
    let Ok(ActionOrder::Memory { name }) = orders.recv() else { return Err("no memory".into()) };
    let length = done.as_raw().len();
    let room = SharedMemory::open(&name, length).map_err(|err| err.to_string())?;
    // SAFETY: the viewer reads it only after "done".
    unsafe { room.bytes_mut(0, length) }.copy_from_slice(done.as_raw());
    Ok(())
}
