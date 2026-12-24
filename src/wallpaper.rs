// The shown image as desktop wallpaper (task 17). The picture is written to the program's own data folder
// (`~/.local/share/exoimageviewer/wallpaper/` on Linux) with a new name each time, so the desktop notices the
// change; older copies there are removed. Then the desktop is told:
// - KDE Plasma: a desktop script through Plasma's D-Bus interface (the way plasma-apply-wallpaperimage works),
//   which also sets the fill mode, on every monitor;
// - GNOME (and desktops using its settings): gsettings;
// - Windows: the registry style values + SystemParametersInfo;
// - macOS: System Events through osascript (no fill mode there).

use std::path::{Path, PathBuf};

use image::DynamicImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperMode {
    /// Fills the screen, cut where needed (aspect kept).
    Fill,
    /// Whole picture visible (aspect kept), bars where needed.
    Fit,
    Stretch,
    Center,
    Tile,
}

/// In menu order (the index is what main.slint sends).
pub const ALL_MODES: [WallpaperMode; 5] = [
    WallpaperMode::Fill,
    WallpaperMode::Fit,
    WallpaperMode::Stretch,
    WallpaperMode::Center,
    WallpaperMode::Tile,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Desktop {
    Kde,
    Gnome,
    Windows,
    MacOs,
    /// No known way: the menu stays grey.
    Unsupported,
}

pub fn desktop() -> Desktop {
    desktop_from(std::env::consts::OS, std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
}

fn desktop_from(os: &str, xdg: Option<&str>) -> Desktop {
    let has = |name: &str| xdg.is_some_and(|d| d.split(':').any(|part| part.eq_ignore_ascii_case(name)));
    match os {
        "windows" => Desktop::Windows,
        "macos" => Desktop::MacOs,
        "linux" if has("KDE") => Desktop::Kde,
        // These desktops keep their wallpaper in GNOME's settings.
        "linux" if has("GNOME") || has("Unity") || has("Budgie") || has("Pantheon") => Desktop::Gnome,
        _ => Desktop::Unsupported,
    }
}

/// The fill modes the desktop can do.
pub fn modes(desktop: Desktop) -> &'static [WallpaperMode] {
    match desktop {
        Desktop::Kde | Desktop::Gnome | Desktop::Windows => &ALL_MODES,
        Desktop::MacOs => &ALL_MODES[..1],
        Desktop::Unsupported => &[],
    }
}

/// The folder for the wallpaper copies.
pub fn folder() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| dirs.data_dir().join("exoimageviewer").join("wallpaper"))
}

/// Writes `img` into `dir` as `wallpaper-<stamp>.jpg` (PNG when it has transparency) and removes the older
/// copies there. Returns the new file.
pub fn write_copy(img: &DynamicImage, dir: &Path, stamp: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let png = img.color().has_alpha();
    let file = dir.join(format!("wallpaper-{stamp}.{}", if png { "png" } else { "jpg" }));
    let options = crate::image_io::SaveOptions {
        format: if png { image::ImageFormat::Png } else { image::ImageFormat::Jpeg },
        jpeg_quality: 95,
        png_compression: crate::settings::PngLevel::Fast,
        webp_lossless: true,
        webp_quality: 100.0,
        background: [0, 0, 0],
    };
    let data = crate::image_io::encode(img, &options).map_err(|e| e.to_string())?;
    std::fs::write(&file, data).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Removes the copies of earlier wallpapers (only our own files).
pub fn remove_others(dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let ours = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("wallpaper-"));
        if ours && path != keep {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Plasma's FillMode numbers (Qt Image fill modes): 0 stretch, 1 fit, 2 crop, 3 tile, 6 centred ("pad").
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn kde_fill_mode(mode: WallpaperMode) -> u8 {
    match mode {
        WallpaperMode::Stretch => 0,
        WallpaperMode::Fit => 1,
        WallpaperMode::Fill => 2,
        WallpaperMode::Tile => 3,
        WallpaperMode::Center => 6,
    }
}

/// The Plasma desktop script that sets the picture and the fill mode on every desktop (monitor).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn kde_script(file: &Path, mode: WallpaperMode) -> String {
    // A JSON string is a valid JavaScript string literal: quotes and backslashes in the path are escaped.
    let url = serde_json::to_string(&format!("file://{}", file.display())).unwrap_or_else(|_| "\"\"".into());
    format!(
        "var all = desktops();\n\
         for (var i = 0; i < all.length; i++) {{\n\
         \x20   var d = all[i];\n\
         \x20   d.wallpaperPlugin = \"org.kde.image\";\n\
         \x20   d.currentConfigGroup = [\"Wallpaper\", \"org.kde.image\", \"General\"];\n\
         \x20   d.writeConfig(\"Image\", {url});\n\
         \x20   d.writeConfig(\"FillMode\", {});\n\
         }}\n",
        kde_fill_mode(mode)
    )
}

/// GNOME's picture-options value.
fn gnome_option(mode: WallpaperMode) -> &'static str {
    match mode {
        WallpaperMode::Fill => "zoom",
        WallpaperMode::Fit => "scaled",
        WallpaperMode::Stretch => "stretched",
        WallpaperMode::Center => "centered",
        WallpaperMode::Tile => "wallpaper",
    }
}

/// "file:///…" with the characters a URI may not hold percent-encoded.
fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Windows registry values (HKCU\Control Panel\Desktop): WallpaperStyle, TileWallpaper.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_style(mode: WallpaperMode) -> (&'static str, &'static str) {
    match mode {
        WallpaperMode::Fill => ("10", "0"),
        WallpaperMode::Fit => ("6", "0"),
        WallpaperMode::Stretch => ("2", "0"),
        WallpaperMode::Center => ("0", "0"),
        WallpaperMode::Tile => ("0", "1"),
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let status =
        std::process::Command::new(program).args(args).status().map_err(|e| format!("{program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program}: {status}"))
    }
}

/// Makes `file` the wallpaper (blocking: call it on a worker thread).
pub fn set(file: &Path, mode: WallpaperMode, desktop: Desktop) -> Result<(), String> {
    match desktop {
        Desktop::Kde => set_kde(file, mode),
        Desktop::Gnome => {
            let uri = file_uri(file);
            let schema = "org.gnome.desktop.background";
            run("gsettings", &["set", schema, "picture-uri", &uri])?;
            // Newer GNOME has its own value for the dark style; older ones do not know it (not an error).
            let _ = run("gsettings", &["set", schema, "picture-uri-dark", &uri]);
            run("gsettings", &["set", schema, "picture-options", gnome_option(mode)])
        }
        Desktop::Windows => set_windows(file, mode),
        Desktop::MacOs => {
            let path = file.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!(
                "tell application \"System Events\" to tell every desktop to set picture to \"{path}\""
            );
            run("osascript", &["-e", &script])
        }
        Desktop::Unsupported => Err("this desktop is not supported".into()),
    }
}

/// Name, object and interface of the desktop on the session bus.
#[cfg(target_os = "linux")]
const PLASMA_SHELL: (&str, &str, &str) = ("org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell");
#[cfg(target_os = "linux")]
const SONIC_SHELL: (&str, &str, &str) = ("org.sonicde.sonicshell", "/SonicShell", "org.sonicde.SonicShell");

#[cfg(target_os = "linux")]
fn set_kde(file: &Path, mode: WallpaperMode) -> Result<(), String> {
    let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
    // SonicDE (the Plasma fork for X11) has the same desktop under names of its own.
    let sonic = zbus::blocking::fdo::DBusProxy::new(&conn).is_ok_and(|bus| {
        zbus::names::BusName::try_from(SONIC_SHELL.0)
            .is_ok_and(|name| bus.name_has_owner(name).unwrap_or(false))
    });
    let (name, path, interface) = if sonic { SONIC_SHELL } else { PLASMA_SHELL };
    conn.call_method(Some(name), path, Some(interface), "evaluateScript", &(kde_script(file, mode),))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
fn set_kde(_file: &Path, _mode: WallpaperMode) -> Result<(), String> {
    Err("KDE only on Linux".into())
}

#[cfg(windows)]
fn set_windows(file: &Path, mode: WallpaperMode) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
    };
    let (style, tile) = windows_style(mode);
    crate::integrate::set_user_value("Control Panel\\Desktop", Some("WallpaperStyle"), style)
        .map_err(|e| e.to_string())?;
    crate::integrate::set_user_value("Control Panel\\Desktop", Some("TileWallpaper"), tile)
        .map_err(|e| e.to_string())?;
    let mut path: Vec<u16> =
        file.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: a zero-terminated UTF-16 path that lives until the call returns.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            path.as_mut_ptr().cast(),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

#[cfg(not(windows))]
fn set_windows(_file: &Path, _mode: WallpaperMode) -> Result<(), String> {
    Err("Windows only".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    #[test]
    fn desktop_detected() {
        assert_eq!(desktop_from("linux", Some("KDE")), Desktop::Kde);
        assert_eq!(desktop_from("linux", Some("ubuntu:GNOME")), Desktop::Gnome);
        assert_eq!(desktop_from("linux", Some("XFCE")), Desktop::Unsupported);
        assert_eq!(desktop_from("linux", None), Desktop::Unsupported);
        assert_eq!(desktop_from("windows", None), Desktop::Windows);
        assert_eq!(modes(Desktop::MacOs), &[WallpaperMode::Fill]);
        assert!(modes(Desktop::Unsupported).is_empty());
    }

    #[test]
    fn copy_replaces_older_ones() {
        let dir = temp_dir("wallpaper");
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 6, image::Rgb([10, 20, 30])));
        let first = write_copy(&img, &dir, "1").unwrap();
        let second = write_copy(&img, &dir, "2").unwrap();
        assert!(first.exists(), "the desktop may still show it");
        remove_others(&dir, &second);
        assert!(!first.exists() && second.exists());
        assert_eq!(second.extension().unwrap(), "jpg");
        std::fs::write(dir.join("mine.txt"), "x").unwrap();
        let rgba = DynamicImage::ImageRgba8(image::RgbaImage::new(4, 4));
        let third = write_copy(&rgba, &dir, "3").unwrap();
        remove_others(&dir, &third);
        assert_eq!(third.extension().unwrap(), "png");
        assert!(!second.exists() && dir.join("mine.txt").exists(), "only our own copies are removed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn kde_script_sets_file_and_mode() {
        let script = kde_script(Path::new("/home/a \"b\"/w.jpg"), WallpaperMode::Fit);
        assert!(script.contains(r#"d.writeConfig("Image", "file:///home/a \"b\"/w.jpg");"#), "{script}");
        assert!(script.contains("d.writeConfig(\"FillMode\", 1);"));
        assert_eq!(kde_fill_mode(WallpaperMode::Center), 6);
    }

    #[test]
    fn gnome_and_windows_values() {
        assert_eq!(file_uri(Path::new("/home/user/a b/ü.jpg")), "file:///home/user/a%20b/%C3%BC.jpg");
        assert_eq!(gnome_option(WallpaperMode::Fill), "zoom");
        assert_eq!(windows_style(WallpaperMode::Tile), ("0", "1"));
        assert_eq!(windows_style(WallpaperMode::Fill), ("10", "0"));
    }
}
