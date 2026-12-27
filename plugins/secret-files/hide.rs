//! Hiding by the plan, and finding what is hidden.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::container;
use crate::files::Part;
use crate::formats::{self, Format};
use crate::jpeg::{Jpeg, Numbers};
use crate::keys::{data_key, random, Head, Key, Kind, COMPRESSED, TAG};
use crate::payload::{unpack, Packed};
use crate::pixels::Pixels;
use crate::plan::{Share, Way};
use crate::slots;
use crate::Work;

/// The piece in the values of a file.
fn read_values(path: &Path, format: Format, password: &Key) -> Option<(Head, Vec<u8>)> {
    match format {
        Format::Jpeg => {
            let data = std::fs::read(path).ok()?;
            slots::read(&Numbers::new(Jpeg::read(&data).ok()?), password)
        }
        Format::Png | Format::WebpLossless | Format::Bmp | Format::Tiff | Format::Gif => {
            slots::read(&Pixels::read(path, format).ok()?, password)
        }
        _ => None,
    }
}

fn read_all(path: &Path, password: &Key) -> Vec<(Head, Vec<u8>)> {
    let Some(format) = formats::of(path) else { return Vec::new() };
    let mut found: Vec<_> = read_values(path, format, password).into_iter().collect();
    found.extend(container::find(path, format, password));
    found
}

fn write_one(share: &Share, head: &Head, piece: &[u8], password: &Key, part: &Path) -> Result<(), String> {
    let written = match share.way {
        Way::Container => {
            // The same file can already have a piece in its values.
            let from = if part.exists() { part } else { &share.path };
            return container::write(from, share.format, &container::block(password, head, piece), part);
        }
        Way::Slots { becomes: None, .. } if share.format == Format::Jpeg => {
            let data = std::fs::read(&share.path).map_err(|e| e.to_string())?;
            let mut numbers = Numbers::new(Jpeg::read(&data)?);
            slots::write(&mut numbers, password, head, piece)?;
            numbers.jpeg.write()
        }
        Way::Slots { becomes, .. } => {
            let mut pixels = Pixels::read(&share.path, share.format)?;
            slots::write(&mut pixels, password, head, piece)?;
            pixels.written(becomes.unwrap_or(share.format))?
        }
    };
    std::fs::write(part, written).map_err(|e| e.to_string())
}

/// Writes the files into the folder; each is read again before anything gets its name.
pub fn hide(
    packed: &Packed,
    shares: &[Share],
    password: &Key,
    folder: &Path,
    work: &Work,
) -> Result<Vec<PathBuf>, String> {
    let (set, nonce) = (random(), random());
    let key = data_key(password, &set);
    let mut from = 0;
    let mut files: BTreeMap<&Path, (Part, &Share)> = BTreeMap::new();
    for (index, share) in shares.iter().enumerate() {
        work.check()?;
        let text = |e: String| format!("{}: {e}", share.path.display());
        let plain = &packed.data[from..from + share.bytes as usize];
        from += plain.len();
        let head = Head {
            flags: if packed.compressed { COMPRESSED } else { 0 },
            planes: if let Way::Slots { planes, .. } = share.way { planes } else { 0 },
            kind: if share.way == Way::Container { Kind::Container } else { Kind::Slots },
            set,
            index: index as u16,
            count: shares.len() as u16,
            piece: (plain.len() + TAG) as u32,
            total: packed.data.len() as u64,
            nonce,
        };
        let piece = head.seal_piece(&key, plain);
        if !files.contains_key(&*share.path) {
            files.insert(&share.path, (Part::new(folder)?, share));
        }
        let part = &files[&*share.path].0;
        write_one(share, &head, &piece, password, &part.path).map_err(text)?;
        if !read_all(&part.path, password).contains(&(head, piece)) {
            return Err(text("reading it again gave something else".into()));
        }
        work.progress((index + 1) as f32 / shares.len() as f32);
    }
    let finish = |(part, share): (Part, &Share)| part.finish(&folder.join(&share.name), Some(&share.path));
    files.into_values().map(finish).collect()
}

/// What belongs together.
pub struct Set {
    count: u16,
    total: u64,
    compressed: bool,
    pieces: BTreeMap<u16, (Head, Vec<u8>)>,
    pub files: Vec<PathBuf>,
}

impl Set {
    /// Numbers of the pieces that were not found, from 1.
    pub fn missing(&self) -> Vec<u16> {
        (0..self.count).filter(|index| !self.pieces.contains_key(index)).map(|index| index + 1).collect()
    }

    pub fn count(&self) -> u16 {
        self.count
    }

    pub fn unpacked(&self, password: &Key, folder: &Path, work: &Work) -> Result<Vec<PathBuf>, String> {
        let mut data = Vec::new();
        for (head, piece) in self.pieces.values() {
            let key = data_key(password, &head.set);
            data.extend(head.open_piece(&key, piece).ok_or("damaged")?);
        }
        if data.len() as u64 != self.total {
            return Err("damaged".into());
        }
        unpack(&data, self.compressed, folder, work)
    }
}

pub fn find(files: &[PathBuf], password: &Key, work: &Work) -> Result<Vec<Set>, String> {
    let mut sets: BTreeMap<[u8; 16], Set> = BTreeMap::new();
    for (done, file) in files.iter().enumerate() {
        work.check()?;
        for (head, piece) in read_all(file, password) {
            let set = sets.entry(head.set).or_insert_with(|| Set {
                count: head.count,
                total: head.total,
                compressed: head.flags & COMPRESSED != 0,
                pieces: BTreeMap::new(),
                files: Vec::new(),
            });
            if !set.files.contains(file) {
                set.files.push(file.clone());
            }
            set.pieces.entry(head.index).or_insert((head, piece));
        }
        work.progress((done + 1) as f32 / files.len() as f32);
    }
    Ok(sets.into_values().collect())
}
