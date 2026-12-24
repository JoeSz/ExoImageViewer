// Which file a path really leads to. One file can be written in many ways (./a.jpg, a link to it, A.JPG on a memory
// card), and a batch run must never take two of them for two files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Equal for two paths to the same file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    /// Device and file number (Unix): tells a.jpg from A.jpg where these are two files.
    id: Option<(u64, u64)>,
    /// The full path without links, in lower case (the drive may not care about case). Hard links with different
    /// names stay different files.
    name: String,
}

/// None: there is no such file.
pub fn place(path: &Path) -> Option<Place> {
    let name = path.canonicalize().ok()?.to_string_lossy().to_lowercase();
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
    };
    #[cfg(not(unix))]
    let id = None;
    Some(Place { id, name })
}

pub fn same_place(a: &Path, b: &Path) -> bool {
    a == b || place(a).is_some_and(|a| place(b) == Some(a))
}

/// The folder without links; also for one that does not exist yet.
fn real_folder(dir: &Path) -> PathBuf {
    if let Ok(real) = dir.canonicalize() {
        return real;
    }
    match (dir.parent(), dir.file_name()) {
        (Some(parent), Some(name)) => {
            real_folder(if parent.as_os_str().is_empty() { Path::new(".") } else { parent }).join(name)
        }
        _ => std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()),
    }
}

/// Compares names of files that are still to be written. Names that differ only in case count as the same: on many
/// drives they are.
#[derive(Default)]
pub struct TargetKeys {
    folders: HashMap<PathBuf, String>,
}

impl TargetKeys {
    pub fn key(&mut self, target: &Path) -> (String, String) {
        let dir = target.parent().unwrap_or(Path::new("."));
        let folder = match self.folders.get(dir) {
            Some(folder) => folder.clone(),
            None => {
                let folder = real_folder(dir).to_string_lossy().to_lowercase();
                self.folders.insert(dir.to_path_buf(), folder.clone());
                folder
            }
        };
        (folder, target.file_name().unwrap_or_default().to_string_lossy().to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, touch};

    #[test]
    fn one_file_written_in_two_ways() {
        let dir = temp_dir("place");
        touch(&dir.join("a.jpg"));
        touch(&dir.join("b.jpg"));
        assert!(same_place(&dir.join("a.jpg"), &dir.join("./a.jpg")));
        assert!(!same_place(&dir.join("a.jpg"), &dir.join("b.jpg")));
        assert_eq!(place(&dir.join("none.jpg")), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&dir, dir.join("link")).unwrap();
            assert!(same_place(&dir.join("a.jpg"), &dir.join("link/a.jpg")));
            // Names that differ only in case: two files, or (on most Macs) one.
            touch(&dir.join("A.jpg"));
            let files = std::fs::read_dir(&dir).unwrap().flatten();
            let two = files.filter(|f| f.file_name().eq_ignore_ascii_case("a.jpg")).count() == 2;
            assert_eq!(same_place(&dir.join("a.jpg"), &dir.join("A.jpg")), !two);
        }
        let mut keys = TargetKeys::default();
        assert_eq!(keys.key(&dir.join("new/x.jpg")), keys.key(&dir.join("./new/X.JPG")));
        assert_ne!(keys.key(&dir.join("new/x.jpg")), keys.key(&dir.join("other/x.jpg")));
    }
}
