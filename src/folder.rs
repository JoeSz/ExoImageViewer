// The images of one folder, in display order, and paging through them.
//
// The list is read once when a file is opened. Files deleted from outside are noticed lazily: paging skips
// (and forgets) a file that no longer exists, instead of checking the whole folder on every key press.

use std::cmp::Ordering;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::SystemTime;

use crate::settings::SortOrder;

/// File extensions the viewer can open (compared in lower case).
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "jif", "pjpeg", "pjp", "png", "apng", "webp", "gif", "bmp", "dib", "tif",
    "tiff", "ico", "jxl", "heic", "heif", "hif", "avif", "tga", "qoi", "pnm", "pbm", "pgm", "ppm", "pam",
    "dds", "exr", "hdr", "svg", "svgz", "psd", "psb", "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "dng",
];

/// True if the file name has one of the supported image extensions. Does not look into the file.
pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// The file types, as groups with one name, for the settings.
pub const TYPE_GROUPS: &[(&str, &[&str])] = &[
    ("JPEG", &["jpg", "jpeg", "jpe", "jfif", "jif", "pjpeg", "pjp"]),
    ("PNG", &["png", "apng"]),
    ("WebP", &["webp"]),
    ("GIF", &["gif"]),
    ("BMP", &["bmp", "dib"]),
    ("TIFF", &["tif", "tiff"]),
    ("ICO", &["ico"]),
    ("JPEG XL", &["jxl"]),
    ("HEIC", &["heic", "heif", "hif"]),
    ("AVIF", &["avif"]),
    ("SVG", &["svg", "svgz"]),
    ("Photoshop", &["psd", "psb"]),
    ("TGA", &["tga"]),
    ("QOI", &["qoi"]),
    ("PNM", &["pnm", "pbm", "pgm", "ppm", "pam"]),
    ("DDS", &["dds"]),
    ("OpenEXR", &["exr"]),
    ("Radiance HDR", &["hdr"]),
    ("PDF", &["pdf"]),
    ("Video", crate::video::EXTENSIONS),
    ("Canon RAW", &["cr2", "cr3"]),
    ("Nikon RAW", &["nef"]),
    ("Sony RAW", &["arw"]),
    ("Fujifilm RAW", &["raf"]),
    ("Olympus RAW", &["orf"]),
    ("Panasonic RAW", &["rw2"]),
    ("DNG", &["dng"]),
];

static TYPES_OFF: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// The types that are left out of a folder (settings), in lower case.
pub fn set_types_off(types: &[String]) {
    *TYPES_OFF.write().unwrap_or_else(std::sync::PoisonError::into_inner) =
        types.iter().map(|ext| ext.to_lowercase()).collect();
}

fn is_switched_off(path: &Path, off: &[String]) -> bool {
    path.extension().is_some_and(|ext| off.contains(&ext.to_string_lossy().to_lowercase()))
}

/// Not one of the images that are loaded ahead and compared.
fn is_no_image(path: &Path) -> bool {
    is_pdf_name(path) || crate::video::is_video(path)
}

/// By the name only.
fn is_pdf_name(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

pub struct FolderList {
    dir: PathBuf,
    sort: SortOrder,
    entries: Vec<PathBuf>,
    /// Index of the current image in `entries`; only meaningful while `entries` is not empty.
    index: usize,
}

impl FolderList {
    /// Reads the folder of `file` and makes `file` the current image.
    /// `file` is kept in the list even if its extension is unknown (the user chose it on purpose).
    pub fn open(file: &Path, sort: SortOrder) -> io::Result<FolderList> {
        let dir = match file.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let mut entries = read_images(&dir, sort)?;
        let index = match entries.iter().position(|entry| same_file_name(entry, file)) {
            Some(index) => index,
            None => {
                entries.push(dir.join(file.file_name().unwrap_or_default()));
                sort_entries(&mut entries, sort);
                entries.iter().position(|entry| same_file_name(entry, file)).unwrap_or(0)
            }
        };
        Ok(FolderList { dir, sort, entries, index })
    }

    /// Reads a folder given directly (command line: `exoimageviewer ~/Pictures`); the first image is current.
    /// A folder without images gives an empty list (`current()` = None).
    pub fn open_dir(dir: &Path, sort: SortOrder) -> io::Result<FolderList> {
        let entries = read_images(dir, sort)?;
        Ok(FolderList { dir: dir.to_path_buf(), sort, entries, index: 0 })
    }

    /// Jumps to the first image (Home key).
    pub fn go_first(&mut self) -> Option<&Path> {
        self.index = 0;
        self.current()
    }

    /// Jumps to the last image (End key).
    pub fn go_last(&mut self) -> Option<&Path> {
        self.index = self.entries.len().saturating_sub(1);
        self.current()
    }

    /// Position of the current image, counted from 1 (for "3 / 120").
    pub fn position(&self) -> usize {
        self.index + 1
    }

    /// The current image; None only if every image of the folder is gone.
    pub fn current(&self) -> Option<&Path> {
        self.entries.get(self.index).map(PathBuf::as_path)
    }

    /// At most `count` files from the place `first` on (counted from 0).
    pub fn part(&self, first: usize, count: usize) -> &[PathBuf] {
        let first = first.min(self.entries.len());
        &self.entries[first..first.saturating_add(count).min(self.entries.len())]
    }

    /// Number of images in the list.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when every image of the folder is gone.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Goes to the next image. At the end: with `wrap` to the first one, otherwise None (the current stays).
    pub fn next(&mut self, wrap: bool) -> Option<&Path> {
        self.step(true, wrap)
    }

    /// Goes to the previous image. At the start: with `wrap` to the last one, otherwise None.
    pub fn prev(&mut self, wrap: bool) -> Option<&Path> {
        self.step(false, wrap)
    }

    /// The next (or previous) existing image (no PDF) from `path` on, without changing the current one; `skip` is left
    /// out.
    pub fn beside(&self, path: &Path, forward: bool, wrap: bool, skip: Option<&Path>) -> Option<PathBuf> {
        let len = self.entries.len();
        let start = self.entries.iter().position(|entry| entry == path)?;
        (1..len)
            .map_while(|distance| match (forward, wrap) {
                (true, true) => Some((start + distance) % len),
                (false, true) => Some((start + len - distance) % len),
                (true, false) => (start + distance < len).then_some(start + distance),
                (false, false) => start.checked_sub(distance),
            })
            .map(|i| &self.entries[i])
            .find(|entry| Some(entry.as_path()) != skip && !is_no_image(entry) && entry.exists())
            .cloned()
    }

    /// The next (or previous) existing PDF from `path` on; nothing at the end of the list.
    pub fn next_pdf(&self, path: &Path, forward: bool) -> Option<PathBuf> {
        let start = self.entries.iter().position(|entry| entry == path)?;
        let fits = |entry: &&PathBuf| is_pdf_name(entry) && entry.exists();
        if forward {
            self.entries[start + 1..].iter().find(fits).cloned()
        } else {
            self.entries[..start].iter().rev().find(fits).cloned()
        }
    }

    /// Place of `path` in the list, counted from 1.
    pub fn place(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|entry| entry == path).map(|i| i + 1)
    }

    /// Makes `path` the current image; false if it is not in the list.
    pub fn select(&mut self, path: &Path) -> bool {
        let place = self.place(path);
        self.index = place.map_or(self.index, |place| place - 1);
        place.is_some()
    }

    /// The images around the current one for loading ahead: next 1, previous 1, next 2, previous 2, ...
    /// (closer ones first, at most `count` in each direction, no wrap-around, no PDF, no video).
    pub fn neighbors(&self, count: usize) -> Vec<PathBuf> {
        let mut result = Vec::new();
        for distance in 1..=count {
            if let Some(next) = self.entries.get(self.index + distance) {
                result.push(next.clone());
            }
            if let Some(prev) = self.index.checked_sub(distance).and_then(|i| self.entries.get(i)) {
                result.push(prev.clone());
            }
        }
        result.retain(|path| !is_no_image(path));
        result
    }

    /// Reads the folder again (new files appear). The current image stays if it still exists; if it is gone, the
    /// image that took its place in the list becomes current.
    pub fn refresh(&mut self) -> io::Result<()> {
        let fresh = read_images(&self.dir, self.sort)?;
        let current = self.current().map(Path::to_path_buf);
        self.index = match current.and_then(|cur| fresh.iter().position(|entry| *entry == cur)) {
            Some(index) => index,
            None => self.index.min(fresh.len().saturating_sub(1)),
        };
        self.entries = fresh;
        Ok(())
    }

    /// Sorts the list in another way; the current image stays.
    pub fn set_sort(&mut self, sort: SortOrder) {
        let current = self.current().map(Path::to_path_buf);
        self.sort = sort;
        sort_entries(&mut self.entries, sort);
        if let Some(index) = current.and_then(|c| self.entries.iter().position(|e| *e == c)) {
            self.index = index;
        }
    }

    /// Takes a file out of the list (after it was moved to the trash, for example).
    /// If it was the current image, the next one becomes current (or the previous one at the end).
    pub fn remove(&mut self, path: &Path) {
        if let Some(pos) = self.entries.iter().position(|entry| entry == path) {
            self.entries.remove(pos);
            if pos < self.index || self.index >= self.entries.len() {
                self.index = self.index.saturating_sub(1);
            }
        }
    }

    fn step(&mut self, forward: bool, wrap: bool) -> Option<&Path> {
        loop {
            let len = self.entries.len();
            if len < 2 {
                return None;
            }
            let target = match (forward, self.index) {
                (true, i) if i + 1 < len => i + 1,
                (true, _) if wrap => 0,
                (false, i) if i > 0 => i - 1,
                (false, _) if wrap => len - 1,
                _ => return None,
            };
            if self.entries[target].exists() {
                self.index = target;
                return Some(&self.entries[self.index]);
            }
            // Deleted (or renamed) from outside: forget it and try the next one.
            self.entries.remove(target);
            if target < self.index {
                self.index -= 1;
            }
        }
    }
}

fn same_file_name(entry: &Path, file: &Path) -> bool {
    entry.file_name() == file.file_name()
}

/// All image and PDF files of `dir` (no subfolders), sorted.
/// Has no extension, or a known one with something behind it ("photo", "photo.jpg_large", "photo.jpg!d", as some
/// websites name them): only its content tells whether it is an image.
fn has_unclear_name(path: &Path) -> bool {
    if path.file_name().is_none_or(|name| name.as_encoded_bytes().starts_with(b".")) {
        return false;
    }
    let Some(ext) = path.extension() else { return true };
    let ext = ext.to_string_lossy().to_ascii_lowercase();
    let known = ext.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
    known.len() < ext.len() && IMAGE_EXTENSIONS.contains(&known)
}

/// By the first bytes of the file.
fn is_image_inside(path: &Path) -> bool {
    let mut head = Vec::new();
    let read = fs::File::open(path).and_then(|file| file.take(64).read_to_end(&mut head));
    read.is_ok()
        && (image::guess_format(&head).is_ok()
            || matches!(crate::image_io::special_format(path), Ok(Some(_))))
}

/// So many files with an unclear name are looked into at most: a folder full of other things still opens at once.
const MOST_LOOKED_INTO: usize = 1000;

fn read_images(dir: &Path, sort: SortOrder) -> io::Result<Vec<PathBuf>> {
    let mut looked_into = 0;
    let off = TYPES_OFF.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let videos = crate::video::playable();
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        // file_type() of a symlink is the link itself; metadata() follows it, so linked images count too.
        // Without the plugin, or without mpv, the videos are left out.
        let video = path.extension().is_some_and(|ext| {
            let ext = ext.to_string_lossy().to_lowercase();
            videos.contains(&ext)
        });
        if is_supported_image(&path) || is_pdf_name(&path) || video {
            if !is_switched_off(&path, &off) && path.is_file() {
                entries.push(path);
            }
        } else if looked_into < MOST_LOOKED_INTO && has_unclear_name(&path) && path.is_file() {
            looked_into += 1;
            if is_image_inside(&path) {
                entries.push(path);
            }
        }
    }
    sort_entries(&mut entries, sort);
    Ok(entries)
}

pub(crate) fn sort_entries(entries: &mut [PathBuf], sort: SortOrder) {
    match sort {
        SortOrder::Name => entries.sort_by(|a, b| compare_names(a, b)),
        SortOrder::Modified => {
            entries.sort_by(|a, b| modified(a).cmp(&modified(b)).then_with(|| compare_names(a, b)))
        }
    }
}

/// Natural order without case (Img1, img2, img10); exact name as tie-breaker so the order is always the same.
fn compare_names(a: &Path, b: &Path) -> Ordering {
    let a = a.file_name().unwrap_or_default().to_string_lossy();
    let b = b.file_name().unwrap_or_default().to_string_lossy();
    natord::compare_ignore_case(&a, &b).then_with(|| a.cmp(&b))
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).and_then(|meta| meta.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, touch};

    fn names(list: &FolderList) -> Vec<String> {
        list.entries.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    fn current_name(list: &FolderList) -> String {
        list.current().unwrap().file_name().unwrap().to_string_lossy().into_owned()
    }

    /// Folder with a.png, b.png, c.png; opened at `start`.
    fn abc(name: &str, start: &str) -> (PathBuf, FolderList) {
        let dir = temp_dir(name);
        for file in ["a.png", "b.png", "c.png"] {
            touch(&dir.join(file));
        }
        let list = FolderList::open(&dir.join(start), SortOrder::Name).unwrap();
        (dir, list)
    }

    #[test]
    fn folder_natural_order() {
        let dir = temp_dir("natural");
        for file in ["img2.png", "img10.png", "Img1.png"] {
            touch(&dir.join(file));
        }
        let list = FolderList::open(&dir.join("img2.png"), SortOrder::Name).unwrap();
        assert_eq!(names(&list), ["Img1.png", "img2.png", "img10.png"]);
        assert_eq!(current_name(&list), "img2.png");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pdfs_are_in_the_list_but_no_images() {
        let dir = crate::test_fixtures::temp_dir("folder-pdf");
        let files = ["a.PDF", "b.png", "c.pdf", "d.png", "e.txt"].map(|name| dir.join(name));
        files.iter().for_each(|file| crate::test_fixtures::touch(file));
        let [a, b, c, d, _] = files;
        let list = FolderList::open(&b, SortOrder::Name).unwrap();
        assert_eq!(list.len(), 4);
        assert_eq!(list.neighbors(3), std::slice::from_ref(&d));
        assert_eq!(list.beside(&b, true, false, None), Some(d));
        assert_eq!(list.next_pdf(&a, true), Some(c.clone()));
        assert_eq!(list.next_pdf(&c, false), Some(a.clone()));
        assert_eq!((list.next_pdf(&c, true), list.next_pdf(&a, false)), (None, None));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn images_with_other_names_are_in_the_list() {
        let dir = crate::test_fixtures::temp_dir("folder-names");
        let image = dir.join("a.jpg");
        crate::test_fixtures::write_image(&image, 8, 8);
        for name in ["b.jfif", "c.JPE", "d.jpeg", "e", "f.jpg_large", "g.JPG!d", ".hidden", "h.txt"] {
            fs::copy(&image, dir.join(name)).unwrap();
        }
        fs::write(dir.join("Makefile"), "all:\n\techo picture\n").unwrap();
        fs::write(dir.join("i.jpg-notes"), "no picture").unwrap();
        fs::create_dir(dir.join("folder")).unwrap();
        let list = FolderList::open_dir(&dir, SortOrder::Name).unwrap();
        let names: Vec<_> = list.entries.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["a.jpg", "b.jfif", "c.JPE", "d.jpeg", "e", "f.jpg_large", "g.JPG!d"]);
        for path in &list.entries {
            assert!(crate::image_io::load_image(path).is_ok(), "{path:?}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_type_is_in_one_group() {
        let grouped: Vec<&str> = TYPE_GROUPS.iter().flat_map(|(_, types)| types.iter().copied()).collect();
        assert!(IMAGE_EXTENSIONS.iter().all(|ext| grouped.iter().filter(|g| *g == ext).count() == 1));
        assert_eq!(grouped.len(), IMAGE_EXTENSIONS.len() + 1 + crate::video::EXTENSIONS.len()); // and the PDF
        let off = ["cr2".to_string()];
        assert!(is_switched_off(Path::new("a.CR2"), &off) && !is_switched_off(Path::new("a.jpg"), &off));
        assert!(!is_switched_off(Path::new("cr2"), &off));
    }

    #[test]
    fn beside_without_moving() {
        let (dir, mut list) = abc("beside", "a.png");
        let [a, b, c] = ["a.png", "b.png", "c.png"].map(|name| dir.join(name));
        assert_eq!(list.beside(&a, true, false, None), Some(b.clone()));
        assert_eq!(list.beside(&a, true, false, Some(&b)), Some(c.clone()));
        assert_eq!(list.beside(&a, false, false, None), None);
        assert_eq!(list.beside(&a, false, true, None), Some(c.clone()));
        assert_eq!(list.beside(&c, true, true, Some(&a)), Some(b.clone()));
        // Deleted by another program: passed over.
        fs::remove_file(&b).unwrap();
        assert_eq!(list.beside(&a, true, false, None), Some(c.clone()));
        assert_eq!(list.beside(&dir.join("x.png"), true, true, None), None);
        assert_eq!(current_name(&list), "a.png");
        assert!(list.select(&c) && !list.select(&dir.join("x.png")));
        assert_eq!((current_name(&list).as_str(), list.place(&c)), ("c.png", Some(3)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_skips_non_images() {
        let dir = temp_dir("non-images");
        for file in ["a.JPG", "notes.txt", "b.webp", "noext"] {
            touch(&dir.join(file));
        }
        fs::create_dir(dir.join("sub.png")).unwrap(); // a folder with an image-like name
        let list = FolderList::open(&dir.join("a.JPG"), SortOrder::Name).unwrap();
        assert_eq!(names(&list), ["a.JPG", "b.webp"]);
        assert!(is_supported_image(Path::new("x.TiFf")));
        assert!(!is_supported_image(Path::new("x.txt")));
        assert!(!is_supported_image(Path::new("png")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_next_prev_stop_at_ends() {
        let (dir, mut list) = abc("ends", "c.png");
        assert_eq!(list.next(false), None);
        assert_eq!(current_name(&list), "c.png");
        assert!(list.prev(false).unwrap().ends_with("b.png"));
        assert!(list.prev(false).unwrap().ends_with("a.png"));
        assert_eq!(list.prev(false), None);
        assert_eq!(current_name(&list), "a.png");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_wrap_around() {
        let (dir, mut list) = abc("wrap", "c.png");
        assert!(list.next(true).unwrap().ends_with("a.png"));
        assert!(list.prev(true).unwrap().ends_with("c.png"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_file_deleted_outside() {
        let (dir, mut list) = abc("deleted", "a.png");
        fs::remove_file(dir.join("b.png")).unwrap();
        assert!(list.next(false).unwrap().ends_with("c.png"));
        assert_eq!(names(&list), ["a.png", "c.png"]);
        // Everything else gone too: no panic, paging just stops.
        fs::remove_file(dir.join("a.png")).unwrap();
        assert_eq!(list.prev(false), None);
        assert_eq!(list.next(true), None);
        assert_eq!(current_name(&list), "c.png");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_refresh_keeps_current_and_sees_new() {
        let (dir, mut list) = abc("refresh", "b.png");
        touch(&dir.join("a2.png"));
        list.refresh().unwrap();
        assert_eq!(names(&list), ["a.png", "a2.png", "b.png", "c.png"]);
        assert_eq!(current_name(&list), "b.png");
        // The current file deleted from outside: its successor takes its place.
        fs::remove_file(dir.join("b.png")).unwrap();
        list.refresh().unwrap();
        assert_eq!(current_name(&list), "c.png");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_open_dir_first_last() {
        let (dir, _) = abc("open-dir", "a.png");
        let mut list = FolderList::open_dir(&dir, SortOrder::Name).unwrap();
        assert_eq!(current_name(&list), "a.png");
        assert!(list.go_last().unwrap().ends_with("c.png"));
        assert_eq!(list.position(), 3);
        assert!(list.go_first().unwrap().ends_with("a.png"));
        let empty = temp_dir("open-dir-empty");
        let mut none = FolderList::open_dir(&empty, SortOrder::Name).unwrap();
        assert!(none.current().is_none() && none.is_empty());
        assert_eq!(none.go_last(), None);
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(empty).unwrap();
    }

    #[test]
    fn folder_neighbors_and_remove() {
        let dir = temp_dir("neighbors");
        for file in ["1.png", "2.png", "3.png", "4.png", "5.png"] {
            touch(&dir.join(file));
        }
        let mut list = FolderList::open(&dir.join("2.png"), SortOrder::Name).unwrap();
        let near: Vec<String> =
            list.neighbors(2).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(near, ["3.png", "1.png", "4.png"]);
        list.remove(&dir.join("2.png"));
        assert_eq!(current_name(&list), "3.png");
        list.remove(&dir.join("1.png"));
        assert_eq!(current_name(&list), "3.png");
        assert_eq!(list.len(), 3);
        fs::remove_dir_all(dir).unwrap();
    }
}
