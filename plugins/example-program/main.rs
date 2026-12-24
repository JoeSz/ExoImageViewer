// Example of a plugin that is a program of its own (docs/plugins.md). Build it with:
//   rustc --edition 2021 -O -o example-program main.rs      (Windows: example-program.exe)
// and put the program together with plugin.toml into the folder plugins/example-program.

use std::io::{BufRead, Write};
use std::sync::mpsc::{channel, Receiver};

fn main() {
    // Read on a thread of its own, so "cancel" is seen during the work.
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    // The end of the input: the viewer does not need the program any more.
    while let Ok(line) = lines.recv() {
        let fields = fields_of(&line);
        if fields.first().is_none_or(|word| word != "run") || fields.len() < 7 {
            continue;
        }
        match run(&fields, &lines) {
            Ok(()) => say(&["done"]),
            Err(why) if why == "cancel" => say(&["cancelled"]),
            Err(why) => say(&["failed", &why]),
        }
    }
}

/// run, action, memory, width, height, channels, path
fn run(fields: &[String], lines: &Receiver<String>) -> Result<(), String> {
    let number = |place: usize| fields[place].parse::<usize>().map_err(|err| err.to_string());
    let (width, height, channels) = (number(3)?, number(4)?, number(5)?);
    match fields[1].as_str() {
        "negative" => {
            let mut pixels = vec![0; width * height * channels];
            memory::read(&fields[2], &mut pixels)?;
            for pixel in pixels.chunks_exact_mut(channels) {
                pixel[..3].iter_mut().for_each(|value| *value = 255 - *value);
            }
            // The viewer makes room for the result and says where.
            say(&["image", &width.to_string(), &height.to_string(), &channels.to_string()]);
            let answer = fields_of(&lines.recv().map_err(|err| err.to_string())?);
            match answer.as_slice() {
                [word, name] if word == "memory" => memory::write(name, &pixels)?,
                _ => return Err("cancel".into()),
            }
            say(&["progress", "1"]);
        }
        "describe" => say(&["text", &format!("{width} x {height}\n{}", fields[6])]),
        "slow" => {
            for step in 0..100 {
                say(&["progress", &(step as f32 / 100.0).to_string()]);
                std::thread::sleep(std::time::Duration::from_millis(100));
                if lines.try_recv().is_ok_and(|line| line == "cancel") {
                    return Err("cancel".into());
                }
            }
        }
        _ => return Err("unknown action".into()),
    }
    Ok(())
}

/// One line: the fields with tabs between them.
fn say(fields: &[&str]) {
    let escaped = |field: &&str| field.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n");
    let line = fields.iter().map(escaped).collect::<Vec<_>>().join("\t");
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

fn fields_of(line: &str) -> Vec<String> {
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
    line.split('\t').map(plain).collect()
}

/// Linux: the name of the memory is that of a file, which also a script can open and map.
#[cfg(target_os = "linux")]
mod memory {
    use std::os::unix::fs::FileExt;

    pub fn read(name: &str, pixels: &mut [u8]) -> Result<(), String> {
        std::fs::File::open(name).and_then(|file| file.read_exact_at(pixels, 0)).map_err(|err| err.to_string())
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
            fn MapViewOfFile(mapping: *mut c_void, access: u32, high: u32, low: u32, length: usize) -> *mut c_void;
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
            fn mmap(place: *mut c_void, length: usize, access: i32, flags: i32, file: i32, from: i64) -> *mut c_void;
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
