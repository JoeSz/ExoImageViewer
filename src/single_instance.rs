// "Only one running program" (setting single_instance, off by default): a second start hands its file to the
// program that already runs and ends. Linux: a Unix socket in XDG_RUNTIME_DIR (a folder only the user can
// reach). Windows: a port on 127.0.0.1 plus a random token in a file in the user's own folder.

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

/// One line per start: "open\t<absolute path>" or "show".
fn message(file: Option<&Path>) -> String {
    match file.map(|f| std::path::absolute(f).unwrap_or_else(|_| f.to_path_buf())) {
        Some(path) => format!("open\t{}\n", path.display()),
        None => "show\n".to_string(),
    }
}

fn parse(line: &str) -> Option<Option<PathBuf>> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line == "show" {
        return Some(None);
    }
    line.strip_prefix("open\t").filter(|p| !p.is_empty()).map(|p| Some(PathBuf::from(p)))
}

/// Reads one message (at most 64 KiB) from a connection.
fn read_message(stream: impl Read) -> Option<String> {
    let mut line = String::new();
    BufReader::new(stream.take(64 * 1024)).read_line(&mut line).ok()?;
    Some(line)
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

    pub fn claim_in(dir: &Path, file: Option<&Path>) -> Claim {
        let user = std::env::var("USER").unwrap_or_default();
        let path = dir.join(format!("exoimageviewer-{user}.sock"));
        if let Ok(mut stream) = UnixStream::connect(&path) {
            if stream.write_all(message(file).as_bytes()).is_ok() {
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

    pub fn claim_in(dir: &Path, file: Option<&Path>) -> Claim {
        let info = dir.join("instance.txt");
        if let Some((port, token)) = std::fs::read_to_string(&info).ok().and_then(|text| {
            let (port, token) = text.trim().split_once(' ')?;
            Some((port.parse::<u16>().ok()?, token.to_string()))
        }) {
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
                if stream.write_all(format!("{token}\t{}", message(file)).as_bytes()).is_ok() {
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
                let Some(line) = read_message(stream) else { continue };
                // Only starts of this user know the token.
                if let Some(rest) = line.strip_prefix(&format!("{}\t", self.token)) {
                    handle(rest.to_string());
                }
            }
        }
    }
}

pub use imp::Listener;

/// Tries to hand `file` to a running program; otherwise this program becomes the one that listens.
pub fn claim(file: Option<&Path>) -> Claim {
    imp::claim_in(&imp::default_dir(), file)
}

impl Listener {
    /// Serves later starts on a background thread: `on_start` gets the file of each (None = no file given).
    pub fn serve(self, on_start: impl Fn(Option<PathBuf>) + Send + 'static) {
        let spawned = std::thread::Builder::new().name("single-instance".into()).spawn(move || {
            self.incoming(|line| {
                if let Some(file) = parse(&line) {
                    on_start(file);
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
        assert_eq!(parse(&message(None)), Some(None));
        let file = PathBuf::from("/home/user/Bilder/a b.jpg");
        assert_eq!(parse(&message(Some(&file))), Some(Some(file)));
        assert_eq!(parse("garbage\n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn second_start_hands_over_its_file() {
        // (Not in the usual folder for tests: a socket's path may only have 103 characters on a Mac.)
        let dir = Path::new("/tmp").join(format!("exo-single-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let Claim::Primary(listener) = imp::claim_in(&dir, None) else { panic!("first start must listen") };
        let (tx, rx) = std::sync::mpsc::channel();
        listener.serve(move |file| {
            let _ = tx.send(file);
        });
        let file = dir.join("x.jpg");
        assert!(matches!(imp::claim_in(&dir, Some(&file)), Claim::Handed));
        let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(got, Some(file));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
