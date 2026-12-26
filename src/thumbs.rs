// Small pictures of the files of a folder, for the strip at the bottom of the window. They are made in the background,
// only for the files that are to be seen (and a few beside them), and the ones used last stay in the memory.
//
// Nothing is written to the disk: a JPEG is decoded at an eighth of its size, which takes a few milliseconds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use image::{DynamicImage, RgbaImage};

/// Longer sides the pictures are made in: one of them is at least as large as what is on the screen.
const SIDES: [u32; 4] = [128, 256, 512, 1024];
const THREADS: usize = 2;

/// The size to make for `pixels` on the screen.
pub fn side_for(pixels: f64) -> u32 {
    SIDES.into_iter().find(|side| f64::from(*side) >= pixels).unwrap_or(SIDES[SIDES.len() - 1])
}

type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

struct Thumb {
    /// None: this file cannot be shown.
    picture: Option<Pixels>,
    side: u32,
    modified: Option<SystemTime>,
    used: u64,
}

impl Thumb {
    fn bytes(&self) -> usize {
        self.picture.as_ref().map_or(0, |picture| picture.as_bytes().len())
    }
}

#[derive(Default)]
struct Inner {
    /// What is still to be made, the next one last.
    wanted: Vec<PathBuf>,
    side: u32,
    /// Counts up with every `forget`: what was read before is not kept.
    round: u64,
    busy: Vec<PathBuf>,
    there: HashMap<PathBuf, Thumb>,
    clock: u64,
    stop: bool,
}

impl Inner {
    fn is_done(&self, path: &Path) -> bool {
        self.there.get(path).is_some_and(|thumb| thumb.side >= self.side || thumb.picture.is_none())
    }

    /// Takes the next file from the list.
    fn next(&mut self) -> Option<PathBuf> {
        while let Some(path) = self.wanted.pop() {
            if !self.is_done(&path) && !self.busy.contains(&path) {
                self.busy.push(path.clone());
                return Some(path);
            }
        }
        None
    }

    fn tidy(&mut self, budget: usize) {
        let mut sum: usize = self.there.values().map(Thumb::bytes).sum();
        if sum <= budget {
            return;
        }
        let mut by_age: Vec<(u64, PathBuf)> =
            self.there.iter().map(|(path, thumb)| (thumb.used, path.clone())).collect();
        by_age.sort_unstable();
        for (_, path) in by_age {
            if sum <= budget {
                break;
            }
            sum -= self.there.remove(&path).map_or(0, |thumb| thumb.bytes());
        }
    }
}

struct Shared {
    inner: Mutex<Inner>,
    work: Condvar,
}

pub struct Thumbs {
    shared: Arc<Shared>,
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.shared.inner.lock().expect("thumbs lock").stop = true;
        self.shared.work.notify_all();
    }
}

impl Thumbs {
    /// `news` is called (on a working thread) whenever a picture is ready.
    pub fn new(budget: usize, news: fn()) -> Thumbs {
        let shared = Arc::new(Shared { inner: Mutex::default(), work: Condvar::new() });
        for _ in 0..THREADS {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || work(&shared, budget, news));
        }
        Thumbs { shared }
    }

    /// These files are to be seen, the most important one first; what was asked before and is not among them is left.
    pub fn want(&self, paths: &[PathBuf], side: u32) {
        let mut inner = self.shared.inner.lock().expect("thumbs lock");
        inner.side = side;
        inner.wanted = paths.iter().rev().filter(|path| !inner.is_done(path)).cloned().collect();
        // What is on the screen is the last to go.
        inner.clock += 1;
        let clock = inner.clock;
        for path in paths {
            if let Some(thumb) = inner.there.get_mut(path) {
                thumb.used = clock;
            }
        }
        drop(inner);
        self.shared.work.notify_all();
    }

    /// The picture and the size it was made in, if it is there; it may be a smaller one than asked for. No picture:
    /// the file cannot be shown.
    pub fn get(&self, path: &Path) -> Option<(Option<Pixels>, u32)> {
        let inner = self.shared.inner.lock().expect("thumbs lock");
        inner.there.get(path).map(|thumb| (thumb.picture.clone(), thumb.side))
    }

    /// True if the picture was made from another state of the file than this one.
    pub fn is_old(&self, path: &Path, modified: SystemTime) -> bool {
        let inner = self.shared.inner.lock().expect("thumbs lock");
        inner.there.get(path).is_some_and(|thumb| thumb.modified.is_some_and(|then| then != modified))
    }

    pub fn forget(&self, path: &Path) {
        let mut inner = self.shared.inner.lock().expect("thumbs lock");
        inner.round += 1;
        inner.there.remove(path);
    }

    pub fn forget_all(&self) {
        let mut inner = self.shared.inner.lock().expect("thumbs lock");
        inner.round += 1;
        inner.there.clear();
        inner.wanted.clear();
    }
}

fn work(shared: &Shared, budget: usize, news: fn()) {
    loop {
        let (path, side, round) = {
            let mut inner = shared.inner.lock().expect("thumbs lock");
            loop {
                if inner.stop {
                    return;
                }
                if let Some(path) = inner.next() {
                    break (path, inner.side, inner.round);
                }
                inner = shared.work.wait(inner).expect("thumbs lock");
            }
        };
        let modified = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok();
        // A damaged file may trip a decoder up; the strip goes on.
        let small = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| small_picture(&path, side)));
        let picture = small.ok().flatten().map(|picture| {
            slint::SharedPixelBuffer::clone_from_slice(picture.as_raw(), picture.width(), picture.height())
        });
        let mut inner = shared.inner.lock().expect("thumbs lock");
        inner.busy.retain(|busy| *busy != path);
        if inner.round == round {
            let used = inner.clock;
            inner.there.insert(path, Thumb { picture, side, modified, used });
            inner.tidy(budget);
        } else {
            // Something was changed meanwhile: once more.
            inner.wanted.push(path);
        }
        drop(inner);
        news();
    }
}

/// The picture of a file, its longer side at most `side` pixels, upright.
pub fn small_picture(path: &Path, side: u32) -> Option<RgbaImage> {
    if crate::pdf::is_document(path) {
        return pdf_picture(path, side);
    }
    if crate::video::is_video(path) {
        return crate::video::small_picture(path, side);
    }
    let picture = match small_jpeg(path, side) {
        Some(picture) => picture,
        None => crate::image_io::load_image(path).ok()?.into_image(),
    };
    Some(shrunk(&picture, side))
}

/// Only smaller, never larger: a small icon stays sharp.
fn shrunk(picture: &DynamicImage, side: u32) -> RgbaImage {
    if picture.width().max(picture.height()) <= side {
        picture.to_rgba8()
    } else {
        picture.thumbnail(side, side).into_rgba8()
    }
}

fn pdf_picture(path: &Path, side: u32) -> Option<RgbaImage> {
    // With a password: no picture.
    let document = crate::pdf::open(path, "").ok()?;
    let (w, h) = *document.info().pages.first()?;
    let dpi = f64::from(side) * 72.0 / w.max(h).max(1.0);
    crate::pdf::page_picture(document.as_ref(), 0, dpi)
}

/// JPEG: libjpeg-turbo leaves out what would be thrown away anyway. None: not a JPEG, or one it does not like.
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
fn small_jpeg(path: &Path, side: u32) -> Option<DynamicImage> {
    use std::io::Read;
    use turbojpeg::{Decompressor, Image, PixelFormat, ScalingFactor};

    let mut file = std::fs::File::open(path).ok()?;
    let mut data = vec![0; 3];
    file.read_exact(&mut data).ok()?;
    if data != [0xff, 0xd8, 0xff] {
        return None;
    }
    file.read_to_end(&mut data).ok()?;
    let mut decoder = Decompressor::new().ok()?;
    let header = decoder.read_header(&data).ok()?;
    let longer = header.width.max(header.height);
    // The smallest one that is still large enough.
    let factor = [ScalingFactor::ONE_EIGHTH, ScalingFactor::ONE_QUARTER, ScalingFactor::ONE_HALF]
        .into_iter()
        .find(|factor| factor.scale(longer) >= side as usize)
        .unwrap_or(ScalingFactor::ONE);
    decoder.set_scaling_factor(factor).ok()?;
    let small = header.scaled(factor);
    let pitch = small.width * 3;
    let mut pixels = vec![0; pitch * small.height];
    let image = Image {
        pixels: &mut pixels[..],
        width: small.width,
        pitch,
        height: small.height,
        format: PixelFormat::RGB,
    };
    decoder.decompress(&data, image).ok()?;
    let rgb = image::RgbImage::from_raw(small.width as u32, small.height as u32, pixels)?;
    let mut picture = DynamicImage::ImageRgb8(rgb);
    let turned = crate::image_io::read_exif(path)
        .and_then(|exif| exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0))
        .and_then(|value| image::metadata::Orientation::from_exif(value as u8));
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    Some(picture)
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn small_jpeg(_path: &Path, _side: u32) -> Option<DynamicImage> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, write_image, write_jpeg_with_orientation};
    use std::time::{Duration, Instant};

    fn wait(thumbs: &Thumbs, path: &Path) -> Option<(u32, u32)> {
        let start = Instant::now();
        loop {
            if let Some((picture, _)) = thumbs.get(path) {
                return picture.map(|picture| (picture.width(), picture.height()));
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{path:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn sizes() {
        assert_eq!([10.0, 128.0, 128.5, 700.0, 9000.0].map(side_for), [128, 128, 256, 1024, 1024]);
    }

    #[test]
    fn small_and_upright() {
        let dir = temp_dir("thumbs");
        let photo = dir.join("photo.jpg");
        // 6 = turned by 90 degrees; large enough to be decoded at an eighth of its size.
        write_jpeg_with_orientation(&photo, 1600, 1200, 6);
        let small = small_picture(&photo, 128).unwrap();
        assert_eq!(small.dimensions(), (96, 128));
        // The red corner has 16 pixels, here little more than one.
        let red = |x, y| small.get_pixel(x, y).0[0] > small.get_pixel(x, y).0[2];
        assert_eq!(
            [red(95, 0), red(0, 0), red(95, 127)],
            [true, false, false],
            "the red corner is at the top right"
        );
        let icon = dir.join("icon.png");
        write_image(&icon, 20, 10);
        assert_eq!(small_picture(&icon, 128).unwrap().dimensions(), (20, 10));
        std::fs::write(dir.join("broken.jpg"), [0xff, 0xd8, 0xff, 0, 1, 2]).unwrap();
        assert!(small_picture(&dir.join("broken.jpg"), 128).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn made_in_the_background_and_kept_within_the_budget() {
        let dir = temp_dir("thumbs-queue");
        let paths: Vec<PathBuf> = (0..12).map(|n| dir.join(format!("{n}.png"))).collect();
        paths.iter().for_each(|path| write_image(path, 100, 50));
        let missing = dir.join("gone.png");
        // Room for five.
        let thumbs = Thumbs::new(100 * 50 * 4 * 5, || {});
        for group in paths.chunks(3) {
            thumbs.want(group, 128);
            for path in group {
                assert_eq!(wait(&thumbs, path), Some((100, 50)));
            }
        }
        thumbs.want(std::slice::from_ref(&missing), 128);
        assert_eq!(wait(&thumbs, &missing), None);
        assert_eq!(paths.iter().filter(|path| thumbs.get(path).is_some()).count(), 5);
        // Changed on the disk: made again.
        let last = &paths[11];
        let modified = std::fs::metadata(last).unwrap().modified().unwrap();
        assert!(!thumbs.is_old(last, modified) && thumbs.is_old(last, modified + Duration::from_secs(1)));
        write_image(last, 60, 60);
        thumbs.forget(last);
        thumbs.want(std::slice::from_ref(last), 128);
        assert_eq!(wait(&thumbs, last), Some((60, 60)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
