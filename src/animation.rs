// Making and changing animations (round 3, task 34b), without the window: a list of frames (pictures and frames of
// other animations), how they are put on the common picture, and writing the result frame by frame.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use image::{DynamicImage, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::batch::Turn;
use crate::edit::{apply, EditOp};
use crate::image_io::{
    load_image, read_frames, AnimationFormat, AnimationOptions, AnimationWriter, FrameReader, LoadError,
    SaveError, SaveOptions,
};

/// Memory for the frames of an animation that were read already: going backwards needs them again.
const KEEP: usize = 300_000_000;

/// Where the picture of a frame comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Source {
    pub path: Arc<Path>,
    /// The frame of an animation; None: a picture.
    pub frame: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub source: Source,
    pub delay: Duration,
}

/// What happens with pictures of another size than the first one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fit {
    /// All of it is seen, with an edge.
    #[default]
    Transparent,
    Black,
    White,
    /// The edge in the fill colour of the program.
    Colour,
    /// No edge, what is too much is cut off.
    Fill,
}

/// How the frames are put on the picture.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    pub turn: Turn,
    pub fit: Fit,
    /// For `Fit::Colour`.
    pub colour: [u8; 4],
    /// Left, top, width, height as parts of the whole (0..1); None: everything.
    pub crop: Option<[f32; 4]>,
    /// The largest width and height; 0: no limit.
    pub limit: (u32, u32),
}

impl Look {
    fn turned(&self, (w, h): (u32, u32)) -> (u32, u32) {
        if matches!(self.turn, Turn::Left | Turn::Right) {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// The common picture: as large as the first frame.
    pub fn canvas(&self, first: (u32, u32)) -> (u32, u32) {
        self.turned(first)
    }

    /// The part of the canvas that stays: left, top, width, height.
    fn part(&self, (w, h): (u32, u32)) -> [f64; 4] {
        let whole = [0.0, 0.0, f64::from(w), f64::from(h)];
        let Some([x, y, pw, ph]) = self.crop.map(|c| c.map(|v| f64::from(v.clamp(0.0, 1.0)))) else {
            return whole;
        };
        let left = (x * whole[2]).round().min(whole[2] - 1.0);
        let top = (y * whole[3]).round().min(whole[3] - 1.0);
        let right = ((x + pw) * whole[2]).round().clamp(left + 1.0, whole[2]);
        let bottom = ((y + ph) * whole[3]).round().clamp(top + 1.0, whole[3]);
        [left, top, right - left, bottom - top]
    }

    /// Never larger than the pictures are.
    fn scale(&self, [_, _, w, h]: [f64; 4]) -> f64 {
        let side = |limit: u32, size: f64| if limit == 0 { 1.0 } else { (f64::from(limit) / size).min(1.0) };
        side(self.limit.0, w).min(side(self.limit.1, h))
    }

    /// The size of the animation.
    pub fn size(&self, first: (u32, u32)) -> (u32, u32) {
        let part = self.part(self.canvas(first));
        let scale = self.scale(part);
        let side = |v: f64| (v * scale).round().max(1.0) as u32;
        (side(part[2]), side(part[3]))
    }

    /// One finished frame. `size`: of the frame's file (`picture` may be a smaller copy of it).
    pub fn draw(&self, picture: &DynamicImage, size: (u32, u32), first: (u32, u32)) -> RgbaImage {
        let canvas = self.canvas(first);
        let part = self.part(canvas);
        let scale = self.scale(part);
        let out = self.size(first);
        let (fw, fh) = self.turned(size);
        let (sx, sy) = (f64::from(canvas.0) / f64::from(fw), f64::from(canvas.1) / f64::from(fh));
        let zoom = if self.fit == Fit::Fill { sx.max(sy) } else { sx.min(sy) };
        // The edges of the frame on the finished picture.
        let edges = |canvas: u32, frame: u32, start: f64| {
            let long = f64::from(frame) * zoom;
            let from = (f64::from(canvas) - long) / 2.0 - start;
            ((from * scale).round(), ((from + long) * scale).round())
        };
        let (left, right) = edges(canvas.0, fw, part[0]);
        let (top, bottom) = edges(canvas.1, fh, part[1]);
        let (w, h) = ((right - left).max(1.0) as u32, (bottom - top).max(1.0) as u32);
        let (rw, rh) = self.turned((w, h));
        let resized;
        let mut picture = picture;
        if (picture.width(), picture.height()) != (rw, rh) {
            resized = apply(picture, &EditOp::Resize { w: rw, h: rh });
            picture = &resized;
        }
        let picture = match self.turn.op() {
            Some(op) => apply(picture, &op).into_rgba8(),
            None => picture.to_rgba8(),
        };
        let edge = match self.fit {
            Fit::Transparent | Fit::Fill => None,
            Fit::Black => Some([0, 0, 0, 255]),
            Fit::White => Some([255; 4]),
            Fit::Colour => Some(self.colour),
        };
        let (x, y) = (left as i64, top as i64);
        if edge.is_none() && (x, y) == (0, 0) && picture.dimensions() == out {
            return picture;
        }
        let mut done = RgbaImage::from_pixel(out.0, out.1, Rgba(edge.unwrap_or_default()));
        match edge {
            None => image::imageops::replace(&mut done, &picture, x, y),
            Some(_) => image::imageops::overlay(&mut done, &picture, x, y),
        }
        done
    }
}

/// Reads the pictures in any order; animations can only be read forwards, so their last frames are kept.
#[derive(Default)]
struct Pictures {
    animation: Option<Animation>,
}

struct Animation {
    path: Arc<Path>,
    frames: FrameReader,
    next: usize,
    last: VecDeque<(usize, Arc<DynamicImage>)>,
}

impl Pictures {
    fn get(&mut self, source: &Source) -> Result<Arc<DynamicImage>, LoadError> {
        let Some(wanted) = source.frame else {
            return Ok(load_image(&source.path)?.seen());
        };
        if let Some(animation) = self.animation.as_ref().filter(|a| a.path == source.path) {
            if let Some((_, picture)) = animation.last.iter().find(|(index, _)| *index == wanted) {
                return Ok(Arc::clone(picture));
            }
        }
        let current = self.animation.take().filter(|a| a.path == source.path && a.next <= wanted);
        let mut animation = match current {
            Some(animation) => animation,
            None => Animation {
                path: Arc::clone(&source.path),
                frames: read_frames(&source.path)?,
                next: 0,
                last: VecDeque::new(),
            },
        };
        loop {
            let frame = animation.frames.next().ok_or(LoadError::Unsupported)??;
            let index = animation.next;
            animation.next += 1;
            let picture = Arc::new(frame.image);
            let room = KEEP / picture.as_bytes().len().max(1);
            while animation.last.len() >= room.max(2) {
                animation.last.pop_front();
            }
            animation.last.push_back((index, Arc::clone(&picture)));
            if index == wanted {
                self.animation = Some(animation);
                return Ok(picture);
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MakeError {
    #[error("{}: {error}", path.display())]
    Load { path: PathBuf, error: LoadError },
    #[error(transparent)]
    Save(#[from] SaveError),
    /// The user stopped it.
    #[error("stopped")]
    Stopped,
}

/// The frames and everything that is done with them.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub frames: Vec<Frame>,
    pub look: Look,
    /// Size of the first frame's file.
    pub first: (u32, u32),
}

impl Plan {
    /// Gives every finished frame to `take`, one after the other.
    fn each(
        &self,
        frames: &[Frame],
        stop: &AtomicBool,
        mut take: impl FnMut(usize, &RgbaImage, Duration) -> Result<(), MakeError>,
    ) -> Result<(), MakeError> {
        let mut pictures = Pictures::default();
        let mut last: Option<(&Source, RgbaImage)> = None;
        for (index, frame) in frames.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return Err(MakeError::Stopped);
            }
            let done = match last.take().filter(|(source, _)| **source == frame.source) {
                Some((_, same)) => same,
                None => {
                    let picture = pictures
                        .get(&frame.source)
                        .map_err(|error| MakeError::Load { path: frame.source.path.to_path_buf(), error })?;
                    self.look.draw(&picture, (picture.width(), picture.height()), self.first)
                }
            };
            take(index, &done, frame.delay)?;
            last = Some((&frame.source, done));
        }
        Ok(())
    }

    /// Writes the animation; gives the size of the file. `progress`: how many frames are done.
    pub fn write(
        &self,
        target: &Path,
        options: &AnimationOptions,
        stop: &AtomicBool,
        progress: impl Fn(usize),
    ) -> Result<u64, MakeError> {
        self.write_part(&self.frames, target, options, stop, progress)
    }

    fn write_part(
        &self,
        frames: &[Frame],
        target: &Path,
        options: &AnimationOptions,
        stop: &AtomicBool,
        progress: impl Fn(usize),
    ) -> Result<u64, MakeError> {
        let mut writer = AnimationWriter::create(target, self.look.size(self.first), frames.len(), options)?;
        self.each(frames, stop, |index, picture, delay| {
            writer.add(picture, delay)?;
            progress(index + 1);
            Ok(())
        })?;
        Ok(writer.finish()?)
    }

    /// About how large the file gets: the first frame, and a few from the middle for what the others need.
    pub fn estimate(&self, options: &AnimationOptions, stop: &AtomicBool) -> Result<u64, MakeError> {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        static NUMBER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let target = folder.join(format!("exoimageviewer-{}-{number}.tmp", std::process::id()));
        let count = self.frames.len();
        let size = |frames: &[Frame]| {
            let size = self.write_part(frames, &target, options, stop, |_| {});
            let _ = std::fs::remove_file(&target);
            size
        };
        if count <= 5 {
            return size(&self.frames);
        }
        let middle = count / 2 - 2;
        let first = size(&self.frames[..1])?;
        let alone = size(&self.frames[middle..=middle])?;
        let several = size(&self.frames[middle..middle + 5])?;
        Ok(first + several.saturating_sub(alone) * (count as u64 - 1) / 4)
    }

    /// Every frame as a PNG picture `name-001.png` ... in a new folder inside `folder`; gives the new folder.
    pub fn save_frames(
        &self,
        folder: &Path,
        name: &str,
        options: &SaveOptions,
        stop: &AtomicBool,
        progress: impl Fn(usize),
    ) -> Result<PathBuf, MakeError> {
        let names =
            (1..).map(|n| if n == 1 { format!("{name}-frames") } else { format!("{name}-frames-{n}") });
        let mut made = Err(std::io::ErrorKind::AlreadyExists.into());
        let mut target = PathBuf::new();
        for name in names.take(10_000) {
            target = folder.join(name);
            made = std::fs::create_dir(&target);
            if !matches!(&made, Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists) {
                break;
            }
        }
        made.map_err(SaveError::Io)?;
        let digits = self.frames.len().to_string().len().max(3);
        self.each(&self.frames, stop, |index, picture, _| {
            let data = crate::image_io::encode(&DynamicImage::ImageRgba8(picture.clone()), options)?;
            std::fs::write(target.join(format!("{name}-{:0digits$}.png", index + 1)), data)
                .map_err(SaveError::Io)?;
            progress(index + 1);
            Ok(())
        })?;
        Ok(target)
    }
}

// The order of the frames. `selected` tells which ones an action is for.

/// Moves the selected frames one place to the front or the back.
pub fn move_selected<T>(frames: &mut [T], selected: impl Fn(&T) -> bool, back: bool) {
    let count = frames.len();
    // From the side they move to, so a block stays together at the end of the list.
    for n in 1..count {
        let (from, to) = if back { (count - 1 - n, count - n) } else { (n, n - 1) };
        if selected(&frames[from]) && !selected(&frames[to]) {
            frames.swap(from, to);
        }
    }
}

/// A copy of each selected frame right after it.
pub fn double_selected<T: Clone>(frames: &mut Vec<T>, selected: impl Fn(&T) -> bool) {
    *frames = frames
        .iter()
        .flat_map(|frame| std::iter::repeat_n(frame, if selected(frame) { 2 } else { 1 }))
        .cloned()
        .collect();
}

/// There and back: the frames again in the other direction, without showing the two ends twice.
pub fn there_and_back<T: Clone>(frames: &mut Vec<T>) {
    let back: Vec<T> = frames.iter().skip(1).rev().skip(1).cloned().collect();
    frames.extend(back);
}

/// The fields of the window, kept for the next time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationSettings {
    pub format: AnimationFormat,
    pub dither: bool,
    pub quality: u8,
    pub lossless: bool,
    pub fit: Fit,
    /// For new pictures, ms.
    pub delay: u32,
}

impl Default for AnimationSettings {
    fn default() -> Self {
        let (format, fit) = (AnimationFormat::Gif, Fit::default());
        AnimationSettings { format, dither: true, quality: 80, lossless: false, fit, delay: 100 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::animation_info;
    use crate::settings::PngLevel;
    use crate::test_fixtures::temp_dir;

    fn picture(w: u32, h: u32, colour: [u8; 4]) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(colour)))
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const NONE: [u8; 4] = [0; 4];

    #[test]
    fn frames_of_other_sizes() {
        let draw = |look: Look, w, h| look.draw(&picture(w, h, RED), (w, h), (100, 50));
        let fit = Look::default();
        // As it is.
        let same = draw(fit, 100, 50);
        assert!(same.dimensions() == (100, 50) && same.pixels().all(|p| p.0 == RED));
        // A square: edges at the left and the right.
        let inside = draw(fit, 20, 20);
        assert_eq!([10, 24, 25, 74, 75].map(|x| inside.get_pixel(x, 0).0), [NONE, NONE, RED, RED, NONE]);
        let white = draw(Look { fit: Fit::White, ..fit }, 20, 20);
        assert_eq!((white.get_pixel(10, 10).0, white.get_pixel(50, 10).0), ([255; 4], RED));
        let filled = draw(Look { fit: Fit::Fill, ..fit }, 20, 20);
        assert!(filled.dimensions() == (100, 50) && filled.pixels().all(|p| p.0 == RED));
        // Turned, cut and made smaller: the canvas is 50 x 100, its lower half 50 x 50.
        let look = Look { turn: Turn::Right, crop: Some([0.0, 0.5, 1.0, 0.5]), limit: (0, 25), ..fit };
        assert_eq!((look.canvas((100, 50)), look.size((100, 50))), ((50, 100), (25, 25)));
        assert!(draw(look, 100, 50).pixels().all(|p| p.0 == RED));
        // A smaller copy of the picture gives the same places.
        let small = fit.draw(&picture(10, 10, RED), (20, 20), (100, 50));
        assert_eq!([24, 25, 74, 75].map(|x| small.get_pixel(x, 9).0), [NONE, RED, RED, NONE]);
        // Never larger than the pictures, never empty.
        assert_eq!(Look { limit: (900, 900), ..fit }.size((100, 50)), (100, 50));
        assert_eq!(Look { crop: Some([1.0, 1.0, 0.0, 0.0]), ..fit }.size((100, 50)), (1, 1));
    }

    #[test]
    fn order_of_the_frames() {
        let mut list = vec![1, 2, 3, 4, 5];
        move_selected(&mut list, |n| *n == 2 || *n == 3, false);
        assert_eq!(list, [2, 3, 1, 4, 5]);
        move_selected(&mut list, |n| *n == 2 || *n == 3, false);
        assert_eq!(list, [2, 3, 1, 4, 5]);
        move_selected(&mut list, |n| *n == 2 || *n == 4, true);
        assert_eq!(list, [3, 2, 1, 5, 4]);
        double_selected(&mut list, |n| *n == 1);
        assert_eq!(list, [3, 2, 1, 1, 5, 4]);
        let mut list = vec![1, 2, 3, 4];
        there_and_back(&mut list);
        assert_eq!(list, [1, 2, 3, 4, 3, 2]);
        let mut one = vec![1];
        there_and_back(&mut one);
        assert_eq!(one, [1]);
    }

    fn frame(path: &Path, frame: Option<usize>) -> Frame {
        Frame { source: Source { path: path.into(), frame }, delay: Duration::from_millis(80) }
    }

    #[test]
    fn made_changed_and_taken_apart() {
        let dir = temp_dir("animation");
        for n in 1..=9u8 {
            picture(40, 30, [n * 20, 0, 0, 255]).save(dir.join(format!("p{n}.png"))).unwrap();
        }
        let options =
            AnimationOptions { format: AnimationFormat::Apng, plays: None, dither: false, quality: None };
        let go = AtomicBool::new(false);
        let frames = (1..=9).map(|n| frame(&dir.join(format!("p{n}.png")), None)).collect();
        let plan = Plan { frames, look: Look::default(), first: (40, 30) };
        let made = dir.join("made.png");
        let last = std::cell::Cell::new(0);
        let size = plan.write(&made, &options, &go, |n| last.set(n)).unwrap();
        assert_eq!((last.get(), size), (9, std::fs::metadata(&made).unwrap().len()));
        let guess = plan.estimate(&options, &go).unwrap();
        assert!(guess.abs_diff(size) < size / 4, "{guess} {size}");

        // The frames of it backwards, smaller, as WebP.
        let frames = (0..9).rev().map(|n| frame(&made, Some(n))).collect();
        let look = Look { limit: (20, 0), ..Look::default() };
        let plan = Plan { frames, look, first: (40, 30) };
        let webp = AnimationOptions { format: AnimationFormat::WebP, ..options };
        plan.write(&dir.join("back.webp"), &webp, &go, |_| {}).unwrap();
        assert_eq!(animation_info(&dir.join("back.webp")).unwrap().frames, 9);
        let reds: Vec<u8> = read_frames(&dir.join("back.webp"))
            .unwrap()
            .map(|f| f.unwrap().image.to_rgba8())
            .inspect(|p| assert_eq!(p.dimensions(), (20, 15)))
            .map(|p| p.get_pixel(5, 5).0[0])
            .collect();
        assert_eq!(reds, [180, 160, 140, 120, 100, 80, 60, 40, 20]);

        // Each frame as a picture, twice: nothing is overwritten.
        let png = SaveOptions {
            format: image::ImageFormat::Png,
            jpeg_quality: 90,
            png_compression: PngLevel::Fast,
            webp_lossless: true,
            webp_quality: 80.0,
            background: [255; 3],
        };
        for folder in ["back-frames", "back-frames-2"] {
            assert_eq!(plan.save_frames(&dir, "back", &png, &go, |_| {}).unwrap(), dir.join(folder));
            assert!(dir.join(folder).join("back-009.png").is_file());
        }

        // Stopped or damaged: no file.
        let stopped = plan.write(&dir.join("no.webp"), &webp, &AtomicBool::new(true), |_| {});
        assert!(matches!(stopped, Err(MakeError::Stopped)));
        let bad = Plan { frames: vec![frame(&dir.join("gone.png"), None)], ..plan };
        assert!(matches!(bad.write(&dir.join("no.webp"), &webp, &go, |_| {}), Err(MakeError::Load { .. })));
        assert!(!dir.join("no.webp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
