// The timed series of screenshots from the menu (round 2, task 22): dialog, counter and stop button in the status bar.

use super::*;
use crate::screenshot::series::{Series, SeriesEvent, TimedSeries};

thread_local! {
    static RUNNING: RefCell<Option<TimedSeries>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow) {
    ui.on_open_series(action(ui, |ui| {
        if ui.get_modal() {
            return;
        }
        let settings = with_state(|st| st.settings.series.clone());
        ui.set_series_interval(settings.interval_s.clamp(1, 86_400) as i32);
        ui.set_series_count(settings.count.min(100_000) as i32);
        ui.set_series_minimize(settings.minimize);
        ui.set_series_folder(settings.folder.display().to_string().into());
        let choice = crate::screenshot::screen_choice(with_state(|st| st.platform.name() == "linux-kde"));
        ui.set_series_only_all(!choice);
        if !choice {
            ui.set_series_what(0);
        }
        ui.set_series_open(true);
    }));
    ui.on_series_accepted(action(ui, start));
    // Also while an image is being saved.
    ui.on_stop_series(|| {
        RUNNING.with(|r| {
            if let Some(series) = r.borrow().as_ref() {
                series.stop();
            }
        });
    });
}

fn start(ui: &MainWindow) {
    if RUNNING.with(|r| r.borrow().is_some()) {
        return;
    }
    let (settings, all, kde) = with_state(|st| {
        let series = &mut st.settings.series;
        series.interval_s = ui.get_series_interval().max(1) as u32;
        series.count = ui.get_series_count().max(0) as u32;
        series.minimize = ui.get_series_minimize();
        (series.clone(), st.settings.clone(), st.platform.name() == "linux-kde")
    });
    let mode = shot_mode(ui.get_series_what());
    let count = settings.count;
    let minimize = settings.minimize;
    let mut first = true;
    let capture = move || {
        // A moment for the dialog (and the window) to leave the screen.
        if std::mem::take(&mut first) {
            std::thread::sleep(Duration::from_millis(600));
        }
        crate::screenshot::capture(mode, kde).map(|shot| shot.image)
    };
    let started = Series::open(&all, chrono::Local::now()).and_then(|series| {
        let folder = series.folder().display().to_string();
        let report = move |event| {
            let folder = folder.clone();
            let _ = slint::invoke_from_event_loop(move || show(event, count, &folder, minimize));
        };
        let wanted = (count > 0).then_some(u64::from(count));
        let interval = Duration::from_secs(u64::from(settings.interval_s));
        TimedSeries::start(series, interval, wanted, capture, report)
    });
    match started {
        Ok(series) => {
            RUNNING.with(|r| *r.borrow_mut() = Some(series));
            ui.set_series_text(tr(ui).invoke_series_progress(0, count as i32));
            ui.set_series_running(true);
            if minimize {
                ui.window().set_minimized(true);
            }
        }
        Err(err) => ui.set_info_text(tr(ui).invoke_series_failed(0, err.to_string().into())),
    }
}

fn show(event: SeriesEvent, count: u32, folder: &str, minimized: bool) {
    let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else { return };
    let t = tr(&ui);
    match event {
        SeriesEvent::Saved(done) => ui.set_series_text(t.invoke_series_progress(done as i32, count as i32)),
        SeriesEvent::Ended { saved, error } => {
            RUNNING.with(|r| *r.borrow_mut() = None);
            ui.set_series_running(false);
            if minimized {
                ui.window().set_minimized(false);
                // Wayland lets no program bring its window back. On KDE the window manager does it; elsewhere the
                // desktop at least tells that the series is over.
                if wayland_session() {
                    let text = t.invoke_series_ended(saved as i32, folder.into()).to_string();
                    let tell = move || crate::portal::notify(&text);
                    let told = tell.clone();
                    if !crate::screen::restore(Box::new(tell)) {
                        let _ = std::thread::Builder::new().spawn(told);
                    }
                }
            }
            match error {
                None => ui.set_info_note(t.invoke_series_ended(saved as i32, folder.into())),
                Some(err) if crate::screenshot::is_spectacle_missing(&err) => {
                    ui.set_info_text(t.invoke_spectacle_missing())
                }
                Some(err) => ui.set_info_text(t.invoke_series_failed(saved as i32, err.into())),
            }
        }
    }
}

/// At the end of the program: the picture being taken is still finished.
pub fn stop_and_wait() {
    if let Some(series) = RUNNING.with(|r| r.borrow_mut().take()) {
        series.stop();
        series.wait();
    }
}
