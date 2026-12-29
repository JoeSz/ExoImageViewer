//! Starting a program with a model, and ending it together with ours. Only what was started here is ended.

use std::collections::VecDeque;
use std::io::BufRead;
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// So many of its last lines are kept, to say why it has ended.
const LINES: usize = 12;

pub struct Started {
    child: Child,
    said: Arc<Mutex<VecDeque<String>>>,
}

/// Host and port of an address like "http://127.0.0.1:8188/v1".
pub fn host_and_port(address: &str) -> Option<(String, u16)> {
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

impl Started {
    /// (Its error texts are read here; what else it says goes where the command says.)
    pub fn new(mut command: Command) -> Result<Started, String> {
        command.stderr(Stdio::piped());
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
