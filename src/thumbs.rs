// Small pictures of the files of a folder, for the strip at the bottom of the window. They are made in the background,
// only for the files that are to be seen (and a few beside them), and the ones used last stay in the memory.
//
// Nothing is written to the disk: a JPEG is decoded at an eighth of its size, which takes a few milliseconds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use image::RgbaImage;

pub use exoimage_core::small::side_for;

const THREADS: usize = 2;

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
        // Encrypted ones are slow and come one after the other; the others do not wait for them.
        let one_is_opened = self.busy.iter().any(|path| crate::sealed::is_sealed(path));
        let mut wanted = std::mem::take(&mut self.wanted);
        wanted.retain(|path| !self.is_done(path) && !self.busy.contains(path));
        let next = wanted.iter().rposition(|path| !one_is_opened || !crate::sealed::is_sealed(path));
        let path = next.map(|at| wanted.remove(at));
        self.wanted = wanted;
        self.busy.extend(path.clone());
        path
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

/// The size of one that was made somewhere else.
const GIVEN: u32 = u32::MAX;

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

    /// A picture that was made somewhere else. It stays, whatever size is wanted.
    pub fn put(&self, path: &Path, picture: Pixels, modified: Option<SystemTime>) {
        let mut inner = self.shared.inner.lock().expect("thumbs lock");
        let used = inner.clock;
        inner.there.insert(path.to_path_buf(), Thumb { picture: Some(picture), side: GIVEN, modified, used });
    }

    /// Those of encrypted pictures that show only a padlock.
    pub fn forget_padlocks(&self) {
        let mut inner = self.shared.inner.lock().expect("thumbs lock");
        inner.round += 1;
        inner.there.retain(|path, thumb| thumb.side == GIVEN || !crate::sealed::is_sealed(path));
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
        let sealed = crate::sealed::is_sealed(&path);
        let make = || match crate::sealed::small_picture(&path, crate::app::LARGEST_SMALL) {
            // (Large enough for every strip: it is not decrypted again when the strip is made higher.)
            Some(picture) => (Some(picture), GIVEN),
            None => (Some(crate::sealed::padlock(side)), side),
        };
        let make = || if sealed { make() } else { (small_picture(&path, side), side) };
        let small = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make));
        let (small, side) = small.unwrap_or((None, side));
        let picture = small.map(|picture| {
            slint::SharedPixelBuffer::clone_from_slice(picture.as_raw(), picture.width(), picture.height())
        });
        let mut inner = shared.inner.lock().expect("thumbs lock");
        inner.busy.retain(|busy| *busy != path);
        if inner.there.get(&path).is_some_and(|thumb| thumb.side == GIVEN) {
            // (It has come meanwhile.)
        } else if inner.round == round {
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
    exoimage_core::small::small_picture(path, side)
}

fn pdf_picture(path: &Path, side: u32) -> Option<RgbaImage> {
    // With a password: no picture.
    let document = crate::pdf::open(path, "").ok()?;
    let (w, h) = *document.info().pages.first()?;
    let dpi = f64::from(side) * 72.0 / w.max(h).max(1.0);
    crate::pdf::page_picture(document.as_ref(), 0, dpi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, write_image};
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
