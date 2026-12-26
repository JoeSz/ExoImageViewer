// The common part of the plugins for documents: a plugin of the kind "program" with a [document] part (docs/plugins.md). The
// viewer (src/documents.rs) starts it once and lets it open files; every file has a thread of its own, and pieces of its
// pages are drawn into memory that both programs see. A plugin only has to provide a `Document`.
//
// What the viewer says (stdin) and hears (stdout) are lines of fields with a tab between them; in a field "\t", "\n"
// and "\\" stand for a tab, a line end and a backslash.

#[path = "../../src/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use shared_memory::SharedMemory;

/// Without an open file the program ends after this time; the viewer starts it again when it needs it.
const IDLE: Duration = Duration::from_secs(300);
/// Room for deeply nested files.
const STACK: usize = 16 << 20;
/// 4 bytes per pixel; no piece is larger.
const LARGEST_PIECE: u64 = 64 << 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    /// Width and height of each page as it is shown, in points (1/72 inch).
    pub pages: Vec<(f64, f64)>,
    pub title: String,
    pub author: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Io(String),
    /// Needs a password, or the one given is wrong.
    Password,
    /// Encrypted in a way that is not known here.
    Encryption,
    Damaged,
    TooLarge,
}

/// A piece of a page: the page is `page_w` × `page_h` pixels, the piece starts at `x`, `y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub page: usize,
    pub page_w: u32,
    pub page_h: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Red, green, blue and an alpha of 255 for each pixel of the piece; None: it cannot be drawn.
pub type Pixels = Option<Vec<u8>>;

pub trait Document {
    fn info(&self) -> &Info;

    /// Draws what `next` asks for (on white) until it answers None. (So an engine can keep what it needs for all pieces.)
    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Pixels));

    /// The text that the file has for this page; None: it has none.
    fn text(&self, page: usize) -> Option<String>;
}

/// Opens a file; the text is its password ("": none is known).
pub type Opener = fn(&Path, &str) -> Result<Box<dyn Document>, Refusal>;

/// All the work of a plugin; ends with the viewer.
pub fn serve(open: Opener) {
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut line = Vec::new();
        while input.read_until(b'\n', &mut line).is_ok_and(|count| count > 0) {
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if sender.send(fields(&line)).is_err() {
                break;
            }
            line.clear();
        }
    });
    let mut files: HashMap<String, Sender<Order>> = HashMap::new();
    loop {
        let line = if files.is_empty() {
            match lines.recv_timeout(IDLE) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match lines.recv() {
                Ok(line) => line,
                Err(_) => return,
            }
        };
        let text = |place: usize| line.get(place).map(|field| String::from_utf8_lossy(field).into_owned());
        let (Some(what), Some(id)) = (text(0), text(1)) else { continue };
        match what.as_str() {
            "open" => {
                let (path, password) = (path_of(line.get(2)), text(3).unwrap_or_default());
                let (orders, work) = channel();
                let (name, thread_id) = (id.clone(), id.clone());
                let started = std::thread::Builder::new()
                    .name("document".into())
                    .stack_size(STACK)
                    .spawn(move || work_on(&thread_id, open, &path, &password, &work));
                match started {
                    Ok(_) => {
                        files.insert(name, orders);
                    }
                    Err(err) => refuse(&id, &Refusal::Io(err.to_string())),
                }
            }
            "close" => {
                files.remove(&id);
            }
            _ => match (files.get(&id), order(&line)) {
                (Some(orders), Some(order)) => {
                    let _ = orders.send(order);
                }
                // (The answer is waited for.)
                _ => say(&[if what == "text" { "text" } else { "drawn" }, &id, "0"]),
            },
        }
    }
}

enum Order {
    Draw { memory: String, length: usize, tile: Tile },
    Text(usize),
}

fn order(line: &[Vec<u8>]) -> Option<Order> {
    let text = |place: usize| line.get(place).and_then(|field| std::str::from_utf8(field).ok());
    let number = |place: usize| text(place)?.parse::<u32>().ok();
    match text(0)? {
        "text" => Some(Order::Text(number(2)? as usize)),
        "draw" => {
            let tile = Tile {
                page: number(4)? as usize,
                page_w: number(5)?,
                page_h: number(6)?,
                x: number(7)?,
                y: number(8)?,
                w: number(9)?,
                h: number(10)?,
            };
            let inside = |from: u32, length: u32, whole: u32| {
                length > 0 && from.checked_add(length).is_some_and(|end| end <= whole)
            };
            let good = inside(tile.x, tile.w, tile.page_w)
                && inside(tile.y, tile.h, tile.page_h)
                && u64::from(tile.w) * u64::from(tile.h) <= LARGEST_PIECE;
            let (memory, length) = (text(2)?.to_string(), text(3)?.parse().ok()?);
            good.then_some(Order::Draw { memory, length, tile })
        }
        _ => None,
    }
}

/// The thread of a file: opens it, then does what is asked for until it is closed.
fn work_on(id: &str, open: Opener, path: &Path, password: &str, orders: &Receiver<Order>) {
    // A damaged file may trip the engine up.
    let document = match catch_unwind(AssertUnwindSafe(|| open(path, password))) {
        Ok(Ok(document)) => document,
        Ok(Err(why)) => return refuse(id, &why),
        Err(_) => return refuse(id, &Refusal::Damaged),
    };
    let info = document.info();
    let pages: Vec<String> = info.pages.iter().map(|(w, h)| format!("{w} {h}")).collect();
    say(&["opened", id, &info.title, &info.author, &pages.join(";")]);
    // Where the piece that is being drawn goes; the memory stays the same for many of them.
    let target: RefCell<(String, usize)> = RefCell::default();
    let memory: RefCell<Option<SharedMemory>> = RefCell::default();
    let mut next = || loop {
        match orders.recv().ok()? {
            Order::Text(page) => {
                let text = catch_unwind(AssertUnwindSafe(|| document.text(page))).ok().flatten();
                match text {
                    Some(text) => say(&["text", id, "1", &text]),
                    None => say(&["text", id, "0"]),
                }
            }
            Order::Draw { memory, length, tile } => {
                target.replace((memory, length));
                return Some(tile);
            }
        }
    };
    let mut done = |tile: Tile, pixels: Pixels| {
        let (name, length) = &*target.borrow();
        let mut memory = memory.borrow_mut();
        if memory.as_ref().is_none_or(|memory| memory.name() != name) {
            *memory = SharedMemory::open(name, *length).ok();
        }
        let count = tile.w as usize * tile.h as usize * 4;
        let good = match (&*memory, pixels) {
            (Some(memory), Some(pixels)) if pixels.len() == count && count <= *length => {
                // SAFETY: the viewer reads only after "drawn", and asks for one piece at a time.
                unsafe { memory.bytes_mut(0, count) }.copy_from_slice(&pixels);
                true
            }
            _ => false,
        };
        say(&["drawn", id, if good { "1" } else { "0" }]);
    };
    document.draw(&mut next, &mut done);
}

fn refuse(id: &str, why: &Refusal) {
    let (reason, detail) = match why {
        Refusal::Io(detail) => ("io", detail.as_str()),
        Refusal::Password => ("password", ""),
        Refusal::Encryption => ("encryption", ""),
        Refusal::Damaged => ("damaged", ""),
        Refusal::TooLarge => ("too-large", ""),
    };
    say(&["refused", id, reason, detail]);
}

/// One line to the viewer.
fn say(fields: &[&str]) {
    let mut line = String::new();
    for (place, field) in fields.iter().enumerate() {
        if place > 0 {
            line.push('\t');
        }
        for c in field.chars() {
            match c {
                '\\' => line.push_str("\\\\"),
                '\t' => line.push_str("\\t"),
                '\n' => line.push_str("\\n"),
                c => line.push(c),
            }
        }
    }
    line.push('\n');
    let mut out = std::io::stdout().lock();
    if out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err() {
        // The viewer is gone.
        std::process::exit(0);
    }
}

/// A line of the viewer; file names on Linux are bytes, not always text.
fn fields(line: &[u8]) -> Vec<Vec<u8>> {
    let mut fields = vec![Vec::new()];
    let mut bytes = line.iter().copied();
    while let Some(byte) = bytes.next() {
        let byte = match byte {
            b'\t' => {
                fields.push(Vec::new());
                continue;
            }
            b'\\' => match bytes.next() {
                Some(b't') => b'\t',
                Some(b'n') => b'\n',
                Some(other) => other,
                None => break,
            },
            byte => byte,
        };
        if let Some(field) = fields.last_mut() {
            field.push(byte);
        }
    }
    fields
}

#[cfg(unix)]
fn path_of(field: Option<&Vec<u8>>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(field.cloned().unwrap_or_default()).into()
}

#[cfg(not(unix))]
fn path_of(field: Option<&Vec<u8>>) -> PathBuf {
    String::from_utf8_lossy(field.map(Vec::as_slice).unwrap_or_default()).into_owned().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_are_read_and_checked() {
        let line = |text: &str| fields(text.as_bytes());
        let Some(Order::Draw { memory, length, tile }) =
            order(&line("draw\t7\t/mem\\\\a\t400\t2\t100\t50\t10\t0\t10\t10"))
        else {
            panic!("not read")
        };
        assert_eq!((memory.as_str(), length, tile.page, tile.x, tile.h), ("/mem\\a", 400, 2, 10, 10));
        // Outside the page, empty, or not a number.
        assert!(order(&line("draw\t7\tm\t400\t2\t100\t50\t95\t0\t10\t10")).is_none());
        assert!(order(&line("draw\t7\tm\t400\t2\t100\t50\t10\t0\t0\t10")).is_none());
        assert!(order(&line("draw\t7\tm\t400\t2\t100\t50\t10\t0\t4294967295\t10")).is_none());
        assert!(order(&line("draw\t7\tm\t400\tx\t100\t50\t10\t0\t10\t10")).is_none());
        assert!(matches!(order(&line("text\t7\t3")), Some(Order::Text(3))));
    }
}
