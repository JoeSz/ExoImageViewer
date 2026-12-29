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
}

/// One line per start: "open\t<absolute path>" or "show"; perhaps a second one: "passwords\t<JSON>" (an older program does not read it).
fn message(start: &Start) -> String {
    let mut text = file_line(start.file.as_deref());
    if let Some(passwords) = &start.passwords {
        text += &format!("passwords\t{}\n", passwords.replace(['\r', '\n'], " "));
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
    let passwords = lines.next().and_then(|line| line.strip_prefix("passwords\t")).map(str::to_string);
    Some(Start { file, passwords })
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
        let user = std::env::var("USER").unwrap_or_default();
        let path = dir.join(format!("exoimageviewer-{user}.sock"));
        if let Ok(mut stream) = UnixStream::connect(&path) {
            let passwords = start.passwords.clone().filter(|_| is_private(dir));
            let start = Start { file: start.file.clone(), passwords };
            if stream.write_all(message(&start).as_bytes()).is_ok() {
                return Claim::Handed;
            }
        }
        // Nobody answers: a socket file left by a crashed program.
        let _ = std::fs::remove_file(&path);
        match UnixListener::bind(&path) {
            Ok(listener) => Claim::Primary(Listener { listener }),
            Err(_) => Claim::Alone,
        }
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
        let info = dir.join("instance.txt");
        if let Some((port, token)) = std::fs::read_to_string(&info).ok().and_then(|text| {
            let (port, token) = text.trim().split_once(' ')?;
            Some((port.parse::<u16>().ok()?, token.to_string()))
        }) {
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            let passwords = start.passwords.clone().filter(|_| knows(&addr, &token));
            let start = Start { file: start.file.clone(), passwords };
            if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
                if stream.write_all(format!("{token}\t{}", message(&start)).as_bytes()).is_ok() {
                    return Claim::Handed;
                }
            }
        }
        let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return Claim::Alone };
        let Ok(addr) = listener.local_addr() else { return Claim::Alone };
        let token = random_token();
        if std::fs::create_dir_all(dir).is_err()
            || std::fs::write(&info, format!("{} {token}", addr.port())).is_err()
        {
            return Claim::Alone;
        }
        Claim::Primary(Listener { listener, token })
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
            Start { file: file.clone(), passwords: None },
            Start { file: None, passwords: passwords.clone() },
            Start { file, passwords },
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
        let start = Start { file: Some(dir.join("x.jpg")), passwords: Some("[]".into()) };
        // Passwords only where nobody else can listen.
        for (mode, passwords) in [(0o755, None), (0o700, start.passwords.clone())] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(matches!(imp::claim_in(&dir, &start), Claim::Handed));
            let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            assert!(got == Start { file: start.file.clone(), passwords });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
