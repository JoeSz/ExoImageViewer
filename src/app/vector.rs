// Drawings (SVG) sharp at every zoom (round 3, task 33): what the canvas shows is drawn anew from the file for each
// view, by a thread of its own. The canvas waits a moment for it; if it takes longer, it shows the picture made when
// loading first, and is drawn again as soon as the sharp one is there.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

use super::*;
use crate::image_io::SvgImage;

/// How long the canvas waits (longer would make dragging jerky).
const PATIENCE: Duration = Duration::from_millis(30);
/// Pictures kept: canvas, magnifier, both sides of a comparison.
const KEPT: usize = 4;
/// Pictures still to be drawn; older ones are no longer needed.
const WAITING: usize = 3;

/// One picture: which drawing, and which part of it.
#[derive(Clone)]
struct Part {
    svg: Arc<SvgImage>,
    left: f64,
    top: f64,
    zoom: f64,
    size: (u32, u32),
}

impl PartialEq for Part {
    fn eq(&self, other: &Part) -> bool {
        Arc::ptr_eq(&self.svg, &other.svg)
            && (self.left, self.top, self.zoom, self.size) == (other.left, other.top, other.zoom, other.size)
    }
}

#[derive(Default)]
struct Inner {
    /// None: cannot be drawn sharp (needs too long or too much memory).
    done: VecDeque<(Part, Option<Arc<image::RgbaImage>>)>,
    waiting: VecDeque<Part>,
    running: Option<Part>,
    /// The canvas did not wait for these: it is told when they are there.
    missed: Vec<Part>,
    started: bool,
    stop: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    work: Condvar,
    ready: Condvar,
}

pub struct Vector {
    shared: Arc<Shared>,
}

impl Default for Vector {
    fn default() -> Vector {
        Vector {
            shared: Arc::new(Shared { inner: Mutex::default(), work: Condvar::new(), ready: Condvar::new() }),
        }
    }
}

impl Drop for Vector {
    fn drop(&mut self) {
        self.shared.inner.lock().expect("drawing lock").stop = true;
        self.shared.work.notify_all();
    }
}

impl Vector {
    /// The visible part of the drawing, if it is there within `patience`; otherwise `late` is called (on another
    /// thread) once it is.
    fn picture(
        &self,
        svg: &Arc<SvgImage>,
        view: &ViewState,
        patience: Duration,
        late: fn(),
    ) -> Option<Arc<image::RgbaImage>> {
        let size = (view.view_w.round().max(1.0) as u32, view.view_h.round().max(1.0) as u32);
        let (left, top, zoom) = (view.offset_x, view.offset_y, view.zoom);
        let part = Part { svg: Arc::clone(svg), left, top, zoom, size };
        let mut inner = self.shared.inner.lock().expect("drawing lock");
        let find =
            |inner: &Inner| inner.done.iter().find(|(p, _)| *p == part).map(|(_, picture)| picture.clone());
        if let Some(picture) = find(&inner) {
            return picture;
        }
        if inner.running.as_ref() != Some(&part) && !inner.waiting.contains(&part) {
            inner.waiting.push_back(part.clone());
            while inner.waiting.len() > WAITING {
                inner.waiting.pop_front();
            }
            self.shared.work.notify_one();
        }
        if !inner.started {
            inner.started = true;
            let shared = Arc::clone(&self.shared);
            std::thread::spawn(move || worker(&shared, late));
        }
        let (mut inner, _) = self
            .shared
            .ready
            .wait_timeout_while(inner, patience, |inner| find(inner).is_none())
            .expect("drawing lock");
        let picture = find(&inner);
        if picture.is_none() && !inner.missed.contains(&part) {
            inner.missed.push(part);
        }
        picture.flatten()
    }

    /// Another image: the pictures of the old one are not needed any more.
    pub fn forget(&self) {
        let mut inner = self.shared.inner.lock().expect("drawing lock");
        inner.done.clear();
        inner.waiting.clear();
        inner.missed.clear();
    }
}

fn worker(shared: &Shared, late: fn()) {
    let mut inner = shared.inner.lock().expect("drawing lock");
    loop {
        if inner.stop {
            return;
        }
        // The newest first: that is what the screen shows.
        let Some(part) = inner.waiting.pop_back() else {
            inner = shared.work.wait(inner).expect("drawing lock");
            continue;
        };
        inner.running = Some(part.clone());
        drop(inner);
        let picture = part.svg.draw_in_time(part.left, part.top, part.zoom, part.size).map(Arc::new);
        inner = shared.inner.lock().expect("drawing lock");
        inner.running = None;
        let missed = inner.missed.iter().position(|p| *p == part).map(|i| inner.missed.swap_remove(i));
        // Without a sharp picture there is nothing to draw again.
        let again = missed.is_some() && picture.is_some();
        inner.done.push_back((part, picture));
        while inner.done.len() > KEPT {
            inner.done.pop_front();
        }
        // What was dropped from the queue never comes.
        if inner.waiting.is_empty() {
            inner.missed.clear();
        }
        shared.ready.notify_all();
        if again {
            late();
        }
    }
}

/// The sharp picture for the image as it is in the file; None for everything that is not a drawing.
pub fn picture(st: &AppState, loaded: &LoadedImage, view: &ViewState) -> Option<Arc<image::RgbaImage>> {
    st.vector.picture(loaded.svg.as_ref()?, view, PATIENCE, || {
        let _ = slint::invoke_from_event_loop(arrived);
    })
}

/// A sharp picture came late: draw again what is on the screen.
fn arrived() {
    let Some(ui) = editors::window() else { return };
    with_state(|st| {
        if st.compare.is_some() {
            compare::draw(&ui, st);
        } else if st.pan_buffer.is_some() {
            pan_again(&ui, st);
        } else {
            redraw(&ui, st);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn late_picture_is_reported_once() {
        static LATE: AtomicUsize = AtomicUsize::new(0);
        let late = || {
            LATE.fetch_add(1, Ordering::SeqCst);
        };
        let dir = crate::test_fixtures::temp_dir("vector");
        let path = dir.join("a.svg");
        let text = "<svg xmlns='http://www.w3.org/2000/svg' width='50' height='40'><rect width='25' height='40'/></svg>";
        std::fs::write(&path, text).unwrap();
        let svg = crate::image_io::load_image(&path).unwrap().svg.unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let vector = Vector::default();
        let mut view = ViewState::new(50, 40, 200.0, 160.0);
        view.zoom_at(0.0, 0.0, 4.0);
        // No patience at all: it comes later.
        assert!(vector.picture(&svg, &view, Duration::ZERO, late).is_none());
        let start = Instant::now();
        while LATE.load(Ordering::SeqCst) == 0 && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let picture = vector.picture(&svg, &view, Duration::ZERO, late).unwrap();
        assert_eq!(picture.dimensions(), (200, 160));
        assert_eq!((picture.get_pixel(98, 80).0[3], picture.get_pixel(102, 80).0[3]), (255, 0));
        // With patience it is there at once, without a report.
        view.zoom_at(0.0, 0.0, 8.0);
        assert!(vector.picture(&svg, &view, Duration::from_secs(5), late).is_some());
        assert_eq!(LATE.load(Ordering::SeqCst), 1);
        vector.forget();
        assert!(vector.shared.inner.lock().unwrap().done.is_empty());
    }
}
