// A series of screenshots (round 2, task 22): numbered files in a folder of the day, without a window and without
// questions. Two ways: `--screenshot all --series` takes one per start (bound to a shortcut of the desktop), and
// `TimedSeries` takes one every few seconds.
//
// Two starts right after each other must not write into the same file: a name is reserved by creating the file (only
// one of them can), the picture then replaces the empty file in one step.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use image::RgbaImage;

use super::{format_pattern, save, save_options};
use crate::image_io::SaveOptions;
use crate::settings::Settings;

pub struct Series {
    folder: PathBuf,
    /// The file name around the number.
    before: String,
    after: String,
    digits: usize,
    next: u64,
    /// ".png"
    ending: String,
    options: SaveOptions,
}

/// A file name that is ours. Without a picture in it the empty file is removed again.
pub struct Reserved {
    pub path: PathBuf,
    options: SaveOptions,
    filled: bool,
}

/// The folder of the series for `now`.
pub fn folder(all: &Settings, now: DateTime<Local>) -> PathBuf {
    PathBuf::from(format_pattern(&all.series.folder.to_string_lossy(), now))
}

impl Series {
    /// The folder for `now` (created if needed). An existing series is continued after its highest number.
    pub fn open(all: &Settings, now: DateTime<Local>) -> std::io::Result<Series> {
        let settings = &all.series;
        let folder = folder(all, now);
        std::fs::create_dir_all(&folder)?;
        let name = format_pattern(&settings.name_pattern, now).replace(['/', '\\'], "_");
        let (before, digits, after) = split_number(&name);
        let mut series = Series {
            folder,
            before,
            after,
            digits,
            next: 1,
            ending: format!(".{}", all.screenshot.format.extension()),
            options: save_options(all),
        };
        for entry in std::fs::read_dir(&series.folder)?.flatten() {
            if let Some(n) = series.number_of(&entry.file_name().to_string_lossy()) {
                series.next = series.next.max(n.saturating_add(1));
            }
        }
        Ok(series)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The number of a file of this series.
    fn number_of(&self, file: &str) -> Option<u64> {
        let number =
            file.strip_suffix(self.ending.as_str())?.strip_prefix(&self.before)?.strip_suffix(&self.after)?;
        (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
            .then(|| number.parse().ok())
            .flatten()
    }

    /// The next free name, reserved by an empty file.
    pub fn reserve(&mut self) -> std::io::Result<Reserved> {
        loop {
            let number = format!("{:0width$}", self.next, width = self.digits);
            let path = self.folder.join(format!("{}{number}{}{}", self.before, self.after, self.ending));
            self.next += 1;
            match std::fs::File::options().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(Reserved { path, options: self.options, filled: false }),
                // Taken by another start in the meantime.
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
    }
}

impl Reserved {
    pub fn fill(mut self, image: &RgbaImage) -> Result<PathBuf, String> {
        save(image, &self.path, &self.options)?;
        self.filled = true;
        Ok(self.path.clone())
    }
}

impl Drop for Reserved {
    fn drop(&mut self) {
        if !self.filled {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// "shot_###" -> ("shot_", 3, ""); without a # the number comes at the end: "shot" -> ("shot_", 3, "").
fn split_number(name: &str) -> (String, usize, String) {
    let name = if name.trim().is_empty() { "shot" } else { name };
    match name.find('#') {
        Some(at) => {
            let digits = name[at..].bytes().take_while(|b| *b == b'#').count();
            (name[..at].into(), digits, name[at + digits..].into())
        }
        None => (format!("{name}_"), 3, String::new()),
    }
}

/// What a running series reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeriesEvent {
    /// So many pictures are saved.
    Saved(u64),
    /// The end: all taken or stopped (error None), or given up.
    Ended { saved: u64, error: Option<String> },
}

/// After so many failures in a row the series gives up (one alone may be a window that just closed).
const MAX_FAILURES: u32 = 3;

pub struct TimedSeries {
    stop: Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

impl TimedSeries {
    /// A picture now and then every `interval`, `count` times (None: until stopped). `capture` and `report` run on
    /// the series' own thread.
    pub fn start(
        mut series: Series,
        interval: Duration,
        count: Option<u64>,
        mut capture: impl FnMut() -> Result<RgbaImage, String> + Send + 'static,
        report: impl Fn(SeriesEvent) + Send + 'static,
    ) -> std::io::Result<TimedSeries> {
        let (stop, stopped) = channel::<()>();
        let thread = std::thread::Builder::new().name("screenshot-series".into()).spawn(move || {
            let (mut saved, mut failures) = (0, 0);
            let mut error = None;
            let mut due = Instant::now();
            while count.is_none_or(|count| saved < count) {
                match stopped.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Err(RecvTimeoutError::Timeout) => {}
                    // Stopped, or nobody is there any more who could stop it.
                    _ => break,
                }
                let result =
                    capture().and_then(|image| series.reserve().map_err(|e| e.to_string())?.fill(&image));
                match result {
                    Ok(_) => {
                        saved += 1;
                        failures = 0;
                        report(SeriesEvent::Saved(saved));
                    }
                    Err(err) => {
                        failures += 1;
                        if failures >= MAX_FAILURES {
                            error = Some(err);
                            break;
                        }
                    }
                }
                // Fixed times, so the pictures do not drift; a time that has passed already is left out.
                due += interval;
                due = due.max(Instant::now());
            }
            report(SeriesEvent::Ended { saved, error });
        })?;
        Ok(TimedSeries { stop, thread })
    }

    pub fn stop(&self) {
        let _ = self.stop.send(());
    }

    /// Waits for the end.
    pub fn wait(self) {
        let TimedSeries { stop, thread } = self;
        let _ = thread.join();
        drop(stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SeriesSettings, ShotFormat};
    use crate::test_fixtures::{temp_dir, touch};
    use chrono::TimeZone;
    use std::sync::{Arc, Mutex};

    fn settings(dir: &Path, name: &str) -> Settings {
        let series = SeriesSettings {
            folder: dir.to_path_buf(),
            name_pattern: name.into(),
            ..SeriesSettings::default()
        };
        Settings { series, ..Settings::default() }
    }

    fn noon() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 22, 12, 0, 0).unwrap()
    }

    fn picture() -> RgbaImage {
        RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255]))
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn series_numbering_continues() {
        let dir = temp_dir("series-continues");
        for name in ["shot_001.png", "shot_007.png", "shot_900.jpg", "shot_x.png", "other_050.png"] {
            touch(&dir.join(name));
        }
        let mut series = Series::open(&settings(&dir, "shot_###"), noon()).unwrap();
        let path = series.reserve().unwrap().fill(&picture()).unwrap();
        assert_eq!(path, dir.join("shot_008.png"));
        assert_eq!(image::open(&path).unwrap().width(), 3);
        // More numbers than digits.
        touch(&dir.join("shot_1234.png"));
        let mut series = Series::open(&settings(&dir, "shot_###"), noon()).unwrap();
        assert_eq!(series.reserve().unwrap().path, dir.join("shot_1235.png"));
    }

    #[test]
    fn series_folder_created() {
        let dir = temp_dir("series-folder");
        let series = Series::open(&settings(&dir.join("a/series-%Y-%m-%d"), "x"), noon()).unwrap();
        assert_eq!(series.folder(), dir.join("a/series-2026-12-22"));
        assert!(series.folder().is_dir());
    }

    #[test]
    fn name_patterns() {
        assert_eq!(split_number("shot_###"), ("shot_".into(), 3, "".into()));
        assert_eq!(split_number("#-a#"), ("".into(), 1, "-a#".into()));
        assert_eq!(split_number("shot"), ("shot_".into(), 3, "".into()));
        assert_eq!(split_number(" "), ("shot_".into(), 3, "".into()));
        let dir = temp_dir("series-names");
        let mut series = Series::open(&settings(&dir, "%Y/kép ##"), noon()).unwrap();
        assert_eq!(series.reserve().unwrap().path, dir.join("2026_kép 01.png"));
        let mut all = settings(&dir, "s#");
        all.screenshot.format = ShotFormat::Jpeg;
        let path = Series::open(&all, noon()).unwrap().reserve().unwrap().fill(&picture()).unwrap();
        assert_eq!(path, dir.join("s1.jpg"));
        assert_eq!(Series::open(&all, noon()).unwrap().next, 2);
    }

    #[test]
    fn unused_name_is_given_back() {
        let dir = temp_dir("series-unused");
        let mut series = Series::open(&settings(&dir, "s#"), noon()).unwrap();
        drop(series.reserve().unwrap());
        assert!(names(&dir).is_empty());
    }

    #[test]
    fn fast_starts_get_their_own_files() {
        // Like a shortcut pressed quickly: every start opens the series on its own.
        let dir = temp_dir("series-parallel");
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let settings = settings(&dir, "shot_###");
                std::thread::spawn(move || {
                    Series::open(&settings, noon()).unwrap().reserve().unwrap().fill(&picture()).unwrap()
                })
            })
            .collect();
        let mut paths: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), 8);
        assert_eq!(names(&dir).len(), 8, "no temporary files: {:?}", names(&dir));
    }

    type Events = Arc<Mutex<Vec<SeriesEvent>>>;

    fn collect() -> (Events, impl Fn(SeriesEvent) + Send + 'static) {
        let events = Events::default();
        let log = Arc::clone(&events);
        (events, move |e| log.lock().unwrap().push(e))
    }

    #[test]
    fn timed_series_takes_the_wanted_number() {
        let dir = temp_dir("series-timed");
        let series = Series::open(&settings(&dir, "shot_###"), noon()).unwrap();
        let (events, report) = collect();
        // The second picture fails once: it is tried again at the next time.
        let mut calls = 0;
        let capture = move || {
            calls += 1;
            if calls == 2 {
                Err("no window".to_string())
            } else {
                Ok(picture())
            }
        };
        TimedSeries::start(series, Duration::from_millis(5), Some(3), capture, report).unwrap().wait();
        assert_eq!(names(&dir), ["shot_001.png", "shot_002.png", "shot_003.png"]);
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 4);
        assert_eq!(events.last(), Some(&SeriesEvent::Ended { saved: 3, error: None }));
    }

    #[test]
    fn timed_series_stops_at_once() {
        let dir = temp_dir("series-stop");
        let series = Series::open(&settings(&dir, "shot_###"), noon()).unwrap();
        let (events, report) = collect();
        let started = Instant::now();
        let running =
            TimedSeries::start(series, Duration::from_secs(3600), None, || Ok(picture()), report).unwrap();
        while events.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(2));
        }
        running.stop();
        running.wait();
        assert!(started.elapsed() < Duration::from_secs(60), "does not wait for the next time");
        assert_eq!(events.lock().unwrap().last(), Some(&SeriesEvent::Ended { saved: 1, error: None }));
    }

    #[test]
    fn timed_series_gives_up_after_failures() {
        let dir = temp_dir("series-fails");
        let series = Series::open(&settings(&dir, "shot_###"), noon()).unwrap();
        let (events, report) = collect();
        let fail = || Err("no screen".to_string());
        TimedSeries::start(series, Duration::from_millis(1), None, fail, report).unwrap().wait();
        let end = SeriesEvent::Ended { saved: 0, error: Some("no screen".into()) };
        assert_eq!(*events.lock().unwrap(), [end]);
        assert!(names(&dir).is_empty());
    }
}
