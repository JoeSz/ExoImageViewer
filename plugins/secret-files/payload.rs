//! Files and folders as one archive (tar), and back.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use tar::{Archive, Builder, EntryType};

use crate::files::{free, Part};
use crate::Work;

pub struct Packed {
    pub data: Vec<u8>,
    pub compressed: bool,
    /// Before it was packed.
    pub raw: usize,
}

/// Everything in it with the name of the last folder. Links are followed; what is neither a file nor a folder stays out.
pub fn archive(paths: &[PathBuf], to: impl Write, work: &Work) -> Result<(), String> {
    let mut tar = Builder::new(to);
    let mut names: Vec<PathBuf> = Vec::new();
    for path in paths {
        let whole = std::path::absolute(path).map_err(|e| e.to_string())?;
        let name = PathBuf::from(whole.file_name().ok_or("a whole drive")?);
        if names.contains(&name) {
            return Err(format!("same name: {}", name.display()));
        }
        add(&mut tar, &whole, &name, &mut vec![], work)?;
        names.push(name);
    }
    tar.into_inner().map(|_| ()).map_err(|e| e.to_string())
}

fn add(
    tar: &mut Builder<impl Write>,
    path: &Path,
    name: &Path,
    above: &mut Vec<PathBuf>,
    work: &Work,
) -> Result<(), String> {
    work.check()?;
    let text = |e: io::Error| format!("{}: {e}", path.display());
    let about = fs::metadata(path).map_err(text)?;
    if about.is_file() {
        return tar.append_path_with_name(path, name).map_err(text);
    }
    if !about.is_dir() {
        work.left_out(path);
        return Ok(());
    }
    // A link to a folder above would never end.
    let real = path.canonicalize().map_err(text)?;
    if above.contains(&real) {
        work.left_out(path);
        return Ok(());
    }
    tar.append_dir(name, path).map_err(text)?;
    above.push(real);
    let mut inside: Vec<_> = fs::read_dir(path).and_then(Iterator::collect::<Result<_, _>>).map_err(text)?;
    inside.sort_by_key(fs::DirEntry::file_name);
    for entry in inside {
        add(tar, &entry.path(), &name.join(entry.file_name()), above, work)?;
    }
    above.pop();
    Ok(())
}

pub fn pack(paths: &[PathBuf], work: &Work) -> Result<Packed, String> {
    let mut raw = Vec::new();
    archive(paths, &mut raw, work)?;
    let small = zstd::encode_all(&raw[..], 12).map_err(|e| e.to_string())?;
    let length = raw.len();
    // (Pictures and films do not get smaller: then without.)
    if small.len() as f64 <= 0.95 * length as f64 {
        Ok(Packed { data: small, compressed: true, raw: length })
    } else {
        Ok(Packed { data: raw, compressed: false, raw: length })
    }
}

pub fn unpack(data: &[u8], compressed: bool, folder: &Path, work: &Work) -> Result<Vec<PathBuf>, String> {
    if compressed {
        let small = zstd::Decoder::new(Cursor::new(data)).map_err(|e| e.to_string())?;
        extract(small, folder, work)
    } else {
        extract(data, folder, work)
    }
}

/// Writes what is in the archive into the folder; what it is called there. What has the name of something that exists gets another
/// one. Names that lead out of the folder, links and other special things are refused.
pub fn extract(archive: impl Read, folder: &Path, work: &Work) -> Result<Vec<PathBuf>, String> {
    let part = Part::new(folder)?;
    fs::create_dir(&part.path).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut tops: BTreeSet<PathBuf> = BTreeSet::new();
    let text = |e: io::Error| format!("archive: {e}");
    let mut archive = Archive::new(archive);
    for entry in archive.entries().map_err(text)? {
        work.check()?;
        let mut entry = entry.map_err(text)?;
        let name: PathBuf =
            entry.path().map_err(text)?.components().filter(|part| *part != Component::CurDir).collect();
        if name.as_os_str().is_empty() {
            continue;
        }
        if !name.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(format!("refused: {}", name.display()));
        }
        let place = part.path.join(&name);
        match entry.header().entry_type() {
            EntryType::Directory => {
                fs::create_dir_all(&place).map_err(text)?;
            }
            EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse => {
                if let Some(above) = place.parent() {
                    fs::create_dir_all(above).map_err(text)?;
                }
                let mut file = File::create_new(&place).map_err(text)?;
                io::copy(&mut entry, &mut file).map_err(text)?;
                #[cfg(unix)]
                if let Ok(mode) = entry.header().mode() {
                    use std::os::unix::fs::PermissionsExt;
                    // (Never more rights than usual, and never those of another user.)
                    let _ = file.set_permissions(fs::Permissions::from_mode(mode & 0o755 | 0o600));
                }
                if let Ok(time) = entry.header().mtime() {
                    let _ = file.set_modified(UNIX_EPOCH + Duration::from_secs(time));
                }
            }
            _ => return Err(format!("refused: {}", name.display())),
        }
        tops.insert(name.components().take(1).collect());
    }
    let mut written = Vec::new();
    for top in tops {
        let place = free(&folder.join(&top));
        fs::rename(part.path.join(&top), &place).map_err(|e| format!("{}: {e}", place.display()))?;
        written.push(place);
    }
    Ok(written)
}
