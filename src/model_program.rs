// Starting the program in which a model runs (ComfyUI, Lemonade, Forge ...), and ending it together with the viewer. Only a file
// that the user has chosen is started, and only what was started here is ended.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use exoimage_core::setup::running::host_and_port;
pub use exoimage_core::setup::running::{answers, Started};

/// Where the Python of a program lies, seen from its folder. (The last one: ComfyUI for Windows, it is written like this.)
const PYTHONS: [&str; 6] = [
    "venv/bin/python",
    ".venv/bin/python",
    "../venv/bin/python",
    "venv/Scripts/python.exe",
    ".venv/Scripts/python.exe",
    "../python_embeded/python.exe",
];

fn python(folder: &Path) -> PathBuf {
    let own = PYTHONS.iter().map(|python| folder.join(python)).find(|python| python.is_file());
    own.unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into())
}

/// `text`: a file, perhaps with arguments after it: "~/Scripts/comfyui_control.sh start". `address`: where it shall answer;
/// "" = where it wants.
fn command(text: &str, address: &str) -> Command {
    let mut parts = crate::platform::split_command(text).into_iter();
    let file = crate::settings::expand_home(&parts.next().unwrap_or_default());
    let file = file.as_path();
    let folder = file.parent().unwrap_or(Path::new("."));
    let ends = |ending: &str| file.extension().is_some_and(|own| own.eq_ignore_ascii_case(ending));
    let mut command = if ends("py") {
        let mut command = Command::new(python(folder));
        command.arg(file);
        let port = host_and_port(address).map(|(_, port)| port);
        // (ComfyUI. The others have their port in their own settings.)
        if let Some(port) = port.filter(|_| file.file_name().is_some_and(|name| name == "main.py")) {
            command.args(["--port", &port.to_string()]);
        }
        command
    } else if cfg!(unix) && ends("sh") {
        // (It may not be marked as a program.)
        let mut command = Command::new("bash");
        command.arg(file);
        command
    } else {
        Command::new(file)
    };
    // (ComfyUI with an AMD card would be many times slower with it: https://github.com/Comfy-Org/ComfyUI/issues/15674.)
    command.env_remove("COMFYUI_ENABLE_MIOPEN");
    command.args(parts);
    command.current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null());
    command
}

/// Starts it. `text` and `address` as above.
pub fn start(text: &str, address: &str) -> Result<Started, String> {
    Started::new(command(text, address))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Folder {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let folder = std::env::temp_dir()
                .join(format!("exoimageviewer-model-program-{}-{number}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn addresses() {
        assert_eq!(host_and_port("http://127.0.0.1:8188"), Some(("127.0.0.1".into(), 8188)));
        assert_eq!(host_and_port("http://[::1]:8188/v1"), Some(("::1".into(), 8188)));
        assert_eq!(host_and_port("https://example.com/v1"), Some(("example.com".into(), 443)));
        assert_eq!(host_and_port(""), None);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        assert!(answers(&address));
        // (Nothing listens at port 1; the one of the listener could be given to another test at once.)
        assert!(!answers("http://127.0.0.1:1/v1"));
    }

    #[test]
    fn how_it_is_started() {
        let folder = Folder::new();
        let python = folder.0.join("venv/bin/python");
        std::fs::create_dir_all(python.parent().unwrap()).unwrap();
        std::fs::write(&python, "").unwrap();
        let comfy = command(&folder.0.join("main.py").display().to_string(), "http://127.0.0.1:8000");
        assert_eq!(comfy.get_program(), python.as_os_str());
        let arguments: Vec<_> = comfy.get_args().skip(1).collect();
        assert_eq!(arguments, ["--port", "8000"]);
        assert_eq!(
            command(&folder.0.join("launch.py").display().to_string(), "http://127.0.0.1:8000")
                .get_args()
                .count(),
            1
        );
        let script = format!("\"{}\" start --quiet", folder.0.join("control.sh").display());
        let arguments: Vec<_> = command(&script, "").get_args().map(|one| one.to_owned()).collect();
        // (Before them: the script itself, where a shell runs it.)
        assert!(arguments.ends_with(&["start".into(), "--quiet".into()]));
    }

    #[cfg(unix)]
    #[test]
    fn it_and_its_children_end() {
        let folder = Folder::new();
        let script = folder.0.join("run.sh");
        std::fs::write(&script, "sleep 61 &\necho $! > child\nwait\n").unwrap();
        let mut started = start(&script.display().to_string(), "").unwrap();
        let child = folder.0.join("child");
        while std::fs::read_to_string(&child).map_or(true, |text| !text.ends_with('\n')) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(started.failed(), None);
        started.stop();
        let child: i32 = std::fs::read_to_string(&child).unwrap().trim().parse().unwrap();
        // (One that has ended may still wait to be collected: "Z".)
        let gone = || {
            let state = std::fs::read_to_string(format!("/proc/{child}/stat")).unwrap_or_default();
            // SAFETY: signal 0 only asks whether it is there.
            let there = unsafe { libc::kill(child, 0) } == 0;
            !there || state.contains(") Z ")
        };
        for _ in 0..50 {
            if gone() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(gone());

        std::fs::write(&script, "echo no graphics card >&2\nexit 3\n").unwrap();
        let mut started = start(&script.display().to_string(), "").unwrap();
        let why = loop {
            if let Some(why) = started.failed() {
                break why;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(why, "no graphics card");
    }
}
