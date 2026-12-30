// Loading one image file into memory, already turned the way the camera's EXIF orientation says.
// Runs on a background thread (never on the UI thread): it may take a while for big files.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

use super::anim::animated_webp;
use super::layers::{self, LayeredFile, LayeredKind};
use super::{heic, jxl, svg};
use crate::{colour, raw};

/// Images with more pixels than this are refused before decoding (400 MP = 1.6 GB as RGBA).
pub const MAX_PIXELS: u64 = 400_000_000;

/// The kinds of files the program reads: those of the image library, and some more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Known(ImageFormat),
    Svg,
    Jxl,
    /// Photos of phones and cameras: only read.
    Heic,
    Avif,
    /// Camera RAW files: only read, never written.
    Raw,
    /// Photoshop, Krita, OpenRaster, GIMP: only read.
    Layered(LayeredKind),
}

impl From<ImageFormat> for FileFormat {
    fn from(format: ImageFormat) -> FileFormat {
        FileFormat::Known(format)
    }
}

impl PartialEq<ImageFormat> for FileFormat {
    fn eq(&self, other: &ImageFormat) -> bool {
        *self == FileFormat::Known(*other)
    }
}

impl std::fmt::Display for FileFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileFormat::Known(format) => f.write_str(&format!("{format:?}").to_uppercase()),
            FileFormat::Svg => f.write_str("SVG"),
            FileFormat::Jxl => f.write_str("JPEG XL"),
            FileFormat::Heic => f.write_str("HEIC"),
            FileFormat::Avif => f.write_str("AVIF"),
            FileFormat::Raw => f.write_str("RAW"),
            FileFormat::Layered(LayeredKind::Photoshop) => f.write_str("PSD"),
            FileFormat::Layered(LayeredKind::Krita) => f.write_str("KRA"),
            FileFormat::Layered(LayeredKind::OpenRaster) => f.write_str("ORA"),
            FileFormat::Layered(LayeredKind::Gimp) => f.write_str("XCF"),
        }
    }
}

/// SVG, JPEG XL, HEIC, AVIF, camera RAW or a file with layers, by the content of the file (RAW: with the name); None: something for the image library.
pub fn special_format(path: &Path) -> io::Result<Option<FileFormat>> {
    let mut head = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(super::opened::open(path)?, 2048), &mut head)?;
    Ok(special_format_of(&head, path))
}

/// `head`: the first 2 KB.
fn special_format_of(head: &[u8], path: &Path) -> Option<FileFormat> {
    if jxl::is_jxl(head) {
        Some(FileFormat::Jxl)
    } else if let Some(kind) = layered::kind(head) {
        Some(FileFormat::Layered(kind))
    } else if let Some(format) = heic::kind(head) {
        Some(format)
    } else if svg::is_svg(head, path) {
        Some(FileFormat::Svg)
    } else if raw::is_raw(head, path) {
        Some(FileFormat::Raw)
    } else {
        None
    }
}

/// A decoded image plus what the viewer needs to know about its file.
pub struct LoadedImage {
    pub path: PathBuf,
    /// The pixels, already rotated / flipped according to the EXIF orientation.
    pub image: Arc<DynamicImage>,
    /// The drawing itself, for a sharp view at every zoom (SVG only).
    pub svg: Option<Arc<svg::SvgImage>>,
    pub format: FileFormat,
    /// The original EXIF orientation value (1..8, 1 = as stored); needed when saving.
    pub orientation: u8,
    pub file_size: u64,
    pub modified: SystemTime,
    /// The colour profile of the pixels, if they are not sRGB.
    pub colours: Option<colour::Profile>,
}

impl LoadedImage {
    /// Only the picture, in the usual colours (sRGB).
    pub fn into_image(self) -> DynamicImage {
        Arc::unwrap_or_clone(self.seen())
    }

    /// The same.
    pub fn seen(&self) -> Arc<DynamicImage> {
        match colour::to_srgb(&self.image, self.colours.as_ref()) {
            Some(image) => Arc::new(image),
            None => Arc::clone(&self.image),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("cannot read the file: {0}")]
    Io(#[from] io::Error),
    #[error("unsupported file format")]
    Unsupported,
    #[error("the image is damaged or cannot be decoded: {0}")]
    Decode(String),
    #[error("the image is too large ({width} x {height} pixels)")]
    TooLarge { width: u32, height: u32 },
    #[error("the drawing is too complex")]
    TooComplex,
    #[error("the plugin for this kind of file is not switched on")]
    NoPlugin,
}

/// Some decoders read files with "assert" here and there: a damaged file is then an error, not the end of the thread.
pub(super) fn careful<T>(format: &str, work: impl FnOnce() -> Result<T, LoadError>) -> Result<T, LoadError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(LoadError::Decode(format.into())))
}

/// What the header of an image file tells, without decoding the pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageHead {
    pub format: FileFormat,
    /// EXIF orientation (1..8).
    pub orientation: u8,
    /// The size as the image is seen (EXIF orientation applied).
    pub width: u32,
    pub height: u32,
}

pub fn read_head(path: &Path) -> Result<ImageHead, LoadError> {
    let special = special_format(path)?;
    if let Some(FileFormat::Raw) = special {
        let (width, height, orientation) = raw::head(path)?;
        return Ok(ImageHead { format: FileFormat::Raw, orientation, width, height });
    }
    if let Some(format) = special {
        let (width, height) = match format {
            FileFormat::Jxl => jxl::head(path).map(|(width, height, _)| (width, height))?,
            FileFormat::Heic | FileFormat::Avif => {
                heic::head(path).map(|(width, height, _)| (width, height))?
            }
            FileFormat::Layered(_) => layers::head(path)?,
            _ => svg::load(path)?.1.dimensions(),
        };
        return Ok(ImageHead { format, orientation: 1, width, height });
    }
    let mut reader = ImageReader::new(io::BufReader::new(super::opened::open(path)?));
    if let Ok(format) = ImageFormat::from_path(path) {
        reader.set_format(format);
    }
    let mut reader = reader.with_guessed_format()?;
    let format = reader.format().ok_or(LoadError::Unsupported)?;
    reader.no_limits();
    let mut decoder = reader.into_decoder().map_err(to_load_error)?;
    let (width, height) = decoder.dimensions();
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms).to_exif();
    let (width, height) = if orientation >= 5 { (height, width) } else { (width, height) };
    Ok(ImageHead { format: format.into(), orientation, width, height })
}

/// True for an animation or a file with several pages: `load_image` gives only the first picture of it.
pub fn more_pictures(path: &Path, format: impl Into<FileFormat>) -> bool {
    use image::codecs::{gif::GifDecoder, png::PngDecoder};
    use image::AnimationDecoder;
    let open = || super::opened::open(path).ok().map(io::BufReader::new);
    let format = match format.into() {
        FileFormat::Known(format) => format,
        FileFormat::Jxl => return jxl::head(path).is_ok_and(|(_, _, animated)| animated),
        FileFormat::Heic | FileFormat::Avif => return heic::head(path).is_ok_and(|(_, _, more)| more),
        FileFormat::Svg | FileFormat::Raw | FileFormat::Layered(_) => return false,
    };
    match format {
        ImageFormat::Gif => open()
            .and_then(|r| GifDecoder::new(r).ok())
            .is_some_and(|d| d.into_frames().take(2).filter(Result::is_ok).count() > 1),
        ImageFormat::Png => {
            open().and_then(|r| PngDecoder::new(r).ok()).is_some_and(|d| d.is_apng().unwrap_or(false))
        }
        ImageFormat::WebP => {
            // "RIFF" size "WEBP" "VP8X" size flags: bit 2 = animation
            let mut head = [0u8; 21];
            open().is_some_and(|mut r| io::Read::read_exact(&mut r, &mut head).is_ok())
                && &head[12..16] == b"VP8X"
                && head[20] & 0b10 != 0
        }
        ImageFormat::Tiff => super::opened::read(path)
            .ok()
            .and_then(|data| super::exif_write::Tiff::parse(&data))
            .is_some_and(|tiff| tiff.pages() > 1),
        _ => false,
    }
}

/// A file, or its content in the memory.
trait Source: io::BufRead + io::Seek {}
impl<T: io::BufRead + io::Seek> Source for T {}

pub fn load_image(path: &Path) -> Result<LoadedImage, LoadError> {
    let meta = fs::metadata(path)?;
    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    if let Some(format) = special_format(path)? {
        let mut colours = None;
        let (image, svg, orientation) = match format {
            FileFormat::Jxl => (jxl::load(path)?, None, 1),
            FileFormat::Heic | FileFormat::Avif => (heic::load(path)?, None, 1),
            FileFormat::Layered(_) => {
                let picture = layers::load(LayeredFile::Path(path))?;
                colours = own_colours(picture.profile, &picture.image);
                (picture.image, None, 1)
            }
            FileFormat::Raw => raw::load(path).map(|(image, orientation)| (image, None, orientation))?,
            _ => svg::load(path).map(|(svg, picture)| (DynamicImage::ImageRgba8(picture), Some(svg), 1))?,
        };
        let (path, image) = (path.to_path_buf(), Arc::new(image));
        let file_size = meta.len();
        return Ok(LoadedImage { path, image, svg, format, orientation, file_size, modified, colours });
    }

    // The format comes from the file content first, the extension only as a fallback (a .jpg may be a PNG).
    let source: Box<dyn Source> = match animated_webp(path) {
        Some(data) => Box::new(io::Cursor::new(data)),
        None => Box::new(io::BufReader::new(fs::File::open(path)?)),
    };
    let (image, format, orientation, colours) = decoded(source, path)?;
    Ok(LoadedImage {
        path: path.to_path_buf(),
        image: Arc::new(image),
        svg: None,
        format: format.into(),
        orientation,
        file_size: meta.len(),
        modified,
        colours,
    })
}

fn own_colours(icc: Option<Vec<u8>>, image: &DynamicImage) -> Option<colour::Profile> {
    icc.and_then(|icc| colour::own(icc, image.color().has_color()))
}

/// Of which file a picture is that was read somewhere else.
pub struct Origin {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

/// A picture whose file is in the memory only (it was encrypted). `name`: what the file would be called, for its ending. Nothing is
/// written anywhere.
pub fn load_data(data: Vec<u8>, name: &Path, origin: Origin) -> Result<LoadedImage, LoadError> {
    let format = special_format_of(&data[..data.len().min(2048)], name);
    let mut colours = None;
    let (image, svg, format, orientation) = match format {
        Some(format @ FileFormat::Jxl) => (jxl::load_data(&data)?, None, format, 1),
        Some(format @ (FileFormat::Heic | FileFormat::Avif)) => (heic::load_data(&data)?, None, format, 1),
        Some(format @ FileFormat::Layered(_)) => {
            let picture = layers::load(LayeredFile::Data(&data))?;
            colours = own_colours(picture.profile, &picture.image);
            (picture.image, None, format, 1)
        }
        Some(format @ FileFormat::Raw) => {
            raw::load_data(data, name).map(|(image, orientation)| (image, None, format, orientation))?
        }
        Some(format) => {
            let (svg, picture) = svg::load_data(data)?;
            (DynamicImage::ImageRgba8(picture), Some(svg), format, 1)
        }
        None => {
            let (image, format, orientation, own) = decoded(Box::new(io::Cursor::new(data)), name)?;
            colours = own;
            (image, None, format.into(), orientation)
        }
    };
    let Origin { path, size, modified } = origin;
    let image = Arc::new(image);
    Ok(LoadedImage { path, image, svg, format, orientation, file_size: size, modified, colours })
}

/// What the image library reads: the picture upright, its format, the EXIF orientation it had, and its colour profile.
type Decoded = (DynamicImage, ImageFormat, u8, Option<colour::Profile>);

fn decoded(source: Box<dyn Source>, name: &Path) -> Result<Decoded, LoadError> {
    let mut reader = ImageReader::new(source);
    if let Some(format) = crate::filetypes::usual_ending(name).and_then(ImageFormat::from_extension) {
        reader.set_format(format);
    }
    let mut reader = reader.with_guessed_format()?;
    let format = reader.format().ok_or(LoadError::Unsupported)?;
    // (The decoder below reads no profile that is larger than the picture itself, as in a small TIFF file.)
    let mut tiff_icc = None;
    if format == ImageFormat::Tiff {
        let mut source = reader.into_inner();
        source.rewind()?;
        if let Ok(mut decoder) = image::codecs::tiff::TiffDecoder::new(&mut source) {
            tiff_icc = decoder.icc_profile().ok().flatten();
        }
        source.rewind()?;
        reader = ImageReader::with_format(source, format);
    }
    // We do our own size check below; the library's default limit (512 MB) would refuse big photos.
    reader.no_limits();

    let mut decoder = reader.into_decoder().map_err(to_load_error)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(LoadError::TooLarge { width, height });
    }
    // A broken EXIF block is no reason to refuse the image: then it is shown as stored.
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);

    let icc = decoder.icc_profile().ok().flatten().or(tiff_icc);
    let adobe = icc.is_none() && decoder.exif_metadata().ok().flatten().is_some_and(says_adobe_rgb);

    // JPEG goes through zune-jpeg (SIMD): measured 2026-12-21 as fast as libjpeg-turbo (72 vs 87 ms, 24 MP).
    let mut image = DynamicImage::from_decoder(decoder).map_err(to_load_error)?;
    image.apply_orientation(orientation);
    let colours = if adobe { colour::adobe_rgb() } else { own_colours(icc, &image) };
    Ok((image, format, orientation.to_exif(), colours))
}

/// The colour profile of a JPEG whose picture somebody else decodes.
pub fn jpeg_colours(data: &[u8]) -> Option<colour::Profile> {
    let mut decoder = image::codecs::jpeg::JpegDecoder::new(io::Cursor::new(data)).ok()?;
    match decoder.icc_profile().ok().flatten() {
        Some(icc) => colour::own(icc, true),
        None => decoder
            .exif_metadata()
            .ok()
            .flatten()
            .filter(|exif| says_adobe_rgb(exif.clone()))
            .and_then(|_| colour::adobe_rgb()),
    }
}

/// Cameras that are set to Adobe RGB often put no profile into the file, only this sign into the EXIF data.
fn says_adobe_rgb(exif: Vec<u8>) -> bool {
    let exif = exif.strip_prefix(b"Exif\0\0").map(<[u8]>::to_vec).unwrap_or(exif);
    let Ok(exif) = exif::Reader::new().read_raw(exif) else { return false };
    let sign = exif.get_field(exif::Tag::InteroperabilityIndex, exif::In::PRIMARY);
    matches!(sign.map(|field| &field.value), Some(exif::Value::Ascii(text)) if text.first().is_some_and(|t| t.starts_with(b"R03")))
}

pub(super) fn to_load_error(err: image::ImageError) -> LoadError {
    match err {
        image::ImageError::Unsupported(_) => LoadError::Unsupported,
        // The file was opened fine, so a read error here means a cut-off file (unexpected end), not a disk problem.
        image::ImageError::IoError(err) => LoadError::Decode(err.to_string()),
        other => LoadError::Decode(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, write_image, write_jpeg_with_orientation};

    /// True if the pixel is clearly red (JPEG is lossy, so no exact compare).
    fn is_red(img: &DynamicImage, x: u32, y: u32) -> bool {
        let p = img.to_rgb8().get_pixel(x, y).0;
        p[0] > 200 && p[1] < 80 && p[2] < 80
    }

    #[test]
    fn a_file_in_the_memory_gives_the_same() {
        let dir = temp_dir("load-data");
        write_jpeg_with_orientation(&dir.join("a.jpg"), 60, 40, 6);
        write_image(&dir.join("b.png"), 50, 30);
        std::fs::write(
            dir.join("c.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#,
        )
        .unwrap();
        for name in ["a.jpg", "b.png", "c.svg"] {
            let path = dir.join(name);
            let file = load_image(&path).unwrap();
            let origin = Origin { path: dir.join("other.age"), size: 7, modified: SystemTime::UNIX_EPOCH };
            let data = load_data(std::fs::read(&path).unwrap(), Path::new(name), origin).unwrap();
            assert_eq!(data.image.to_rgba8(), file.image.to_rgba8(), "{name}");
            assert_eq!((data.format, data.orientation), (file.format, file.orientation), "{name}");
            assert_eq!(
                (data.path, data.file_size, data.svg.is_some()),
                (dir.join("other.age"), 7, name == "c.svg")
            );
        }
        let origin = Origin { path: "x".into(), size: 0, modified: SystemTime::UNIX_EPOCH };
        assert!(load_data(b"no picture".to_vec(), Path::new("x.jpg"), origin).is_err());
    }

    #[test]
    fn colours_of_the_file() {
        use img_parts::ImageICC;
        let dir = temp_dir("colours");
        let adobe = colour::adobe_rgb().unwrap();
        for name in ["a.jpg", "b.png", "c.webp"] {
            let path = dir.join(name);
            let plain = image::RgbImage::from_pixel(64, 64, image::Rgb([144, 255, 60]));
            if name == "c.webp" {
                plain.save_with_format(&path, ImageFormat::WebP).unwrap();
            } else {
                plain.save(&path).unwrap();
            }
            assert!(load_image(&path).unwrap().colours.is_none());
            let data = img_parts::Bytes::from(fs::read(&path).unwrap());
            let mut file = img_parts::DynImage::from_bytes(data).unwrap().unwrap();
            file.set_icc_profile(Some(img_parts::Bytes::from(adobe.to_vec())));
            file.encoder().write_to(fs::File::create(&path).unwrap()).unwrap();
            let loaded = load_image(&path).unwrap();
            assert_eq!(loaded.colours.as_ref(), Some(&adobe), "{name}");
            // The pixels are as in the file, but what is seen is sRGB; in a small picture, too.
            let near = |p: &[u8], want: [u8; 3]| p.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 6);
            assert!(near(&loaded.image.as_bytes()[..3], [144, 255, 60]));
            let small = crate::small::small_picture(&path, 128).unwrap();
            assert!(near(&small.get_pixel(9, 9).0[..3], [0, 255, 0]), "{name} {:?}", small.get_pixel(9, 9));
            assert!(near(&loaded.into_image().as_bytes()[..3], [0, 255, 0]), "{name}");
        }
        // Only the sign of a camera: IFD0 with the EXIF part, that one with the interoperability part.
        let mut exif = b"II*\0\x08\0\0\0".to_vec();
        for (tag, kind, count, value) in
            [(0x8769u16, 4u16, 1u32, 26u32), (0xA005, 4, 1, 44), (1, 2, 4, 0x0033_3052)]
        {
            exif.extend(1u16.to_le_bytes());
            exif.extend(tag.to_le_bytes());
            exif.extend(kind.to_le_bytes());
            exif.extend(count.to_le_bytes());
            exif.extend(value.to_le_bytes());
            exif.extend([0; 4]);
        }
        assert!(says_adobe_rgb(exif.clone()));
        let sign = exif.len() - 6;
        exif[sign] = b'9';
        assert!(!says_adobe_rgb(exif));
    }

    #[test]
    fn load_orientation_1_unchanged() {
        let dir = temp_dir("orient1");
        let path = dir.join("o1.jpg");
        write_jpeg_with_orientation(&path, 64, 48, 1);
        let loaded = load_image(&path).unwrap();
        assert_eq!((loaded.image.width(), loaded.image.height()), (64, 48));
        assert_eq!(loaded.orientation, 1);
        assert_eq!(loaded.format, ImageFormat::Jpeg);
        assert!(is_red(&loaded.image, 4, 4));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_orientation_6_is_rotated() {
        let dir = temp_dir("orient6");
        let path = dir.join("o6.jpg");
        write_jpeg_with_orientation(&path, 64, 48, 6);
        let loaded = load_image(&path).unwrap();
        // 6 = turn 90 degrees clockwise: 64x48 becomes 48x64, the red top-left corner goes top-right.
        assert_eq!((loaded.image.width(), loaded.image.height()), (48, 64));
        assert_eq!(loaded.orientation, 6);
        assert!(is_red(&loaded.image, 44, 4));
        assert!(!is_red(&loaded.image, 4, 4));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_orientation_8_is_rotated() {
        let dir = temp_dir("orient8");
        let path = dir.join("o8.jpg");
        write_jpeg_with_orientation(&path, 64, 48, 8);
        let loaded = load_image(&path).unwrap();
        // 8 = turn 90 degrees counter-clockwise: the red corner goes bottom-left.
        assert_eq!((loaded.image.width(), loaded.image.height()), (48, 64));
        assert_eq!(loaded.orientation, 8);
        assert!(is_red(&loaded.image, 4, 60));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_png_and_webp() {
        let dir = temp_dir("png-webp");
        for name in ["a.png", "a.webp"] {
            let path = dir.join(name);
            write_image(&path, 40, 30);
            let loaded = load_image(&path).unwrap();
            assert_eq!((loaded.image.width(), loaded.image.height()), (40, 30));
            assert_eq!(loaded.orientation, 1);
            assert!(is_red(&loaded.image, 2, 2));
            assert!(loaded.file_size > 0);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_zero_bytes_is_error() {
        let dir = temp_dir("zero");
        let path = dir.join("empty.jpg");
        fs::write(&path, b"").unwrap();
        let result = load_image(&path);
        assert!(
            matches!(result, Err(LoadError::Decode(_)) | Err(LoadError::Unsupported)),
            "got {:?}",
            result.err()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_garbage_is_error() {
        let dir = temp_dir("garbage");
        let path = dir.join("garbage.png");
        fs::write(&path, b"this is not a png at all, just some text").unwrap();
        let result = load_image(&path);
        assert!(
            matches!(result, Err(LoadError::Decode(_)) | Err(LoadError::Unsupported)),
            "got {:?}",
            result.err()
        );
        // Not an image at all, with a text extension.
        let txt = dir.join("notes.txt");
        fs::write(&txt, b"hello").unwrap();
        assert!(matches!(load_image(&txt), Err(LoadError::Unsupported)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn load_missing_file_is_io_error() {
        let result = load_image(Path::new("/nonexistent/exoimageviewer/none.png"));
        assert!(matches!(result, Err(LoadError::Io(_))));
    }

    #[test]
    fn load_path_with_spaces_and_accents() {
        let dir = temp_dir("accents");
        let path = dir.join("ékezet és szóköz.png");
        write_image(&path, 20, 20);
        assert!(load_image(&path).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
}
