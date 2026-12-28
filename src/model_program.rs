// Starting the program in which a model runs (ComfyUI, Lemonade, Forge ...), and ending it together with the viewer. Only a file
// that the user has chosen is started, and only what was started here is ended.

use std::collections::VecDeque;
use std::io::BufRead;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where the Python of a program lies, seen from its folder. (The last one: ComfyUI for Windows, it is written like this.)
const PYTHONS: [&str; 6] = [
    "venv/bin/python",
    ".venv/bin/python",
    "../venv/bin/python",
    "venv/Scripts/python.exe",
    ".venv/Scripts/python.exe",
    "../python_embeded/python.exe",
];

/// So many of its last lines are kept, to say why it has ended.
const LINES: usize = 12;

pub struct Started {
    child: Child,
    said: Arc<Mutex<VecDeque<String>>>,
}

fn python(folder: &Path) -> PathBuf {
    let own = PYTHONS.iter().map(|python| folder.join(python)).find(|python| python.is_file());
    own.unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into())
}

/// Host and port of an address like "http://127.0.0.1:8188/v1".
fn host_and_port(address: &str) -> Option<(String, u16)> {
    let (scheme, rest) = address.split_once("://")?;
    let place = rest.split('/').next()?;
    match place.rsplit_once(':') {
        Some((host, port)) if !port.ends_with(']') => {
            Some((host.trim_matches(['[', ']']).to_string(), port.parse().ok()?))
        }
        _ => Some((place.trim_matches(['[', ']']).to_string(), if scheme == "https" { 443 } else { 80 })),
    }
}

/// Something listens there. (Takes up to half a second for each address of the name: not for the thread of the window.)
pub fn answers(address: &str) -> bool {
    let Some((host, port)) = host_and_port(address) else { return false };
    let Ok(all) = (host.as_str(), port).to_socket_addrs() else { return false };
    all.take(3).any(|one| TcpStream::connect_timeout(&one, Duration::from_millis(500)).is_ok())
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
    command.current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    command
}

impl Started {
    pub fn new(text: &str, address: &str) -> Result<Started, String> {
        let mut command = command(text, address);
        // A group of its own: a script starts others, and all of them are ended.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let mut child = command.spawn().map_err(|err| err.to_string())?;
        let said = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(errors) = child.stderr.take() {
            let said = Arc::clone(&said);
            // Read to the end: with a full pipe the program would stand still.
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(errors).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line).trim().chars().take(300).collect::<String>();
                    if let (false, Ok(mut said)) = (line.is_empty(), said.lock()) {
                        if said.len() == LINES {
                            said.pop_front();
                        }
                        said.push_back(line);
                    }
                }
            });
        }
        Ok(Started { child, said })
    }

    /// Has it ended with an error? Its last words. (A script may start the program and end without one: that is fine.)
    pub fn failed(&mut self) -> Option<String> {
        let status = self.child.try_wait().ok()??;
        if status.success() {
            return None;
        }
        // What it said last may still be on its way.
        std::thread::sleep(Duration::from_millis(50));
        let last = self.said.lock().ok().and_then(|said| said.back().cloned());
        Some(last.unwrap_or_else(|| status.to_string()))
    }

    pub fn stop(mut self) {
        let group = self.child.id();
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        #[cfg(unix)]
        // SAFETY: a signal to the group that was made for this child, which was not waited for yet.
        unsafe {
            libc::kill(-(group as i32), libc::SIGTERM);
        }
        #[cfg(windows)]
        {
            let mut end = Command::new("taskkill");
            std::os::windows::process::CommandExt::creation_flags(&mut end, 0x0800_0000);
            let _ = end.args(["/T", "/F", "/PID", &group.to_string()]).status();
        }
        for _ in 0..30 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        #[cfg(unix)]
        // SAFETY: as above.
        unsafe {
            libc::kill(-(group as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut started = Started::new(&script.display().to_string(), "").unwrap();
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
        let mut started = Started::new(&script.display().to_string(), "").unwrap();
        let why = loop {
            if let Some(why) = started.failed() {
                break why;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(why, "no graphics card");
    }
}
