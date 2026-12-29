//! What a setup has to know about this computer: the graphics card, and the room on the disk.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Card {
    Nvidia,
    Amd,
    Apple,
    /// None that helps: a model runs on the processor.
    None,
}

/// The graphics card of this computer, without starting anything that takes long.
pub fn card() -> Card {
    if cfg!(target_os = "macos") {
        return if cfg!(target_arch = "aarch64") { Card::Apple } else { Card::None };
    }
    let there = |path: &str| Path::new(path).exists();
    if cfg!(windows) {
        let system =
            std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        let has = |name: &str| system.join("System32").join(name).is_file();
        return if has("nvidia-smi.exe") {
            Card::Nvidia
        } else if ["amdhip64_7.dll", "amdhip64_6.dll"].into_iter().any(has) {
            Card::Amd
        } else {
            Card::None
        };
    }
    if there("/proc/driver/nvidia/version") || there("/usr/lib/wsl/lib/nvidia-smi") {
        return Card::Nvidia;
    }
    let maker = |card: std::fs::DirEntry| std::fs::read_to_string(card.path().join("device/vendor")).ok();
    let cards = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().filter_map(maker);
    if there("/dev/kfd") && cards.into_iter().any(|maker| maker.trim() == "0x1002") {
        return Card::Amd;
    }
    Card::None
}

/// The folder of the user.
pub fn home() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    home.filter(|home| home.is_absolute())
}

/// What a file has on the disk. ("uv" gives its files their full length before anything is in them.)
fn written(about: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(about) * 512;
    #[cfg(not(unix))]
    about.len()
}

/// How much lies in a folder. (Files that are linked twice count once for each name: only good for a bar.)
pub fn size_of(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    let size = |entry: std::fs::DirEntry| match entry.file_type() {
        Ok(kind) if kind.is_dir() => size_of(&entry.path()),
        Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |about| written(&about)),
        _ => 0,
    };
    entries.flatten().map(size).sum()
}

/// The room that is left on the disk of this folder (or of the one in which it will be made).
pub fn free_room(folder: &Path) -> Option<u64> {
    let there = folder.ancestors().find(|folder| folder.is_dir())?;
    #[cfg(unix)]
    {
        let path = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(there.as_os_str())).ok()?;
        // SAFETY: a path that ends with 0, and room for the answer, which is only read if the call has filled it.
        let about = unsafe {
            let mut about = std::mem::zeroed::<libc::statvfs>();
            (libc::statvfs(path.as_ptr(), &mut about) == 0).then_some(about)?
        };
        #[allow(clippy::unnecessary_cast)]
        Some(about.f_bavail as u64 * about.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let path: Vec<u16> =
            std::os::windows::ffi::OsStrExt::encode_wide(there.as_os_str()).chain([0]).collect();
        let mut free = 0;
        // SAFETY: a path that ends with 0, and room for one number.
        let good = unsafe {
            GetDiskFreeSpaceExW(path.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
        };
        (good != 0).then_some(free)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_on_the_disk() {
        let folder = crate::test_fixtures::temp_dir("setup-room");
        assert!(free_room(&folder.join("not/there/yet")).is_some_and(|free| free > 0));
        std::fs::write(folder.join("a"), vec![1; 100_000]).unwrap();
        assert!(size_of(&folder) >= 100_000);
    }
}
