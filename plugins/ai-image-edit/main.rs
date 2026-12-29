// Changing a painted part of a picture as the user says: a plugin of the kind "program" (docs/plugins.md). The model runs in
// another program (Lemonade, stable-diffusion.cpp, ComfyUI, Forge ...) on this computer or in the own network; it gets only the
// surroundings of the painted part (part.rs). It cannot go farther than that (limits.rs, net.rs): for a service in the internet
// there is a plugin of its own, "cloud-services", which does the same work with the same code.
//
// The settings of an order: server, farthest ("here", "network"), model, wish (what shall be there).

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod comfy;
mod limits;
#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
#[path = "../ai-assistant/net.rs"]
mod net;
mod part;
mod server;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod webui;
mod work;

use std::io::BufRead;
use std::sync::mpsc::channel;

use messages::{say, unpack, ActionNews, ActionOrder};

fn main() {
    let (sender, orders) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            match unpack(&line) {
                // (Not all can be told to stop. With the others this program ends, and what comes is not read.)
                Some(ActionOrder::Cancel) => {
                    comfy::stop();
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
        comfy::stop();
        std::process::exit(0);
    });
    while let Ok(order) = orders.recv() {
        let ActionOrder::Run { action, picture, settings, .. } = order else { continue };
        work::run(&action, picture.as_ref(), &settings, &orders);
    }
}
