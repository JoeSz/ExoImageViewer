// Image tools with small neural networks: a plugin of the kind "program" (docs/plugins.md). Nothing leaves the computer:
// the viewer loads the models down when the user asks for them, this program only reads them.
//
// It stays between two actions (`keep_running`), so a model is opened once and not for every picture.

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod background;
mod engine;
mod eyes;
mod hungarian;
mod layout;
#[path = "../../crates/exoimage-core/src/memory.rs"]
#[allow(dead_code)]
mod memory;
#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
mod noise;
mod object;
#[path = "../../src/outline.rs"]
mod outline;
mod page;
mod resample;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod subject;
mod text;
mod tiles;
mod upscale;

use std::io::BufRead;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};

use engine::Engine;
use messages::{say, unpack, ActionNews, ActionOrder, Shared};
use shared_memory::SharedMemory;
use tiles::Picture;

/// Why an action ended without a result.
pub enum Stop {
    Cancelled,
    /// So many bytes would have to be free.
    Memory(u64),
    Failed(String),
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Stop::Failed(why)
    }
}

impl From<std::io::Error> for Stop {
    fn from(err: std::io::Error) -> Self {
        Stop::Failed(err.to_string())
    }
}

fn main() {
    memory::give_back_large_blocks();
    // Read on a thread of its own, so "cancel" is seen during the work.
    let (sender, orders) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            if unpack(&line).is_some_and(|order: ActionOrder| sender.send(order).is_err()) {
                return;
            }
        }
    });
    let mut talk = Talk { orders };
    let mut engine: Option<Engine> = None;
    // The end of the input: the viewer does not need this program any more.
    while let Ok(order) = talk.orders.recv() {
        let ActionOrder::Run { action, picture, settings, .. } = order else { continue };
        let set = |name: &str| settings.get(name).map(String::as_str).unwrap_or_default();
        let result = match &mut engine {
            Some(engine) => Ok(engine),
            none => Engine::start(Path::new(set("models"))).map(|new| none.insert(new)),
        };
        let result = result.map_err(Stop::Failed).and_then(|engine| {
            engine.use_processor(set("device") == "processor");
            run(&action, &picture.ok_or("no picture".to_string())?, engine, &mut talk)
        });
        let (reason, gigabytes) = match result {
            Ok(()) => {
                say(&ActionNews::Done);
                continue;
            }
            Err(Stop::Cancelled) => {
                say(&ActionNews::Cancelled);
                continue;
            }
            Err(Stop::Memory(bytes)) => ("memory".into(), Some(bytes as f64 / 1e9)),
            Err(Stop::Failed(why)) => (why, None),
        };
        say(&ActionNews::Failed { reason, gigabytes });
    }
}

/// What has calculated, for the user.
pub fn tell_used(engine: &Engine) {
    let device = if engine.is_on_graphics() { "graphics" } else { "processor" };
    say(&ActionNews::Used { device: device.into(), reason: engine.refusal().into() });
}

fn run(action: &str, shared: &Shared, engine: &mut Engine, talk: &mut Talk) -> Result<(), Stop> {
    let [width, height, channels] = [shared.width, shared.height, shared.channels].map(|side| side as usize);
    let length = Some(width).and_then(|n| n.checked_mul(height)).and_then(|n| n.checked_mul(channels));
    let length = length.filter(|_| matches!(channels, 3 | 4)).ok_or("the size of the picture".to_string())?;
    let given = SharedMemory::open(&shared.memory, length)?;
    // SAFETY: the viewer writes there before "run" and never after it.
    let picture = Picture { bytes: unsafe { given.bytes(0, length) }, width, height, channels };
    match action {
        "upscale-fast-2" => upscale::run(engine, talk, &picture, upscale::FAST, 2),
        "upscale-fast-4" => upscale::run(engine, talk, &picture, upscale::FAST, 4),
        "upscale-fine-2" => upscale::run(engine, talk, &picture, upscale::FINE, 2),
        "upscale-fine-4" => upscale::run(engine, talk, &picture, upscale::FINE, 4),
        "remove-object" => object::run(engine, talk, &picture),
        "remove-noise-half" => noise::run(engine, talk, &picture, 0.5),
        "remove-noise" => noise::run(engine, talk, &picture, 1.0),
        "find-eyes" => eyes::run(engine, talk, &picture),
        "read-text" => text::run(engine, talk, &picture),
        "flatten-page" => page::run(engine, talk, &picture),
        "remove-background" => background::run(engine, talk, &picture),
        "select-subject" => subject::run(engine, talk, &picture),
        _ => Err(Stop::Failed("unknown action".into())),
    }
}

/// The viewer while an action runs.
pub struct Talk {
    orders: Receiver<ActionOrder>,
}

impl Talk {
    /// Room for the result, made by the viewer.
    pub fn room(&mut self, width: usize, height: usize, channels: usize) -> Result<SharedMemory, Stop> {
        let sides = [width, height, channels].map(|side| u32::try_from(side).unwrap_or(0));
        say(&ActionNews::Image { width: sides[0], height: sides[1], channels: sides[2] });
        match self.orders.recv() {
            Ok(ActionOrder::Memory { name }) => Ok(SharedMemory::open(&name, width * height * channels)?),
            _ => Err(Stop::Cancelled),
        }
    }

    /// How far it is (0 to 1). An error: the user has stopped it.
    pub fn progress(&mut self, part: f32) -> Result<(), Stop> {
        say(&ActionNews::Progress { value: part });
        match self.orders.try_recv() {
            Ok(ActionOrder::Cancel) => Err(Stop::Cancelled),
            _ => Ok(()),
        }
    }
}
