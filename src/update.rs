// Is there a newer version? Asks GitHub for the latest release of the project, only when the user presses the button
// in the "About" window. The place of the project is `repository` in Cargo.toml; as long as it is empty, neither the
// link nor the button is shown.
//
// "Update now" loads the file of the release that fits this program (the AppImage, or an archive with the program and the
// plugins that come with it), compares its SHA-256 with the one GitHub names, starts it once with --version, and only
// then puts it in the place of the old one. Whatever goes wrong before that: the old program stays as it was.
//
// No helper program is needed for that: on Linux a file in use can be replaced (what runs keeps the old one until it
// ends), on Windows it can be renamed.

use std::io::{Read, Seek, SeekFrom, Write};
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
/// The program for Windows in its archive.
const WINDOWS_PROGRAM: &str = "exoimageviewer.exe";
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
            Self::Windows => "windows-x86_64.zip",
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
        if file.name.ends_with(".tar.gz") || file.name.ends_with(".zip") {
            return install_archive(own, &part, file, version);
        }
        starts(&part, version)?;
        replace(own, &part, &file.name).map_err(|err| err.to_string())
    });
    // (Gone already if it took the place of the old one.)
    let _ = std::fs::remove_file(&part);
    result.map(|new| crate::integrate::follow_update_to(&new))
}

/// The files in the archive take the places of `own` and of those beside it: the program, for Linux its second file, and
/// the plugins and skins that come with it.
fn install_archive(own: &Path, archive: &Path, file: &Download, version: &str) -> Result<PathBuf, String> {
    // Tried together, under their real names.
    let trial = archive.with_extension("trial");
    std::fs::create_dir(&trial).map_err(|err| err.to_string())?;
    let result = (|| {
        let input = std::fs::File::open(archive).map_err(|err| err.to_string())?;
        let zip = file.name.ends_with(".zip");
        let (program, second) = if zip { (WINDOWS_PROGRAM, None) } else { (STARTER, Some(PROGRAM)) };
        let mut found = if zip { unzip(input, &trial)? } else { untar(input, &trial)? };
        let mut main = [Some(program), second].into_iter().flatten().map(PathBuf::from);
        if !main.all(|file| found.contains(&file)) {
            return Err(NOT_COMPLETE.into());
        }
        starts(&trial.join(program), version)?;
        // The program itself comes last: if a step fails, the old one also runs with the new files beside it.
        found.retain(|file| file != Path::new(program));
        for file in found {
            let place = own.with_file_name(&file);
            place.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(|err| err.to_string())?;
            put(&trial.join(&file), &place, &aside(&place))
                .map_err(|err| format!("{}: {err}", file.display()))?;
        }
        if zip {
            // (A name with a version in it gets the new one.)
            let name = format!("exoimageviewer-{version}-windows-x86_64.exe");
            replace(own, &trial.join(program), &name).map_err(|err| err.to_string())
        } else {
            let result = std::fs::rename(trial.join(program), own);
            result.map(|()| own.to_path_buf()).map_err(|err| err.to_string())
        }
    })();
    let _ = std::fs::remove_dir_all(&trial);
    result
}

const NOT_COMPLETE: &str = "archive: not complete";

fn broken(err: impl std::fmt::Display) -> String {
    format!("archive: {err}")
}

/// Which file of an archive this is, seen from the folder of the program: the program, or
/// "exoimageviewer/plugins/NAME/FILE", or a file of a skin. None: nothing for here.
fn wanted(path: &str) -> Option<PathBuf> {
    let plain = |name: &&str| {
        !name.is_empty()
            && !name.starts_with('.')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    match path.strip_prefix("./").unwrap_or(path).split('/').collect::<Vec<_>>()[..] {
        ["exoimageviewer", name] if [STARTER, PROGRAM, WINDOWS_PROGRAM].contains(&name) => Some(name.into()),
        ["exoimageviewer", "skins", file] if plain(&file) && file.ends_with(".zip") => {
            Some(["skins", file].iter().collect())
        }
        ["exoimageviewer", kind @ ("plugins" | "skins"), name, file] if [name, file].iter().all(plain) => {
            Some([kind, name, file].iter().collect())
        }
        ["exoimageviewer", "skins", name, "icons", file] if [name, file].iter().all(plain) => {
            Some(["skins", name, "icons", file].iter().collect())
        }
        _ => None,
    }
}

/// A new file in the folder, with all the folders on the way.
fn write_new(folder: &Path, file: &Path, content: &mut dyn Read) -> Result<u64, String> {
    let place = folder.join(file);
    place.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(broken)?;
    let mut file = std::fs::File::create_new(place).map_err(broken)?;
    let copied = std::io::copy(content, &mut file).map_err(broken)?;
    file.sync_all().map_err(broken)?;
    Ok(copied)
}

/// Takes the wanted files out of a .tar.gz, nothing else that may be in it, and names them.
fn untar(archive: std::fs::File, folder: &Path) -> Result<Vec<PathBuf>, String> {
    const BLOCK: u64 = 512;
    let mut input = flate2::read::GzDecoder::new(archive);
    let mut found = Vec::new();
    loop {
        // One block before every file: its name, its size (octal), what it is ("0": a file) and who may do what with it.
        let mut head = [0; BLOCK as usize];
        input.read_exact(&mut head).map_err(broken)?;
        // Two empty blocks are the end.
        if head.iter().all(|byte| *byte == 0) {
            return Ok(found);
        }
        let text = |from: usize, to: usize| {
            let text = head[from..to].split(|byte| *byte == 0).next().unwrap_or_default();
            String::from_utf8_lossy(text).trim().to_string()
        };
        let (path, size) = (text(0, 100), text(124, 136));
        let size = u64::from_str_radix(&size, 8).ok().filter(|size| *size <= LARGEST).ok_or(NOT_COMPLETE)?;
        let mut content = (&mut input).take(size);
        let copied = match wanted(&path).filter(|_| head[156] == b'0') {
            Some(file) => {
                let copied = write_new(folder, &file, &mut content)?;
                #[cfg(unix)]
                if u32::from_str_radix(&text(100, 108), 8).is_ok_and(|mode| mode & 0o100 != 0) {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(folder.join(&file), std::fs::Permissions::from_mode(0o755))
                        .map_err(broken)?;
                }
                found.push(file);
                copied
            }
            None => std::io::copy(&mut content, &mut std::io::sink()).map_err(broken)?,
        };
        if copied != size {
            return Err(NOT_COMPLETE.into());
        }
        let filling = size.next_multiple_of(BLOCK) - size;
        std::io::copy(&mut (&mut input).take(filling), &mut std::io::sink()).map_err(broken)?;
    }
}

/// The same with a .zip: a list of all files is at its end.
pub fn unzip(mut archive: std::fs::File, folder: &Path) -> Result<Vec<PathBuf>, String> {
    // The end of the list: 22 bytes, and a text of up to 65535 bytes after it.
    let size = archive.metadata().map_err(broken)?.len();
    let mut end = Vec::new();
    archive.seek(SeekFrom::Start(size.saturating_sub(22 + 0xFFFF))).map_err(broken)?;
    archive.read_to_end(&mut end).map_err(broken)?;
    let at = end.windows(4).rposition(|four| four == b"PK\x05\x06").ok_or(NOT_COMPLETE)?;
    let end = end.get(at..at + 22).ok_or(NOT_COMPLETE)?;
    let two = |bytes: &[u8], at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let four = |bytes: &[u8], at: usize| u32::from(two(bytes, at)) | u32::from(two(bytes, at + 2)) << 16;

    let mut list = vec![0; four(end, 12).min(1 << 20) as usize];
    archive.seek(SeekFrom::Start(four(end, 16).into())).map_err(broken)?;
    archive.read_exact(&mut list).map_err(broken)?;
    let (mut rest, mut found) = (&list[..], Vec::new());
    while let Some(entry) = rest.get(..46).filter(|entry| entry.starts_with(b"PK\x01\x02")) {
        let name = 46..46 + usize::from(two(entry, 28));
        let next = name.end + usize::from(two(entry, 30)) + usize::from(two(entry, 32));
        let path = String::from_utf8_lossy(rest.get(name).ok_or(NOT_COMPLETE)?);
        if let Some(file) = wanted(&path) {
            let (packing, packed, size) = (two(entry, 10), four(entry, 20), four(entry, 24));
            // Before the content there is a second head, with a name and more of any length.
            let mut head = [0; 30];
            archive.seek(SeekFrom::Start(four(entry, 42).into())).map_err(broken)?;
            archive.read_exact(&mut head).map_err(broken)?;
            let skip = i64::from(two(&head, 26)) + i64::from(two(&head, 28));
            archive.seek(SeekFrom::Current(skip)).map_err(broken)?;
            let content = (&mut archive).take(packed.into());
            // (Never more than it should be.)
            let most = u64::from(size) + 1;
            let copied = match packing {
                0 => write_new(folder, &file, &mut content.take(most)),
                8 => write_new(folder, &file, &mut flate2::read::DeflateDecoder::new(content).take(most)),
                _ => Err(broken("unknown packing")),
            }?;
            if copied != u64::from(size) || !head.starts_with(b"PK\x03\x04") {
                return Err(NOT_COMPLETE.into());
            }
            found.push(file);
        }
        rest = rest.get(next..).ok_or(NOT_COMPLETE)?;
    }
    Ok(found)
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
    put(new, &place, &old_place(own))?;
    if place != own {
        if cfg!(windows) {
            // (The running one cannot be removed, only renamed.)
            std::fs::rename(own, old_place(own))?;
        } else {
            // Into the trash, not for good: it had another name.
            let _ = trash::delete(own);
        }
    }
    Ok(place)
}

/// One file takes the place of another one, which may be in use. A running program cannot be overwritten on Windows, but it
/// can be renamed: `clean_up` removes it later.
fn put(new: &Path, place: &Path, aside: &Path) -> std::io::Result<()> {
    if !cfg!(windows) || !place.exists() {
        return std::fs::rename(new, place);
    }
    let _ = std::fs::remove_file(aside);
    std::fs::rename(place, aside)?;
    std::fs::rename(new, place).inspect_err(|_| {
        let _ = std::fs::rename(aside, place);
    })
}

fn old_place(own: &Path) -> PathBuf {
    own.with_file_name(".exoimageviewer-old.exe")
}

/// The same for a file of a plugin.
fn aside(place: &Path) -> PathBuf {
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    place.with_file_name(format!(".{name}-old"))
}

/// Windows: the old files of an update, once they are no longer in use.
pub fn clean_up() {
    if cfg!(windows) {
        let own = crate::integrate::program_file();
        let _ = std::fs::remove_file(old_place(&own));
        let plugins = std::fs::read_dir(own.with_file_name("plugins")).into_iter().flatten().flatten();
        for file in plugins.filter_map(|plugin| std::fs::read_dir(plugin.path()).ok()).flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            // Only where the new one is there.
            let new = name.strip_prefix('.').and_then(|name| name.strip_suffix("-old"));
            if new.is_some_and(|new| file.path().with_file_name(new).is_file()) {
                let _ = std::fs::remove_file(file.path());
            }
        }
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
            let assets = ["linux-x86_64.tar.gz", "linux-x86_64.AppImage", "windows-x86_64.zip"]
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
        assert!(file(&good, Kind::Windows).unwrap().name.ends_with(".zip"));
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
                std::fs::create_dir_all(inside.join(name).parent().unwrap()).unwrap();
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
        assert_eq!(state(), (GOOD.to_string(), new.clone(), 2));

        // With a plugin; what else is in its folder stays, and nothing gets out of the folder.
        let plugin = folder.join("plugins/video-player");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("own.txt"), "mine").unwrap();
        std::fs::write(plugin.join("video-player"), "old player").unwrap();
        let good = archive(&[
            ("plugins/video-player/plugin.toml", "api = 1"),
            ("plugins/video-player/video-player", "new player"),
            ("plugins/loose.txt", "x"),
            (STARTER, GOOD),
            (PROGRAM, &new),
        ]);
        install(&own, &good, "9.0.0", &quiet).unwrap();
        let text = |name: &str| std::fs::read_to_string(plugin.join(name)).unwrap();
        assert_eq!(
            [text("video-player"), text("plugin.toml"), text("own.txt")],
            ["new player", "api = 1", "mine"]
        );
        assert_eq!((state().2, folder.join("plugins/loose.txt").exists()), (3, false));
        std::fs::remove_dir_all(folder).unwrap();
        std::fs::remove_dir_all(packed).unwrap();
    }

    #[test]
    fn what_is_taken_out_of_an_archive() {
        let place = |path: &str| wanted(path).map(|file| file.to_string_lossy().replace('\\', "/"));
        assert_eq!(place("exoimageviewer/exoimageviewer.app").as_deref(), Some(PROGRAM));
        assert_eq!(
            place("./exoimageviewer/plugins/video-player/video-player.exe").as_deref(),
            Some("plugins/video-player/video-player.exe")
        );
        for file in ["skins/paper/skin.toml", "skins/line-icons/icons/zoom-in.svg", "skins/garuda.zip"] {
            assert_eq!(place(&format!("exoimageviewer/{file}")).as_deref(), Some(file));
        }
        for foreign in [
            "exoimageviewer/skins/a/other/b.svg",
            "exoimageviewer/skins/a.txt",
            "exoimageviewer/skins/../a.zip",
            "exoimageviewer/skins/.zip",
            "exoimageviewer/plugins/a/icons/b.svg",
            "exoimageviewer/skins/../icons/b.svg",
            "exoimageviewer/skins/a/icons/",
            "exoimageviewer/LICENSE",
            "exoimageviewer.exe",
            "exoimageviewer/plugins/x",
            "exoimageviewer/plugins/../x",
            "exoimageviewer/plugins/a/",
            "exoimageviewer/plugins/a/..",
            "exoimageviewer/plugins/a/C:x",
            "exoimageviewer/plugins/a\\..\\b/x",
            "/exoimageviewer/plugins/a/b",
        ] {
            assert_eq!(wanted(foreign), None, "{foreign}");
        }
    }

    /// Made by hand as the program bsdtar and "zip" do it: stored and packed files, a second head of another length.
    #[test]
    fn a_zip_is_read() {
        let mut zip: Vec<u8> = Vec::new();
        let mut list: Vec<u8> = Vec::new();
        let long = "video ".repeat(5000);
        let files = [
            ("exoimageviewer/", "", 0_u16),
            ("exoimageviewer/exoimageviewer.exe", "program", 0),
            ("exoimageviewer/README.txt", "text", 8),
            ("exoimageviewer/plugins/video-player/video-player.exe", long.as_str(), 8),
        ];
        for (name, content, packing) in files {
            let packed = if packing == 0 {
                content.as_bytes().to_vec()
            } else {
                let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
                packer.write_all(content.as_bytes()).unwrap();
                packer.finish().unwrap()
            };
            let at = zip.len() as u32;
            let sizes = [0_u32, packed.len() as u32, content.len() as u32].map(u32::to_le_bytes).concat();
            let kind = [packing, 0, 0].map(u16::to_le_bytes).concat();
            let length = (name.len() as u16).to_le_bytes();
            zip.extend([b"PK\x03\x04\x14\0\0\0".as_slice(), &kind, &sizes, &length, &[4, 0]].concat());
            zip.extend([name.as_bytes(), b"more", &packed].concat());
            list.extend([b"PK\x01\x02\x14\0\x14\0\0\0".as_slice(), &kind, &sizes, &length].concat());
            list.extend([[0; 12].as_slice(), &at.to_le_bytes(), name.as_bytes()].concat());
        }
        let count = [0, 0, files.len() as u16, files.len() as u16].map(u16::to_le_bytes).concat();
        let place = [list.len() as u32, zip.len() as u32].map(u32::to_le_bytes).concat();
        let start = zip.len();
        zip.extend([list.as_slice(), b"PK\x05\x06", &count, &place, &[2, 0], b"ok"].concat());

        let folder = crate::test_fixtures::temp_dir("update-zip");
        let read = |name: &str, bytes: &[u8]| {
            let (file, target) = (folder.join(format!("{name}.zip")), folder.join(name));
            std::fs::write(&file, bytes).unwrap();
            std::fs::create_dir(&target).unwrap();
            unzip(std::fs::File::open(file).unwrap(), &target).map(|found| (found, target))
        };
        let (found, target) = read("good", &zip).unwrap();
        let text = |file: &Path| std::fs::read_to_string(target.join(file)).unwrap();
        assert_eq!(found.iter().map(|file| text(file)).collect::<Vec<_>>(), ["program".to_string(), long]);
        // Cut off, or another content than the list says.
        assert!(read("cut", &zip[..start]).is_err());
        zip[start + 46 * 2 + "exoimageviewer/".len() - 22] += 1;
        assert!(read("wrong", &zip).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
