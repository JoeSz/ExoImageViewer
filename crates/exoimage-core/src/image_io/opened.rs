// Where the reading of notes and camera data opens a file. Usually that is the disk; for a picture that was encrypted it is the
// decrypted content in the memory (`read_about`), so the same code reads both.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{read_exif, read_metadata, read_notes, Metadata, Notes};

thread_local! {
    /// The one that this thread reads from the memory just now.
    static IN_MEMORY: RefCell<Option<(PathBuf, Content)>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct Content(Arc<Vec<u8>>);

impl AsRef<[u8]> for Content {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub enum Opened {
    File(File),
    Memory(Cursor<Content>),
}

impl Read for Opened {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        match self {
            Opened::File(file) => file.read(to),
            Opened::Memory(content) => content.read(to),
        }
    }
}

impl Seek for Opened {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match self {
            Opened::File(file) => file.seek(to),
            Opened::Memory(content) => content.seek(to),
        }
    }
}

/// The content of this file if it is in the memory.
pub fn in_memory(path: &Path) -> Option<Arc<Vec<u8>>> {
    IN_MEMORY.with_borrow(|now| {
        now.as_ref().filter(|(of, _)| of == path).map(|(_, content)| Arc::clone(&content.0))
    })
}

pub fn open(path: &Path) -> io::Result<Opened> {
    match in_memory(path) {
        Some(content) => Ok(Opened::Memory(Cursor::new(Content(content)))),
        None => File::open(path).map(Opened::File),
    }
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    match in_memory(path) {
        Some(content) => Ok(content.to_vec()),
        None => std::fs::read(path),
    }
}

/// What is written in a picture file besides the picture.
pub struct About {
    /// The block as it stands in the file (TIFF structure); `exif::Reader::read_raw` reads it.
    pub exif: Option<Vec<u8>>,
    /// For a copy of the picture.
    pub metadata: Metadata,
    pub notes: Notes,
}

/// Of a file that is in the memory only. `name`: what it would be called, for its ending.
pub fn read_about(name: &Path, content: Arc<Vec<u8>>) -> About {
    /// (Also if a decoder trips up.)
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            IN_MEMORY.set(None);
        }
    }
    // A place that is on no disk: nothing that lies beside a real file of this name is taken for it.
    let place = Path::new("<memory>").join(name.file_name().unwrap_or_default());
    IN_MEMORY.set(Some((place.clone(), Content(content))));
    let _over = Over;
    About {
        exif: read_exif(&place).map(|exif| exif.buf().to_vec()),
        metadata: read_metadata(&place),
        notes: read_notes(&place),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{camera_file, temp_dir};
    use image::ImageFormat;

    #[test]
    fn a_file_in_the_memory_tells_the_same() {
        let dir = temp_dir("about");
        for (name, format) in
            [("a.jpg", ImageFormat::Jpeg), ("b.png", ImageFormat::Png), ("c.webp", ImageFormat::WebP)]
        {
            let path = dir.join(name);
            std::fs::write(&path, camera_file(format, 1)).unwrap();
            let notes = Notes { title: "Tó".into(), tags: vec!["fog".into()], ..read_notes(&path) };
            super::super::write_notes(&path, &super::super::NotesEdit::between(&read_notes(&path), &notes))
                .unwrap();
            let content = Arc::new(std::fs::read(&path).unwrap());
            let about = read_about(Path::new(name), Arc::clone(&content));
            assert_eq!((about.metadata, about.notes.title.as_str()), (read_metadata(&path), "Tó"), "{name}");
            let of_file = read_exif(&path).map(|exif| exif.buf().to_vec());
            assert!(of_file.is_some() && about.exif == of_file, "{name}");
            assert!(in_memory(&Path::new("<memory>").join(name)).is_none(), "nothing stays");
        }
    }
}
