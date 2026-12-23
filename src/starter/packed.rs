// One file for everything: tools/pack-linux.sh puts the library with the program behind the starter:
//   starter | library | its length, 16 hex digits | "EXOIVPK1"
// Every start copies it into memory and loads it from there: nothing is written to the disk. (The loader of the system
// can only open whole files, not a part of one.)

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::fd::{AsRawFd, FromRawFd};
use std::path::{Path, PathBuf};

const MARK: &[u8] = b"EXOIVPK1";
const TRAILER: u64 = 24;

/// The library behind this program file, as a file that exists only in memory until the program ends. None: nothing is
/// packed behind it.
pub fn in_memory(own: &Path) -> io::Result<Option<PathBuf>> {
    let mut file = File::open(own)?;
    let Some(length) = packed_length(&mut file)? else { return Ok(None) };
    // SAFETY: a plain system call with a constant name; the new descriptor belongs to nobody else.
    let mut memory = unsafe {
        match libc::memfd_create(c"exoimageviewer".as_ptr(), libc::MFD_CLOEXEC) {
            -1 => return Err(io::Error::last_os_error()),
            number => File::from_raw_fd(number),
        }
    };
    if io::copy(&mut file.take(length), &mut memory)? != length {
        return Err(broken());
    }
    // (Not /proc/self: ldd reads it too.)
    let path = PathBuf::from(format!("/proc/{}/fd/{}", std::process::id(), memory.as_raw_fd()));
    // Stays open: the loader opens it by this path.
    std::mem::forget(memory);
    Ok(Some(path))
}

fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "broken file")
}

/// Leaves the file at the start of the library.
fn packed_length(file: &mut File) -> io::Result<Option<u64>> {
    let Some(end) = file.metadata()?.len().checked_sub(TRAILER) else { return Ok(None) };
    let mut trailer = [0; TRAILER as usize];
    file.seek(SeekFrom::Start(end))?;
    file.read_exact(&mut trailer)?;
    let (digits, mark) = trailer.split_at(16);
    if mark != MARK {
        return Ok(None);
    }
    let digits = std::str::from_utf8(digits).map_err(|_| broken())?;
    let length = u64::from_str_radix(digits, 16).map_err(|_| broken())?;
    file.seek(SeekFrom::Start(end.checked_sub(length).ok_or_else(broken)?))?;
    Ok(Some(length))
}

/// Version 0.3.0 unpacked itself into the cache folder: that is not needed any more.
pub fn remove_old_copies() {
    let absolute = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let cache = absolute("XDG_CACHE_HOME").or_else(|| Some(absolute("HOME")?.join(".cache")));
    if let Some(cache) = cache {
        let _ = std::fs::remove_dir_all(cache.join("exoimageviewer/program"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_behind_the_program() {
        let own = std::env::temp_dir().join(format!("exoimageviewer-packed-{}", std::process::id()));
        let library: Vec<u8> = (0..3_000_000_u32).map(|i| (i / 7) as u8).collect();
        let with = |length: usize| {
            [b"starter".as_slice(), &library, format!("{length:016x}").as_bytes(), MARK].concat()
        };
        std::fs::write(&own, with(library.len())).unwrap();
        assert_eq!(std::fs::read(in_memory(&own).unwrap().unwrap()).unwrap(), library);
        // Longer than the whole file.
        std::fs::write(&own, with(library.len() * 2)).unwrap();
        assert!(in_memory(&own).is_err());
        for nothing in ["only the starter, nothing behind it", "short"] {
            std::fs::write(&own, nothing).unwrap();
            assert!(in_memory(&own).unwrap().is_none());
        }
        std::fs::remove_file(own).unwrap();
    }
}
