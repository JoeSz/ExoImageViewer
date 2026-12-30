// Files of programs that paint in layers, only read: Photoshop (psd.rs), Krita and OpenRaster (zipped.rs), GIMP (gimp.rs). The first
// three hold the finished picture beside the layers; that of GIMP is put together here from the layers.

mod blend;
mod gimp;
pub mod psd;
mod zipped;

use std::io::{self, Read, Seek, SeekFrom};

use image::DynamicImage;

/// Pictures with more pixels than this are refused (400 MP = 1.6 GB as RGBA).
pub const MAX_PIXELS: u64 = 400_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Photoshop,
    Krita,
    OpenRaster,
    Gimp,
}

/// What is needed at most for `kind`.
pub const HEAD: usize = 512;

/// By the beginning of the file.
pub fn kind(head: &[u8]) -> Option<Kind> {
    if psd::is_psd(head) {
        Some(Kind::Photoshop)
    } else if head.starts_with(b"gimp xcf ") {
        Some(Kind::Gimp)
    } else {
        zipped::kind(head)
    }
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Unsupported,
    Damaged(String),
    TooLarge {
        width: u32,
        height: u32,
    },
    /// It was saved without the finished picture.
    OnlyLayers,
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Error {
        Error::Io(err)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(err) => err.fmt(f),
            Error::Unsupported => f.write_str("unsupported file format"),
            Error::Damaged(why) => f.write_str(why),
            Error::TooLarge { width, height } => write!(f, "{width} x {height} pixels"),
            Error::OnlyLayers => {
                f.write_str("this file holds only layers, it was saved without the finished picture")
            }
        }
    }
}

pub(crate) fn damaged(what: &str) -> Error {
    Error::Damaged(what.into())
}

pub struct Picture {
    pub image: DynamicImage,
    /// The colour profile (ICC) of these pixels.
    pub profile: Option<Vec<u8>>,
}

fn kind_of(file: &mut (impl Read + Seek)) -> Result<Kind, Error> {
    let mut head = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.by_ref().take(HEAD as u64).read_to_end(&mut head)?;
    file.seek(SeekFrom::Start(0))?;
    kind(&head).ok_or(Error::Unsupported)
}

/// Width and height, without reading the picture.
pub fn size(file: &mut (impl Read + Seek)) -> Result<(u32, u32), Error> {
    match kind_of(file)? {
        Kind::Photoshop => psd::size(file),
        Kind::Gimp => gimp::size(file),
        Kind::Krita | Kind::OpenRaster => zipped::size(file),
    }
}

pub fn read(file: &mut (impl Read + Seek)) -> Result<Picture, Error> {
    let kind = kind_of(file)?;
    // A damaged file is an error, not the end of the program.
    let work = std::panic::AssertUnwindSafe(|| match kind {
        Kind::Photoshop => psd::read(file),
        Kind::Gimp => gimp::read(file),
        Kind::Krita | Kind::OpenRaster => zipped::read(file),
    });
    std::panic::catch_unwind(work).unwrap_or_else(|_| Err(damaged("damaged file")))
}

fn fits(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(damaged("wrong size"));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Error::TooLarge { width, height });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// Files of the real programs: `LAYERED_SAMPLES=<folder> cargo test -p layered -- --ignored --nocapture`. With LAYERED_OUT=<folder>
    /// the pictures are written there.
    #[test]
    #[ignore]
    fn real_files() {
        fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                if path.is_dir() {
                    walk(&path, found);
                } else if ["psd", "psb", "kra", "ora", "xcf"].contains(&ending.as_str()) {
                    found.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(Path::new(&std::env::var("LAYERED_SAMPLES").unwrap()), &mut files);
        files.sort();
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let start = std::time::Instant::now();
            let result = super::read(&mut std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
            let ms = start.elapsed().as_millis();
            match result {
                Ok(picture) => {
                    let (image, profile) = (picture.image, picture.profile.map(|icc| icc.len()));
                    let (width, height) = (image.width(), image.height());
                    println!("{name}: {width} x {height} {:?} {profile:?} {ms} ms", image.color());
                    if let Ok(out) = std::env::var("LAYERED_OUT") {
                        image.save(Path::new(&out).join(format!("{name}.png"))).unwrap();
                    }
                }
                Err(err) => println!("{name}: ERROR {err}"),
            }
        }
    }
}
