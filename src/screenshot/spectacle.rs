// Fallback on KDE: KDE's own screenshot program, run in the background (no window of its own), writing a PNG that
// is read back. Spectacle scales all monitors to one factor for "all monitors", so mixed scaling may blur.

use image::RgbaImage;

use crate::platform::ShotMode;

/// Error text of `capture` when the program is not installed (the app shows its own translated message for it).
pub const MISSING: &str = "spectacle-missing";

/// True when the `spectacle` program is on the PATH.
pub fn installed() -> bool {
    in_path("spectacle", std::env::var_os("PATH"))
}

/// True when an executable file `name` is in one of the folders of `path`.
pub fn in_path(name: &str, path: Option<std::ffi::OsString>) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(path) = path else { return false };
    std::env::split_paths(&path).any(|dir| {
        std::fs::metadata(dir.join(name)).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

pub fn capture(mode: ShotMode) -> Result<RgbaImage, String> {
    // In the runtime folder (RAM, /run/user/<uid>): the picture never touches the disk.
    let dir =
        std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let file = dir.join(format!("exoimageviewer-shot-{}.png", std::process::id()));
    let flag = match mode {
        ShotMode::AllScreens | ShotMode::Fixed(_) => "--fullscreen",
        ShotMode::CurrentScreen => "--current",
        ShotMode::ActiveWindow | ShotMode::WindowContent => "--activewindow",
        ShotMode::Region => "--region",
    };
    let status = std::process::Command::new("spectacle")
        .args(["--background", "--nonotify", flag])
        .args(super::with_pointer().then_some("--pointer"))
        .args((mode == ShotMode::WindowContent).then_some("--no-decoration"))
        .arg("--output")
        .arg(&file)
        .status()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                MISSING.to_string()
            } else {
                format!("spectacle: {e}")
            }
        })?;
    let result = if status.success() && file.exists() {
        image::open(&file).map(|img| img.to_rgba8()).map_err(|e| e.to_string())
    } else if mode == ShotMode::Region {
        // Esc.
        Err(super::CANCELLED.to_string())
    } else {
        Err("no screenshot taken".to_string())
    };
    let _ = std::fs::remove_file(&file);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn spectacle_found_only_when_executable() {
        let dir = crate::test_fixtures::temp_dir("inpath");
        let file = dir.join("spectacle");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        let path = Some(std::env::join_paths([std::path::Path::new("/nonexistent"), &dir]).unwrap());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!in_path("spectacle", path.clone()));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(in_path("spectacle", path.clone()));
        assert!(!in_path("other", path));
        assert!(!in_path("spectacle", None));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
