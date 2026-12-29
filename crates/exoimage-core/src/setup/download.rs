//! Loading files down: checked by their size and SHA-256, whole or as one part of an archive; very large ones go on where they were
//! interrupted. And taking files out of a .zip.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;

const USER_AGENT: &str = "ExoImage (desktop program)";
/// The answer of all of these when the user has stopped it.
pub const STOPPED: &str = "stopped";

/// `[[model.file]]`
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ModelFile {
    /// Only for this one ("linux-x86_64", "windows-x86_64", "macos-aarch64"); "": for all.
    #[serde(default)]
    pub system: String,
    /// Its place in the folder of the plugin's models.
    pub name: String,
    pub address: String,
    /// Of the finished file.
    pub size: u64,
    pub sha256: String,
    /// It is one file inside a .zip: only this part of the archive is loaded.
    pub part: Option<Part>,
}

/// Where the compressed bytes (deflate) of the file lie in the archive.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Part {
    pub at: u64,
    pub size: u64,
}

impl ModelFile {
    /// What goes over the network.
    pub fn load_size(&self) -> u64 {
        self.part.map_or(self.size, |part| part.size)
    }

    pub fn is_there(&self, folder: &Path) -> bool {
        std::fs::metadata(folder.join(&self.name)).is_ok_and(|meta| meta.is_file() && meta.len() == self.size)
    }
}

/// One file, also one that belongs to no model. `report`: the bytes that came. Waits: not on the UI thread.
pub fn load_file(
    file: &ModelFile,
    folder: &Path,
    report: &dyn Fn(u64),
    stop: &AtomicBool,
) -> Result<(), String> {
    let place = folder.join(&file.name);
    let said = |err: std::io::Error| format!("{}: {err}", place.display());
    if let Some(dir) = place.parent() {
        std::fs::create_dir_all(dir).map_err(said)?;
    }
    // Under another name until it is complete and checked.
    let mut name = place.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let trial = place.with_file_name(name);
    let result =
        fetch(file, &trial, report, stop).and_then(|()| std::fs::rename(&trial, &place).map_err(said));
    if result.is_err() {
        let _ = std::fs::remove_file(&trial);
    }
    result
}

/// How often a very large file is tried again when the connection breaks, as long as something has come in between.
const TRIES: u32 = 5;

/// Like `load_file`, for very large ones that are not inside an archive: what has come stays when it is interrupted, and the
/// next time it goes on from there. Waits: not on the UI thread.
pub fn load_onward(
    file: &ModelFile,
    folder: &Path,
    report: &dyn Fn(u64),
    stop: &AtomicBool,
) -> Result<(), String> {
    let place = folder.join(&file.name);
    let said = |err: std::io::Error| format!("{}: {err}", place.display());
    if let Some(dir) = place.parent() {
        std::fs::create_dir_all(dir).map_err(said)?;
    }
    let mut name = place.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    let trial = place.with_file_name(name);
    let there = || std::fs::metadata(&trial).map_or(0, |about| about.len());
    let mut tries = 0;
    while there() != file.size {
        let before = there();
        if let Err(why) = go_on(file, &trial, report, stop) {
            tries = if there() > before { 1 } else { tries + 1 };
            if why == STOPPED || tries >= TRIES {
                return Err(why);
            }
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 10 } else { 3000 }));
        }
    }
    if sum_of(&trial, report, stop)? != file.sha256.to_ascii_lowercase() {
        let _ = std::fs::remove_file(&trial);
        return Err("SHA-256".into());
    }
    std::fs::rename(&trial, &place).map_err(said)
}

/// Adds what is missing at the end of this file.
fn go_on(file: &ModelFile, trial: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<(), String> {
    let mut output = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(trial)
        .map_err(|err| format!("{}: {err}", trial.display()))?;
    let mut there = output.metadata().map_err(|err| err.to_string())?.len();
    let mut request = agent().get(&file.address).header("User-Agent", USER_AGENT);
    if (1..file.size).contains(&there) {
        request = request.header("Range", format!("bytes={there}-"));
    }
    let answer = request.call().map_err(|err| err.to_string())?;
    if answer.status() != 206 {
        // From the beginning: the server does not know parts, or what is there is too much.
        output.set_len(0).map_err(|err| err.to_string())?;
        there = 0;
    }
    let mut body = answer.into_body().into_with_config().limit(u64::MAX).reader().take(file.size - there);
    let mut block = vec![0; 1 << 16];
    while !stop.load(Ordering::Relaxed) {
        let read = body.read(&mut block).map_err(|err| err.to_string())?;
        if read == 0 {
            output.sync_all().map_err(|err| err.to_string())?;
            return if there == file.size { Ok(()) } else { Err("the connection has ended".into()) };
        }
        output.write_all(&block[..read]).map_err(|err| format!("{}: {err}", trial.display()))?;
        there += read as u64;
        report(there);
    }
    Err(STOPPED.into())
}

fn sum_of(path: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<String, String> {
    let mut input = std::fs::File::open(path).map_err(|err| err.to_string())?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let (mut block, mut all) = (vec![0; 1 << 20], 0);
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let read = input.read(&mut block).map_err(|err| err.to_string())?;
        if read == 0 {
            break;
        }
        sum.update(&block[..read]);
        all += read as u64;
    }
    report(all);
    Ok(sum.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Counts what goes through it, and ends when the user stops.
struct Counted<'a, R> {
    inner: R,
    loaded: u64,
    report: &'a dyn Fn(u64),
    stop: &'a AtomicBool,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other(STOPPED));
        }
        let read = self.inner.read(buffer)?;
        self.loaded += read as u64;
        (self.report)(self.loaded);
        Ok(read)
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        // (No data for so long: the connection is gone.)
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_global(Some(Duration::from_secs(6 * 3600)))
        .build()
        .into()
}

fn fetch(file: &ModelFile, target: &Path, report: &dyn Fn(u64), stop: &AtomicBool) -> Result<(), String> {
    let mut request = agent().get(&file.address).header("User-Agent", USER_AGENT);
    if let Some(part) = file.part {
        request = request.header("Range", format!("bytes={}-{}", part.at, part.at + part.size - 1));
    }
    let answer = request.call().map_err(|err| err.to_string())?;
    let whole = file.part.is_some() && answer.status() != 206;
    let mut body = answer.into_body().into_with_config().limit(u64::MAX).reader();
    let said = |err: std::io::Error| {
        let text = err.to_string();
        if text.contains(STOPPED) {
            STOPPED.to_string()
        } else {
            text
        }
    };
    if let Some(part) = file.part.filter(|_| whole) {
        // A server that does not know parts: what comes before is thrown away.
        std::io::copy(&mut (&mut body).take(part.at), &mut std::io::sink()).map_err(said)?;
    }
    let input = Counted { inner: body.take(file.load_size()), loaded: 0, report, stop };
    // One byte more than expected is noticed, not written for ever.
    let mut content: Box<dyn Read> = match file.part {
        Some(_) => Box::new(flate2::read::DeflateDecoder::new(input).take(file.size + 1)),
        None => Box::new(input),
    };
    let mut output = std::fs::File::create(target).map_err(|err| format!("{}: {err}", target.display()))?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let (mut block, mut written) = (vec![0; 1 << 16], 0);
    loop {
        let read = content.read(&mut block).map_err(said)?;
        if read == 0 {
            break;
        }
        output.write_all(&block[..read]).map_err(said)?;
        sum.update(&block[..read]);
        written += read as u64;
    }
    output.sync_all().map_err(said)?;
    let sum: String = sum.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    if written != file.size || !sum.eq_ignore_ascii_case(&file.sha256) {
        return Err("SHA-256".into());
    }
    Ok(())
}

const NOT_COMPLETE: &str = "archive: not complete";

fn broken(err: impl std::fmt::Display) -> String {
    format!("archive: {err}")
}

/// A new file in the folder, with all the folders on the way.
pub fn write_new(folder: &Path, file: &Path, content: &mut dyn Read) -> Result<u64, String> {
    let place = folder.join(file);
    place.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(broken)?;
    let mut file = std::fs::File::create_new(place).map_err(broken)?;
    let copied = std::io::copy(content, &mut file).map_err(broken)?;
    file.sync_all().map_err(broken)?;
    Ok(copied)
}

/// Takes files out of a .zip (a list of all of them is at its end), and names them. `wanted`: the place of a file in `folder`, by its
/// name in the archive; None: not that one.
pub fn unzip(
    mut archive: std::fs::File,
    folder: &Path,
    wanted: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<Vec<PathBuf>, String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{serve, temp_dir};

    fn file(name: &str, address: String, content: &[u8]) -> ModelFile {
        let sum = ring::digest::digest(&ring::digest::SHA256, content);
        let sha256 = sum.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        let size = content.len() as u64;
        ModelFile { system: String::new(), name: name.into(), address, size, sha256, part: None }
    }

    #[test]
    fn a_large_one_goes_on_where_it_was() {
        let folder = temp_dir("models-onward");
        let content = "0123456789".repeat(30_000).into_bytes();
        let (go, halt) = (AtomicBool::new(false), AtomicBool::new(true));
        for parts in [true, false] {
            let file = file("big", serve(content.clone(), parts), &content);
            // Stopped at once: the beginning that was there before stays.
            std::fs::write(folder.join("big.part"), &content[..100_000]).unwrap();
            assert_eq!(load_onward(&file, &folder, &|_| (), &halt), Err(STOPPED.into()));
            let first = std::cell::Cell::new(0);
            let report = |loaded| first.set(if first.get() == 0 { loaded } else { first.get() });
            std::fs::write(folder.join("big.part"), &content[..100_000]).unwrap();
            load_onward(&file, &folder, &report, &go).unwrap();
            assert_eq!(first.get() > 100_000, parts);
            assert_eq!(std::fs::read(folder.join("big")).unwrap(), content);
            std::fs::remove_file(folder.join("big")).unwrap();
        }
        // A wrong beginning is noticed, and does not stay.
        std::fs::write(folder.join("big.part"), vec![1; 100]).unwrap();
        let file = file("big", serve(content.clone(), true), &content);
        assert_eq!(load_onward(&file, &folder, &|_| (), &go), Err("SHA-256".into()));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    }
}
