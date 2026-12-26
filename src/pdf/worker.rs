// The thread that opens a PDF and draws its pages. It works on what was asked for last; dropping the `Worker` ends it
// (at the latest when the piece it is drawing is finished).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use image::RgbaImage;

use super::{open, PdfError, PdfInfo, Tile};

pub enum Event {
    Opened(Result<PdfInfo, PdfError>),
    /// None: the page cannot be drawn.
    Drawn(Tile, Option<RgbaImage>),
}

#[derive(Default)]
struct Orders {
    wanted: VecDeque<Tile>,
    /// Being drawn, or drawn and not yet taken over by the window.
    under_way: Vec<Tile>,
    over: bool,
}

type Shared = Arc<(Mutex<Orders>, Condvar)>;

pub struct Worker {
    shared: Shared,
}

fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Orders> {
    shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Worker {
    /// `report` is called in the thread.
    pub fn start(
        path: PathBuf,
        password: String,
        report: impl Fn(Event) + Send + 'static,
    ) -> std::io::Result<Worker> {
        let shared = Shared::default();
        let orders = Arc::clone(&shared);
        // Room for deeply nested files.
        std::thread::Builder::new().name("pdf".into()).stack_size(16 << 20).spawn(move || {
            let document = match open(&path, &password) {
                Ok(document) => document,
                Err(err) => return report(Event::Opened(Err(err))),
            };
            report(Event::Opened(Ok(document.info().clone())));
            let mut next = || {
                let mut state = lock(&orders);
                loop {
                    if state.over {
                        return None;
                    }
                    if let Some(tile) = state.wanted.pop_front() {
                        state.under_way.push(tile);
                        return Some(tile);
                    }
                    state = orders.1.wait(state).unwrap_or_else(PoisonError::into_inner);
                }
            };
            document.draw(&mut next, &mut |tile, picture| report(Event::Drawn(tile, picture)));
        })?;
        Ok(Worker { shared })
    }

    /// Replaces everything asked for before; the first one is drawn first.
    pub fn want(&self, tiles: impl Iterator<Item = Tile>) {
        let mut orders = lock(&self.shared);
        let wanted = tiles.filter(|tile| !orders.under_way.contains(tile)).collect();
        orders.wanted = wanted;
        self.shared.1.notify_one();
    }

    /// The window has the piece (or knows that there is none).
    pub fn taken(&self, tile: Tile) {
        lock(&self.shared).under_way.retain(|other| *other != tile);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        lock(&self.shared).over = true;
        self.shared.1.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::sample, tiles_of};
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn opens_draws_and_ends() {
        crate::documents::tests::use_built_plugin();
        let folder = crate::test_fixtures::temp_dir("pdf-worker");
        let file = folder.join("two.pdf");
        std::fs::write(&file, sample(&[(100, 100), (50, 60)])).unwrap();
        let (sender, events) = mpsc::channel();
        let report = move |event| {
            let _ = sender.send(event);
        };
        let worker = Worker::start(file, String::new(), report).unwrap();
        let wait = Duration::from_secs(20);
        let Ok(Event::Opened(Ok(info))) = events.recv_timeout(wait) else { panic!("not opened") };
        assert_eq!(info.pages.len(), 2);
        let tile = tiles_of(1, 50, 60, 100)[0];
        worker.want([tile].into_iter());
        let Ok(Event::Drawn(drawn, Some(picture))) = events.recv_timeout(wait) else { panic!("not drawn") };
        assert_eq!((drawn, picture.dimensions()), (tile, (50, 60)));
        // Not asked for twice while the window has not taken it.
        worker.want([tile].into_iter());
        assert!(events.recv_timeout(Duration::from_millis(100)).is_err());
        worker.taken(tile);
        worker.want([tile].into_iter());
        assert!(matches!(events.recv_timeout(wait), Ok(Event::Drawn(_, Some(_)))));
        drop(worker);
        assert!(matches!(events.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Disconnected)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn says_why_a_file_does_not_open() {
        crate::documents::tests::use_built_plugin();
        let (sender, events) = mpsc::channel();
        let report = move |event| {
            let _ = sender.send(event);
        };
        let _worker = Worker::start("/no/such/file.pdf".into(), String::new(), report).unwrap();
        let event = events.recv_timeout(Duration::from_secs(20));
        assert!(matches!(event, Ok(Event::Opened(Err(PdfError::Io(_))))));
    }
}
