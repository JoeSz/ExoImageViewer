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
#[path = "../../src/memory.rs"]
#[allow(dead_code)]
mod memory;
mod noise;
mod object;
mod page;
mod resample;
#[path = "../../src/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod text;
mod tiles;
mod upscale;

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use engine::Engine;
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
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            // (The path of the picture is bytes on Linux; it is not used here.)
            if sender.send(fields(&String::from_utf8_lossy(&line))).is_err() {
                return;
            }
        }
    });
    let mut talk = Talk { lines };
    let (mut models, mut processor) = (PathBuf::new(), false);
    let mut engine: Option<Engine> = None;
    // The end of the input: the viewer does not need this program any more.
    while let Ok(line) = talk.lines.recv() {
        match line.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["set", "models", folder] => models = folder.into(),
            ["set", "device", device] => processor = *device == "processor",
            ["run", action, memory, width, height, channels, ..] => {
                let size = [width, height, channels].map(|number| number.parse().unwrap_or(0));
                let result = match &mut engine {
                    Some(engine) => Ok(engine),
                    none => Engine::start(&models).map(|new| none.insert(new)),
                };
                let result = result.map_err(Stop::Failed).and_then(|engine| {
                    engine.use_processor(processor);
                    run(action, memory, size, engine, &mut talk)
                });
                match result {
                    Ok(()) => say(&["done"]),
                    Err(Stop::Cancelled) => say(&["cancelled"]),
                    Err(Stop::Memory(bytes)) => {
                        say(&["failed", "memory", &format!("{:.1}", bytes as f64 / 1e9)])
                    }
                    Err(Stop::Failed(why)) => say(&["failed", &why]),
                }
            }
            _ => {}
        }
    }
}

fn run(
    action: &str,
    memory: &str,
    [width, height, channels]: [usize; 3],
    engine: &mut Engine,
    talk: &mut Talk,
) -> Result<(), Stop> {
    let length = Some(width).and_then(|n| n.checked_mul(height)).and_then(|n| n.checked_mul(channels));
    let length = length.filter(|_| matches!(channels, 3 | 4)).ok_or("the size of the picture".to_string())?;
    let given = SharedMemory::open(memory, length)?;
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
        _ => Err(Stop::Failed("unknown action".into())),
    }
}

/// The viewer while an action runs.
pub struct Talk {
    lines: Receiver<Vec<String>>,
}

impl Talk {
    /// Room for the result, made by the viewer.
    pub fn room(&mut self, width: usize, height: usize, channels: usize) -> Result<SharedMemory, Stop> {
        say(&["image", &width.to_string(), &height.to_string(), &channels.to_string()]);
        match self.lines.recv().unwrap_or_default().as_slice() {
            [word, name] if word == "memory" => Ok(SharedMemory::open(name, width * height * channels)?),
            _ => Err(Stop::Cancelled),
        }
    }

    /// How far it is (0 to 1). An error: the user has stopped it.
    pub fn progress(&mut self, part: f32) -> Result<(), Stop> {
        say(&["progress", &part.to_string()]);
        match self.lines.try_recv() {
            Ok(line) if line.first().is_some_and(|word| word == "cancel") => Err(Stop::Cancelled),
            _ => Ok(()),
        }
    }
}

/// One line to the viewer: the fields with tabs between them.
pub fn say(fields: &[&str]) {
    let escaped = |field: &&str| {
        field.replace('\\', "\\\\").replace('\t', "\\t").replace('\r', "").replace('\n', "\\n")
    };
    let line = fields.iter().map(escaped).collect::<Vec<_>>().join("\t");
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        // The viewer is gone.
        std::process::exit(0);
    }
}

fn fields(line: &str) -> Vec<String> {
    let plain = |field: &str| {
        let (mut text, mut chars) = (String::new(), field.chars());
        while let Some(c) = chars.next() {
            text.push(match c {
                '\\' => match chars.next() {
                    Some('t') => '\t',
                    Some('n') => '\n',
                    Some(other) => other,
                    None => break,
                },
                c => c,
            });
        }
        text
    };
    line.trim_end_matches('\r').split('\t').map(plain).collect()
}
