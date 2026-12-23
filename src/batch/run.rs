// Running a batch on worker threads (round 2, task 20). A file that fails does not stop the others; "stop" lets the
// files in work finish and starts no new ones, so there is never a half-written file.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use super::naming::{CollisionMode, NameProblem, PlannedName};
use super::ops::{process_one, BatchError, BatchOptions, Made, Notes};

/// Puts a file into the trash (tests use their own).
pub type TrashFn = fn(&Path) -> Result<(), String>;

pub fn system_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}

/// Worker threads of a run: the processor's cores, at most 4 (each one holds a whole image in memory).
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(4)
}

/// A file that is done.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub source: PathBuf,
    pub target: PathBuf,
    pub made: Made,
    /// The original should have gone to the trash, but that failed (it is still there).
    pub trash_error: Option<String>,
    pub notes: Notes,
}

/// Why a file failed.
#[derive(Debug)]
pub enum Failure {
    Batch(BatchError),
    /// A decoder or encoder crashed on this file.
    Crashed,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Batch(err) => err.fmt(f),
            Failure::Crashed => f.write_str("internal error while processing the image"),
        }
    }
}

#[derive(Debug, Default)]
pub struct BatchReport {
    pub ok: Vec<Done>,
    pub skipped: Vec<(PathBuf, NameProblem)>,
    pub failed: Vec<(PathBuf, Failure)>,
    /// Files that were not started because of "stop".
    pub not_started: usize,
}

enum FileResult {
    Ok(Done),
    Skipped(NameProblem),
    Failed(Failure),
}

struct Shared {
    list: Vec<PlannedName>,
    mode: CollisionMode,
    opts: BatchOptions,
    trash: TrashFn,
    /// One at a time: two originals with the same name would race for a name in the trash.
    trash_lock: Mutex<()>,
    next: AtomicUsize,
    done: AtomicUsize,
    stop: AtomicBool,
    results: Mutex<Vec<Option<FileResult>>>,
}

pub struct BatchRun {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl BatchRun {
    /// `list`: the plan made with the same `mode`. `Ask` has to be answered before: marked files are left out.
    pub fn start(
        list: Vec<PlannedName>,
        mode: CollisionMode,
        opts: BatchOptions,
        threads: usize,
        trash: TrashFn,
    ) -> BatchRun {
        let results = list.iter().map(|_| None).collect();
        let shared = Arc::new(Shared {
            list,
            mode,
            opts,
            trash,
            trash_lock: Mutex::new(()),
            next: AtomicUsize::new(0),
            done: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            results: Mutex::new(results),
        });
        let threads = (0..threads.max(1))
            .filter_map(|i| {
                let shared = Arc::clone(&shared);
                std::thread::Builder::new().name(format!("batch-{i}")).spawn(move || shared.work()).ok()
            })
            .collect();
        BatchRun { shared, threads }
    }

    /// (files done, all files)
    pub fn progress(&self) -> (usize, usize) {
        (self.shared.done.load(Ordering::Relaxed), self.shared.list.len())
    }

    /// The files in work are finished, no new one is started.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }

    pub fn is_finished(&self) -> bool {
        self.threads.iter().all(JoinHandle::is_finished)
    }

    /// Waits for the threads and collects the results in list order.
    pub fn finish(self) -> BatchReport {
        for thread in self.threads {
            let _ = thread.join();
        }
        let mut report = BatchReport::default();
        let results =
            std::mem::take(&mut *self.shared.results.lock().unwrap_or_else(PoisonError::into_inner));
        for (planned, result) in self.shared.list.iter().zip(results) {
            match result {
                Some(FileResult::Ok(done)) => report.ok.push(done),
                Some(FileResult::Skipped(why)) => report.skipped.push((planned.source.clone(), why)),
                Some(FileResult::Failed(why)) => report.failed.push((planned.source.clone(), why)),
                None => report.not_started += 1,
            }
        }
        report
    }
}

impl Shared {
    fn work(&self) {
        while !self.stop.load(Ordering::Relaxed) {
            let index = self.next.fetch_add(1, Ordering::Relaxed);
            let Some(planned) = self.list.get(index) else { break };
            // A crash of an image library on one file must not take the others with it.
            let result = catch_unwind(AssertUnwindSafe(|| self.one(planned)))
                .unwrap_or(FileResult::Failed(Failure::Crashed));
            self.results.lock().unwrap_or_else(PoisonError::into_inner)[index] = Some(result);
            self.done.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn one(&self, planned: &PlannedName) -> FileResult {
        let may_replace = match planned.problem {
            None => false,
            Some(NameProblem::ExistsOnDisk) if self.mode == CollisionMode::Overwrite => true,
            Some(problem) => return FileResult::Skipped(problem),
        };
        match process_one(&planned.source, &planned.target, &self.opts, may_replace) {
            Ok(outcome) => {
                let ops = &self.opts.ops;
                // An animation of which only the first picture was taken stays.
                let trash_original =
                    ops.trash_originals && !ops.overwrite_originals && !outcome.notes.first_only;
                let to_trash = outcome.original_left || trash_original;
                let trash_error = to_trash.then(|| self.throw_away(&planned.source)).flatten();
                FileResult::Ok(Done {
                    source: planned.source.clone(),
                    target: planned.target.clone(),
                    made: outcome.made,
                    trash_error,
                    notes: outcome.notes,
                })
            }
            Err(err) => FileResult::Failed(Failure::Batch(err)),
        }
    }

    fn throw_away(&self, original: &Path) -> Option<String> {
        let _one_at_a_time = self.trash_lock.lock().unwrap_or_else(PoisonError::into_inner);
        (self.trash)(original).err()
    }
}

#[cfg(test)]
mod tests {
    use super::super::ops::{BatchOps, OutFormat, ResizeSpec, Turn};
    use super::*;
    use crate::test_fixtures::{temp_dir, write_image};

    fn planned(dir: &Path, names: &[&str]) -> Vec<PlannedName> {
        names
            .iter()
            .map(|name| PlannedName {
                source: dir.join(name),
                target: dir.join("out").join(name),
                problem: None,
            })
            .collect()
    }

    fn turned() -> BatchOptions {
        let ops = BatchOps { turn: Turn::Right, ..BatchOps::default() };
        BatchOptions { ops, watermark: None, background: [255, 255, 255] }
    }

    fn no_trash(path: &Path) -> Result<(), String> {
        panic!("nothing should go to the trash: {}", path.display())
    }

    /// "Trash" for the tests: a folder next to the file.
    fn test_trash(path: &Path) -> Result<(), String> {
        let bin = path.parent().unwrap().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::rename(path, bin.join(path.file_name().unwrap())).map_err(|e| e.to_string())
    }

    #[test]
    fn bad_file_does_not_stop_run() {
        let dir = temp_dir("batch-run-bad");
        write_image(&dir.join("a.png"), 20, 10);
        std::fs::write(dir.join("b.png"), b"this is no image").unwrap();
        write_image(&dir.join("c.png"), 20, 10);
        let list = planned(&dir, &["a.png", "b.png", "c.png"]);
        let report = BatchRun::start(list, CollisionMode::Ask, turned(), 2, no_trash).finish();
        let sources: Vec<_> = report.ok.iter().map(|d| d.source.clone()).collect();
        assert_eq!(sources, [dir.join("a.png"), dir.join("c.png")]);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, dir.join("b.png"));
        assert!(!report.failed[0].1.to_string().is_empty());
        assert!(!dir.join("out/b.png").exists());
    }

    #[test]
    fn stop_leaves_no_partial_files() {
        let dir = temp_dir("batch-run-stop");
        let names: Vec<String> = (0..40).map(|i| format!("{i}.png")).collect();
        for name in &names {
            write_image(&dir.join(name), 300, 200);
        }
        let list = planned(&dir, &names.iter().map(String::as_str).collect::<Vec<_>>());
        let run = BatchRun::start(list, CollisionMode::Ask, turned(), 2, no_trash);
        while run.progress().0 == 0 {
            std::thread::yield_now();
        }
        run.stop();
        let report = run.finish();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.ok.len() + report.not_started, 40);
        let written: Vec<_> =
            std::fs::read_dir(dir.join("out")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(written.len(), report.ok.len(), "no temporary files: {written:?}");
        for file in written {
            assert_eq!(image::open(&file).unwrap().width(), 200, "{}", file.display());
        }
    }

    #[test]
    fn trash_originals_only_successful() {
        let dir = temp_dir("batch-run-trash");
        write_image(&dir.join("a.png"), 20, 10);
        std::fs::write(dir.join("b.png"), b"garbage").unwrap();
        write_image(&dir.join("c.png"), 20, 10);
        let mut list = planned(&dir, &["a.png", "b.png", "c.png"]);
        list[2].problem = Some(NameProblem::ExistsOnDisk);
        let mut opts = turned();
        opts.ops.trash_originals = true;
        let report = BatchRun::start(list, CollisionMode::Skip, opts, 2, test_trash).finish();
        assert_eq!((report.ok.len(), report.failed.len(), report.skipped.len()), (1, 1, 1));
        assert!(!dir.join("a.png").exists() && dir.join("bin/a.png").exists());
        assert!(
            dir.join("b.png").exists() && dir.join("c.png").exists(),
            "failed and skipped originals stay"
        );
    }

    #[test]
    fn replaced_original_goes_to_the_trash() {
        let dir = temp_dir("batch-run-in-place");
        write_image(&dir.join("a.png"), 20, 10);
        let list = vec![PlannedName { source: dir.join("a.png"), target: dir.join("a.jpg"), problem: None }];
        let ops = BatchOps {
            overwrite_originals: true,
            convert: Some(OutFormat::Jpg),
            do_resize: true,
            resize: ResizeSpec { width: 10, height: 0, ..ResizeSpec::default() },
            ..BatchOps::default()
        };
        let opts = BatchOptions { ops, watermark: None, background: [255, 255, 255] };
        let report = BatchRun::start(list, CollisionMode::Ask, opts, 1, test_trash).finish();
        assert_eq!(report.ok.len(), 1);
        assert_eq!(report.ok[0].trash_error, None);
        assert_eq!(image::image_dimensions(dir.join("a.jpg")).unwrap(), (10, 5));
        assert!(!dir.join("a.png").exists() && dir.join("bin/a.png").exists());
    }
}
