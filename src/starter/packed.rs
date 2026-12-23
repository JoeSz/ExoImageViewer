// One file for everything: tools/pack-linux.sh puts the compressed library with the program behind the starter:
//   starter | library (gzip) | length of the gzip part, 16 hex digits | "EXOIVPK1"
// The first start of a version unpacks it into the cache folder; every later start loads it from there directly, so it
// costs neither time nor additional memory.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const MARK: &[u8] = b"EXOIVPK1";
const TRAILER: usize = 24;

struct Packed {
    file: File,
    start: u64,
    length: u64,
    /// Checksum and size of the library as gzip notes them at its end: they tell one build from another.
    checksum: u32,
    size: u32,
}

impl Packed {
    /// None: nothing is packed behind this program.
    fn find(own: &Path) -> io::Result<Option<Self>> {
        let mut file = File::open(own)?;
        let end = file.metadata()?.len();
        let mut trailer = [0; TRAILER];
        if end < TRAILER as u64 {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(end - TRAILER as u64))?;
        file.read_exact(&mut trailer)?;
        if &trailer[16..] != MARK {
            return Ok(None);
        }
        let broken = || io::Error::new(io::ErrorKind::InvalidData, "broken file");
        let digits = std::str::from_utf8(&trailer[..16]).map_err(|_| broken())?;
        let length = u64::from_str_radix(digits, 16).map_err(|_| broken())?;
        let start = (end - TRAILER as u64).checked_sub(length).filter(|_| length > 18).ok_or_else(broken)?;
        let mut tail = [0; 8];
        file.seek(SeekFrom::Start(start + length - 8))?;
        file.read_exact(&mut tail)?;
        let number = |at: usize| u32::from_le_bytes([tail[at], tail[at + 1], tail[at + 2], tail[at + 3]]);
        Ok(Some(Self { file, start, length, checksum: number(0), size: number(4) }))
    }

    /// (The reader checks the checksum at the end.)
    fn write_to(&mut self, target: &mut File) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(self.start))?;
        let mut library = flate2::read::GzDecoder::new((&mut self.file).take(self.length));
        let mut block = vec![0; 1 << 20];
        loop {
            match library.read(&mut block)? {
                0 => return Ok(()),
                n => target.write_all(&block[..n])?,
            }
        }
    }
}

/// The unpacked library of this program file. None: nothing is packed in it.
pub fn unpacked(own: &Path) -> io::Result<Option<PathBuf>> {
    let Some(mut packed) = Packed::find(own)? else { return Ok(None) };
    // Without a cache folder (or with a full disk) from memory.
    let cached = cache_folder().and_then(|folder| in_folder(&mut packed, &folder).ok());
    cached.map_or_else(|| from(&mut packed), Ok).map(Some)
}

pub fn in_memory(own: &Path) -> io::Result<Option<PathBuf>> {
    Packed::find(own)?.map(|mut packed| from(&mut packed)).transpose()
}

fn cache_folder() -> Option<PathBuf> {
    let absolute = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let cache = absolute("XDG_CACHE_HOME").or_else(|| Some(absolute("HOME")?.join(".cache")))?;
    Some(cache.join("exoimageviewer/program"))
}

fn in_folder(packed: &mut Packed, folder: &Path) -> io::Result<PathBuf> {
    let name = format!("{}-{:08x}.so", env!("CARGO_PKG_VERSION"), packed.checksum);
    let library = folder.join(&name);
    if library.metadata().is_ok_and(|data| data.is_file() && data.len() == u64::from(packed.size)) {
        return Ok(library);
    }
    std::fs::create_dir_all(folder)?;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    // Under another name first: a second start at the same moment must not see half a library.
    let part = folder.join(format!("{name}.{}", std::process::id()));
    let written = File::create(&part).and_then(|mut file| packed.write_to(&mut file));
    if let Err(err) = written.and_then(|()| std::fs::rename(&part, &library)) {
        let _ = std::fs::remove_file(&part);
        return Err(err);
    }
    // Those of earlier versions. (A program that still runs keeps its own.)
    for entry in std::fs::read_dir(folder)?.flatten() {
        if entry.path() != library && entry.path().extension().is_some_and(|ending| ending == "so") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(library)
}

/// A file that exists only in memory, until the program ends.
fn from(packed: &mut Packed) -> io::Result<PathBuf> {
    // SAFETY: a plain system call with a constant name; the new descriptor belongs to nobody else.
    let mut file = unsafe {
        match libc::memfd_create(c"exoimageviewer".as_ptr(), libc::MFD_CLOEXEC) {
            -1 => return Err(io::Error::last_os_error()),
            number => File::from_raw_fd(number),
        }
    };
    packed.write_to(&mut file)?;
    let path = PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()));
    // Stays open: the loader opens it by this path.
    std::mem::forget(file);
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_behind_the_program() {
        let folder = std::env::temp_dir().join(format!("exoimageviewer-packed-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let own = folder.join("program");
        std::fs::write(&own, b"only the starter, nothing behind it").unwrap();
        assert!(Packed::find(&own).unwrap().is_none());

        let library: Vec<u8> = (0..3_000_000_u32).map(|i| (i / 7) as u8).collect();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(&library).unwrap();
        let gzip = gzip.finish().unwrap();
        let pack = |gzip: &[u8]| {
            [b"starter".as_slice(), gzip, format!("{:016x}", gzip.len()).as_bytes(), MARK].concat()
        };
        std::fs::write(&own, pack(&gzip)).unwrap();
        let cache = folder.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("0.0.1-aaaaaaaa.so"), "old").unwrap();
        let first = in_folder(&mut Packed::find(&own).unwrap().unwrap(), &cache).unwrap();
        assert_eq!(std::fs::read(&first).unwrap(), library);
        // Only the new one is left, and the second start takes it as it is.
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
        let written = first.metadata().unwrap().modified().unwrap();
        let second = in_folder(&mut Packed::find(&own).unwrap().unwrap(), &cache).unwrap();
        assert_eq!((second.metadata().unwrap().modified().unwrap(), &second), (written, &first));
        assert_eq!(std::fs::read(in_memory(&own).unwrap().unwrap()).unwrap(), library);

        // Damaged on the way: noticed, and nothing is left behind.
        let mut damaged = gzip.clone();
        let middle = damaged.len() / 2;
        damaged[middle] ^= 0xff;
        std::fs::write(&own, pack(&damaged)).unwrap();
        std::fs::remove_file(&first).unwrap();
        assert!(in_folder(&mut Packed::find(&own).unwrap().unwrap(), &cache).is_err());
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
