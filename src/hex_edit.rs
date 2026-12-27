//! Changes to the bytes of a file, before they are saved. The file itself stays as it is and is not read into the memory:
//! a changed file is a list of pieces, some of the file, some of what was typed. So it does not matter how big it is.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

/// More steps back than these are forgotten.
const MOST_STEPS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Piece {
    /// Of what was typed, not of the file.
    typed: bool,
    start: u64,
    len: u64,
}

impl Piece {
    /// The part of it from `from` to `to`, counted from its own start.
    fn cut(self, from: u64, to: u64) -> Piece {
        Piece { start: self.start + from, len: to - from, ..self }
    }
}

/// What the file would be after saving. Cheap to copy, also for another thread.
#[derive(Debug, Clone, Default)]
pub struct Content {
    pieces: Arc<Vec<Piece>>,
    typed: Arc<Vec<u8>>,
    len: u64,
}

impl Content {
    fn of_file(len: u64) -> Content {
        let whole = Piece { typed: false, start: 0, len };
        Content {
            pieces: Arc::new(if len > 0 { vec![whole] } else { Vec::new() }),
            typed: Arc::default(),
            len,
        }
    }

    /// The pieces between two addresses, with where each of them is.
    fn between(&self, from: u64, to: u64) -> impl Iterator<Item = (u64, Piece)> + '_ {
        let mut at = 0;
        self.pieces.iter().filter_map(move |piece| {
            let start = at;
            at += piece.len;
            let (first, last) = (from.max(start), to.min(at));
            (first < last).then(|| (first, piece.cut(first - start, last - start)))
        })
    }

    /// The changed bytes between two addresses: first and last of each group.
    pub fn changed(&self, from: u64, to: u64) -> Vec<(u64, u64)> {
        let typed = self.between(from, to).filter(|(_, piece)| piece.typed);
        typed.map(|(at, piece)| (at, at + piece.len - 1)).collect()
    }
}

/// A step: how the pieces were, and what was chosen.
type Step = (Arc<Vec<Piece>>, u64, (u64, u64));

pub struct Edits {
    now: Content,
    file_len: u64,
    back: Vec<Step>,
    forth: Vec<Step>,
}

impl Edits {
    pub fn new(file_len: u64) -> Edits {
        Edits { now: Content::of_file(file_len), file_len, back: Vec::new(), forth: Vec::new() }
    }

    pub fn content(&self) -> Content {
        self.now.clone()
    }

    pub fn len(&self) -> u64 {
        self.now.len
    }

    pub fn is_changed(&self) -> bool {
        self.now.len != self.file_len || self.now.pieces.iter().any(|piece| piece.typed)
    }

    /// So many bytes longer (or shorter) than the file.
    pub fn longer(&self) -> i64 {
        self.now.len as i64 - self.file_len as i64
    }

    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.forth.is_empty()
    }

    /// `count` bytes from `at` on become `bytes`. `chosen`: what was chosen before, for the way back. `join`: a part of the
    /// last step (the second digit of a byte).
    pub fn replace(&mut self, at: u64, count: u64, bytes: &[u8], chosen: (u64, u64), join: bool) {
        let at = at.min(self.now.len);
        let count = count.min(self.now.len - at);
        if count == 0 && bytes.is_empty() {
            return;
        }
        let join = join && self.forth.is_empty() && !self.back.is_empty();
        if !join {
            if self.back.len() == MOST_STEPS {
                self.back.remove(0);
            }
            self.back.push((Arc::clone(&self.now.pieces), self.now.len, chosen));
            self.forth.clear();
        }
        // The byte that was typed last gets its second digit: no new piece for that.
        if let (true, 1, [byte]) = (join, count, bytes) {
            let end = self.now.typed.len() as u64;
            let here = self.now.between(at, at + 1).next();
            if here.is_some_and(|(_, piece)| piece.typed && piece.start + 1 == end) {
                *Arc::make_mut(&mut self.now.typed).last_mut().expect("not empty") = *byte;
                return;
            }
        }
        let new = Piece { typed: true, start: self.now.typed.len() as u64, len: bytes.len() as u64 };
        Arc::make_mut(&mut self.now.typed).extend_from_slice(bytes);
        let before = self.now.between(0, at).map(|(_, piece)| piece);
        let after = self.now.between(at + count, self.now.len).map(|(_, piece)| piece);
        let mut pieces: Vec<Piece> = Vec::with_capacity(self.now.pieces.len() + 2);
        for piece in before.chain(std::iter::once(new)).chain(after).filter(|piece| piece.len > 0) {
            match pieces.last_mut() {
                Some(last) if last.typed == piece.typed && last.start + last.len == piece.start => {
                    last.len += piece.len;
                }
                _ => pieces.push(piece),
            }
        }
        self.now.len = self.now.len - count + bytes.len() as u64;
        self.now.pieces = Arc::new(pieces);
    }

    /// One step back; what was chosen then.
    pub fn undo(&mut self, chosen: (u64, u64)) -> Option<(u64, u64)> {
        Self::step(&mut self.now, &mut self.back, &mut self.forth, chosen)
    }

    pub fn redo(&mut self, chosen: (u64, u64)) -> Option<(u64, u64)> {
        Self::step(&mut self.now, &mut self.forth, &mut self.back, chosen)
    }

    fn step(
        now: &mut Content,
        from: &mut Vec<Step>,
        to: &mut Vec<Step>,
        chosen: (u64, u64),
    ) -> Option<(u64, u64)> {
        let (pieces, len, then) = from.pop()?;
        to.push((std::mem::replace(&mut now.pieces, pieces), now.len, chosen));
        now.len = len;
        Some(then)
    }
}

/// A file as it is, or as it would be with changes. Only what is asked for is read.
pub struct HexFile {
    file: File,
    content: Option<Content>,
    at: u64,
    pub len: u64,
}

impl HexFile {
    pub fn open(path: &Path) -> io::Result<HexFile> {
        HexFile::with(path, None)
    }

    pub fn with(path: &Path, content: Option<Content>) -> io::Result<HexFile> {
        let file = File::open(path)?;
        let len = match &content {
            Some(content) => content.len,
            None => file.metadata()?.len(),
        };
        Ok(HexFile { file, content, at: 0, len })
    }

    /// The bytes from `start` on, fewer at the end of the file.
    pub fn read_at(&mut self, start: u64, count: usize) -> io::Result<Vec<u8>> {
        let mut data = Vec::with_capacity(count.min(1 << 24));
        self.at = start;
        self.take(count as u64).read_to_end(&mut data)?;
        Ok(data)
    }
}

impl Read for HexFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let (place, most) = match &self.content {
            None => (self.at, buffer.len()),
            Some(content) => {
                let Some((_, piece)) = content.between(self.at, content.len).next() else { return Ok(0) };
                let most = buffer.len().min(usize::try_from(piece.len).unwrap_or(usize::MAX));
                if piece.typed {
                    let start = piece.start as usize;
                    buffer[..most].copy_from_slice(&content.typed[start..start + most]);
                    self.at += most as u64;
                    return Ok(most);
                }
                (piece.start, most)
            }
        };
        self.file.seek(SeekFrom::Start(place))?;
        let read = self.file.read(&mut buffer[..most])?;
        if read == 0 && self.content.is_some() && most > 0 {
            // The file is shorter than it was: nothing must be saved from this.
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for HexFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
        };
        self.at = place.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    fn all(path: &Path, edits: &Edits) -> Vec<u8> {
        let mut data = Vec::new();
        HexFile::with(path, Some(edits.content())).unwrap().read_to_end(&mut data).unwrap();
        data
    }

    #[test]
    fn typed_put_in_and_taken_out() {
        let dir = temp_dir("hex-edit");
        let path = dir.join("a");
        std::fs::write(&path, b"0123456789").unwrap();
        let mut edits = Edits::new(10);
        assert!(!edits.is_changed() && !edits.can_undo());
        edits.replace(2, 1, b"X", (2, 2), false);
        edits.replace(3, 1, b"Y", (3, 3), false);
        assert_eq!((all(&path, &edits), edits.now.pieces.len()), (b"01XY456789".to_vec(), 3));
        assert_eq!(edits.content().changed(0, 10), [(2, 3)]);
        assert_eq!(edits.content().changed(3, 10), [(3, 3)]);
        edits.replace(0, 0, b"ab", (0, 0), false);
        edits.replace(12, 0, b"cd", (0, 0), false);
        assert_eq!((all(&path, &edits), edits.longer()), (b"ab01XY456789cd".to_vec(), 4));
        edits.replace(1, 5, b"", (1, 5), false);
        assert_eq!(all(&path, &edits), b"a456789cd");
        // Over the end: only what is there.
        edits.replace(7, 100, b"!", (7, 7), false);
        assert_eq!(all(&path, &edits), b"a456789!");
        edits.replace(99, 0, b"?", (7, 7), false);
        assert_eq!((all(&path, &edits), edits.len()), (b"a456789!?".to_vec(), 9));
        // All the way back and forth again.
        let end = all(&path, &edits);
        while edits.can_undo() {
            edits.undo((0, 0)).unwrap();
        }
        assert_eq!((all(&path, &edits), edits.is_changed()), (b"0123456789".to_vec(), false));
        while edits.can_redo() {
            edits.redo((0, 0)).unwrap();
        }
        assert_eq!((all(&path, &edits), edits.undo((5, 6))), (end, Some((0, 0))));
        assert_eq!(edits.redo((0, 0)), Some((5, 6)));
        // Something new: no way forth any more.
        edits.undo((0, 0));
        edits.replace(0, 1, b"z", (0, 0), false);
        assert!(!edits.can_redo());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn both_digits_of_a_byte_are_one_step() {
        let dir = temp_dir("hex-digits");
        let path = dir.join("a");
        std::fs::write(&path, b"abc").unwrap();
        let mut edits = Edits::new(3);
        for (at, digits) in [(0, [0x40, 0x41]), (1, [0x40, 0x42])] {
            edits.replace(at, 1, &digits[..1], (at, at), false);
            let seen = edits.content();
            edits.replace(at, 1, &digits[1..], (at, at), true);
            // A thread that has the content from before does not see it change.
            assert_eq!(*seen.typed.last().unwrap(), 0x40);
        }
        assert_eq!((all(&path, &edits), edits.back.len()), (b"ABc".to_vec(), 2));
        assert_eq!(edits.now.pieces.len(), 2);
        edits.undo((0, 0));
        assert_eq!(all(&path, &edits), b"Abc");
        // After a step back a second digit is a step of its own.
        edits.replace(1, 1, b"?", (1, 1), true);
        assert_eq!((all(&path, &edits), edits.back.len()), (b"A?c".to_vec(), 2));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn everything_taken_out_and_an_empty_file() {
        let dir = temp_dir("hex-empty");
        let path = dir.join("a");
        std::fs::write(&path, b"abc").unwrap();
        let mut edits = Edits::new(3);
        edits.replace(2, 1, b"", (2, 2), false);
        assert!(edits.is_changed());
        edits.replace(0, 3, b"", (0, 2), false);
        assert_eq!((all(&path, &edits), edits.is_changed()), (Vec::new(), true));
        std::fs::write(&path, b"").unwrap();
        let mut edits = Edits::new(0);
        edits.replace(0, 0, b"", (0, 0), false);
        assert!(!edits.is_changed() && !edits.can_undo());
        edits.replace(0, 0, b"new", (0, 0), false);
        assert_eq!(all(&path, &edits), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The same as with a list of bytes in the memory, for a lot of steps without a plan.
    #[test]
    fn many_steps_give_the_same_as_a_simple_list() {
        let dir = temp_dir("hex-many");
        let path = dir.join("a");
        let mut plain: Vec<u8> = (0..200u8).collect();
        std::fs::write(&path, &plain).unwrap();
        let mut edits = Edits::new(200);
        let mut number = 12345u64;
        let mut next = |below: u64| {
            number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (number >> 33) % below.max(1)
        };
        for _ in 0..600 {
            let at = next(plain.len() as u64 + 1);
            let count = next(6).min(plain.len() as u64 - at);
            let bytes: Vec<u8> = (0..next(6)).map(|_| next(256) as u8).collect();
            edits.replace(at, count, &bytes, (0, 0), false);
            plain.splice(at as usize..(at + count) as usize, bytes);
        }
        assert_eq!((all(&path, &edits), edits.len()), (plain.clone(), plain.len() as u64));
        let mut file = HexFile::with(&path, Some(edits.content())).unwrap();
        for _ in 0..200 {
            let (at, count) = (next(plain.len() as u64 + 10), next(40) as usize);
            let from = plain.len().min(at as usize);
            assert_eq!(file.read_at(at, count).unwrap(), plain[from..plain.len().min(from + count)]);
        }
        assert_eq!(file.seek(SeekFrom::End(-1)).unwrap(), plain.len() as u64 - 1);
        assert!(file.seek(SeekFrom::Current(-1 << 40)).is_err());
        // The file got shorter: an error, not a shorter result.
        std::fs::write(&path, b"").unwrap();
        let mut rest = Vec::new();
        assert!(HexFile::with(&path, Some(Content::of_file(200))).unwrap().read_to_end(&mut rest).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
