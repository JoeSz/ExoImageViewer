// The work on one order of the viewer. Two plugins do it: "ai-image-edit" with the programs on this computer and in the own
// network, and "cloud-services" with a service in the internet. What each of them may reach stands in its own module `limits`.

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

use serde_json::{json, Value};

use super::limits::{key_for, LOOKED_FOR, MOST, SERVICES};
use super::messages::{say, ActionNews, ActionOrder, Shared};
use super::net::{self, Place};
use super::part::Marked;
use super::server::Server;
use super::shared_memory::SharedMemory;

/// Does it, and says what came out.
pub fn run(
    action: &str,
    picture: Option<&Shared>,
    settings: &BTreeMap<String, String>,
    orders: &Receiver<ActionOrder>,
) {
    let result = match action {
        "servers" => Ok(Some(servers(settings))),
        "change" => change(settings, picture, orders).map(|()| None),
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

/// How far it may go: as the user has allowed, and never farther than this plugin can. (Without a word: only this computer.)
fn farthest(settings: &BTreeMap<String, String>) -> Place {
    let allowed = match settings.get("farthest").map(String::as_str) {
        Some("network") => Place::Network,
        Some("internet") => Place::Internet,
        _ => Place::Here,
    };
    allowed.min(MOST)
}

/// Asked for its key only if it is not on this computer: the store of the system may want a password.
fn server_at(url: &str, farthest: Place) -> Result<Server, String> {
    let server = Server::new(url, farthest)?;
    let key = if server.place == Place::Here { None } else { key_for(url)? };
    Ok(server.with_key(key))
}

/// Which servers run, and their models. (In the form of the AI assistant: the viewer reads both in the same way.)
fn servers(settings: &BTreeMap<String, String>) -> Value {
    let far = farthest(settings);
    let own = settings.get("server").map(String::as_str).unwrap_or_default();
    let services: &[_] = if far == Place::Internet { SERVICES } else { &[] };
    let mut all: Vec<(&str, &str)> = LOOKED_FOR.iter().chain(services).copied().collect();
    if !own.is_empty() && !all.iter().any(|(_, url)| *url == own) {
        all.push(("", own));
    }
    let look = |(name, url): (&str, &str)| {
        let place = net::place_of_server(url).map_or("unknown", Place::name);
        let server = server_at(url, far);
        let key = server.as_ref().is_ok_and(Server::has_key);
        let found = server.and_then(|server| {
            if !key && services.iter().any(|(_, of)| *of == url) {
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
