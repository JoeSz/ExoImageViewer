// PDF and DjVu: a plugin of the kind "program" with a [document] part. The talk with the viewer is in ../document-host.

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod djvu;
mod pdf;

use std::path::Path;

use document_host::{Document, Refusal};

/// Larger files are not read into the memory.
const MAX_FILE: u64 = 2 << 30;

fn main() {
    document_host::serve(open);
}

fn open(path: &Path, password: &str) -> Result<Box<dyn Document>, Refusal> {
    let io = |err: std::io::Error| Refusal::Io(err.to_string());
    if std::fs::metadata(path).map_err(io)?.len() > MAX_FILE {
        return Err(Refusal::TooLarge);
    }
    let data = std::fs::read(path).map_err(io)?;
    // By the content, whatever the name says.
    if data.starts_with(b"AT&TFORM") {
        Ok(Box::new(djvu::Djvu::open(data)?))
    } else {
        Ok(Box::new(pdf::Hayro::open(data, password)?))
    }
}
