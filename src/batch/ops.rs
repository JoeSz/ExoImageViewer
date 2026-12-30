// The operations of a batch run on one file (round 2, task 20): first the orientation, then the steps in the user's order
// (steps.rs), at the end the format and the metadata. What can be done without touching the pixels is done so: a file
// nothing happens to is copied byte by byte, a JPEG that is only turned is turned without loss.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU8;
use std::sync::Arc;

use image::ImageFormat;
use serde::{Deserialize, Serialize};

use super::list::{read_facts, FileFacts};
use super::naming::{plan_names, PlannedName, TargetDir};
use super::place::same_place;
use super::steps::{run_steps, MoreOps, StepKind};
use super::BatchSettings;
use crate::edit::{EditOp, Enhance, OverlayError, Watermark};
use crate::image_io::meta_edit::Edited;
use crate::image_io::{
    copy_atomic, edit_metadata, encode_with_metadata, format_for_path, jpeg_extras, load_image,
    more_pictures, read_head, read_metadata, set_dpi, special_format, transform_jpeg, write_atomic, Clean,
    FileFormat, JpegExtras, LoadError, MetaEdit, MetaError, SaveError, SaveOptions,
};
use crate::settings::PngLevel;

/// The quick rotations and flips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turn {
    #[default]
    None,
    /// Clockwise.
    Right,
    Half,
    Left,
    FlipH,
    FlipV,
}

impl Turn {
    pub fn op(self) -> Option<EditOp> {
        match self {
            Turn::None => None,
            Turn::Right => Some(EditOp::Rotate90),
            Turn::Half => Some(EditOp::Rotate180),
            Turn::Left => Some(EditOp::Rotate270),
            Turn::FlipH => Some(EditOp::FlipH),
            Turn::FlipV => Some(EditOp::FlipV),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResizeSpec {
    /// Pixels; 0 = follows from the other side.
    pub width: u32,
    pub height: u32,
    /// Percent instead of pixels.
    pub percent: Option<f32>,
    /// Width and height are then a box the image has to fit into.
    pub keep_aspect: bool,
    pub only_shrink: bool,
}

impl Default for ResizeSpec {
    fn default() -> Self {
        ResizeSpec { width: 1920, height: 1920, percent: None, keep_aspect: true, only_shrink: true }
    }
}

impl ResizeSpec {
    /// The new size of a `w` x `h` image.
    pub fn target(&self, w: u32, h: u32) -> (u32, u32) {
        let (fw, fh) = (f64::from(w.max(1)), f64::from(h.max(1)));
        let (mut sx, mut sy) = match self.percent {
            Some(percent) => (f64::from(percent) / 100.0, f64::from(percent) / 100.0),
            None => {
                let sx = (self.width > 0).then(|| f64::from(self.width) / fw);
                let sy = (self.height > 0).then(|| f64::from(self.height) / fh);
                if self.keep_aspect {
                    let scale = match (sx, sy) {
                        (Some(x), Some(y)) => x.min(y),
                        (one, other) => one.or(other).unwrap_or(1.0),
                    };
                    (scale, scale)
                } else {
                    (sx.unwrap_or(1.0), sy.unwrap_or(1.0))
                }
            }
        };
        if self.only_shrink {
            sx = sx.min(1.0);
            sy = sy.min(1.0);
        }
        (((fw * sx).round() as u32).max(1), ((fh * sy).round() as u32).max(1))
    }
}

/// The formats a batch run can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum OutFormat {
    #[value(alias = "jpeg")]
    Jpg,
    Png,
    Webp,
    Bmp,
    #[value(alias = "tif")]
    Tiff,
}

impl OutFormat {
    pub fn ext(self) -> &'static str {
        match self {
            OutFormat::Jpg => "jpg",
            OutFormat::Png => "png",
            OutFormat::Webp => "webp",
            OutFormat::Bmp => "bmp",
            OutFormat::Tiff => "tiff",
        }
    }

    pub fn format(self) -> ImageFormat {
        match self {
            OutFormat::Jpg => ImageFormat::Jpeg,
            OutFormat::Png => ImageFormat::Png,
            OutFormat::Webp => ImageFormat::WebP,
            OutFormat::Bmp => ImageFormat::Bmp,
            OutFormat::Tiff => ImageFormat::Tiff,
        }
    }
}

/// What happens with the EXIF data and the like (task 21).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExifSpec {
    pub clean: Clean,
    /// "" = stays as it is. Set after cleaning, so "remove everything, then my copyright" works.
    pub artist: String,
    pub copyright: String,
    /// The new file's modification time = when the photo was taken.
    pub file_time_from_exif: bool,
}

impl ExifSpec {
    /// None: the data stay as they are.
    fn edit(&self) -> Option<MetaEdit<'_>> {
        let (artist, copyright) = (self.artist.trim(), self.copyright.trim());
        let edit = MetaEdit {
            clean: self.clean,
            artist: (!artist.is_empty()).then_some(artist),
            copyright: (!copyright.is_empty()).then_some(copyright),
        };
        (edit.clean != Clean::Keep || edit.artist.is_some() || edit.copyright.is_some()).then_some(edit)
    }
}

/// The switches of the batch window; kept in the settings file for the next run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BatchOps {
    /// Turn the pixels as the EXIF orientation says (and set it to 1).
    pub fix_orientation: bool,
    pub turn: Turn,
    pub do_resize: bool,
    /// "Improve image" with `enhance`.
    pub do_enhance: bool,
    /// The watermark saved in the text / watermark panel.
    pub do_watermark: bool,
    /// None: the format stays.
    pub convert: Option<OutFormat>,
    /// JPEG and lossy WebP.
    pub quality: u8,
    pub png_compression: PngLevel,
    pub webp_lossless: bool,
    /// None: "exo-batch" next to each source.
    pub folder: Option<PathBuf>,
    /// Replace the originals instead of writing into a folder.
    pub overwrite_originals: bool,
    /// Successful originals go to the trash (only with a folder).
    pub trash_originals: bool,
    /// Dots per inch noted in the new file; None: stays.
    pub dpi: Option<u16>,
    /// All steps in the order they run in, also those that are off.
    pub order: Vec<StepKind>,
    pub resize: ResizeSpec,
    pub exif: ExifSpec,
    pub enhance: Enhance,
    pub more: MoreOps,
}

impl Default for BatchOps {
    fn default() -> Self {
        BatchOps {
            fix_orientation: false,
            turn: Turn::None,
            do_resize: false,
            do_enhance: false,
            do_watermark: false,
            convert: None,
            quality: 90,
            png_compression: PngLevel::Default,
            webp_lossless: false,
            folder: None,
            overwrite_originals: false,
            trash_originals: false,
            dpi: None,
            order: StepKind::ALL.to_vec(),
            resize: ResizeSpec::default(),
            exif: ExifSpec::default(),
            enhance: Enhance::default(),
            more: MoreOps::default(),
        }
    }
}

impl BatchOps {
    /// The finished file with the wanted metadata; None: they stay as they are.
    fn retagged(&self, data: &[u8]) -> Result<Option<Edited>, MetaError> {
        let edited = self.exif.edit().map(|edit| edit_metadata(data, &edit)).transpose()?;
        let Some(dpi) = self.dpi else { return Ok(edited) };
        let extras_dropped = edited.as_ref().is_some_and(|e| e.extras_dropped);
        let data = set_dpi(edited.as_ref().map_or(data, |e| &e.data), dpi)?;
        Ok(Some(Edited { data, extras_dropped }))
    }
}

/// Everything one run needs.
#[derive(Debug, Clone)]
pub struct BatchOptions {
    pub ops: BatchOps,
    /// Used when `ops.do_watermark` is on.
    pub watermark: Option<Watermark>,
    /// Colour of transparent areas saved as JPEG.
    pub background: [u8; 3],
}

/// The new names for the list with these settings (preview and run use the same plan).
pub fn plan(
    files: &[PathBuf],
    facts: &HashMap<PathBuf, FileFacts>,
    settings: &BatchSettings,
) -> Vec<PlannedName> {
    let ops = &settings.ops;
    let dir = match &ops.folder {
        _ if ops.overwrite_originals => TargetDir::InPlace,
        Some(folder) => TargetDir::Folder(folder),
        None => TargetDir::ExoBatch,
    };
    let ext = ops.convert.map(OutFormat::ext);
    plan_names(files, facts, &settings.names, dir, ext, &|w, h| ops.size_after(w, h))
}

#[derive(Debug, thiserror::Error)]
pub enum BatchError {
    #[error("{0}")]
    Load(#[from] LoadError),
    #[error("{0}")]
    Save(#[from] SaveError),
    #[error("watermark: {0:?}")]
    Watermark(OverlayError),
    #[error("{0}")]
    Meta(#[from] MetaError),
    #[error("no watermark is saved")]
    NoWatermark,
    #[error("a file with this name already exists")]
    Exists,
    #[error("the original would be overwritten")]
    WouldOverwriteOriginal,
    #[error("it holds an animation or several pages, of which only the first would be left")]
    MorePictures,
}

/// How the new file was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// Nothing to do in place: the file stayed as it was.
    Unchanged,
    /// Byte by byte (or renamed in place).
    Copied,
    /// Only the metadata were changed, the pixels are the same.
    Retagged,
    /// A JPEG turned without loss.
    Lossless,
    Encoded,
    /// A JPEG that was only to be turned, but libjpeg-turbo could not do it without loss (odd image size):
    /// compressed again. The report says so.
    Recompressed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileOutcome {
    pub made: Made,
    /// The original is another file now and should go to the trash (replaced in place by a file with a new name).
    pub original_left: bool,
    pub notes: Notes,
}

/// What the report should tell about a file that worked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Notes {
    /// Something hidden in the file was removed as a whole, because a position was in it.
    pub extras_dropped: bool,
    /// A video or second picture hidden in a JPEG (motion photo, HDR) could not be taken over.
    pub extras_lost: bool,
    /// Only the first picture of an animation or of several pages was taken over (the original stays).
    pub first_only: bool,
    /// The file's time could not be set.
    pub time_failed: bool,
}

/// Makes `target` out of `src`. `may_replace`: an existing `target` may be overwritten. The original itself is only
/// replaced when the options say "overwrite the originals".
pub fn process_one(
    src: &Path,
    target: &Path,
    opts: &BatchOptions,
    may_replace: bool,
) -> Result<FileOutcome, BatchError> {
    let ops = &opts.ops;
    let in_place = ops.overwrite_originals;
    let same = same_place(src, target);
    if same && !in_place {
        return Err(BatchError::WouldOverwriteOriginal);
    }
    if !same && !may_replace && target.exists() {
        return Err(BatchError::Exists);
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(SaveError::Io)?;
    }
    // Read before writing: in place the source is replaced.
    let taken = if ops.exif.file_time_from_exif { read_facts(src).exif_date } else { None };
    let mut notes = Notes::default();
    let made = write_result(src, &Target { path: target, free: !same && !may_replace }, opts, &mut notes)?;
    notes.time_failed = taken.is_some_and(|taken| set_file_time(target, taken).is_none());
    // A plain rename in place moved the file: nothing is left. Otherwise the old file is still there.
    let original_left = in_place && !same && made != Made::Copied;
    Ok(FileOutcome { made, original_left, notes })
}

/// The camera's clock is taken as local time.
fn set_file_time(path: &Path, taken: chrono::NaiveDateTime) -> Option<()> {
    use chrono::TimeZone;
    let time = chrono::Local.from_local_datetime(&taken).earliest()?;
    let file = std::fs::File::options().write(true).open(path).ok()?;
    file.set_modified(time.into()).ok()
}

/// The file to be written.
struct Target<'a> {
    path: &'a Path,
    /// There must not be one yet.
    free: bool,
}

impl Target<'_> {
    /// Runs `write`, which puts the finished file in its place. The name is taken by an empty file first: only one can
    /// create it, whatever happened since the names were planned.
    fn fill<T>(&self, write: impl FnOnce() -> Result<T, SaveError>) -> Result<T, BatchError> {
        if self.free {
            let new = std::fs::File::options().write(true).create_new(true).open(self.path);
            new.map_err(|err| match err.kind() {
                std::io::ErrorKind::AlreadyExists => BatchError::Exists,
                _ => SaveError::Io(err).into(),
            })?;
        }
        let result = write();
        if result.is_err() && self.free {
            let _ = std::fs::remove_file(self.path);
        }
        Ok(result?)
    }

    /// Changes the metadata of the finished file (if wanted) and writes it.
    fn write(&self, data: Vec<u8>, ops: &BatchOps, notes: &mut Notes) -> Result<(), BatchError> {
        let data = match ops.retagged(&data)? {
            Some(edited) => {
                notes.extras_dropped = edited.extras_dropped;
                edited.data
            }
            None => data,
        };
        self.fill(|| write_atomic(self.path, &data))
    }
}

fn write_result(
    src: &Path,
    target: &Target,
    opts: &BatchOptions,
    notes: &mut Notes,
) -> Result<Made, BatchError> {
    let ops = &opts.ops;
    // The pixels stay: only the metadata may change.
    let mut unchanged = || -> Result<Made, BatchError> {
        if ops.exif.edit().is_some() || ops.dpi.is_some() {
            // Many RAW files look like a TIFF file, but they are never changed.
            if matches!(special_format(src), Ok(Some(FileFormat::Raw))) {
                return Err(SaveError::Unsupported.into());
            }
            let data = std::fs::read(src).map_err(LoadError::Io)?;
            if let Some(edited) = ops.retagged(&data)?.filter(|edited| edited.data != data) {
                notes.extras_dropped = edited.extras_dropped;
                target.fill(|| write_atomic(target.path, &edited.data))?;
                return Ok(Made::Retagged);
            }
        }
        if ops.overwrite_originals {
            if src == target.path {
                return Ok(Made::Unchanged);
            }
            target.fill(|| Ok(std::fs::rename(src, target.path)?))?;
        } else {
            target.fill(|| copy_atomic(src, target.path))?;
        }
        Ok(Made::Copied)
    };
    if !ops.fix_orientation && ops.convert.is_none() && ops.steps().is_empty() {
        return unchanged();
    }

    let head = read_head(src)?;
    let turn = ops.turn.op();
    let convert = ops.convert.is_some_and(|f| head.format != f.format());
    let upright = ops.fix_orientation && head.orientation != 1;
    // A step may find nothing to do ("only make smaller" on a small image, no edge to cut off): then there is no
    // reason to compress the image again.
    let mut finished = None;
    if ops.may_change(head.width, head.height)? || convert {
        let (img, changed) = run_steps(Arc::unwrap_or_clone(load_image(src)?.image), opts)?;
        finished = (changed || convert).then_some(img);
    }
    let new_pixels = finished.is_some();
    if !new_pixels && !upright && turn.is_none() {
        return unchanged();
    }

    let format = match ops.convert {
        Some(format) => format.format(),
        None => format_for_path(target.path).ok_or(SaveError::Unsupported)?,
    };
    let only_turned_jpeg = !new_pixels && head.format == ImageFormat::Jpeg && format == ImageFormat::Jpeg;
    if only_turned_jpeg {
        let data = std::fs::read(src).map_err(LoadError::Io)?;
        let turns: Vec<EditOp> = turn.iter().cloned().collect();
        if let Ok(out) = transform_jpeg(&data, head.orientation, &turns) {
            // A video behind the image is taken over, a second picture (HDR) cannot be turned with it.
            notes.extras_lost = jpeg_extras(&data) == JpegExtras::Other;
            target.write(out, ops, notes)?;
            return Ok(Made::Lossless);
        }
    }

    if more_pictures(src, head.format) {
        if ops.overwrite_originals {
            return Err(BatchError::MorePictures);
        }
        notes.first_only = true;
    }
    if head.format == ImageFormat::Jpeg {
        let data = std::fs::read(src).map_err(LoadError::Io)?;
        notes.extras_lost = jpeg_extras(&data) != JpegExtras::None;
    }
    let mut meta = read_metadata(src);
    let img = match finished {
        Some(img) => img,
        // (The pixels as they are in the file: their colour profile goes with them.)
        None => {
            let loaded = load_image(src)?;
            if let Some(own) = &loaded.colours {
                meta.icc = Some(own.to_vec());
            }
            run_steps(Arc::unwrap_or_clone(loaded.image), opts)?.0
        }
    };
    let save = SaveOptions {
        format,
        jpeg_quality: ops.quality,
        png_compression: ops.png_compression,
        webp_lossless: ops.webp_lossless,
        webp_quality: f32::from(ops.quality),
        background: opts.background,
    };
    target.write(encode_with_metadata(&img, &meta, &save, &AtomicU8::new(0))?, ops, notes)?;
    Ok(if only_turned_jpeg { Made::Recompressed } else { Made::Encoded })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Placement, WatermarkSource};
    use crate::info::gps_position;
    use crate::test_fixtures::camera_file;
    use crate::test_fixtures::{temp_dir, write_image, write_jpeg_with_orientation};

    fn options(ops: BatchOps) -> BatchOptions {
        BatchOptions { ops, watermark: None, background: [255, 255, 255] }
    }

    #[test]
    fn resize_sizes() {
        let spec = |width, height, percent, keep_aspect, only_shrink| ResizeSpec {
            width,
            height,
            percent,
            keep_aspect,
            only_shrink,
        };
        assert_eq!(spec(1000, 0, None, true, true).target(500, 300), (500, 300));
        assert_eq!(spec(1000, 0, None, true, false).target(500, 300), (1000, 600));
        assert_eq!(spec(0, 100, None, true, true).target(400, 200), (200, 100));
        // A box: portrait and landscape both fit into it.
        assert_eq!(spec(1920, 1920, None, true, true).target(6000, 4000), (1920, 1280));
        assert_eq!(spec(1920, 1920, None, true, true).target(4000, 6000), (1280, 1920));
        assert_eq!(spec(100, 100, None, false, true).target(400, 50), (100, 50));
        assert_eq!(spec(0, 0, Some(50.0), true, true).target(400, 201), (200, 101));
        assert_eq!(spec(0, 0, None, true, true).target(400, 200), (400, 200));
    }

    #[test]
    fn resize_only_shrink_keeps_the_file() {
        let dir = temp_dir("batch-only-shrink");
        let (src, out) = (dir.join("a.jpg"), dir.join("out/a.jpg"));
        write_image(&src, 500, 300);
        let resize = ResizeSpec { width: 1000, height: 0, ..ResizeSpec::default() };
        let opts = options(BatchOps { do_resize: true, resize, ..BatchOps::default() });
        let done = process_one(&src, &out, &opts, false).unwrap();
        assert_eq!(done.made, Made::Copied);
        assert_eq!(std::fs::read(&src).unwrap(), std::fs::read(&out).unwrap());
    }

    #[test]
    fn batch_lossless_rotate_jpeg() {
        let dir = temp_dir("batch-lossless");
        let (src, out) = (dir.join("a.jpg"), dir.join("out/a.jpg"));
        write_image(&src, 64, 48);
        let opts = options(BatchOps { turn: Turn::Right, ..BatchOps::default() });
        assert_eq!(process_one(&src, &out, &opts, false).unwrap().made, Made::Lossless);
        let expected = transform_jpeg(&std::fs::read(&src).unwrap(), 1, &[EditOp::Rotate90]).unwrap();
        assert_eq!(image::open(&out).unwrap(), image::load_from_memory(&expected).unwrap());
    }

    #[test]
    fn odd_jpeg_is_reported_as_recompressed() {
        let dir = temp_dir("batch-odd-jpeg");
        let (src, out) = (dir.join("a.jpg"), dir.join("out/a.jpg"));
        write_image(&src, 61, 43);
        let opts = options(BatchOps { turn: Turn::Right, ..BatchOps::default() });
        assert_eq!(process_one(&src, &out, &opts, false).unwrap().made, Made::Recompressed);
        assert_eq!(image::image_dimensions(&out).unwrap(), (43, 61));
    }

    #[test]
    fn watermark_on_oriented_image() {
        let dir = temp_dir("batch-watermark-oriented");
        let (src, out, logo) = (dir.join("a.jpg"), dir.join("out/a.jpg"), dir.join("logo.png"));
        // Stored 80 x 48, seen 48 x 80 (orientation 6).
        write_jpeg_with_orientation(&src, 80, 48, 6);
        image::RgbImage::from_pixel(10, 10, image::Rgb([0, 255, 0])).save(&logo).unwrap();
        let mut opts = options(BatchOps { do_watermark: true, quality: 100, ..BatchOps::default() });
        assert!(matches!(process_one(&src, &out, &opts, false), Err(BatchError::NoWatermark)));
        opts.watermark = Some(Watermark {
            placement: Placement::BottomRight,
            margin_px: 0,
            width_percent: 50.0,
            opacity: 1.0,
            source: WatermarkSource::Image(logo),
        });
        process_one(&src, &out, &opts, false).unwrap();
        let img = load_image(&out).unwrap();
        assert_eq!((img.image.width(), img.image.height(), img.orientation), (48, 80, 1));
        let rgb = img.image.to_rgb8();
        let green = |x, y| {
            let p = rgb.get_pixel(x, y).0;
            p[1] > 180 && p[0] < 90 && p[2] < 90
        };
        assert!(green(44, 76), "bottom right corner of the seen image: {:?}", rgb.get_pixel(44, 76));
        assert!(!green(4, 76) && !green(44, 4));
    }

    #[test]
    fn convert_and_formats_that_cannot_be_written() {
        let dir = temp_dir("batch-convert");
        let (src, out) = (dir.join("a.png"), dir.join("out/a.jpg"));
        write_image(&src, 20, 10);
        let opts = options(BatchOps { convert: Some(OutFormat::Jpg), ..BatchOps::default() });
        assert_eq!(process_one(&src, &out, &opts, false).unwrap().made, Made::Encoded);
        assert_eq!(read_head(&out).unwrap().format, ImageFormat::Jpeg);
        // A GIF can be copied, but not written after a change.
        let gif = dir.join("a.gif");
        write_image(&gif, 20, 10);
        let turn = options(BatchOps { turn: Turn::Half, ..BatchOps::default() });
        let result = process_one(&gif, &dir.join("out/a.gif"), &turn, false);
        assert!(matches!(result, Err(BatchError::Save(SaveError::Unsupported))));
        let copy = options(BatchOps::default());
        assert_eq!(process_one(&gif, &dir.join("out/a.gif"), &copy, false).unwrap().made, Made::Copied);
    }

    #[test]
    fn overwrite_originals_requires_flag() {
        let dir = temp_dir("batch-overwrite-flag");
        let src = dir.join("a.png");
        write_image(&src, 40, 20);
        let before = std::fs::read(&src).unwrap();
        let mut opts = options(BatchOps { turn: Turn::Right, ..BatchOps::default() });
        // Even with "may replace", and with the path written in another way.
        for target in [src.clone(), dir.join(".").join("a.png")] {
            let result = process_one(&src, &target, &opts, true);
            assert!(matches!(result, Err(BatchError::WouldOverwriteOriginal)));
        }
        assert_eq!(std::fs::read(&src).unwrap(), before);
        // An existing other file only when allowed.
        let other = dir.join("b.png");
        write_image(&other, 5, 5);
        assert!(matches!(process_one(&src, &other, &opts, false), Err(BatchError::Exists)));
        assert_eq!(image::image_dimensions(&other).unwrap(), (5, 5));

        opts.ops.overwrite_originals = true;
        let done = process_one(&src, &src, &opts, false).unwrap();
        assert!(!done.original_left);
        assert_eq!(image::image_dimensions(&src).unwrap(), (20, 40));
    }

    #[test]
    fn in_place_rename_and_convert() {
        let dir = temp_dir("batch-in-place");
        let src = dir.join("a.png");
        write_image(&src, 8, 8);
        let mut opts = options(BatchOps { overwrite_originals: true, ..BatchOps::default() });
        // Only a new name: the file is moved.
        let renamed = dir.join("b.png");
        let done = process_one(&src, &renamed, &opts, false).unwrap();
        assert_eq!((done.made, done.original_left), (Made::Copied, false));
        assert!(!src.exists() && renamed.exists());
        // A new format: the old file is still there, the run puts it into the trash.
        opts.ops.convert = Some(OutFormat::Jpg);
        let done = process_one(&renamed, &dir.join("b.jpg"), &opts, false).unwrap();
        assert_eq!((done.made, done.original_left), (Made::Encoded, true));
        assert!(renamed.exists());
    }

    #[test]
    fn a_file_that_appeared_meanwhile_is_kept() {
        let dir = temp_dir("batch-appeared");
        let (src, out) = (dir.join("a.png"), dir.join("out.png"));
        write_image(&src, 9, 9);
        write_image(&out, 5, 5);
        // As if it had come after the first look: straight to the writing.
        let target = Target { path: &out, free: true };
        for ops in [BatchOps::default(), BatchOps { turn: Turn::Half, ..BatchOps::default() }] {
            let result = write_result(&src, &target, &options(ops), &mut Notes::default());
            assert!(matches!(result, Err(BatchError::Exists)));
        }
        assert_eq!(image::image_dimensions(&out).unwrap(), (5, 5));
        // A failure leaves no empty file behind.
        let gone = dir.join("new.png");
        let result = Target { path: &gone, free: true }.fill(|| Err::<(), _>(SaveError::Unsupported));
        assert!(result.is_err() && !gone.exists());
    }

    #[test]
    fn animations_are_not_cut_in_place() {
        let dir = temp_dir("batch-animation");
        let gif = dir.join("a.gif");
        let frame = |v| image::Frame::new(image::RgbaImage::from_pixel(12, 8, image::Rgba([v, 0, 0, 255])));
        let mut encoder = image::codecs::gif::GifEncoder::new(std::fs::File::create(&gif).unwrap());
        encoder.encode_frames([frame(10), frame(200)]).unwrap();
        drop(encoder);
        assert!(more_pictures(&gif, ImageFormat::Gif));
        let mut opts = options(BatchOps { convert: Some(OutFormat::Png), ..BatchOps::default() });
        let done = process_one(&gif, &dir.join("out/a.png"), &opts, false).unwrap();
        assert!(done.notes.first_only);
        opts.ops.overwrite_originals = true;
        let result = process_one(&gif, &dir.join("a.png"), &opts, false);
        assert!(matches!(result, Err(BatchError::MorePictures)));
        assert!(gif.exists() && !dir.join("a.png").exists());
    }

    #[test]
    fn motion_photo_keeps_its_video_when_turned() {
        let dir = temp_dir("batch-motion");
        let (src, out) = (dir.join("a.jpg"), dir.join("out/a.jpg"));
        let video = b"\0\0\0\x18ftypmp42 the video";
        std::fs::write(&src, [camera_file(ImageFormat::Jpeg, 6), video.to_vec()].concat()).unwrap();
        let fix = options(BatchOps { fix_orientation: true, ..BatchOps::default() });
        let done = process_one(&src, &out, &fix, false).unwrap();
        assert_eq!((done.made, done.notes.extras_lost), (Made::Lossless, false));
        assert!(std::fs::read(&out).unwrap().ends_with(video));
        assert_eq!(load_image(&out).unwrap().orientation, 1);
        // Compressed again: it is gone, and the report says so.
        let resize = ResizeSpec { width: 20, height: 0, ..ResizeSpec::default() };
        let small = options(BatchOps { do_resize: true, resize, ..BatchOps::default() });
        assert!(process_one(&src, &dir.join("out/s.jpg"), &small, false).unwrap().notes.extras_lost);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_in_place() {
        let dir = temp_dir("batch-link");
        std::fs::create_dir_all(dir.join("album")).unwrap();
        let (photo, link) = (dir.join("photo.jpg"), dir.join("album/photo.jpg"));
        std::fs::write(&photo, camera_file(ImageFormat::Jpeg, 1)).unwrap();
        std::os::unix::fs::symlink(&photo, &link).unwrap();
        let ops = BatchOps { overwrite_originals: true, ..exif_ops(Clean::Gps) };
        process_one(&link, &link, &options(ops), false).unwrap();
        assert_eq!(gps_position(&photo), None, "the photo itself, not a copy in place of the link");
        assert!(link.is_symlink());
    }

    #[test]
    fn enhance_every_file() {
        let dir = temp_dir("batch-enhance");
        let (src, out) = (dir.join("a.png"), dir.join("out/a.png"));
        let dark = image::RgbImage::from_fn(80, 60, |x, y| image::Rgb([(x / 3) as u8, (y / 2) as u8, 20]));
        dark.save(&src).unwrap();
        let enhance = Enhance { look: crate::edit::Look::Dark, strength: 1.0, denoise: false };
        let opts = options(BatchOps { do_enhance: true, enhance, ..BatchOps::default() });
        assert_eq!(process_one(&src, &out, &opts, false).unwrap().made, Made::Encoded);
        let sum = |img: &image::RgbImage| img.as_raw().iter().map(|v| u64::from(*v)).sum::<u64>();
        assert!(sum(&image::open(&out).unwrap().to_rgb8()) > 2 * sum(&dark));
    }

    fn exif_ops(clean: Clean) -> BatchOps {
        BatchOps { exif: ExifSpec { clean, ..ExifSpec::default() }, ..BatchOps::default() }
    }

    #[test]
    fn metadata_without_touching_the_pixels() {
        let dir = temp_dir("batch-exif-only");
        let (src, out) = (dir.join("a.jpg"), dir.join("out/a.jpg"));
        std::fs::write(&src, camera_file(ImageFormat::Jpeg, 6)).unwrap();
        let mut opts = options(exif_ops(Clean::Gps));
        opts.ops.exif.artist = " Őze Ágnes ".into();
        assert!(gps_position(&src).is_some());
        assert_eq!(process_one(&src, &out, &opts, false).unwrap().made, Made::Retagged);
        assert_eq!(gps_position(&out), None);
        assert_eq!(image::open(&src).unwrap(), image::open(&out).unwrap());
        assert_eq!(read_head(&out).unwrap().orientation, 6);
        // Nothing to remove: byte by byte.
        let again = dir.join("again.jpg");
        let done = process_one(&out, &again, &options(exif_ops(Clean::Gps)), false).unwrap();
        assert_eq!(done.made, Made::Copied);
    }

    #[test]
    fn raw_files_are_converted_but_never_changed() {
        let dir = temp_dir("batch-raw");
        let src = dir.join("a.dng");
        let before = crate::test_fixtures::raw_sample(120, 80, 6, None, |_, _| [0.3; 3]);
        std::fs::write(&src, &before).unwrap();
        // The metadata of the file itself, or a RAW file as the result: refused.
        let out = dir.join("out.dng");
        assert!(process_one(&src, &out, &options(exif_ops(Clean::Gps)), false).is_err());
        let turned = BatchOps { turn: Turn::Right, ..BatchOps::default() };
        assert!(process_one(
            &src,
            &src,
            &options(BatchOps { overwrite_originals: true, ..turned.clone() }),
            false
        )
        .is_err());
        assert!(!out.exists());
        // As a JPEG file: fine.
        let out = dir.join("out.jpg");
        let ops = BatchOps { convert: Some(OutFormat::Jpg), ..turned };
        process_one(&src, &out, &options(ops), false).unwrap();
        let head = read_head(&out).unwrap();
        // Upright, then turned; and nothing in the file that would turn it once more.
        assert_eq!((head.width, head.height, head.orientation), (120, 80, 1));
        assert_eq!(std::fs::read(&src).unwrap(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn metadata_changed_after_every_operation() {
        let dir = temp_dir("batch-exif-and-ops");
        let src = dir.join("a.jpg");
        std::fs::write(&src, camera_file(ImageFormat::Jpeg, 6)).unwrap();
        let turn = BatchOps { turn: Turn::Right, ..exif_ops(Clean::Gps) };
        let resize = ResizeSpec { width: 20, height: 0, ..ResizeSpec::default() };
        let resize = BatchOps { do_resize: true, resize, ..exif_ops(Clean::Gps) };
        let convert = BatchOps { convert: Some(OutFormat::Webp), ..exif_ops(Clean::Gps) };
        for (i, (ops, name)) in
            [(turn, "t.jpg"), (resize, "r.jpg"), (convert, "c.webp")].into_iter().enumerate()
        {
            let out = dir.join("out").join(name);
            let made = process_one(&src, &out, &options(ops), false).unwrap().made;
            assert_eq!(made, if i == 0 { Made::Lossless } else { Made::Encoded });
            assert_eq!(gps_position(&out), None, "{name}");
            assert!(read_facts(&out).exif_date.is_some(), "{name}: the other fields stay");
        }
    }

    #[test]
    fn dpi_noted_without_touching_the_pixels() {
        let dir = temp_dir("batch-dpi");
        let (src, out) = (dir.join("a.jpg"), dir.join("out/a.jpg"));
        std::fs::write(&src, camera_file(ImageFormat::Jpeg, 6)).unwrap();
        let mut opts = options(BatchOps { dpi: Some(300), ..exif_ops(Clean::Gps) });
        assert_eq!(process_one(&src, &out, &opts, false).unwrap().made, Made::Retagged);
        assert_eq!(crate::print::file_dpi(&out), Some(300.0));
        assert_eq!(gps_position(&out), None);
        assert_eq!(image::open(&src).unwrap(), image::open(&out).unwrap());
        // In a new file, and with all other metadata removed.
        opts.ops = BatchOps { convert: Some(OutFormat::Png), dpi: Some(150), ..exif_ops(Clean::All) };
        let png = dir.join("out/a.png");
        assert_eq!(process_one(&src, &png, &opts, false).unwrap().made, Made::Encoded);
        assert_eq!(crate::print::file_dpi(&png), Some(150.0));
    }

    #[test]
    fn file_time_from_exif() {
        let dir = temp_dir("batch-file-time");
        let (src, out) = (dir.join("a.jpg"), dir.join("out/a.jpg"));
        std::fs::write(&src, camera_file(ImageFormat::Jpeg, 1)).unwrap();
        // Together with "remove everything": the date is gone from the file, but its time is right.
        let mut opts = options(exif_ops(Clean::All));
        opts.ops.exif.file_time_from_exif = true;
        assert!(!process_one(&src, &out, &opts, false).unwrap().notes.time_failed);
        let facts = read_facts(&out);
        assert_eq!(facts.exif_date, None);
        assert_eq!(facts.modified.to_string(), "2019-08-07 06:05:04");
        // In place, nothing else to do.
        let ops = BatchOps { overwrite_originals: true, ..exif_ops(Clean::Keep) };
        let mut opts = options(ops);
        opts.ops.exif.file_time_from_exif = true;
        assert_eq!(process_one(&src, &src, &opts, false).unwrap().made, Made::Unchanged);
        assert_eq!(read_facts(&src).modified.to_string(), "2019-08-07 06:05:04");
    }

    #[test]
    fn fix_orientation_batch() {
        let dir = temp_dir("batch-fix-orientation");
        for orientation in [6, 8] {
            let (src, out) =
                (dir.join(format!("{orientation}.jpg")), dir.join(format!("out/{orientation}.jpg")));
            std::fs::write(&src, camera_file(ImageFormat::Jpeg, orientation)).unwrap();
            let opts = options(BatchOps { fix_orientation: true, ..BatchOps::default() });
            assert_eq!(process_one(&src, &out, &opts, false).unwrap().made, Made::Lossless);
            let (old, new) = (load_image(&src).unwrap(), load_image(&out).unwrap());
            assert_eq!((new.orientation, new.image.width(), new.image.height()), (1, 48, 64));
            assert_eq!(new.image, old.image, "the same picture, without loss");
            assert!(gps_position(&out).is_some(), "the other metadata stay");
        }
    }
}
