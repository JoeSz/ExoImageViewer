// Models of services in the internet: a plugin of the kind "program" (docs/plugins.md). It does the work of "ai-assistant" and of
// "ai-image-edit" with the same code (the modules `assistant` and `editor`), only the files `limits` are its own: they name the
// services, and hold the keys. Whoever switches this plugin off has nothing that could send a picture into the internet.
//
// An order has the setting "of": "assistant" or "editor". Besides the orders of those two it knows
//   "key"        puts the key of a service into the store of the system; an empty one takes it out
//   "sign-in"    with the ChatGPT plan of the user (sign_in.rs); it says {"type":"open","address":"https://…"} for the browser
//   "sign-out"   its result is true if the service has confirmed it, too

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod keys;
#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
#[path = "../ai-assistant/net.rs"]
mod net;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod sign_in;

/// Texts about pictures and documents.
#[path = "../ai-assistant"]
mod assistant {
    mod describe;
    mod document;
    #[path = "../cloud-services/assistant_limits.rs"]
    mod limits;
    mod picture;
    mod server;
    mod talk;
    pub mod work;
    use crate::{messages, net, shared_memory};
}

/// Another content for a painted part.
#[path = "../ai-image-edit"]
mod editor {
    pub mod comfy;
    #[path = "../cloud-services/editor_limits.rs"]
    mod limits;
    mod part;
    mod server;
    mod webui;
    pub mod work;
    use crate::{messages, net, shared_memory};
}

use std::collections::BTreeMap;
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use serde_json::{json, Value};

use messages::{say, unpack, ActionNews, ActionOrder};

/// The editor works: it cannot be told to stop, so this program ends.
static DRAWS: AtomicBool = AtomicBool::new(false);

fn main() {
    // Read on a thread of its own, so "cancel" is seen during the work.
    let (sender, orders) = channel();
    std::thread::spawn(move || {
        for order in
            std::io::stdin().lock().split(b'\n').map_while(Result::ok).filter_map(|line| unpack(&line))
        {
            if order == ActionOrder::Cancel && DRAWS.load(Ordering::Relaxed) {
                editor::comfy::stop();
                say(&ActionNews::Cancelled);
                std::process::exit(0);
            }
            if sender.send(order).is_err() {
                return;
            }
        }
        // The viewer is gone.
        editor::comfy::stop();
        std::process::exit(0);
    });
    while let Ok(order) = orders.recv() {
        let ActionOrder::Run { action, picture, settings, .. } = order else { continue };
        let get = |name: &str| settings.get(name).map(String::as_str).unwrap_or_default();
        match action.as_str() {
            "key" => tell(keys::write(get("server"), get("key").trim()).map(|()| json!(""))),
            "sign-in" => tell(sign_in(&settings, &orders)),
            "sign-out" => tell(sign_in::sign_out(&sign_in::Places::usual(), &keys::Store).map(Value::from)),
            _ if get("of") == "editor" => {
                DRAWS.store(true, Ordering::Relaxed);
                editor::work::run(&action, picture.as_ref(), &settings, &orders);
                DRAWS.store(false, Ordering::Relaxed);
            }
            _ => assistant::work::run(&action, picture.as_ref(), &settings, &orders),
        }
    }
}

fn tell(result: Result<Value, String>) {
    match result {
        Ok(data) => {
            say(&ActionNews::Data { data });
            say(&ActionNews::Done);
        }
        Err(why) if why == sign_in::STOPPED => say(&ActionNews::Cancelled),
        Err(reason) => say(&ActionNews::Failed { reason, gigabytes: None }),
    }
}

/// True: the plan of the user can be used; false: he is signed in, but has not allowed that, or cannot.
fn sign_in(settings: &BTreeMap<String, String>, orders: &Receiver<ActionOrder>) -> Result<Value, String> {
    let get = |name: &str| settings.get(name).map(String::as_str).unwrap_or_default();
    let words = sign_in::Words { done: get("page-done"), failed: get("page-failed") };
    let open = |address: &str| say(&json!({ "type": "open", "address": address }));
    let stopped = || match orders.try_recv() {
        Ok(order) => order == ActionOrder::Cancel,
        Err(why) => why == TryRecvError::Disconnected,
    };
    sign_in::sign_in(&sign_in::Places::usual(), &keys::Store, &words, &open, &stopped).map(Value::from)
}
