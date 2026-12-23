// File operations on the shown image: copy / move to a favourite folder, rename, unique names.
// Nothing is ever overwritten silently: an existing target is reported, the UI asks.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMode {
    Copy,
    Move,
}

#[derive(Debug, thiserror::Error)]
pub enum FileOpError {
    #[error("{} already exists", .0.display())]
    Exists(PathBuf),
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// Copies or moves `src` into `dest_dir` under the same name. Fails with `Exists` instead of overwriting.
pub fn copy_or_move_to(src: &Path, dest_dir: &Path, mode: CopyMode) -> Result<PathBuf, FileOpError> {
    let target = dest_dir.join(src.file_name().unwrap_or_default());
    if target.exists() {
        return Err(FileOpError::Exists(target));
    }
    transfer(src, &target, mode)?;
    Ok(target)
}

/// Copy / move to exactly `target` (overwriting it: only after the user said so).
pub fn transfer(src: &Path, target: &Path, mode: CopyMode) -> io::Result<()> {
    match mode {
        CopyMode::Copy => fs::copy(src, target).map(|_| ()),
        CopyMode::Move => match fs::rename(src, target) {
            Ok(()) => Ok(()),
            // Another file system: rename cannot move there; copy, then remove the original.
            Err(_) => {
                fs::copy(src, target)?;
                fs::remove_file(src)
            }
        },
    }
}

/// "a.jpg" is taken -> "a (2).jpg", then "a (3).jpg", ...
pub fn unique_name(target: &Path) -> PathBuf {
    if !target.exists() {
        return target.to_path_buf();
    }
    let stem = target.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = target.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| target.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|candidate| !candidate.exists())
        .expect("some number is free")
}

/// Renames within the same folder. `new_name` must be a plain file name (no folder parts).
pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf, FileOpError> {
    let new_name = new_name.trim();
    if new_name.is_empty() || new_name.contains(['/', '\\']) {
        return Err(FileOpError::Io(io::Error::new(io::ErrorKind::InvalidInput, "invalid file name")));
    }
    let target = path.with_file_name(new_name);
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        return Err(FileOpError::Exists(target));
    }
    fs::rename(path, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::FolderList;
    use crate::settings::SortOrder;
    use crate::test_fixtures::{temp_dir, touch};

    #[test]
    fn copy_to_favorite() {
        let dir = temp_dir("fav-copy");
        let fav = dir.join("fav");
        fs::create_dir(&fav).unwrap();
        let src = dir.join("a.jpg");
        fs::write(&src, b"image").unwrap();
        let copied = copy_or_move_to(&src, &fav, CopyMode::Copy).unwrap();
        assert_eq!(copied, fav.join("a.jpg"));
        assert!(src.exists() && copied.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn move_to_favorite_updates_folder_list() {
        let dir = temp_dir("fav-move");
        let fav = temp_dir("fav-move-target");
        for name in ["a.jpg", "b.jpg", "c.jpg"] {
            touch(&dir.join(name));
        }
        let mut list = FolderList::open(&dir.join("b.jpg"), SortOrder::Name).unwrap();
        let moved = copy_or_move_to(&dir.join("b.jpg"), &fav, CopyMode::Move).unwrap();
        list.remove(&dir.join("b.jpg"));
        assert!(!dir.join("b.jpg").exists() && moved.exists());
        assert!(list.current().unwrap().ends_with("c.jpg"));
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(fav).unwrap();
    }

    #[test]
    fn copy_existing_target_reports_exists() {
        let dir = temp_dir("fav-exists");
        let fav = dir.join("fav");
        fs::create_dir(&fav).unwrap();
        fs::write(dir.join("a.jpg"), b"new").unwrap();
        fs::write(fav.join("a.jpg"), b"old").unwrap();
        let result = copy_or_move_to(&dir.join("a.jpg"), &fav, CopyMode::Copy);
        assert!(matches!(result, Err(FileOpError::Exists(p)) if p == fav.join("a.jpg")));
        assert_eq!(fs::read(fav.join("a.jpg")).unwrap(), b"old", "not overwritten");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unique_name_suffix() {
        let dir = temp_dir("unique");
        let a = dir.join("a.jpg");
        assert_eq!(unique_name(&a), a);
        touch(&a);
        assert_eq!(unique_name(&a), dir.join("a (2).jpg"));
        touch(&dir.join("a (2).jpg"));
        assert_eq!(unique_name(&a), dir.join("a (3).jpg"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rename_in_place() {
        let dir = temp_dir("rename");
        touch(&dir.join("a.jpg"));
        touch(&dir.join("taken.jpg"));
        let renamed = rename(&dir.join("a.jpg"), "b.jpg").unwrap();
        assert_eq!(renamed, dir.join("b.jpg"));
        assert!(matches!(rename(&renamed, "taken.jpg"), Err(FileOpError::Exists(_))));
        assert!(rename(&renamed, "sub/x.jpg").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
