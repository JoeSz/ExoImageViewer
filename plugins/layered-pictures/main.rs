// Pictures of programs that paint in layers: Photoshop, Krita, OpenRaster, GIMP. A plugin of the kind "program" with a [pictures] part
// (docs/plugins.md). The reading itself is in crates/layered.

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Cursor};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use base64::prelude::{Engine, BASE64_STANDARD};
use image::DynamicImage;

use messages::{say, unpack, ActionNews, ActionOrder};
use shared_memory::SharedMemory;

/// Instead of a reason: the viewer does not want it any more.
const STOPPED: &str = "stopped";

fn main() {
    let (sender, orders) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            if unpack(&line).is_some_and(|order: ActionOrder| sender.send(order).is_err()) {
                return;
            }
        }
    });
    // The end of the input: the viewer does not need the program any more.
    while let Ok(order) = orders.recv() {
        let ActionOrder::Run { file, settings, .. } = order else { continue };
        match give(&PathBuf::from(file), &settings, &orders) {
            Ok(()) => say(&ActionNews::Done),
            Err(why) if why == STOPPED => say(&ActionNews::Cancelled),
            Err(reason) => say(&ActionNews::Failed { reason, gigabytes: None }),
        }
    }
}

/// `content`, `length`: the file is in this memory of the viewer (it was encrypted) and on no disk.
fn read(path: &PathBuf, settings: &BTreeMap<String, String>) -> Result<layered::Picture, String> {
    let picture = match settings.get("content") {
        Some(name) => {
            let length = settings.get("length").and_then(|text| text.parse().ok()).ok_or("length")?;
            let memory = SharedMemory::open(name, length).map_err(|err| err.to_string())?;
            // SAFETY: the viewer leaves it alone until the answer is there.
            layered::read(&mut Cursor::new(unsafe { memory.bytes(0, length) }))
        }
        None => {
            let file = std::fs::File::open(path).map_err(|err| err.to_string())?;
            layered::read(&mut BufReader::with_capacity(1 << 18, file))
        }
    };
    picture.map_err(|err| err.to_string())
}

fn give(
    path: &PathBuf,
    settings: &BTreeMap<String, String>,
    orders: &Receiver<ActionOrder>,
) -> Result<(), String> {
    let layered::Picture { image, profile } = read(path, settings)?;
    if let Some(profile) = profile {
        say(&ActionNews::Profile { data: BASE64_STANDARD.encode(profile) });
    }
    let (width, height) = (image.width(), image.height());
    let (channels, bytes) = match image {
        DynamicImage::ImageRgb16(image) => (3, deep(&image)),
        DynamicImage::ImageRgba16(image) => (4, deep(&image)),
        // (Grey with 16 bits: its three colours are the same.)
        DynamicImage::ImageLuma16(_) => (3, deep(&image.into_rgb16())),
        DynamicImage::ImageLumaA16(_) => (4, deep(&image.into_rgba16())),
        image if image.color().has_alpha() => (4, (false, image.into_rgba8().into_raw())),
        image => (3, (false, image.into_rgb8().into_raw())),
    };
    let (is_deep, bytes) = bytes;
    say(&if is_deep {
        ActionNews::DeepImage { width, height, channels }
    } else {
        ActionNews::Image { width, height, channels }
    });
    // The viewer makes room and says where.
    let Ok(ActionOrder::Memory { name }) = orders.recv() else { return Err(STOPPED.into()) };
    let memory = SharedMemory::open(&name, bytes.len()).map_err(|err| err.to_string())?;
    // SAFETY: the viewer reads it only after "done".
    unsafe { memory.bytes_mut(0, bytes.len()) }.copy_from_slice(&bytes);
    Ok(())
}

/// Two bytes per value, the lower one first.
fn deep(values: &[u16]) -> (bool, Vec<u8>) {
    (true, values.iter().flat_map(|value| value.to_le_bytes()).collect())
}
