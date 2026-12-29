// The common part of the plugins for documents: a plugin of the kind "program" with a [document] part (docs/plugins.md). The
// viewer (src/documents.rs) starts it once and lets it open files; every file has a thread of its own, and pieces of its
// pages are drawn into memory that both programs see. A plugin only has to provide a `Document`.
//
// What the viewer says (stdin) and hears (stdout): crates/exoimage-core/src/plugins/messages.rs.

#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::BufRead;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use messages::{say, unpack, DocumentNews, DocumentOrder};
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
    let (sender, given) = channel();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut line = Vec::new();
        while input.read_until(b'\n', &mut line).is_ok_and(|count| count > 0) {
            if unpack(&line).is_some_and(|order: DocumentOrder| sender.send(order).is_err()) {
                break;
            }
            line.clear();
        }
    });
    let mut files: HashMap<u64, Sender<Order>> = HashMap::new();
    loop {
        let order = if files.is_empty() {
            match given.recv_timeout(IDLE) {
                Ok(order) => order,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match given.recv() {
                Ok(order) => order,
                Err(_) => return,
            }
        };
        match order {
            DocumentOrder::Open { id, file, password } => {
                let (orders, work) = channel();
                let started = std::thread::Builder::new()
                    .name("document".into())
                    .stack_size(STACK)
                    .spawn(move || work_on(id, open, &PathBuf::from(file), &password, &work));
                match started {
                    Ok(_) => {
                        files.insert(id, orders);
                    }
                    Err(err) => refuse(id, &Refusal::Io(err.to_string())),
                }
            }
            DocumentOrder::Close { id } => {
                files.remove(&id);
            }
            DocumentOrder::Text { id, page } => match files.get(&id) {
                Some(orders) => {
                    let _ = orders.send(Order::Text(page));
                }
                // (The answer is waited for.)
                None => say(&DocumentNews::Text { id, text: None }),
            },
            DocumentOrder::Draw { id, .. } => match (files.get(&id), piece(order)) {
                (Some(orders), Some(piece)) => {
                    let _ = orders.send(piece);
                }
                _ => say(&DocumentNews::Drawn { id, done: false }),
            },
        }
    }
}

enum Order {
    Draw { memory: String, length: usize, tile: Tile },
    Text(usize),
}

/// None: this piece is not inside of the page, or too large.
fn piece(order: DocumentOrder) -> Option<Order> {
    let DocumentOrder::Draw { memory, length, page, page_width, page_height, x, y, width, height, .. } =
        order
    else {
        return None;
    };
    let tile = Tile { page, page_w: page_width, page_h: page_height, x, y, w: width, h: height };
    let inside = |from: u32, length: u32, whole: u32| {
        length > 0 && from.checked_add(length).is_some_and(|end| end <= whole)
    };
    let good = inside(tile.x, tile.w, tile.page_w)
        && inside(tile.y, tile.h, tile.page_h)
        && u64::from(tile.w) * u64::from(tile.h) <= LARGEST_PIECE;
    good.then_some(Order::Draw { memory, length, tile })
}

/// The thread of a file: opens it, then does what is asked for until it is closed.
fn work_on(id: u64, open: Opener, path: &Path, password: &str, orders: &Receiver<Order>) {
    // A damaged file may trip the engine up.
    let document = match catch_unwind(AssertUnwindSafe(|| open(path, password))) {
        Ok(Ok(document)) => document,
        Ok(Err(why)) => return refuse(id, &why),
        Err(_) => return refuse(id, &Refusal::Damaged),
    };
    let info = document.info();
    // (A size that is no number has no form in JSON; the viewer takes 0 for a damaged file, too.)
    let side = |side: f64| if side.is_finite() { side } else { 0.0 };
    let pages = info.pages.iter().map(|(w, h)| [side(*w), side(*h)]).collect();
    say(&DocumentNews::Opened { id, title: info.title.clone(), author: info.author.clone(), pages });
    // Where the piece that is being drawn goes; the memory stays the same for many of them.
    let target: RefCell<(String, usize)> = RefCell::default();
    let memory: RefCell<Option<SharedMemory>> = RefCell::default();
    let mut next = || loop {
        match orders.recv().ok()? {
            Order::Text(page) => {
                let text = catch_unwind(AssertUnwindSafe(|| document.text(page))).ok().flatten();
                say(&DocumentNews::Text { id, text });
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
        say(&DocumentNews::Drawn { id, done: good });
    };
    document.draw(&mut next, &mut done);
}

fn refuse(id: u64, why: &Refusal) {
    let (reason, detail) = match why {
        Refusal::Io(detail) => ("io", detail.as_str()),
        Refusal::Password => ("password", ""),
        Refusal::Encryption => ("encryption", ""),
        Refusal::Damaged => ("damaged", ""),
        Refusal::TooLarge => ("too-large", ""),
    };
    say(&DocumentNews::Refused { id, reason: reason.into(), detail: detail.into() });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_has_to_be_inside_of_the_page() {
        let order = |[x, y, width, height]: [u32; 4]| {
            let (memory, length) = ("m".to_string(), 400);
            let (page_width, page_height) = (100, 50);
            piece(DocumentOrder::Draw {
                id: 7,
                memory,
                length,
                page: 2,
                page_width,
                page_height,
                x,
                y,
                width,
                height,
            })
        };
        let Some(Order::Draw { memory, length, tile }) = order([10, 0, 10, 10]) else { panic!("not taken") };
        assert_eq!((memory.as_str(), length, tile.page, tile.x, tile.h), ("m", 400, 2, 10, 10));
        for wrong in [[95, 0, 10, 10], [10, 0, 0, 10], [10, 0, u32::MAX, 10], [0, 45, 10, 10]] {
            assert!(order(wrong).is_none(), "{wrong:?}");
        }
    }
}
