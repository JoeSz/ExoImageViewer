// Help > About: name, version, the animated picture with the logo that draws itself, the look for a newer version;
// and Help > User guide.

use super::*;
use crate::update::{self, Release};

/// Joe's logo: one line, drawn like with a pen.
const LOGO: &str = include_str!("../../ui/icons/own/joeszalai.svg");
/// How long the pen needs.
const DRAWING: Duration = Duration::from_millis(3000);

thread_local! {
    static PEN: slint::Timer = slint::Timer::default();
    /// The newer version that was found.
    static FOUND: RefCell<Option<Release>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow) {
    ui.set_about_version(update::VERSION.into());
    ui.set_about_repository(update::repository().unwrap_or_default().into());
    ui.on_open_about(action(ui, |ui| {
        if !ui.get_modal() {
            ui.set_about_open(true);
            draw_logo(ui);
        }
    }));
    ui.on_about_picture_clicked(action(ui, draw_logo));
    ui.on_about_open_page(action(ui, |ui| {
        let found = FOUND.with(|found| found.borrow().as_ref().map(|release| release.page.clone()));
        if let Some(page) = found.or_else(|| update::repository().map(str::to_string)) {
            open_page(ui, &page);
        }
    }));
    ui.on_about_check(action(ui, check));
    ui.on_about_update(action(ui, start_update));
    ui.on_open_guide(action(ui, |ui| {
        let language = with_state(|st| st.settings.language.clone()).unwrap_or_else(system_language);
        match crate::guide::prepare(&language) {
            Ok(page) => open_page(ui, &page.display().to_string()),
            Err(err) => ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into())),
        }
    }));
}

fn open_page(ui: &MainWindow, page: &str) {
    if let Err(err) = with_state(|st| st.platform.open_url(page)) {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
    }
}

/// Asks GitHub on a thread of its own.
fn check(ui: &MainWindow) {
    let Some(repository) = update::repository() else { return };
    if ui.get_about_checking() {
        return;
    }
    ui.set_about_checking(true);
    ui.set_about_news(SharedString::default());
    let weak = ui.as_weak();
    let asked = std::thread::Builder::new().name("update".into()).spawn(move || {
        let result = update::newer_release(repository);
        let _ = weak.upgrade_in_event_loop(move |ui| show_news(&ui, result));
    });
    if let Err(err) = asked {
        show_news(ui, Err(err.to_string()));
    }
}

fn show_news(ui: &MainWindow, result: Result<Option<Release>, String>) {
    let t = tr(ui);
    ui.set_about_checking(false);
    ui.set_about_news(match &result {
        Ok(Some(release)) => t.invoke_newer_version(release.version.as_str().into()),
        Ok(None) => t.invoke_newest_version(),
        Err(err) => t.invoke_no_version_answer(err.as_str().into()),
    });
    let release = result.ok().flatten();
    ui.set_about_newer(release.is_some());
    ui.set_about_updatable(release.as_ref().is_some_and(|release| release.file.is_some()));
    FOUND.with(|found| *found.borrow_mut() = release);
}

/// Loads the newer version and puts it in the place of this one, on a thread of its own.
fn start_update(ui: &MainWindow) {
    let release = FOUND.with(|found| found.borrow().clone());
    let Some(Release { version, file: Some(file), .. }) = release else { return };
    if ui.get_about_checking() {
        return;
    }
    ui.set_about_checking(true);
    ui.set_about_news(tr(ui).invoke_downloading(0));
    let weak = ui.as_weak();
    let started = std::thread::Builder::new().name("update".into()).spawn(move || {
        let progress = |percent: u8| {
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let t = tr(&ui);
                let done = percent >= 100;
                ui.set_about_news(if done {
                    t.invoke_checking_download()
                } else {
                    t.invoke_downloading(percent.into())
                });
            });
        };
        let result = update::install(&crate::integrate::program_file(), &file, &version, &progress);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let t = tr(&ui);
            ui.set_about_checking(false);
            ui.set_about_news(match &result {
                Ok(()) => t.invoke_update_ready(version.as_str().into()),
                Err(err) if err == update::DOES_NOT_START => t.invoke_update_blocked(),
                Err(err) => t.invoke_update_failed(err.as_str().into()),
            });
            // Done: no second time.
            ui.set_about_updatable(result.is_err());
        });
    });
    if let Err(err) = started {
        ui.set_about_checking(false);
        ui.set_about_news(tr(ui).invoke_update_failed(err.to_string().into()));
    }
}

/// The line grows from its start to its end; the timer stops with the window.
fn draw_logo(ui: &MainWindow) {
    let line = logo_line(LOGO);
    let started = Instant::now();
    let weak = ui.as_weak();
    ui.set_about_logo(SharedString::default());
    PEN.with(|pen| {
        pen.start(slint::TimerMode::Repeated, Duration::from_millis(33), move || {
            let part = (started.elapsed().as_secs_f64() / DRAWING.as_secs_f64()).min(1.0);
            let open = weak.upgrade().filter(|ui| ui.get_about_open());
            if let Some(ui) = &open {
                // Slow at both ends, as a hand does it.
                ui.set_about_logo(drawn(&line, part * part * (3.0 - 2.0 * part)).into());
            }
            if open.is_none() || part >= 1.0 {
                PEN.with(slint::Timer::stop);
            }
        });
    });
}

/// The points along the path of the logo ("M x,y C x1,y1 x2,y2 x,y …").
fn logo_line(svg: &str) -> Vec<(f64, f64)> {
    let path = svg.split(" d=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default();
    let numbers: Vec<f64> = path
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter_map(|number| number.parse().ok())
        .collect();
    let (points, _) = numbers.as_chunks::<2>();
    let Some((start, curves)) = points.split_first() else { return Vec::new() };
    let mut line = vec![(start[0], start[1])];
    let mut from = *start;
    for [a, b, to] in curves.as_chunks::<3>().0 {
        for step in 1..=24 {
            let t = f64::from(step) / 24.0;
            let u = 1.0 - t;
            let at = |i: usize| {
                u * u * u * from[i] + 3.0 * u * u * t * a[i] + 3.0 * u * t * t * b[i] + t * t * t * to[i]
            };
            line.push((at(0), at(1)));
        }
        from = *to;
    }
    line
}

/// The first `part` (0..1) of the line, measured along it, as commands for a path.
fn drawn(line: &[(f64, f64)], part: f64) -> String {
    let length = |pair: &[(f64, f64)]| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
    let mut left = line.windows(2).map(length).sum::<f64>() * part;
    let Some(first) = line.first() else { return String::new() };
    let mut commands = format!("M {:.1} {:.1}", first.0, first.1);
    for pair in line.windows(2) {
        let long = length(pair);
        if left <= 0.0 {
            break;
        }
        let share = if long > left { left / long } else { 1.0 };
        let (x, y) =
            (pair[0].0 + (pair[1].0 - pair[0].0) * share, pair[0].1 + (pair[1].1 - pair[0].1) * share);
        commands.push_str(&format!(" L {x:.1} {y:.1}"));
        left -= long;
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_grows_to_its_end() {
        let line = logo_line(LOGO);
        assert_eq!(line.first(), Some(&(-180.0, 139.25)));
        assert_eq!(line.last(), Some(&(169.25, 254.75)));
        assert!(line.len() > 400 && line.iter().all(|p| p.0.abs() < 333.0 && p.1.abs() < 272.0));
        assert_eq!(drawn(&line, 0.0), "M -180.0 139.2");
        assert!(drawn(&line, 0.4).len() < drawn(&line, 0.6).len());
        assert!(drawn(&line, 1.0).ends_with(" 254.8"));
        assert!(logo_line("").is_empty() && drawn(&[], 1.0).is_empty());
    }
}
