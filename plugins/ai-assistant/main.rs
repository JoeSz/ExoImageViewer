// Texts about a picture from a language model: a plugin of the kind "program" (docs/plugins.md). It talks to a server with a
// model (Ollama, LM Studio, Lemonade) on this computer or in the own network. It cannot go farther than that (limits.rs, net.rs):
// for models in the internet there is a plugin of its own, "cloud-services", which does the same work with the same code.
//
// Besides the messages that every plugin knows it says
//   {"type":"step","step":"load","model":"…"}   what begins now: "picture", "load", "describe", "answer", "name", "translate"
//   {"type":"place","place":"here"}             where the server is: "here", "network", "internet"
//   {"type":"part","part":2,"of":7}            a long document is read part by part; 0 of 0: the answer is written
//   {"type":"piece","text":"…"}                 the text as far as it is written
//   {"type":"notes","notes":…}                  the whole of it in English, before it is translated: it is not lost if that fails

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod describe;
mod document;
mod limits;
#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
mod net;
mod picture;
mod server;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod talk;
mod work;

use std::io::BufRead;
use std::sync::mpsc::channel;

use messages::{unpack, ActionOrder};

fn main() {
    // Read on a thread of its own, so "cancel" is seen during the work.
    let (sender, orders) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            if unpack(&line).is_some_and(|order: ActionOrder| sender.send(order).is_err()) {
                return;
            }
        }
        // The viewer is gone: a request may still wait for its answer.
        std::process::exit(0);
    });
    while let Ok(order) = orders.recv() {
        let ActionOrder::Run { action, picture, settings, .. } = order else { continue };
        work::run(&action, picture.as_ref(), &settings, &orders);
    }
}
