//! Which carrier gets how much: shown before anything is written.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::container;
use crate::formats::{self, Format};
use crate::jpeg::{Jpeg, Numbers};
use crate::keys::{BEFORE_PIECE, TAG};
use crate::pixels;
use crate::slots::{planes_for, room, Values, LEAST};

/// What a file can be used for.
pub struct Candidate {
    pub path: PathBuf,
    pub format: Format,
    /// Values, as the file is (or as the PNG file that a BMP, TIFF or GIF file becomes).
    count: u64,
    most: u8,
    /// Values if a JPEG file becomes PNG, a lossy WebP file one without loss.
    converted: u64,
    container: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    Slots { planes: u8, becomes: Option<Format> },
    Container,
}

/// One piece.
#[derive(Clone, Debug)]
pub struct Share {
    pub path: PathBuf,
    pub format: Format,
    pub way: Way,
    pub bytes: u64,
    /// Name of the file that is written.
    pub name: PathBuf,
}

pub struct Wish {
    /// How many of the lowest bits of a colour may be used.
    pub most_planes: u8,
    /// Every picture gets a part, so that each is changed less.
    pub spread: bool,
    pub convert: bool,
    pub container: bool,
}

/// Not everything has a place.
#[derive(Debug, Serialize, PartialEq)]
pub struct NoRoom {
    pub need: u64,
    pub have: u64,
    /// It would fit if this was allowed.
    pub with_convert: bool,
    pub with_container: bool,
}

pub fn look(path: &Path) -> Option<Candidate> {
    let format = formats::of(path)?;
    let mut candidate =
        Candidate { path: path.into(), format, count: 0, most: 4, converted: 0, container: false };
    match format {
        Format::Png | Format::WebpLossless | Format::Bmp | Format::Tiff | Format::Gif => {
            candidate.count = pixels::count(path, format);
        }
        Format::Jpeg => {
            candidate.most = 1;
            let data = std::fs::read(path).ok()?;
            candidate.count = Jpeg::read(&data).map_or(0, |jpeg| Numbers::new(jpeg).count());
            candidate.converted = pixels::count(path, format);
        }
        Format::WebpLossy => candidate.converted = pixels::count(path, format),
        Format::WebpAnimated => return None,
        Format::Mp3 | Format::Mp4 => {}
    }
    candidate.container = container::possible(path, format);
    Some(candidate)
}

/// The files, and those in the folders (not in folders inside of them).
pub fn collect(paths: &[PathBuf], without: &[PathBuf]) -> Vec<PathBuf> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    let without: Vec<PathBuf> = without.iter().map(|path| real(path)).collect();
    let mut files: Vec<PathBuf> = Vec::new();
    for path in paths {
        let mut found = vec![path.clone()];
        if path.is_dir() {
            let inside = std::fs::read_dir(path).into_iter().flatten().flatten().map(|entry| entry.path());
            found = inside.filter(|path| path.is_file()).collect();
            found.sort_by_key(|path| path.file_name().map(|name| name.to_string_lossy().to_lowercase()));
        }
        for file in found {
            let itself = real(&file);
            if !files.contains(&file) && !without.iter().any(|other| itself.starts_with(other)) {
                files.push(file);
            }
        }
    }
    files
}

fn share(candidate: &Candidate, bytes: u64, most: u8, becomes: Option<Format>) -> Share {
    let count = if becomes.is_some() { candidate.converted.max(candidate.count) } else { candidate.count };
    let becomes = becomes.or_else(|| candidate.format.becomes());
    let mut name = PathBuf::from(candidate.path.file_name().unwrap_or_default());
    if let Some(format) = becomes {
        name.set_extension(format.extension());
    }
    let planes = planes_for(count, bytes, most).unwrap_or(most);
    Share {
        path: candidate.path.clone(),
        format: candidate.format,
        way: Way::Slots { planes, becomes },
        bytes,
        name,
    }
}

fn name_of(candidate: &Candidate) -> String {
    candidate.path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn make(candidates: &[Candidate], length: u64, wish: &Wish) -> Result<Vec<Share>, NoRoom> {
    make_once(candidates, length, wish).map_err(|have| {
        let fits = |convert: bool, container: bool| {
            let other = Wish { convert, container, ..*wish };
            make_once(candidates, length, &other).is_ok()
        };
        NoRoom {
            need: length,
            have,
            with_convert: !wish.convert && fits(true, wish.container),
            with_container: !wish.container && fits(wish.convert, true),
        }
    })
}

/// Or: for how many bytes there is room.
fn make_once(candidates: &[Candidate], length: u64, wish: &Wish) -> Result<Vec<Share>, u64> {
    let mut need = length;
    let mut shares: Vec<Share> = Vec::new();
    // Pictures that stay what they are first, the bigger ones first.
    let mut real: Vec<&Candidate> = candidates.iter().filter(|candidate| candidate.count >= LEAST).collect();
    real.sort_by_key(|c| (c.format.becomes().is_some(), Reverse(room(c.count, 1)), name_of(c)));
    let planes = if wish.spread {
        let all = |planes: u8| real.iter().map(|c| room(c.count, planes.min(c.most))).sum::<u64>();
        (1..wish.most_planes).find(|planes| all(*planes) >= need).unwrap_or(wish.most_planes)
    } else {
        wish.most_planes
    };
    let rooms: Vec<u64> = real.iter().map(|c| room(c.count, planes.min(c.most))).collect();
    let all: u64 = rooms.iter().sum();
    for (candidate, room) in real.iter().zip(&rooms) {
        let mut bytes = need.min(*room);
        if wish.spread && all > length {
            // (Rounded up, so nothing is left at the end.)
            bytes = bytes.min((u128::from(length) * u128::from(*room)).div_ceil(u128::from(all)) as u64);
        }
        if bytes > 0 {
            shares.push(share(candidate, bytes, planes.min(candidate.most), None));
            need -= bytes;
        }
    }
    if need > 0 && wish.convert {
        let mut other: Vec<&Candidate> = candidates.iter().filter(|c| c.converted >= LEAST).collect();
        other.sort_by_key(|c| (Reverse(room(c.converted, 1)), name_of(c)));
        for candidate in other {
            let room = room(candidate.converted, wish.most_planes);
            let before = shares.iter().position(|share| share.path == candidate.path);
            if need == 0 || before.is_some_and(|at| shares[at].bytes >= room) {
                continue;
            }
            if let Some(at) = before {
                need += shares.remove(at).bytes;
            }
            let becomes = if candidate.format == Format::Jpeg { Format::Png } else { Format::WebpLossless };
            let bytes = need.min(room);
            shares.push(share(candidate, bytes, wish.most_planes, Some(becomes)));
            need -= bytes;
        }
    }
    if need > 0 && wish.container {
        let used = |c: &Candidate| shares.iter().find(|share| share.path == c.path);
        let changed =
            |c: &Candidate| used(c).is_some_and(|s| matches!(s.way, Way::Slots { becomes: Some(_), .. }));
        let mut other: Vec<&Candidate> = candidates.iter().filter(|c| c.container && !changed(c)).collect();
        other.sort_by_key(|c| (used(c).is_none(), name_of(c)));
        let long = need + (TAG + BEFORE_PIECE) as u64;
        if let Some(candidate) = other.into_iter().find(|c| container::room(c.format) >= long) {
            shares.push(Share {
                path: candidate.path.clone(),
                format: candidate.format,
                way: Way::Container,
                bytes: need,
                name: candidate.path.file_name().unwrap_or_default().into(),
            });
            need = 0;
        }
    }
    if need > 0 || shares.len() > usize::from(u16::MAX) {
        return Err(length - need);
    }
    Ok(shares)
}

/// What the window shows of it.
pub fn shown(shares: &[Share]) -> Vec<serde_json::Value> {
    let one = |share: &Share| {
        let (way, planes) = match share.way {
            Way::Container => ("container", 0),
            Way::Slots { planes, becomes: Some(_) } => ("converted", planes),
            Way::Slots { planes, becomes: None } if share.format == Format::Jpeg => ("jpeg", planes),
            Way::Slots { planes, .. } => ("pixels", planes),
        };
        serde_json::json!({
            "from": share.path.file_name().unwrap_or_default().to_string_lossy(),
            "name": share.name.to_string_lossy(),
            "bytes": share.bytes,
            "way": way,
            "planes": planes,
        })
    };
    shares.iter().map(one).collect()
}
