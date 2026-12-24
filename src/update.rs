// Is there a newer version? Asks GitHub for the latest release of the project, only when the user presses the button
// in the "About" window. The place of the project is `repository` in Cargo.toml; as long as it is empty, neither the
// link nor the button is shown.
//
// "Update now" loads the file of the release that fits this program (the .exe, the AppImage, or for Linux an archive with
// the starter and the program), compares its SHA-256 with the one GitHub names, starts it once with --version, and only
// then puts it in the place of the old one. Whatever goes wrong before that: the old program stays as it was.
//
// No helper program is needed for that: on Linux a file in use can be replaced (what runs keeps the old one until it
// ends), on Windows it can be renamed.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const USER_AGENT: &str = concat!("ExoImageViewer/", env!("CARGO_PKG_VERSION"), " (desktop image viewer)");
const GITHUB: &str = "https://github.com/";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Its web page.
    pub page: String,
    /// The file that can replace this program; None: only the page (macOS, own builds, a folder without write access).
    pub file: Option<Download>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub address: String,
    pub size: u64,
    /// 64 hex digits
    pub sha256: String,
}

/// The error of `install` when the system does not let the new program run.
pub const DOES_NOT_START: &str = "does not start";
/// Linux: the two files of the program (src/starter.rs); the second one always has this name.
const STARTER: &str = "exoimageviewer";
const PROGRAM: &str = "exoimageviewer.app";
/// No program of ours is that big.
const LARGEST: u64 = 1 << 30;

/// The web page of the project.
pub fn repository() -> Option<&'static str> {
    let address = env!("CARGO_PKG_REPOSITORY").trim_end_matches('/');
    address.starts_with(GITHUB).then_some(address)
}

/// The latest release if it is newer than this program. Waits for the network: not on the UI thread.
pub fn newer_release(repository: &str) -> Result<Option<Release>, String> {
    let project = repository.strip_prefix(GITHUB).ok_or("not a GitHub project")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        // Not found is an answer here: no release yet.
        .http_status_as_error(false)
        .build()
        .into();
    let mut answer = agent
        .get(format!("https://api.github.com/repos/{project}/releases/latest"))
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| err.to_string())?;
    match answer.status().as_u16() {
        200 => {}
        404 => return Ok(None),
        other => return Err(format!("GitHub: {other}")),
    }
    let text = answer.body_mut().read_to_string().map_err(|err| err.to_string())?;
    let own = crate::integrate::program_file();
    let kind = Kind::of(&own);
    let mut release = parse(&text, repository, kind).ok_or("GitHub: unknown answer")?;
    if release.file.is_some() && !can_replace(&own) {
        release.file = None;
    }
    Ok(is_newer(VERSION, &release.version).then_some(release))
}

/// What this program is, and so which file of a release replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Windows,
    Linux,
    AppImage,
    /// Not made by the release (built here), or a system without it.
    Other,
}

impl Kind {
    fn of(own: &Path) -> Self {
        if cfg!(all(windows, target_arch = "x86_64")) {
            return Self::Windows;
        }
        if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            return Self::Other;
        }
        if crate::integrate::running_file() != own {
            return Self::AppImage;
        }
        if own.with_file_name(PROGRAM).is_file() {
            Self::Linux
        } else {
            Self::Other
        }
    }

    /// The names that .github/workflows/build.yml gives the files.
    fn file_name(self, version: &str) -> Option<String> {
        let ending = match self {
            Self::Windows => "windows-x86_64.exe",
            Self::Linux => "linux-x86_64.tar.gz",
            Self::AppImage => "linux-x86_64.AppImage",
            Self::Other => return None,
        };
        Some(format!("exoimageviewer-{version}-{ending}"))
    }
}

/// Whether files can be made in the folder of the program (not in /usr/bin, for example).
fn can_replace(own: &Path) -> bool {
    let Some(folder) = own.parent() else { return false };
    let trial = folder.join(format!(".exoimageviewer-{}.tmp", std::process::id()));
    let made = std::fs::File::create_new(&trial).is_ok();
    if made {
        let _ = std::fs::remove_file(&trial);
    }
    made
}

/// Puts the new version in the place of `own`. `progress`: 0 to 99 while loading, 100 while checking. Waits: not on the
/// UI thread.
pub fn install(own: &Path, file: &Download, version: &str, progress: &dyn Fn(u8)) -> Result<(), String> {
    let folder = own.parent().ok_or("no folder")?;
    // Beside the old one, so taking its place is one step. (.exe: Windows starts nothing else.)
    let part = folder.join(format!(".exoimageviewer-{}-new.exe", std::process::id()));
    let result = download(file, &part, progress).and_then(|()| {
        progress(100);
        if file.name.ends_with(".tar.gz") {
            return install_pair(own, &part, version);
        }
        starts(&part, version)?;
        replace(own, &part, &file.name).map_err(|err| err.to_string())
    });
    // (Gone already if it took the place of the old one.)
    let _ = std::fs::remove_file(&part);
    result.map(|new| crate::integrate::follow_update_to(&new))
}

/// Linux: the two files in the archive take the places of `own` and of the program beside it.
fn install_pair(own: &Path, archive: &Path, version: &str) -> Result<PathBuf, String> {
    // Tried together, under their real names.
    let trial = archive.with_extension("trial");
    std::fs::create_dir(&trial).map_err(|err| err.to_string())?;
    let result =
        unpack(archive, &trial).and_then(|()| starts(&trial.join(STARTER), version)).and_then(|()| {
            // The program first: if the second step fails, the old starter starts the new program just as well.
            std::fs::rename(trial.join(PROGRAM), own.with_file_name(PROGRAM))
                .and_then(|()| std::fs::rename(trial.join(STARTER), own))
                .map_err(|err| err.to_string())
        });
    let _ = std::fs::remove_dir_all(&trial);
    result.map(|()| own.to_path_buf())
}

/// Takes the starter and the program out of a .tar.gz, nothing else that may be in it.
fn unpack(archive: &Path, folder: &Path) -> Result<(), String> {
    const BLOCK: u64 = 512;
    let broken = |err: std::io::Error| format!("tar.gz: {err}");
    let mut input = flate2::read::GzDecoder::new(std::fs::File::open(archive).map_err(broken)?);
    let mut wanted = vec![STARTER, PROGRAM];
    while !wanted.is_empty() {
        // One block before every file: its name, its size (octal) and what it is ("0": a file).
        let mut head = [0; BLOCK as usize];
        input.read_exact(&mut head).map_err(broken)?;
        let text = |from: usize, to: usize| {
            let text = head[from..to].split(|byte| *byte == 0).next().unwrap_or_default();
            String::from_utf8_lossy(text).trim().to_string()
        };
        let (path, size) = (text(0, 100), text(124, 136));
        // (Two empty blocks are the end.)
        let size = u64::from_str_radix(&size, 8).ok().filter(|size| *size <= LARGEST);
        let size = size.ok_or("tar.gz: not complete")?;
        let name = path.rsplit('/').next().unwrap_or_default();
        let mut content = (&mut input).take(size);
        let copied = match wanted.iter().position(|wanted| *wanted == name).filter(|_| head[156] == b'0') {
            Some(index) => {
                let mut file =
                    std::fs::File::create_new(folder.join(wanted.remove(index))).map_err(broken)?;
                let copied = std::io::copy(&mut content, &mut file).map_err(broken)?;
                file.sync_all().map_err(broken)?;
                copied
            }
            None => std::io::copy(&mut content, &mut std::io::sink()).map_err(broken)?,
        };
        if copied != size {
            return Err("tar.gz: not complete".into());
        }
        let filling = size.next_multiple_of(BLOCK) - size;
        std::io::copy(&mut (&mut input).take(filling), &mut std::io::sink()).map_err(broken)?;
    }
    Ok(())
}

fn download(file: &Download, target: &Path, progress: &dyn Fn(u8)) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .into();
    let answer =
        agent.get(&file.address).header("User-Agent", USER_AGENT).call().map_err(|err| err.to_string())?;
    // One byte more than expected is noticed, not loaded for ever.
    let mut body = answer.into_body().into_with_config().limit(file.size + 1).reader();
    let mut target = std::fs::File::create_new(target).map_err(|err| err.to_string())?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let mut block = vec![0; 1 << 16];
    let (mut loaded, mut told) = (0_u64, 0);
    loop {
        let n = body.read(&mut block).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        target.write_all(&block[..n]).map_err(|err| err.to_string())?;
        sum.update(&block[..n]);
        loaded += n as u64;
        let percent = (loaded * 100 / file.size.max(1)).min(99) as u8;
        if percent > told {
            told = percent;
            progress(percent);
        }
    }
    target.sync_all().map_err(|err| err.to_string())?;
    let sum: String = sum.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    if loaded != file.size || !sum.eq_ignore_ascii_case(&file.sha256) {
        return Err("SHA-256".into());
    }
    Ok(())
}

/// Lets the new program tell its version: libraries, processor and the rules of the system are fine with it then.
fn starts(program: &Path, version: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755))
            .map_err(|err| err.to_string())?;
    }
    let refused = |_| DOES_NOT_START.to_string();
    let mut command = Command::new(program);
    command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let began = Instant::now();
    let mut run = loop {
        match command.spawn() {
            // A program that another thread starts in this moment still holds the file that was just written.
            Err(err)
                if err.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && began.elapsed() < Duration::from_secs(3) =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => break other.map_err(refused)?,
        }
    };
    let status = loop {
        match run.try_wait().map_err(refused)? {
            Some(status) => break status,
            None if began.elapsed() > Duration::from_secs(40) => {
                let _ = run.kill();
                let _ = run.wait();
                return Err(DOES_NOT_START.into());
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let mut said = String::new();
    if let Some(mut out) = run.stdout.take() {
        let _ = out.read_to_string(&mut said);
    }
    // "exoimageviewer 0.3.0"
    if status.success() && said.split_whitespace().nth(1) == Some(version) {
        Ok(())
    } else {
        Err(DOES_NOT_START.into())
    }
}

/// The new file takes the place of the old one; the program that runs keeps running. Returns the place.
fn replace(own: &Path, new: &Path, name: &str) -> std::io::Result<PathBuf> {
    let old_name = own.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // A name with a version in it (as downloaded) gets the new one, any other name stays.
    let place = if old_name.contains(VERSION) { own.with_file_name(name) } else { own.to_path_buf() };
    if cfg!(windows) {
        // A running program cannot be overwritten there, but it can be renamed. `clean_up` removes it later.
        let aside = old_place(own);
        let _ = std::fs::remove_file(&aside);
        std::fs::rename(own, &aside)?;
        if let Err(err) = std::fs::rename(new, &place) {
            std::fs::rename(&aside, own)?;
            return Err(err);
        }
        return Ok(place);
    }
    std::fs::rename(new, &place)?;
    if place != own {
        // Into the trash, not for good: it had another name.
        let _ = trash::delete(own);
    }
    Ok(place)
}

fn old_place(own: &Path) -> PathBuf {
    own.with_file_name(".exoimageviewer-old.exe")
}

/// Windows: the old program of an update, once it no longer runs.
pub fn clean_up() {
    if cfg!(windows) {
        let _ = std::fs::remove_file(old_place(&crate::integrate::program_file()));
    }
}

fn parse(answer: &str, repository: &str, kind: Kind) -> Option<Release> {
    let answer: serde_json::Value = serde_json::from_str(answer).ok()?;
    let version = answer.get("tag_name")?.as_str()?.trim_start_matches(['v', 'V']).to_string();
    numbers(&version)?;
    // Only a page of the project itself is opened.
    let page = answer
        .get("html_url")
        .and_then(|page| page.as_str())
        .filter(|page| page.starts_with(&format!("{repository}/")))
        .map_or_else(|| format!("{repository}/releases/latest"), str::to_string);
    let file = kind.file_name(&version).and_then(|name| {
        let assets = answer.get("assets")?.as_array()?;
        let text = |asset: &serde_json::Value, key: &str| Some(asset.get(key)?.as_str()?.to_string());
        let asset = assets.iter().find(|asset| text(asset, "name").as_ref() == Some(&name))?;
        let address = text(asset, "browser_download_url")?;
        // Only files of the project itself, and only with a checksum.
        let sha256 = text(asset, "digest")?.strip_prefix("sha256:")?.to_string();
        let size = asset.get("size")?.as_u64().filter(|size| (1..=LARGEST).contains(size))?;
        let fits = address.starts_with(&format!("{repository}/releases/download/"))
            && sha256.len() == 64
            && sha256.chars().all(|c| c.is_ascii_hexdigit());
        fits.then_some(Download { name, address, size, sha256 })
    });
    Some(Release { version, page, file })
}

/// "1.10.2" -> [1, 10, 2]; "1.2" -> [1, 2, 0]; what comes after "-" or "+" is left out.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let plain = version.split(['-', '+']).next()?;
    let mut result = [0; 3];
    for (index, part) in plain.split('.').enumerate() {
        *result.get_mut(index)? = part.parse().ok()?;
    }
    Some(result)
}

fn is_newer(own: &str, other: &str) -> bool {
    matches!((numbers(own), numbers(other)), (Some(own), Some(other)) if other > own)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "https://github.com/somebody/exoimageviewer";

    #[test]
    fn versions() {
        assert!(is_newer("0.9.9", "0.10.0"));
        assert!(is_newer("0.1.0", "1"));
        assert!(!is_newer("0.2.0", "0.2.0") && !is_newer("0.2.0", "0.1.9") && !is_newer("0.2", "nightly"));
        assert_eq!(numbers("1.2.3-rc1"), Some([1, 2, 3]));
        assert_eq!(numbers("1.2.3.4"), None);
        assert!(numbers(VERSION).is_some());
    }

    #[test]
    fn answers_of_github() {
        let page = format!("{PROJECT}/releases/tag/v0.3.0");
        let answer = format!(r#"{{"tag_name":"v0.3.0","html_url":"{page}","draft":false}}"#);
        assert_eq!(
            parse(&answer, PROJECT, Kind::Linux),
            Some(Release { version: "0.3.0".into(), page, file: None })
        );
        // A foreign address is not taken over.
        let foreign =
            parse(r#"{"tag_name":"0.3.0","html_url":"https://example.org/x"}"#, PROJECT, Kind::Linux)
                .unwrap();
        assert_eq!(foreign.page, format!("{PROJECT}/releases/latest"));
        assert_eq!(parse(r#"{"message":"rate limit"}"#, PROJECT, Kind::Linux), None);
        assert_eq!(parse("<html>", PROJECT, Kind::Linux), None);
    }

    #[test]
    fn file_of_a_release() {
        let sum = "ab".repeat(32);
        let asset = |name: &str, from: &str, digest: &str| {
            format!(
                r#"{{"name":"{name}","browser_download_url":"{from}/{name}","size":7,"digest":{digest}}}"#
            )
        };
        let answer = |from: &str, digest: &str| {
            let assets = ["linux-x86_64.tar.gz", "linux-x86_64.AppImage", "windows-x86_64.exe"]
                .map(|ending| asset(&format!("exoimageviewer-0.3.0-{ending}"), from, digest));
            format!(r#"{{"tag_name":"v0.3.0","assets":[{}]}}"#, assets.join(","))
        };
        let (from, digest) = (format!("{PROJECT}/releases/download/v0.3.0"), format!("\"sha256:{sum}\""));
        let good = answer(&from, &digest);
        let file = |text: &str, kind| parse(text, PROJECT, kind).unwrap().file;
        let wanted = file(&good, Kind::AppImage).unwrap();
        assert_eq!(wanted.name, "exoimageviewer-0.3.0-linux-x86_64.AppImage");
        assert_eq!((wanted.size, &wanted.sha256), (7, &sum));
        assert!(file(&good, Kind::Linux).unwrap().address.ends_with("-0.3.0-linux-x86_64.tar.gz"));
        assert!(file(&good, Kind::Windows).unwrap().name.ends_with(".exe"));
        assert_eq!(file(&good, Kind::Other), None);
        // From somewhere else, without a checksum or with a strange one: only the page.
        assert_eq!(file(&answer("https://example.org", &digest), Kind::Linux), None);
        assert_eq!(file(&answer(&from, "null"), Kind::Linux), None);
        assert_eq!(file(&answer(&from, "\"sha256:12\""), Kind::Linux), None);
    }

    /// A web server for one file; gives its address.
    #[cfg(unix)]
    fn serve(content: Vec<u8>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    content.len()
                );
                let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&content));
            }
        });
        address
    }

    #[cfg(unix)]
    fn offer(name: &str, content: Vec<u8>) -> Download {
        let sum = ring::digest::digest(&ring::digest::SHA256, &content);
        Download {
            name: format!("exoimageviewer-9.0.0-{name}"),
            size: content.len() as u64,
            sha256: sum.as_ref().iter().map(|byte| format!("{byte:02x}")).collect(),
            address: serve(content),
        }
    }

    #[cfg(unix)]
    const GOOD: &str = "#!/bin/sh\necho exoimageviewer 9.0.0\n";

    #[test]
    #[cfg(unix)]
    fn update_takes_the_place_only_when_it_is_good() {
        let folder = crate::test_fixtures::temp_dir("update");
        let own = folder.join("viewer");
        std::fs::write(&own, "old").unwrap();
        let offer = |script: &str| offer("linux-x86_64.AppImage", script.into());
        let files = || std::fs::read_dir(&folder).unwrap().count();
        let quiet = |_: u8| {};

        // A wrong checksum, a wrong size, one that does not run, another version: the old one stays.
        let wrong = Download { sha256: "ab".repeat(32), ..offer(GOOD) };
        assert_eq!(install(&own, &wrong, "9.0.0", &quiet), Err("SHA-256".into()));
        assert!(install(&own, &Download { size: 5, ..offer(GOOD) }, "9.0.0", &quiet).is_err());
        for script in ["#!/bin/sh\nexit 1\n", "not a program", "#!/bin/sh\necho exoimageviewer 8.0.0\n"] {
            assert_eq!(install(&own, &offer(script), "9.0.0", &quiet), Err(DOES_NOT_START.into()));
        }
        assert_eq!((std::fs::read_to_string(&own).unwrap().as_str(), files()), ("old", 1));

        let seen = std::cell::RefCell::new(Vec::new());
        install(&own, &offer(GOOD), "9.0.0", &|percent| seen.borrow_mut().push(percent)).unwrap();
        assert_eq!((std::fs::read_to_string(&own).unwrap().as_str(), files()), (GOOD, 1));
        assert_eq!(seen.borrow().last(), Some(&100));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn update_of_the_starter_and_the_program() {
        let folder = crate::test_fixtures::temp_dir("update-pair");
        let (own, program) = (folder.join("viewer"), folder.join(PROGRAM));
        std::fs::write(&own, "old starter").unwrap();
        std::fs::write(&program, "old program").unwrap();
        // Packed by the real tar, like tools/pack-linux.sh does it.
        let packed = crate::test_fixtures::temp_dir("update-packed");
        let archive = |files: &[(&str, &str)]| {
            let inside = packed.join("exoimageviewer");
            let _ = std::fs::remove_dir_all(&inside);
            std::fs::create_dir(&inside).unwrap();
            for (name, content) in files {
                std::fs::write(inside.join(name), content).unwrap();
            }
            let file = packed.join("a.tar.gz");
            let mut tar = Command::new("tar");
            tar.arg("-czf").arg(&file).arg("-C").arg(&packed).arg("exoimageviewer");
            assert!(tar.status().unwrap().success());
            offer("linux-x86_64.tar.gz", std::fs::read(file).unwrap())
        };
        let state = || {
            let text = |path: &Path| std::fs::read_to_string(path).unwrap();
            (text(&own), text(&program), std::fs::read_dir(&folder).unwrap().count())
        };
        let quiet = |_: u8| {};
        let old = ("old starter".to_string(), "old program".to_string(), 2);

        // One of the two is missing, or it does not start: both old ones stay.
        assert!(install(&own, &archive(&[(STARTER, GOOD)]), "9.0.0", &quiet).is_err());
        assert!(install(&own, &offer("linux-x86_64.tar.gz", GOOD.into()), "9.0.0", &quiet).is_err());
        let bad = archive(&[(STARTER, "#!/bin/sh\nexit 1\n"), (PROGRAM, "new")]);
        assert_eq!(install(&own, &bad, "9.0.0", &quiet), Err(DOES_NOT_START.into()));
        assert_eq!(state(), old);

        // Longer than one block; and a file that nobody wants.
        let new = "new program ".repeat(1000);
        let good = archive(&[("LICENSE", "text"), (STARTER, GOOD), (PROGRAM, &new)]);
        install(&own, &good, "9.0.0", &quiet).unwrap();
        assert_eq!(state(), (GOOD.to_string(), new, 2));
        std::fs::remove_dir_all(folder).unwrap();
        std::fs::remove_dir_all(packed).unwrap();
    }
}
