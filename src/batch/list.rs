// The file list of the batch window (round 2, task 19) and what the name pattern needs to know of each file.

use chrono::NaiveDateTime;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::naming::DateSource;
use super::place::{place, Place};
use crate::folder::{is_supported_image, sort_entries};
use crate::image_io::{read_exif, read_head};
use crate::settings::SortOrder;

/// The files of a batch run, in run order (the counter follows it). No file twice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BatchList {
    pub files: Vec<PathBuf>,
}

impl BatchList {
    /// Adds the image files among `paths` (others and files already in the list are left out). Returns how many
    /// were added.
    pub fn add_files(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        let before = self.files.len();
        let mut known: HashSet<Place> = self.files.iter().filter_map(|f| place(f)).collect();
        for path in paths {
            // Full paths, so a folder change or "./" makes no difference later.
            let path = std::path::absolute(&path).unwrap_or(path);
            if is_supported_image(&path) && path.is_file() && place(&path).is_some_and(|p| known.insert(p)) {
                self.files.push(path);
            }
        }
        self.files.len() - before
    }

    /// Adds the images of a folder, sorted by name; `recursive`: the subfolders too.
    pub fn add_folder(&mut self, dir: &Path, recursive: bool) -> std::io::Result<usize> {
        let mut found = Vec::new();
        collect(dir, recursive, &mut found)?;
        sort_entries(&mut found, SortOrder::Name);
        Ok(self.add_files(found))
    }

    /// Removes the files at the given positions (out of range ones are ignored).
    pub fn remove(&mut self, indices: &[usize]) {
        let mut index = 0;
        self.files.retain(|_| {
            let keep = !indices.contains(&index);
            index += 1;
            keep
        });
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }

    pub fn sort(&mut self, order: SortOrder) {
        sort_entries(&mut self.files, order);
    }
}

fn collect(dir: &Path, recursive: bool, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if path.is_dir() {
            // The results of an earlier run (the default output folder) are no sources.
            if recursive && path.file_name() != Some(super::naming::EXO_BATCH.as_ref()) {
                // An unreadable subfolder does not stop the others.
                let _ = collect(&path, true, found);
            }
        } else if is_supported_image(&path) {
            found.push(path);
        }
    }
    Ok(())
}

/// What the name pattern needs of a file. Read once per file on a worker thread (EXIF, image header).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileFacts {
    /// When the photo was taken (EXIF DateTimeOriginal, else DateTime).
    pub exif_date: Option<NaiveDateTime>,
    /// The file's modification time (local time).
    pub modified: NaiveDateTime,
    /// The size as the image is seen (EXIF-rotated photos turned).
    pub width: u32,
    pub height: u32,
}

impl FileFacts {
    pub fn date(&self, source: DateSource) -> NaiveDateTime {
        match source {
            DateSource::ExifOrModified => self.exif_date.unwrap_or(self.modified),
            DateSource::Modified => self.modified,
        }
    }
}

/// Reads the facts of one file; what cannot be read stays empty (size 0, no EXIF date).
pub fn read_facts(path: &Path) -> FileFacts {
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local())
        .unwrap_or_default();
    let (width, height) = read_head(path).map(|head| (head.width, head.height)).unwrap_or((0, 0));
    let mut exif_date = None;
    if let Some(exif) = read_exif(path) {
        use exif::{In, Tag, Value};
        exif_date = [Tag::DateTimeOriginal, Tag::DateTime].iter().find_map(|&tag| {
            let Value::Ascii(parts) = &exif.get_field(tag, In::PRIMARY)?.value else { return None };
            let date = exif::DateTime::from_ascii(parts.first()?).ok()?;
            chrono::NaiveDate::from_ymd_opt(date.year.into(), date.month.into(), date.day.into())?
                .and_hms_opt(date.hour.into(), date.minute.into(), date.second.into())
        });
    }
    FileFacts { exif_date, modified, width, height }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, touch, write_image, write_jpeg_with_orientation};

    #[test]
    fn add_remove_sort() {
        let dir = temp_dir("batch-list");
        for name in ["img10.png", "img2.png", "notes.txt"] {
            touch(&dir.join(name));
        }
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        touch(&dir.join("sub/deep.jpg"));
        std::fs::create_dir_all(dir.join("exo-batch")).unwrap();
        touch(&dir.join("exo-batch/old-result.jpg"));
        let mut list = BatchList::default();
        assert_eq!(list.add_folder(&dir, false).unwrap(), 2);
        let names = |list: &BatchList| -> Vec<String> {
            list.files.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
        };
        assert_eq!(names(&list), ["img2.png", "img10.png"]);
        // Already there: not added again; the subfolder only when asked for.
        assert_eq!(list.add_files([dir.join("img2.png"), dir.join("sub/../img2.png")]), 0);
        assert_eq!(list.add_folder(&dir, true).unwrap(), 1);
        assert_eq!(list.files.len(), 3);
        list.remove(&[0, 7]);
        assert_eq!(names(&list), ["img10.png", "deep.jpg"]);
        list.sort(SortOrder::Name);
        assert_eq!(names(&list), ["deep.jpg", "img10.png"]);
        list.clear();
        assert!(list.files.is_empty());
    }

    #[test]
    fn exif_date_fallback() {
        let dir = temp_dir("batch-facts");
        let png = dir.join("plain.png");
        write_image(&png, 40, 30);
        let facts = read_facts(&png);
        assert_eq!(facts.exif_date, None);
        assert_eq!(facts.date(DateSource::ExifOrModified), facts.modified);
        assert!(facts.modified.and_utc().timestamp() > 0);
        assert_eq!((facts.width, facts.height), (40, 30));
    }

    #[test]
    fn turned_photo_size() {
        let dir = temp_dir("batch-facts-turned");
        let jpg = dir.join("turned.jpg");
        write_jpeg_with_orientation(&jpg, 40, 30, 6);
        let facts = read_facts(&jpg);
        assert_eq!((facts.width, facts.height), (30, 40));
    }
}
