// Optional system integration (the program itself stays portable, nothing is installed), for the user only:
// - Linux: a .desktop file and the icon in ~/.local/share. It puts the program into the start menu and "Open with",
//   and KDE needs it to allow the multi-monitor screenshot (X-KDE-DBUS-Restricted-Interfaces).
// - Windows: a Start menu shortcut and the "Open with" entries in HKEY_CURRENT_USER (no administrator rights).
// Removing it deletes exactly these entries again.

// The Linux file functions are also compiled (and tested) elsewhere, but only used on Linux.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const DESKTOP_FILE: &str = "applications/exoimageviewer.desktop";
const ICON_FILE: &str = "icons/hicolor/scalable/apps/exoimageviewer.svg";
const ICON: &[u8] = include_bytes!("../ui/icons/own/exoimageviewer.svg");

/// The image types offered in "Open with".
const MIME_TYPES: &str = "image/jpeg;image/png;image/webp;image/gif;image/bmp;image/tiff;image/x-icon;\
image/vnd.microsoft.icon;image/x-portable-anymap;image/x-tga;image/qoi;image/jxl;image/heic;image/heif;\
image/avif;image/svg+xml;\
image/svg+xml-compressed;image/vnd.adobe.photoshop;application/x-krita;image/openraster;image/x-xcf;application/pdf;image/x-canon-cr2;image/x-canon-cr3;image/x-nikon-nef;\
image/x-sony-arw;image/x-fuji-raf;image/x-olympus-orf;image/x-panasonic-rw2;image/x-adobe-dng;";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrationState {
    NotInstalled,
    /// Installed for this program file.
    Installed,
    /// Installed, but for a program file at another place (moved or another copy): install again to update.
    OtherLocation(PathBuf),
}

/// `~/.local/share` (XDG_DATA_HOME); None without a home folder.
pub fn data_home() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| dirs.data_dir().to_path_buf())
}

/// The file that starts this program: normally itself. An AppImage unpacks the program into a folder that is gone when it
/// ends, there it is the AppImage file (its start part tells it in APPIMAGE and APPDIR).
pub fn program_file() -> PathBuf {
    let exe = running_file();
    let inside = |var: &str| std::env::var_os(var).map(PathBuf::from).filter(|path| path.is_absolute());
    match (inside("APPIMAGE"), inside("APPDIR")) {
        // Both variables are also there in programs started by another AppImage.
        (Some(image), Some(folder)) if exe.starts_with(&folder) => image,
        _ => exe,
    }
}

/// The file of this process, also inside an AppImage.
pub fn running_file() -> PathBuf {
    replaced(std::env::current_exe().unwrap_or_default())
}

/// Linux: after an update of the running program the system calls its file "… (deleted)"; the new one has the name.
fn replaced(exe: PathBuf) -> PathBuf {
    let new = exe.to_str().and_then(|exe| exe.strip_suffix(" (deleted)")).map(PathBuf::from);
    match new {
        Some(new) if !exe.exists() && new.is_file() => new,
        _ => exe,
    }
}

/// An AppImage has its version in its name: after an update the menu entry still names the old file. If the entry is for
/// another version in the same folder, it follows. (Not for a normal program: a second copy may be there on purpose.)
pub fn follow_update() {
    follow_update_to(&program_file());
}

/// The same right after an update: `exe` is the new file.
pub fn follow_update_to(exe: &Path) {
    if let (Some(home), true) = (data_home(), cfg!(target_os = "linux")) {
        follow_update_in(&home, exe);
    }
}

fn follow_update_in(data_home: &Path, exe: &Path) {
    let is_image = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        name.starts_with("exoimageviewer") && name.ends_with(".appimage")
    };
    if let IntegrationState::OtherLocation(old) = state_in(data_home, exe) {
        if is_image(exe) && is_image(&old) && old.parent() == exe.parent() {
            let _ = install_in(data_home, exe);
        }
    }
}

/// Integration is offered on Linux and Windows.
pub fn available() -> bool {
    cfg!(any(target_os = "linux", windows))
}

/// The state for this program file.
pub fn state(exe: &Path) -> IntegrationState {
    #[cfg(windows)]
    return windows_impl::state(exe);
    #[cfg(not(windows))]
    match data_home() {
        Some(home) => state_in(&home, exe),
        None => IntegrationState::NotInstalled,
    }
}

/// Integrates `exe` (an older integration is replaced).
pub fn install(exe: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return windows_impl::install(exe);
    #[cfg(not(windows))]
    install_in(&data_home().ok_or_else(|| io::Error::other("no home folder"))?, exe)
}

/// Removes the integration (nothing there is fine).
pub fn remove() -> io::Result<()> {
    #[cfg(windows)]
    return windows_impl::remove();
    #[cfg(not(windows))]
    remove_in(&data_home().ok_or_else(|| io::Error::other("no home folder"))?)
}

pub fn state_in(data_home: &Path, exe: &Path) -> IntegrationState {
    let Ok(text) = fs::read_to_string(data_home.join(DESKTOP_FILE)) else {
        return IntegrationState::NotInstalled;
    };
    let installed =
        text.lines().find_map(|line| line.strip_prefix("TryExec=")).map(|v| v.trim().replace("\\\\", "\\"));
    match installed {
        Some(path) if Path::new(&path) == exe => IntegrationState::Installed,
        Some(path) => IntegrationState::OtherLocation(PathBuf::from(path)),
        None => IntegrationState::OtherLocation(PathBuf::new()),
    }
}

/// Writes the .desktop file (for `exe`) and the icon; an older integration is replaced.
pub fn install_in(data_home: &Path, exe: &Path) -> io::Result<()> {
    let desktop = data_home.join(DESKTOP_FILE);
    let icon = data_home.join(ICON_FILE);
    for file in [&desktop, &icon] {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
    }
    fs::write(&icon, ICON)?;
    fs::write(&desktop, desktop_entry(exe))?;
    refresh_menus(data_home);
    Ok(())
}

/// Deletes the two files of `install_in` (missing files are fine).
pub fn remove_in(data_home: &Path) -> io::Result<()> {
    for file in [DESKTOP_FILE, ICON_FILE] {
        match fs::remove_file(data_home.join(file)) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
    }
    refresh_menus(data_home);
    Ok(())
}

fn desktop_entry(exe: &Path) -> String {
    let exe = exe.display().to_string();
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=ExoImageViewer\n\
         GenericName=Image Viewer\n\
         GenericName[de]=Bildbetrachter\n\
         GenericName[hu]=Képnézegető\n\
         Comment=Fast image viewer with screenshots\n\
         TryExec={}\n\
         Exec={} %F\n\
         Icon=exoimageviewer\n\
         Terminal=false\n\
         Categories=Graphics;Viewer;\n\
         MimeType={MIME_TYPES}\n\
         X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2\n",
        exe.replace('\\', "\\\\"),
        quote(&exe),
    )
}

/// Desktop entry quoting for Exec (TryExec is a plain string): paths with spaces or special characters go into double quotes.
fn quote(text: &str) -> String {
    if text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
        return text.to_string();
    }
    let escaped: String = text
        .chars()
        .flat_map(|c| match c {
            '"' | '`' | '$' | '\\' => vec!['\\', '\\', c],
            _ => vec![c],
        })
        .collect();
    format!("\"{escaped}\"")
}

#[cfg(test)]
fn unquote(text: &str) -> String {
    let text = text.trim();
    let Some(inner) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) else {
        return text.to_string();
    };
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'\\') {
            chars.next();
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Tells the menus about the change (best effort: the tools may be missing, the files still work).
fn refresh_menus(data_home: &Path) {
    let _ = std::process::Command::new("update-desktop-database")
        .arg(data_home.join("applications"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// File types offered in Windows' "Open with".
#[cfg(windows)]
const WINDOWS_EXTENSIONS: [&str; 36] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "bmp", "tif", "tiff", "ico", "tga", "qoi", "pnm",
    "ppm", "jxl", "heic", "heif", "hif", "avif", "svg", "svgz", "psd", "psb", "kra", "ora", "xcf", "pdf",
    "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2", "dng",
];

#[cfg(windows)]
pub use windows_impl::set_user_value;

#[cfg(windows)]
mod windows_impl {
    use super::{IntegrationState, WINDOWS_EXTENSIONS};
    use std::io;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
    };

    const PROG_ID: &str = "ExoImageViewer.Image";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn exe_name(exe: &Path) -> String {
        exe.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "exoimageviewer.exe".into())
    }

    fn command(exe: &Path) -> String {
        format!("\"{}\" \"%1\"", exe.display())
    }

    /// Sets a string value (`name` None = the default value) in HKCU\Software\Classes\`key`.
    fn set(key: &str, name: Option<&str>, value: &str) -> io::Result<()> {
        set_user_value(&format!("Software\\Classes\\{key}"), name, value)
    }

    /// Sets a string value (`name` None = the default value) in HKCU\`key_path` (created if missing).
    pub fn set_user_value(key_path: &str, name: Option<&str>, value: &str) -> io::Result<()> {
        let path = wide(key_path);
        let name = name.map(wide);
        let data = wide(value);
        // SAFETY: valid zero-terminated UTF-16 strings, out-parameter on the stack, key closed after use.
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            let err = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            );
            if err != 0 {
                return Err(io::Error::from_raw_os_error(err as i32));
            }
            let err = RegSetValueExW(
                hkey,
                name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            );
            RegCloseKey(hkey);
            if err != 0 {
                return Err(io::Error::from_raw_os_error(err as i32));
            }
        }
        Ok(())
    }

    /// The default value of HKCU\Software\Classes\`key`.
    fn get(key: &str) -> Option<String> {
        let path = wide(&format!("Software\\Classes\\{key}"));
        let mut buffer = vec![0u16; 2048];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the buffer is as large as `size` says.
        let err = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if err != 0 {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buffer[..len.min(buffer.len())]))
    }

    fn delete_tree(key: &str) {
        let path = wide(&format!("Software\\Classes\\{key}"));
        // SAFETY: valid zero-terminated string; a missing key is just an error code.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
    }

    fn delete_value(key: &str, name: &str) {
        let (path, name) = (wide(&format!("Software\\Classes\\{key}")), wide(name));
        // SAFETY: valid zero-terminated strings; a missing value is just an error code.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr()) };
    }

    fn start_menu_link() -> Option<PathBuf> {
        directories::BaseDirs::new()
            .map(|d| d.config_dir().join("Microsoft\\Windows\\Start Menu\\Programs\\ExoImageViewer.lnk"))
    }

    /// Explorer reads the associations again.
    fn notify_explorer() {
        use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
        // SAFETY: documented call with null items for SHCNE_ASSOCCHANGED.
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null())
        };
    }

    pub fn state(exe: &Path) -> IntegrationState {
        let Some(registered) = get(&format!("{PROG_ID}\\shell\\open\\command")) else {
            return IntegrationState::NotInstalled;
        };
        // "C:\path\exoimageviewer.exe" "%1"
        let path = registered.trim_start_matches('"').split('"').next().unwrap_or_default();
        if Path::new(path) == exe {
            IntegrationState::Installed
        } else {
            IntegrationState::OtherLocation(PathBuf::from(path))
        }
    }

    pub fn install(exe: &Path) -> io::Result<()> {
        let icon = format!("\"{}\",0", exe.display());
        let app = format!("Applications\\{}", exe_name(exe));
        set(PROG_ID, None, "ExoImageViewer image")?;
        set(&format!("{PROG_ID}\\DefaultIcon"), None, &icon)?;
        set(&format!("{PROG_ID}\\shell\\open\\command"), None, &command(exe))?;
        set(&app, Some("FriendlyAppName"), "ExoImageViewer")?;
        set(&format!("{app}\\DefaultIcon"), None, &icon)?;
        set(&format!("{app}\\shell\\open\\command"), None, &command(exe))?;
        for ext in WINDOWS_EXTENSIONS {
            set(&format!("{app}\\SupportedTypes"), Some(&format!(".{ext}")), "")?;
            set(&format!(".{ext}\\OpenWithProgids"), Some(PROG_ID), "")?;
        }
        if let Some(link) = start_menu_link() {
            create_shortcut(exe, &link)?;
        }
        notify_explorer();
        Ok(())
    }

    pub fn remove() -> io::Result<()> {
        // The application key carries the exe name of whichever copy was integrated.
        let registered = get(&format!("{PROG_ID}\\shell\\open\\command"));
        delete_tree(PROG_ID);
        if let Some(cmd) = registered {
            let path = cmd.trim_start_matches('"').split('"').next().unwrap_or_default().to_string();
            delete_tree(&format!("Applications\\{}", exe_name(Path::new(&path))));
        }
        for ext in WINDOWS_EXTENSIONS {
            delete_value(&format!(".{ext}\\OpenWithProgids"), PROG_ID);
        }
        if let Some(link) = start_menu_link() {
            match std::fs::remove_file(link) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
                _ => {}
            }
        }
        notify_explorer();
        Ok(())
    }

    /// A .lnk file through the shell's own COM object (the format is not meant to be written by hand).
    fn create_shortcut(exe: &Path, link: &Path) -> io::Result<()> {
        use windows::core::{Interface, HSTRING};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
        let err = |e: windows::core::Error| io::Error::other(e.to_string());
        // SAFETY: COM calls on interfaces created right here; the UI thread may already have COM initialised,
        // then CoInitializeEx only reports that.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let shell_link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(err)?;
            shell_link.SetPath(&HSTRING::from(exe)).map_err(err)?;
            shell_link.SetIconLocation(&HSTRING::from(exe), 0).map_err(err)?;
            shell_link.SetDescription(&HSTRING::from("ExoImageViewer")).map_err(err)?;
            if let Some(dir) = exe.parent() {
                shell_link.SetWorkingDirectory(&HSTRING::from(dir)).map_err(err)?;
            }
            let file: IPersistFile = shell_link.cast().map_err(err)?;
            if let Some(dir) = link.parent() {
                std::fs::create_dir_all(dir)?;
            }
            file.Save(&HSTRING::from(link), true).map_err(err)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    #[test]
    fn install_state_and_remove() {
        let home = temp_dir("integrate");
        let exe = PathBuf::from("/opt/Exo Viewer/exoimageviewer");
        assert_eq!(state_in(&home, &exe), IntegrationState::NotInstalled);

        install_in(&home, &exe).unwrap();
        assert_eq!(state_in(&home, &exe), IntegrationState::Installed);
        let text = fs::read_to_string(home.join(DESKTOP_FILE)).unwrap();
        assert!(text.contains("Exec=\"/opt/Exo Viewer/exoimageviewer\" %F"), "{text}");
        assert!(text.contains("X-KDE-DBUS-Restricted-Interfaces=org.kde.KWin.ScreenShot2"));
        assert!(home.join(ICON_FILE).exists());

        let moved = PathBuf::from("/home/user/bin/exoimageviewer");
        assert_eq!(state_in(&home, &moved), IntegrationState::OtherLocation(exe.clone()));

        // A new version of an AppImage takes the entry over; another program, folder or no entry: not.
        follow_update_in(&home, &moved);
        assert_eq!(state_in(&home, &exe), IntegrationState::Installed);
        let image = |name: &str| PathBuf::from("/home/user/Applications").join(name);
        let (old, new) = (
            image("exoimageviewer-0.2.0-linux-x86_64.AppImage"),
            image("exoimageviewer-0.3.0-linux-x86_64.AppImage"),
        );
        install_in(&home, &old).unwrap();
        follow_update_in(&home, &PathBuf::from("/tmp").join(new.file_name().unwrap()));
        assert_eq!(state_in(&home, &old), IntegrationState::Installed);
        follow_update_in(&home, &new);
        assert_eq!(state_in(&home, &new), IntegrationState::Installed);

        remove_in(&home).unwrap();
        follow_update_in(&home, &new);
        assert_eq!(state_in(&home, &exe), IntegrationState::NotInstalled);
        assert!(!home.join(ICON_FILE).exists());
        // Removing twice is fine.
        remove_in(&home).unwrap();
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn quoting_roundtrip() {
        for path in ["/usr/bin/exo", "/a b/c\"d$e\\f"] {
            assert_eq!(unquote(&quote(path)), path);
        }
    }

    #[test]
    fn file_after_an_update() {
        let folder = crate::test_fixtures::temp_dir("replaced");
        let new = folder.join("viewer");
        let old = folder.join("viewer (deleted)");
        // Removed without a new one: nothing to point at.
        assert_eq!(replaced(old.clone()), old);
        std::fs::write(&new, "").unwrap();
        assert_eq!(replaced(old.clone()), new);
        assert_eq!(replaced(new.clone()), new);
        // Somebody really gave it this name.
        std::fs::write(&old, "").unwrap();
        assert_eq!(replaced(old.clone()), old);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
