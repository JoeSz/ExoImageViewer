// Where the reading and writing of notes and camera data opens a file. Usually that is the disk; for a picture that was encrypted it
// is the decrypted content in the memory (`with_content`), so the same code does both, and nothing readable comes to the disk.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{
    read_details, read_exif, read_metadata, read_notes, read_seen, Metadata, Notes, Place, Seen, Shown,
};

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

/// Instead of the disk; false: this file is not in the memory.
pub fn write(path: &Path, data: &[u8]) -> bool {
    IN_MEMORY.with_borrow_mut(|now| match now {
        Some((of, content)) if of == path => {
            *content = Content(Arc::new(data.to_vec()));
            true
        }
        _ => false,
    })
}

/// Does a work with a file that is in the memory only. `name`: what it would be called, for its ending; `work` gets a path that all
/// functions here for notes and camera data understand, on this thread and as long as it runs. Its result, and the content then.
pub fn with_content<R>(
    name: &Path,
    content: Arc<Vec<u8>>,
    work: impl FnOnce(&Path) -> R,
) -> (R, Arc<Vec<u8>>) {
    /// (Also if a decoder trips up.)
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            IN_MEMORY.set(None);
        }
    }
    // A place that is on no disk: nothing that lies beside a real file of this name is taken for it.
    let place = Path::new("<memory>").join(name.file_name().unwrap_or_default());
    IN_MEMORY.set(Some((place.clone(), Content(Arc::clone(&content)))));
    let over = Over;
    let result = work(&place);
    let now = in_memory(&place).unwrap_or(content);
    drop(over);
    (result, now)
}

/// What is written in a picture file besides the picture.
pub struct About {
    /// The block as it stands in the file (TIFF structure); `exif::Reader::read_raw` reads it.
    pub exif: Option<Vec<u8>>,
    /// For a copy of the picture.
    pub metadata: Metadata,
    pub notes: Notes,
    pub seen: Seen,
    /// For changing them; None: not in this kind of file.
    pub details: Option<Vec<Shown>>,
    /// Where notes can be written; `Beside` is not possible for a file that is on no disk.
    pub place: Place,
}

/// Of the file at this place (see `with_content`).
pub fn read_about(place: &Path) -> About {
    About {
        exif: read_exif(place).map(|exif| exif.buf().to_vec()),
        metadata: read_metadata(place),
        notes: read_notes(place),
        seen: read_seen(place),
        details: read_details(place),
        place: super::place(place),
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
            let (about, same) = with_content(Path::new(name), Arc::clone(&content), read_about);
            assert!(Arc::ptr_eq(&same, &content) && about.place == Place::File && about.details.is_some());
            assert_eq!((about.metadata, about.notes.title.as_str()), (read_metadata(&path), "Tó"), "{name}");
            let of_file = read_exif(&path).map(|exif| exif.buf().to_vec());
            assert!(of_file.is_some() && about.exif == of_file, "{name}");
            // Changed there: the same as if it were a file, and the file itself stays.
            let new = Notes { title: "Hegy".into(), rating: 4, ..notes.clone() };
            let edit = super::super::NotesEdit::between(&notes, &new);
            let write = |place: &Path| super::super::write_notes(place, &edit);
            let (result, changed) = with_content(Path::new(name), Arc::clone(&content), write);
            result.unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), *content);
            std::fs::write(&path, &*changed).unwrap();
            assert_eq!((read_notes(&path).title.as_str(), read_notes(&path).rating), ("Hegy", 4), "{name}");
            assert!(in_memory(&Path::new("<memory>").join(name)).is_none(), "nothing stays");
            assert!(!Path::new("<memory>").exists());
        }
    }
}
