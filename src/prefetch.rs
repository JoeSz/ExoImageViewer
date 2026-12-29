// Loading ahead and keeping recently viewed images in memory, so paging is instant.
//
// A few worker threads take paths from a queue, decode them and build the mip levels. The results go into a
// cache with a memory budget (the least recently used image goes first). The UI asks `get()` for the image it
// wants; if it is not there yet it `request()`s it and waits for a `Ready` event.
//
// The UI says with `set_wanted()` which images are still interesting (current one + neighbours). Work for other
// images is skipped, and their results are not kept: fast paging never fills the memory with stale images.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use crate::image_io::{LoadError, LoadedImage};
use crate::memory;
use crate::view::MipChain;

/// A loaded image ready to be shown.
pub struct Prepared {
    pub loaded: LoadedImage,
    pub mips: MipChain,
}

impl Prepared {
    pub fn new(loaded: LoadedImage) -> Prepared {
        let mips = MipChain::build(Arc::clone(&loaded.image));
        Prepared { loaded, mips }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    /// The user waits for this one: to the front of the queue.
    Now,
    /// A neighbour, load when there is time.
    Soon,
}

pub enum PrefetchEvent {
    Ready(PathBuf),
    Failed(PathBuf, LoadError),
}

struct CacheEntry {
    prepared: Arc<Prepared>,
    /// File time when it was loaded; a different time later means the file changed.
    modified: SystemTime,
    bytes: u64,
    /// Larger = used more recently.
    last_used: u64,
    /// The user waits for it and it was not fetched yet: it must not be pushed out before.
    awaited: bool,
}

#[derive(Default)]
struct Inner {
    queue: VecDeque<(PathBuf, Priority)>,
    in_progress: HashSet<PathBuf>,
    /// Being loaded ahead when the user came to them.
    now_awaited: HashSet<PathBuf>,
    cache: HashMap<PathBuf, CacheEntry>,
    /// Empty = everything is wanted (before the first set_wanted).
    wanted: HashSet<PathBuf>,
    used_bytes: u64,
    clock: u64,
    shutdown: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    work: Condvar,
    budget_bytes: u64,
    /// Free memory of the computer.
    free: fn() -> Option<u64>,
}

pub struct Prefetcher {
    shared: Arc<Shared>,
    events: Receiver<PrefetchEvent>,
}

impl Prefetcher {
    /// `notify` is called on a worker thread after every new event (the UI uses it to wake up and call try_recv).
    pub fn new(budget_bytes: u64, threads: usize, notify: impl Fn() + Send + Sync + 'static) -> Prefetcher {
        Self::with_memory(budget_bytes, threads, memory::free, notify)
    }

    fn with_memory(
        budget_bytes: u64,
        threads: usize,
        free: fn() -> Option<u64>,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Prefetcher {
        let shared = Arc::new(Shared { inner: Mutex::default(), work: Condvar::new(), budget_bytes, free });
        let (sender, events) = channel();
        let notify = Arc::new(notify);
        for _ in 0..threads.max(1) {
            let shared = Arc::clone(&shared);
            let sender = sender.clone();
            let notify = Arc::clone(&notify);
            std::thread::spawn(move || worker(&shared, &sender, &*notify));
        }
        Prefetcher { shared, events }
    }

    /// Asks for an image. Nothing happens if it is cached (and unchanged), queued or being loaded already.
    pub fn request(&self, path: PathBuf, priority: Priority) {
        let mut inner = self.shared.inner.lock().expect("prefetch lock");
        if inner.in_progress.contains(&path) {
            if priority == Priority::Now {
                inner.now_awaited.insert(path);
            }
            return;
        }
        if is_fresh(&inner, &path) {
            return;
        }
        if let Some(pos) = inner.queue.iter().position(|(queued, _)| *queued == path) {
            if priority == Priority::Soon {
                return;
            }
            inner.queue.remove(pos);
        }
        match priority {
            Priority::Now => inner.queue.push_front((path, priority)),
            Priority::Soon => inner.queue.push_back((path, priority)),
        }
        self.shared.work.notify_one();
    }

    /// The next request reads the file again, whatever its date says.
    pub fn forget(&self, path: &Path) {
        let mut inner = self.shared.inner.lock().expect("prefetch lock");
        if let Some(old) = inner.cache.remove(path) {
            inner.used_bytes -= old.bytes;
        }
    }

    /// The same for all of these.
    pub fn forget_all(&self, which: impl Fn(&Path) -> bool) {
        let mut inner = self.shared.inner.lock().expect("prefetch lock");
        let paths: Vec<PathBuf> = inner.cache.keys().filter(|path| which(path)).cloned().collect();
        for path in paths {
            inner.used_bytes -= inner.cache.remove(&path).map_or(0, |old| old.bytes);
        }
    }

    /// The cached image as it is; that does not count as a use of it.
    pub fn peek(&self, path: &Path) -> Option<Arc<Prepared>> {
        let inner = self.shared.inner.lock().expect("prefetch lock");
        inner.cache.get(path).map(|entry| Arc::clone(&entry.prepared))
    }

    /// The cached image, if it is there and the file did not change since.
    pub fn get(&self, path: &Path) -> Option<Arc<Prepared>> {
        let mut inner = self.shared.inner.lock().expect("prefetch lock");
        if !is_fresh(&inner, path) {
            if let Some(old) = inner.cache.remove(path) {
                inner.used_bytes -= old.bytes;
            }
            return None;
        }
        inner.clock += 1;
        let now = inner.clock;
        let entry = inner.cache.get_mut(path)?;
        entry.last_used = now;
        entry.awaited = false;
        Some(Arc::clone(&entry.prepared))
    }

    /// The images still of interest. Queued work for other images is dropped; cached images stay (they may be
    /// needed again when the user pages back) until the budget pushes them out.
    pub fn set_wanted(&self, paths: &[PathBuf]) {
        let wanted: HashSet<PathBuf> = paths.iter().cloned().collect();
        let mut inner = self.shared.inner.lock().expect("prefetch lock");
        inner.queue.retain(|(queued, _)| wanted.contains(queued));
        inner.wanted = wanted;
    }

    pub fn try_recv(&self) -> Option<PrefetchEvent> {
        self.events.try_recv().ok()
    }

    #[cfg(test)]
    fn recv_timeout(&self, timeout: std::time::Duration) -> Option<PrefetchEvent> {
        self.events.recv_timeout(timeout).ok()
    }
}

impl Drop for Prefetcher {
    fn drop(&mut self) {
        // Workers finish the image they are on and then stop.
        self.shared.inner.lock().expect("prefetch lock").shutdown = true;
        self.shared.work.notify_all();
    }
}

/// Cached, and the file still has the same modification time.
fn is_fresh(inner: &Inner, path: &Path) -> bool {
    match inner.cache.get(path) {
        Some(entry) => file_time(path) == Some(entry.modified),
        None => false,
    }
}

fn file_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn worker(shared: &Shared, sender: &Sender<PrefetchEvent>, notify: &(dyn Fn() + Send + Sync)) {
    loop {
        // Take the next job, or sleep until there is one.
        let (path, priority) = {
            let mut inner = shared.inner.lock().expect("prefetch lock");
            loop {
                if inner.shutdown {
                    return;
                }
                if let Some((path, priority)) = inner.queue.pop_front() {
                    let mut wanted = inner.wanted.is_empty() || inner.wanted.contains(&path);
                    // Memory is short: nothing is loaded ahead (it is loaded when the user comes to it).
                    if priority == Priority::Soon {
                        let used = inner.used_bytes;
                        let limit = memory::cache_limit(shared.budget_bytes, used, (shared.free)());
                        wanted &= limit == shared.budget_bytes || limit > used;
                    }
                    if wanted && !is_fresh(&inner, &path) && !inner.in_progress.contains(&path) {
                        inner.in_progress.insert(path.clone());
                        break (path, priority);
                    }
                    continue;
                }
                inner = shared.work.wait(inner).expect("prefetch lock");
            }
        };

        // The slow part, without holding the lock.
        let modified = file_time(&path);
        let result = crate::sealed::load(&path).map(Prepared::new);

        let event = {
            let mut inner = shared.inner.lock().expect("prefetch lock");
            inner.in_progress.remove(&path);
            match result {
                Ok(prepared) => {
                    let still_wanted = inner.wanted.is_empty() || inner.wanted.contains(&path);
                    if !still_wanted {
                        continue; // the user paged on: throw it away, no event
                    }
                    let used = inner.used_bytes + prepared.mips.bytes();
                    let limit = memory::cache_limit(shared.budget_bytes, used, (shared.free)());
                    let awaited = inner.now_awaited.remove(&path) || priority == Priority::Now;
                    insert(&mut inner, limit, &path, prepared, modified, awaited);
                    PrefetchEvent::Ready(path)
                }
                Err(err) => PrefetchEvent::Failed(path, err),
            }
        };
        if sender.send(event).is_err() {
            return; // the Prefetcher is gone
        }
        notify();
    }
}

/// Puts an image into the cache and pushes out the least recently used ones until the budget fits again.
/// The new image itself always stays, even if it alone is larger than the budget.
fn insert(
    inner: &mut Inner,
    budget: u64,
    path: &Path,
    prepared: Prepared,
    modified: Option<SystemTime>,
    awaited: bool,
) {
    let bytes = prepared.mips.bytes();
    inner.clock += 1;
    let entry = CacheEntry {
        prepared: Arc::new(prepared),
        modified: modified.unwrap_or(SystemTime::UNIX_EPOCH),
        bytes,
        last_used: inner.clock,
        awaited,
    };
    if let Some(old) = inner.cache.insert(path.to_path_buf(), entry) {
        inner.used_bytes -= old.bytes;
    }
    inner.used_bytes += bytes;
    while inner.used_bytes > budget && inner.cache.len() > 1 {
        let oldest = inner
            .cache
            .iter()
            .filter(|(key, entry)| key.as_path() != path && !(entry.awaited && inner.wanted.contains(*key)))
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone());
        let Some(oldest) = oldest else { break };
        if let Some(old) = inner.cache.remove(&oldest) {
            inner.used_bytes -= old.bytes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, write_image};
    use std::fs;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(10);

    /// Requests `path` and waits for its event.
    fn load(prefetch: &Prefetcher, path: &Path) -> PrefetchEvent {
        prefetch.request(path.to_path_buf(), Priority::Now);
        prefetch.recv_timeout(WAIT).expect("an event within 10 s")
    }

    #[test]
    fn cache_hit_after_ready() {
        let dir = temp_dir("pf-hit");
        let a = dir.join("a.png");
        write_image(&a, 40, 30);
        let prefetch = Prefetcher::new(u64::MAX, 2, || {});
        assert!(prefetch.get(&a).is_none());
        assert!(matches!(load(&prefetch, &a), PrefetchEvent::Ready(p) if p == a));
        let prepared = prefetch.get(&a).expect("cached");
        assert_eq!(prepared.loaded.image.width(), 40);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn budget_evicts_oldest() {
        let dir = temp_dir("pf-budget");
        let paths: Vec<PathBuf> = ["a.png", "b.png", "c.png"].iter().map(|n| dir.join(n)).collect();
        for path in &paths {
            write_image(path, 100, 100);
        }
        // One 100x100 image: 30 000 bytes (RGB); the budget holds two.
        let prefetch = Prefetcher::new(70_000, 1, || {});
        for path in &paths {
            assert!(matches!(load(&prefetch, path), PrefetchEvent::Ready(_)));
        }
        assert!(prefetch.get(&paths[0]).is_none(), "the oldest one must be gone");
        assert!(prefetch.get(&paths[1]).is_some());
        assert!(prefetch.get(&paths[2]).is_some());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changed_file_is_reloaded() {
        let dir = temp_dir("pf-changed");
        let a = dir.join("a.png");
        write_image(&a, 40, 30);
        let prefetch = Prefetcher::new(u64::MAX, 1, || {});
        load(&prefetch, &a);
        assert!(prefetch.get(&a).is_some());
        // Same name, new content and a different modification time.
        write_image(&a, 50, 30);
        let later = SystemTime::now() + Duration::from_secs(5);
        fs::File::options().write(true).open(&a).unwrap().set_modified(later).unwrap();
        assert!(prefetch.get(&a).is_none(), "the changed file must not come from the cache");
        load(&prefetch, &a);
        assert_eq!(prefetch.get(&a).unwrap().loaded.image.width(), 50);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wanted_list_cancels_stale() {
        let dir = temp_dir("pf-wanted");
        let (a, b) = (dir.join("a.png"), dir.join("b.png"));
        write_image(&a, 40, 30);
        write_image(&b, 40, 30);
        let prefetch = Prefetcher::new(u64::MAX, 1, || {});
        prefetch.set_wanted(std::slice::from_ref(&b));
        prefetch.request(a.clone(), Priority::Soon);
        assert!(matches!(load(&prefetch, &b), PrefetchEvent::Ready(p) if p == b));
        // Give a stale job time to run (it must not).
        assert!(prefetch.recv_timeout(Duration::from_millis(300)).is_none());
        assert!(prefetch.get(&a).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_ahead_without_free_memory() {
        let dir = temp_dir("pf-memory");
        let (a, b) = (dir.join("a.png"), dir.join("b.png"));
        write_image(&a, 40, 30);
        write_image(&b, 40, 30);
        let prefetch = Prefetcher::with_memory(1 << 30, 1, || Some(1000), || {});
        prefetch.request(b.clone(), Priority::Soon);
        assert!(prefetch.recv_timeout(Duration::from_millis(300)).is_none());
        // The image the user looks at is always loaded, and the one before it makes room.
        for path in [&a, &b] {
            assert!(matches!(load(&prefetch, path), PrefetchEvent::Ready(p) if p == *path));
            assert!(prefetch.get(path).is_some());
        }
        assert!(prefetch.get(&a).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_image_reports_error() {
        let dir = temp_dir("pf-failed");
        let (bad, good) = (dir.join("bad.png"), dir.join("good.png"));
        fs::write(&bad, b"not a png").unwrap();
        write_image(&good, 40, 30);
        let prefetch = Prefetcher::new(u64::MAX, 1, || {});
        assert!(matches!(load(&prefetch, &bad), PrefetchEvent::Failed(p, _) if p == bad));
        // The worker is still alive.
        assert!(matches!(load(&prefetch, &good), PrefetchEvent::Ready(p) if p == good));
        fs::remove_dir_all(dir).unwrap();
    }
}
