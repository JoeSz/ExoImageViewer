// "Only one running program" (setting single_instance, off by default): a second start hands its file to the
// program that already runs and ends. Linux: a Unix socket in XDG_RUNTIME_DIR (a folder only the user can
// reach). Windows: a port on 127.0.0.1 plus a random token in a file in the user's own folder.
// Passwords of encrypted pictures (from ExoImageBrowser, see `sealed::from_input`) go the same way, but only to a program that is
// surely one of this user: the folder of the socket belongs to the user alone, or the other side shows that it knows the token.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

pub enum Claim {
    /// This is the first program: it listens for later starts.
    Primary(Listener),
    /// Another program runs and got the file: this one ends.
    Handed,
    /// Neither worked (no runtime folder, ...): just run as usual.
    Alone,
}

/// What a later start hands over.
#[derive(Clone, Default, PartialEq)]
pub struct Start {
    /// None: no file given.
    pub file: Option<PathBuf>,
    /// For encrypted pictures, as `sealed::hand_over` takes them. (No `Debug`: they must never be printed.)
    pub passwords: Option<String>,
    /// Wayland: the right to bring a window to the front, which the desktop gives to what the user has started.
    pub token: Option<String>,
}

/// One line per start: "open\t<absolute path>" or "show"; perhaps "passwords\t<JSON>" and "token\t<word>" after it (an older program
/// does not read them).
fn message(start: &Start) -> String {
    let mut text = file_line(start.file.as_deref());
    if let Some(passwords) = &start.passwords {
        text += &format!("passwords\t{}\n", passwords.replace(['\r', '\n'], " "));
    }
    if let Some(token) = start.token.as_ref().filter(|token| !token.contains(['\r', '\n'])) {
        text += &format!("token\t{token}\n");
    }
    text
}

fn file_line(file: Option<&Path>) -> String {
    match file.map(|f| std::path::absolute(f).unwrap_or_else(|_| f.to_path_buf())) {
        Some(path) => format!("open\t{}\n", path.display()),
        None => "show\n".to_string(),
    }
}

fn parse(text: &str) -> Option<Start> {
    let mut lines = text.lines();
    let first = lines.next()?;
    let file = match first.strip_prefix("open\t") {
        Some(path) if !path.is_empty() => Some(PathBuf::from(path)),
        _ if first == "show" => None,
        _ => return None,
    };
    let rest: Vec<&str> = lines.take(2).collect();
    let told = |what: &str| rest.iter().find_map(|line| line.strip_prefix(what)).map(str::to_string);
    Some(Start { file, passwords: told("passwords\t"), token: told("token\t") })
}

/// Reads one message from a connection: a line, and what follows it until the other side closes. A question (`prove`) is only a line.
fn read_message(stream: impl Read) -> Option<String> {
    let mut reader = BufReader::new(stream.take(64 * 1024 + crate::sealed::LONGEST_LIST));
    let mut text = String::new();
    reader.read_line(&mut text).ok()?;
    if !text.starts_with(PROVE) {
        reader.read_to_string(&mut text).ok()?;
    }
    Some(text)
}

const PROVE: &str = "prove\t";

/// Shows that somebody knows the token without telling it. (Linux has the folder that only the user can reach.)
#[cfg_attr(unix, allow(dead_code))]
fn proof(token: &str, question: &str) -> String {
    let sum = ring::digest::digest(&ring::digest::SHA256, format!("{token} {question}").as_bytes());
    sum.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};

    pub struct Listener {
        listener: UnixListener,
    }

    pub fn default_dir() -> PathBuf {
        std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
    }

    /// A folder that nobody else can enter: who listens there is the user.
    fn is_private(dir: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(dir).is_ok_and(|about| about.permissions().mode() & 0o077 == 0)
    }

    pub fn claim_in(dir: &Path, start: &Start) -> Claim {
        if let Ok(mut stream) = UnixStream::connect(path_in(dir)) {
            let passwords = start.passwords.clone().filter(|_| is_private(dir));
            let start = Start { passwords, ..start.clone() };
            if stream.write_all(message(&start).as_bytes()).is_ok() {
                return Claim::Handed;
            }
        }
        listen_in(dir).map_or(Claim::Alone, Claim::Primary)
    }

    /// None: another program listens there already, or it is not possible.
    pub fn listen_in(dir: &Path) -> Option<Listener> {
        let path = path_in(dir);
        if UnixStream::connect(&path).is_ok() {
            return None;
        }
        // Nobody answers: a socket file left by a crashed program.
        let _ = std::fs::remove_file(&path);
        UnixListener::bind(&path).ok().map(|listener| Listener { listener })
    }

    fn path_in(dir: &Path) -> PathBuf {
        let user = std::env::var("USER").unwrap_or_default();
        dir.join(format!("exoimageviewer-{user}.sock"))
    }

    impl Listener {
        pub fn incoming(self, mut handle: impl FnMut(String)) {
            for stream in self.listener.incoming().flatten() {
                if let Some(line) = read_message(stream) {
                    handle(line);
                }
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::hash::{BuildHasher, Hasher};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::time::Duration;
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

    pub struct Listener {
        listener: TcpListener,
        token: String,
    }

    pub fn default_dir() -> PathBuf {
        directories::BaseDirs::new()
            .map(|dirs| dirs.data_local_dir().join("exoimageviewer"))
            .unwrap_or_else(std::env::temp_dir)
    }

    fn random_token() -> String {
        let a = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let mut b = std::collections::hash_map::RandomState::new().build_hasher();
        b.write_u128(
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos(),
        );
        b.write_u32(std::process::id());
        format!("{a:016x}{:016x}", b.finish())
    }

    /// Is it really the program that wrote the token, and not another one that has got its old port?
    fn knows(addr: &SocketAddr, token: &str) -> bool {
        let question = random_token();
        let ask = || -> std::io::Result<String> {
            let mut stream = TcpStream::connect_timeout(addr, Duration::from_millis(300))?;
            stream.set_read_timeout(Some(Duration::from_secs(1)))?;
            stream.write_all(format!("{PROVE}{question}\n").as_bytes())?;
            let mut answer = String::new();
            stream.take(200).read_to_string(&mut answer)?;
            Ok(answer)
        };
        ask().is_ok_and(|answer| answer.trim() == proof(token, &question))
    }

    pub fn claim_in(dir: &Path, start: &Start) -> Claim {
        if let Some((addr, token)) = told_in(dir) {
            let passwords = start.passwords.clone().filter(|_| knows(&addr, &token));
            let start = Start { passwords, ..start.clone() };
            if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
                // The user has just started this program, so it may come to the front; it passes that on.
                // SAFETY: a plain call without pointers.
                unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                if stream.write_all(format!("{token}\t{}", message(&start)).as_bytes()).is_ok() {
                    return Claim::Handed;
                }
            }
        }
        open_in(dir).map_or(Claim::Alone, Claim::Primary)
    }

    /// Where a program listens, and its token.
    fn told_in(dir: &Path) -> Option<(SocketAddr, String)> {
        let text = std::fs::read_to_string(dir.join("instance.txt")).ok()?;
        let (port, token) = text.trim().split_once(' ')?;
        Some((SocketAddr::from(([127, 0, 0, 1], port.parse::<u16>().ok()?)), token.to_string()))
    }

    /// None: another program listens there already, or it is not possible.
    pub fn listen_in(dir: &Path) -> Option<Listener> {
        if told_in(dir).is_some_and(|(addr, token)| knows(&addr, &token)) {
            return None;
        }
        open_in(dir)
    }

    fn open_in(dir: &Path) -> Option<Listener> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
        let (port, token) = (listener.local_addr().ok()?.port(), random_token());
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(dir.join("instance.txt"), format!("{port} {token}")).ok()?;
        Some(Listener { listener, token })
    }

    impl Listener {
        pub fn incoming(self, mut handle: impl FnMut(String)) {
            for stream in self.listener.incoming().flatten() {
                let Some(line) = read_message(&stream) else { continue };
                if let Some(question) = line.strip_prefix(PROVE) {
                    let _ = (&stream).write_all(proof(&self.token, question.trim()).as_bytes());
                    continue;
                }
                // Only starts of this user know the token.
                if let Some(rest) = line.strip_prefix(&format!("{}\t", self.token)) {
                    handle(rest.to_string());
                }
            }
        }
    }
}

pub use imp::Listener;

/// Tries to hand `start` to a running program; otherwise this program becomes the one that listens.
pub fn claim(start: &Start) -> Claim {
    imp::claim_in(&imp::default_dir(), start)
}

/// For a program that runs already and is to be the one from now on.
pub fn listen() -> Option<Listener> {
    imp::listen_in(&imp::default_dir())
}

impl Listener {
    /// Serves later starts on a background thread: `on_start` gets what each hands over.
    pub fn serve(self, on_start: impl Fn(Start) + Send + 'static) {
        let spawned = std::thread::Builder::new().name("single-instance".into()).spawn(move || {
            self.incoming(|line| {
                if let Some(start) = parse(&line) {
                    on_start(start);
                }
            })
        });
        if let Err(err) = spawned {
            eprintln!("exoimageviewer: cannot listen for other starts: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_roundtrip() {
        let file = Some(PathBuf::from("/home/user/Bilder/a b.jpg"));
        let passwords = Some(r#"[{"password":"a\\tb"}]"#.to_string());
        for start in [
            Start::default(),
            Start { file: file.clone(), passwords: None, token: Some("word".into()) },
            Start { file: None, passwords: passwords.clone(), token: None },
            Start { file, passwords, token: Some("word".into()) },
        ] {
            assert!(parse(&message(&start)) == Some(start));
        }
        assert!(parse("garbage\n").is_none() && parse("").is_none() && parse("open\t\n").is_none());
        let question = format!("{PROVE}abc\nmore");
        assert_eq!(read_message(question.as_bytes()).unwrap(), format!("{PROVE}abc\n"));
        assert!(proof("token", "abc") != proof("other", "abc") && proof("token", "abc").len() == 64);
    }

    #[cfg(unix)]
    #[test]
    fn second_start_hands_over_its_file() {
        use std::os::unix::fs::PermissionsExt;
        // (Not in the usual folder for tests: a socket's path may only have 103 characters on a Mac.)
        let dir = Path::new("/tmp").join(format!("exo-single-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let Claim::Primary(listener) = imp::claim_in(&dir, &Start::default()) else {
            panic!("first start must listen")
        };
        let (tx, rx) = std::sync::mpsc::channel();
        listener.serve(move |start| {
            let _ = tx.send(start);
        });
        let start = Start { file: Some(dir.join("x.jpg")), passwords: Some("[]".into()), token: None };
        // Passwords only where nobody else can listen.
        for (mode, passwords) in [(0o755, None), (0o700, start.passwords.clone())] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(matches!(imp::claim_in(&dir, &start), Claim::Handed));
            let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            assert!(got == Start { passwords, ..start.clone() });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
