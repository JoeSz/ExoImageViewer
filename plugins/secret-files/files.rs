//! Names and folders: nothing that exists is ever written over, and nothing half done stays.

use std::fs;
use std::path::{Path, PathBuf};

/// The path, or the first of "name (2).ext", "name (3).ext" … that does not exist.
pub fn free(path: &Path) -> PathBuf {
    if fs::symlink_metadata(path).is_err() {
        return path.to_path_buf();
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // (The end of the name from its first dot on, so that "a.tar.gz.age" stays one.)
    let (stem, end) = match name.char_indices().skip(1).find(|(_, letter)| *letter == '.') {
        Some((dot, _)) if !path.is_dir() => name.split_at(dot),
        _ => (&name[..], ""),
    };
    let other = |number: u32| path.with_file_name(format!("{stem} ({number}){end}"));
    (2..).map(other).find(|path| fs::symlink_metadata(path).is_err()).expect("there are enough numbers")
}

/// A file or a folder with a name of its own until it is finished. It goes away by itself if it does not come to that.
pub struct Part {
    pub path: PathBuf,
    finished: bool,
}

impl Part {
    pub fn new(folder: &Path) -> Result<Part, String> {
        fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let name = format!(".part-{:016x}", u64::from_le_bytes(crate::keys::random()));
        Ok(Part { path: folder.join(name), finished: false })
    }

    /// Gives it its name, or a free one like it; the time is that of the file it comes from.
    pub fn finish(mut self, name: &Path, from: Option<&Path>) -> Result<PathBuf, String> {
        if let Some(time) = from.and_then(|from| fs::metadata(from).and_then(|about| about.modified()).ok()) {
            // (Only nice to have.)
            let _ =
                fs::OpenOptions::new().append(true).open(&self.path).and_then(|file| file.set_modified(time));
        }
        let name = free(name);
        fs::rename(&self.path, &name).map_err(|e| format!("{}: {e}", name.display()))?;
        self.finished = true;
        Ok(name)
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.finished {
            let _ =
                if self.path.is_dir() { fs::remove_dir_all(&self.path) } else { fs::remove_file(&self.path) };
        }
    }
}
