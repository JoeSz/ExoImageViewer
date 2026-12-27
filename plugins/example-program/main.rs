// Example of a plugin that is a program of its own (docs/plugins.md). Build it with "cargo build --release" and put the
// program together with plugin.toml into the folder plugins/example-program.

use std::io::{BufRead, Write};
use std::sync::mpsc::{channel, Receiver};

use serde_json::{json, Value};

fn main() {
    // Read on a thread of its own, so "cancel" is seen during the work.
    let (sender, messages) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            // What is no message is left out, and so is what this program does not know.
            if serde_json::from_str::<Value>(&line).is_ok_and(|message| sender.send(message).is_err()) {
                return;
            }
        }
    });
    // The end of the input: the viewer does not need the program any more.
    while let Ok(message) = messages.recv() {
        if message["type"] != "run" {
            continue;
        }
        match run(&message, &messages) {
            Ok(()) => say(json!({ "type": "done" })),
            Err(why) if why == "cancel" => say(json!({ "type": "cancelled" })),
            Err(why) => say(json!({ "type": "failed", "reason": why })),
        }
    }
}

fn run(job: &Value, messages: &Receiver<Value>) -> Result<(), String> {
    let number = |name: &str| job[name].as_u64().unwrap_or(0) as usize;
    let (width, height, channels) = (number("width"), number("height"), number("channels"));
    match job["action"].as_str().unwrap_or_default() {
        "negative" => {
            let mut pixels = vec![0; width * height * channels];
            memory::read(job["memory"].as_str().unwrap_or_default(), &mut pixels)?;
            for pixel in pixels.chunks_exact_mut(channels) {
                pixel[..3].iter_mut().for_each(|value| *value = 255 - *value);
            }
            // The viewer makes room for the result and says where.
            say(json!({ "type": "image", "width": width, "height": height, "channels": channels }));
            let answer = messages.recv().map_err(|err| err.to_string())?;
            match (answer["type"].as_str(), answer["name"].as_str()) {
                (Some("memory"), Some(name)) => memory::write(name, &pixels)?,
                _ => return Err("cancel".into()),
            }
            say(json!({ "type": "progress", "value": 1 }));
        }
        "describe" => {
            let path = job["path"].as_str().unwrap_or_default();
            say(json!({ "type": "text", "text": format!("{width} x {height}\n{path}") }));
        }
        "slow" => {
            // (Not a message: it goes to the log of the viewer and disturbs nothing.)
            println!("this takes a while");
            for step in 0..100 {
                say(json!({ "type": "progress", "value": step as f32 / 100.0 }));
                std::thread::sleep(std::time::Duration::from_millis(100));
                if messages.try_recv().is_ok_and(|message| message["type"] == "cancel") {
                    return Err("cancel".into());
                }
            }
        }
        _ => return Err("unknown action".into()),
    }
    Ok(())
}

/// One line, sent at once.
fn say(message: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

/// Linux: the name of the memory is that of a file, which also a script can open and map.
#[cfg(target_os = "linux")]
mod memory {
    use std::os::unix::fs::FileExt;

    pub fn read(name: &str, pixels: &mut [u8]) -> Result<(), String> {
        std::fs::File::open(name)
            .and_then(|file| file.read_exact_at(pixels, 0))
            .map_err(|err| err.to_string())
    }

    pub fn write(name: &str, pixels: &[u8]) -> Result<(), String> {
        let file = std::fs::File::options().write(true).open(name);
        file.and_then(|file| file.write_all_at(pixels, 0)).map_err(|err| err.to_string())
    }
}

/// Windows: a named file mapping. macOS: the name for shm_open.
#[cfg(not(target_os = "linux"))]
mod memory {
    use std::ffi::{c_char, c_void};

    #[cfg(windows)]
    fn map(name: &str, _length: usize) -> Result<*mut u8, String> {
        #[link(name = "kernel32")]
        extern "system" {
            fn OpenFileMappingA(access: u32, inherit: i32, name: *const c_char) -> *mut c_void;
            fn MapViewOfFile(
                mapping: *mut c_void,
                access: u32,
                high: u32,
                low: u32,
                length: usize,
            ) -> *mut c_void;
        }
        const READ_AND_WRITE: u32 = 6;
        let name = std::ffi::CString::new(name).map_err(|err| err.to_string())?;
        let address = unsafe {
            let mapping = OpenFileMappingA(READ_AND_WRITE, 0, name.as_ptr());
            if mapping.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            MapViewOfFile(mapping, READ_AND_WRITE, 0, 0, 0)
        };
        if address.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(address.cast())
    }

    #[cfg(not(windows))]
    fn map(name: &str, length: usize) -> Result<*mut u8, String> {
        extern "C" {
            fn shm_open(name: *const c_char, flags: i32, ...) -> i32;
            fn mmap(
                place: *mut c_void,
                length: usize,
                access: i32,
                flags: i32,
                file: i32,
                from: i64,
            ) -> *mut c_void;
        }
        let name = std::ffi::CString::new(name).map_err(|err| err.to_string())?;
        // Read and write, shared.
        let address = unsafe { mmap(std::ptr::null_mut(), length, 3, 1, shm_open(name.as_ptr(), 2), 0) };
        if address as isize == -1 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(address.cast())
    }

    // (The mappings stay until the program ends: enough for an example.)
    pub fn read(name: &str, pixels: &mut [u8]) -> Result<(), String> {
        let from = map(name, pixels.len())?;
        unsafe { std::ptr::copy_nonoverlapping(from, pixels.as_mut_ptr(), pixels.len()) };
        Ok(())
    }

    pub fn write(name: &str, pixels: &[u8]) -> Result<(), String> {
        let to = map(name, pixels.len())?;
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), to, pixels.len()) };
        Ok(())
    }
}
