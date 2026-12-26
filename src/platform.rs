// What differs between systems: trash, starting other programs, "keep above" hint, screenshots (task 10).
// One trait, picked once at start by the operating system and (on Linux) the desktop.

use std::path::Path;
use std::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("{0}")]
    Failed(String),
}

/// Screenshot modes (task 10, src/screenshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotMode {
    AllScreens,
    CurrentScreen,
    ActiveWindow,
    /// The active window without its title bar and frame.
    WindowContent,
    /// The user drags it.
    Region,
    /// x, y, width, height on the picture of all monitors.
    Fixed([u32; 4]),
}

pub trait Platform {
    /// Short name, for tests and diagnostics.
    fn name(&self) -> &'static str;

    /// Moves a file to the system's trash / recycle bin (never deletes it for good).
    fn trash(&self, path: &Path) -> Result<(), PlatformError> {
        trash::delete(path).map_err(|e| PlatformError::Failed(e.to_string()))
    }

    /// Opens a web page in the default browser, without waiting.
    fn open_url(&self, url: &str) -> Result<(), PlatformError> {
        let mut command = if cfg!(windows) {
            let mut c = Command::new("rundll32");
            c.args(["url.dll,FileProtocolHandler", url]);
            c
        } else if cfg!(target_os = "macos") {
            let mut c = Command::new("open");
            c.arg(url);
            c
        } else {
            let mut c = Command::new("xdg-open");
            c.arg(url);
            c
        };
        command.spawn().map(|_| ()).map_err(|e| PlatformError::Failed(e.to_string()))
    }

    /// Starts `command` with the file as its last argument (external editor), without waiting for it.
    /// `command` may contain arguments ("gimp --no-splash"), see `split_command`.
    fn open_with(&self, command: &str, path: &Path) -> Result<(), PlatformError> {
        let mut parts = split_command(command).into_iter();
        let program = parts.next().ok_or_else(|| PlatformError::Failed("no command".into()))?;
        Command::new(&program)
            .args(parts)
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| PlatformError::Failed(format!("{program}: {e}")))
    }

    /// Starts a program with these arguments, without waiting for it.
    fn start(&self, command: &[std::ffi::OsString]) -> Result<(), PlatformError> {
        let (program, arguments) =
            command.split_first().ok_or_else(|| PlatformError::Failed("no command".into()))?;
        Command::new(program)
            .args(arguments)
            .spawn()
            .map(|_| ())
            .map_err(|e| PlatformError::Failed(format!("{}: {e}", program.to_string_lossy())))
    }
}

/// The screen does not switch itself off as long as this lives (a video plays).
pub struct KeepAwake {
    #[cfg(target_os = "linux")]
    _stop: std::sync::mpsc::Sender<()>,
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
}

impl KeepAwake {
    #[cfg(target_os = "linux")]
    pub fn start() -> KeepAwake {
        // The desktop forgets it when the connection ends: the thread holds it.
        let (stop, wait) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let Ok(connection) = zbus::blocking::Connection::session() else { return };
            let _ = connection.call_method(
                Some("org.freedesktop.ScreenSaver"),
                "/org/freedesktop/ScreenSaver",
                Some("org.freedesktop.ScreenSaver"),
                "Inhibit",
                &("ExoImageViewer", "video"),
            );
            let _ = wait.recv();
        });
        KeepAwake { _stop: stop }
    }

    #[cfg(windows)]
    pub fn start() -> KeepAwake {
        use windows_sys::Win32::System::Power::{
            SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
        };
        // SAFETY: only a wish to the system, for this thread.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
        KeepAwake {}
    }

    #[cfg(target_os = "macos")]
    pub fn start() -> KeepAwake {
        KeepAwake { child: Command::new("caffeinate").arg("-d").spawn().ok() }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: as above; the usual state again.
        unsafe {
            use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS};
            SetThreadExecutionState(ES_CONTINUOUS);
        }
        #[cfg(target_os = "macos")]
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().and_then(|()| child.wait());
        }
    }
}

/// The program and its arguments: split at spaces, except inside "quotes". The path of an existing file counts as a whole
/// (C:\Program Files\GIMP\gimp.exe picked in the file dialog).
pub fn split_command(command: &str) -> Vec<String> {
    let command = command.trim();
    if Path::new(command).is_file() {
        return vec![command.to_string()];
    }
    let (mut parts, mut part, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    for c in command.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    parts.push(std::mem::take(&mut part));
                }
                started = false;
            }
            c => {
                part.push(c);
                started = true;
            }
        }
    }
    if started {
        parts.push(part);
    }
    parts
}

struct LinuxKde;
struct LinuxOther;
struct Windows;
struct Other;

impl Platform for LinuxKde {
    fn name(&self) -> &'static str {
        "linux-kde"
    }
}

impl Platform for LinuxOther {
    fn name(&self) -> &'static str {
        "linux"
    }
}

impl Platform for Windows {
    fn name(&self) -> &'static str {
        "windows"
    }
}

impl Platform for Other {
    fn name(&self) -> &'static str {
        "other"
    }
}

/// The platform of this computer.
pub fn detect() -> Box<dyn Platform> {
    detect_from(std::env::consts::OS, std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
}

/// `detect` with the inputs given (testable without changing the environment).
fn detect_from(os: &str, desktop: Option<&str>) -> Box<dyn Platform> {
    match os {
        "linux" if desktop.is_some_and(|d| d.split(':').any(|part| part.eq_ignore_ascii_case("KDE"))) => {
            Box::new(LinuxKde)
        }
        "linux" => Box::new(LinuxOther),
        "windows" => Box::new(Windows),
        _ => Box::new(Other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_kde_from_env() {
        assert_eq!(detect_from("linux", Some("KDE")).name(), "linux-kde");
        assert_eq!(detect_from("linux", Some("ubuntu:GNOME")).name(), "linux");
        assert_eq!(detect_from("linux", Some("X-Cinnamon:KDE")).name(), "linux-kde");
        // SonicDE, the Plasma fork for X11, keeps KWin's names.
        assert_eq!(detect_from("linux", Some("SonicDE:KDE")).name(), "linux-kde");
        assert_eq!(detect_from("linux", None).name(), "linux");
        assert_eq!(detect_from("windows", None).name(), "windows");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn trash_moves_not_deletes() {
        // The test uses its own XDG_DATA_HOME, so the real trash stays untouched.
        let dir = crate::test_fixtures::temp_dir("trash");
        let data_home = dir.join("data");
        std::fs::create_dir_all(&data_home).unwrap();
        std::env::set_var("XDG_DATA_HOME", &data_home);
        let file = dir.join("victim.jpg");
        std::fs::write(&file, b"image").unwrap();
        detect_from("linux", Some("KDE")).trash(&file).unwrap();
        std::env::remove_var("XDG_DATA_HOME");
        assert!(!file.exists());
        let in_trash = data_home.join("Trash").join("files").join("victim.jpg");
        assert!(in_trash.exists(), "the file is in the trash, not deleted");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn commands_split() {
        assert_eq!(split_command("gimp"), ["gimp"]);
        assert_eq!(split_command("  flatpak run  org.gimp.GIMP "), ["flatpak", "run", "org.gimp.GIMP"]);
        assert_eq!(split_command(r#""C:\Program Files\G\g.exe" -n"#), [r"C:\Program Files\G\g.exe", "-n"]);
        assert_eq!(split_command("\"\" x"), ["", "x"]);
        assert!(split_command("   ").is_empty());
        let dir = crate::test_fixtures::temp_dir("command split");
        let program = dir.join("my program");
        crate::test_fixtures::touch(&program);
        assert_eq!(split_command(&program.display().to_string()), [program.display().to_string()]);
    }
}
