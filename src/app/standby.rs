// Screenshots by keyboard shortcut: the window goes away, an icon next to the clock stays, and every press of a
// shortcut saves a picture (or starts and stops the timed series). A click on the icon brings the window back and
// ends it.

use super::*;
use crate::hotkey::{self, Answer, Listening, Refused, Shortcut, Wish};
use crate::screenshot::series::Series;
use crate::settings::{AskedKeys, SHOT_KINDS};
use crate::ScreenshotTray;

/// The place of "start and stop the timed series" in `SHOT_KINDS`.
const SERIES: usize = SHOT_KINDS.len() - 1;

struct Standby {
    _listening: Listening,
    /// None until a shortcut works.
    tray: Option<ScreenshotTray>,
    saved: i32,
    /// Why the last picture failed.
    error: Option<String>,
    /// As the desktop calls them.
    keys: String,
    /// How the last series ended.
    series: Option<SharedString>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Standby>> = const { RefCell::new(None) };
    /// The thread that takes and saves the pictures; it ends when the shortcut is given back.
    static WORKER: RefCell<Option<std::thread::JoinHandle<()>>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow) {
    ui.on_stand_by(action(ui, |ui| {
        if !is_saving() && !ui.get_modal() {
            start(ui);
        }
    }));
}

/// What was asked for, by its place in `SHOT_KINDS`.
type Asked = Vec<(usize, Shortcut)>;

/// Listens for the shortcuts; the window goes when that works.
pub fn start(ui: &MainWindow) {
    if ACTIVE.with(|active| active.borrow().is_some()) {
        return;
    }
    let t = tr(ui);
    let (all, kde) = with_state(|st| (st.settings.clone(), st.platform.name() == "linux-kde"));
    let settings = all.screenshot.clone();
    let keys = |(place, kind): (usize, &&str)| {
        let keys = all.standby.keys.get(*kind)?;
        Some((place, Shortcut::parse(keys)?))
    };
    let asked: Asked = SHOT_KINDS.iter().enumerate().filter_map(keys).collect();
    if asked.is_empty() {
        open_settings(ui);
        SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_standby()));
        ui.set_info_text(t.invoke_standby_needs_keys());
        return;
    }
    // Nobody is there to answer questions: only with everything that is needed for saving.
    let single = asked.iter().any(|(place, _)| *place != SERIES);
    let named = !settings.folder.as_os_str().is_empty() && !settings.name_pattern.trim().is_empty();
    if single && !all.standby.into_series && !(settings.save_to_file && named) {
        open_settings(ui);
        SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_screenshots()));
        ui.set_info_text(t.invoke_standby_needs_saving());
        return;
    }
    let fixed = asked.iter().any(|(place, _)| matches!(shot_mode(*place as i32), ShotMode::Fixed(_)));
    if fixed && rectangle_missing(ui) {
        return;
    }
    set_area_texts(ui);

    let choice = crate::screenshot::screen_choice(kde);
    let modes: Vec<ShotMode> = (0..SERIES).map(|place| possible(shot_mode(place as i32), choice)).collect();
    // The pictures are taken one after the other on a thread of their own: no press is lost while one is saved.
    let (press, presses) = std::sync::mpsc::channel::<ShotMode>();
    let worker = move || {
        for mode in presses {
            let result = crate::screenshot::capture(mode, kde).and_then(|shot| {
                save(&all, &shot.image)?;
                Ok(shot.image)
            });
            let _ = slint::invoke_from_event_loop(move || taken(result));
        }
    };
    let wishes = with_state(|st| {
        let wish = |(place, shortcut): &(usize, Shortcut)| {
            let kind = SHOT_KINDS[*place];
            Wish {
                name: if *place == 0 { "" } else { kind },
                shortcut: *shortcut,
                what: t.invoke_standby_what(*place as i32).into(),
                kde_round: kde.then(|| st.settings.standby.next_round(kind)),
            }
        };
        asked.iter().map(wish).collect::<Vec<_>>()
    });
    let places: Vec<usize> = asked.iter().map(|(place, _)| *place).collect();
    let ready = move |answer| {
        let _ = slint::invoke_from_event_loop(move || listening(&asked, answer));
    };
    let pressed = move |wish: usize| match modes.get(places[wish]) {
        Some(mode) => drop(press.send(*mode)),
        None => drop(slint::invoke_from_event_loop(toggle_series)),
    };
    let started = std::thread::Builder::new()
        .name("standby".into())
        .spawn(worker)
        .map_err(|err| err.to_string())
        .map(|worker| WORKER.with(|w| *w.borrow_mut() = Some(worker)))
        .and_then(|()| hotkey::listen(wishes, ready, pressed));
    match started {
        Ok(listening) => {
            let standby = Standby {
                _listening: listening,
                tray: None,
                saved: 0,
                error: None,
                keys: String::new(),
                series: None,
            };
            ACTIVE.with(|active| *active.borrow_mut() = Some(standby));
        }
        Err(err) => ui.set_info_text(t.invoke_standby_failed(cfg!(target_os = "linux"), err.into())),
    }
}

/// With a name of its own, or with the next number of the series.
fn save(all: &Settings, image: &image::RgbaImage) -> Result<(), String> {
    let now = chrono::Local::now();
    if all.standby.into_series {
        let name = Series::open(all, now).and_then(|mut series| series.reserve());
        return name.map_err(|err| err.to_string())?.fill(image).map(drop);
    }
    let path = crate::screenshot::file_for(&all.screenshot, now);
    crate::screenshot::save(image, &path, &crate::screenshot::save_options(all))
}

/// The system has answered: which shortcuts work, or why none.
fn listening(asked: &Asked, answer: Answer) {
    let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else { return };
    let t = tr(&ui);
    let (mut keys, mut without) = (Vec::new(), Vec::new());
    for ((place, shortcut), given) in asked.iter().zip(answer.given) {
        if let Some(round) = given.kde_round {
            let asked = AskedKeys { keys: shortcut.to_string(), round };
            with_state(|st| st.settings.standby.asked.insert(SHOT_KINDS[*place].to_string(), asked));
        }
        match given.keys {
            Ok(told) => keys.push(told.unwrap_or_else(|| shortcut.to_string())),
            Err(_) => without.push(shortcut.to_string()),
        }
    }
    match answer.result.and_then(|()| Ok(tray(&ui)?)) {
        Ok(tray) => {
            let there = ACTIVE.with(|active| {
                let mut active = active.borrow_mut();
                active
                    .as_mut()
                    .map(|standby| {
                        standby.tray = Some(tray);
                        standby.keys = keys.join(", ");
                        if !without.is_empty() {
                            standby.error = Some(t.invoke_standby_partly(without.join(", ").into()).into());
                        }
                    })
                    .is_some()
            });
            if there {
                show_state(&ui);
                if !without.is_empty() {
                    tell(t.invoke_standby_partly(without.join(", ").into()).into());
                }
                if icons_are_shown() {
                    let _ = ui.hide();
                } else {
                    // Without a place for icons the window would be lost: it stays in the task bar.
                    ui.window().set_minimized(true);
                }
            }
        }
        // The window stays: without keys nobody could take a picture.
        Err(err) => {
            ACTIVE.with(|active| active.borrow_mut().take());
            ui.set_info_text(match err {
                Refused::Declined => t.invoke_standby_declined(),
                Refused::Failed(err) => t.invoke_standby_failed(cfg!(target_os = "linux"), err.into()),
            });
        }
    }
}

/// There is no window to say it in.
fn tell(text: String) {
    let _ = std::thread::Builder::new().spawn(move || crate::portal::notify(&text));
}

/// The key of the series: it starts one, or stops the one that runs.
fn toggle_series() {
    if let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) {
        if ACTIVE.with(|active| active.borrow().is_some()) {
            series::toggle(&ui);
        }
    }
}

/// A series has saved a picture or ended (`ended`: how).
pub fn series_news(ui: &MainWindow, ended: Option<(SharedString, bool)>) {
    ACTIVE.with(|active| {
        if let (Some(standby), Some((text, good))) = (active.borrow_mut().as_mut(), ended) {
            standby.error = (!good).then(|| text.to_string());
            standby.series = Some(text.clone());
            if !good {
                tell(text.into());
            }
        }
    });
    show_state(ui);
}

/// At the end of the program: the pictures asked for are still saved.
pub fn stop_and_wait() {
    ACTIVE.with(|active| active.borrow_mut().take());
    if let Some(worker) = WORKER.with(|worker| worker.borrow_mut().take()) {
        let _ = worker.join();
    }
}

fn tray(ui: &MainWindow) -> Result<ScreenshotTray, String> {
    let tray = ScreenshotTray::new().map_err(|err| err.to_string())?;
    tray.on_open(action(ui, |ui| {
        end(ui);
    }));
    tray.on_leave(action(ui, |ui| {
        end(ui);
        guarded(ui, AfterAsk::Close);
    }));
    tray.show().map_err(|err| err.to_string())?;
    Ok(tray)
}

/// Whether the desktop shows icons next to the clock (GNOME does not without an extension).
fn icons_are_shown() -> bool {
    #[cfg(target_os = "linux")]
    {
        let bus = Some("org.freedesktop.DBus");
        zbus::blocking::Connection::session()
            .and_then(|conn| {
                let name = "org.kde.StatusNotifierWatcher";
                conn.call_method(bus, "/org/freedesktop/DBus", bus, "NameHasOwner", &name)?
                    .body()
                    .deserialize()
            })
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    true
}

/// A picture was taken (or not).
fn taken(result: Result<image::RgbaImage, String>) {
    if result.as_ref().is_err_and(|err| err == crate::screenshot::CANCELLED) {
        return;
    }
    let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else { return };
    let result = result.and_then(|image| {
        let copy = with_state(|st| st.settings.screenshot.to_clipboard);
        let copied = if copy { with_state(|st| st.clipboard.copy_image(&image)) } else { Ok(()) };
        copied.map_err(|err| err.to_string())
    });
    let failed = result.as_ref().err().map(|err| tr(&ui).invoke_screenshot_failed(err.as_str().into()));
    if let Some(text) = &failed {
        tell(text.to_string());
    }
    ACTIVE.with(|active| {
        if let Some(standby) = active.borrow_mut().as_mut() {
            standby.saved += i32::from(failed.is_none());
            standby.error = failed.map(String::from);
        }
    });
    show_state(&ui);
}

fn show_state(ui: &MainWindow) {
    ACTIVE.with(|active| {
        let active = active.borrow();
        let Some(Standby { tray: Some(tray), saved, error, keys, .. }) = active.as_ref() else { return };
        tray.set_state(match error {
            _ if ui.get_series_running() => ui.get_series_text(),
            Some(error) => error.as_str().into(),
            None => tr(ui).invoke_standby_state(keys.as_str().into(), *saved),
        });
    });
}

/// The window comes back, the icon goes and the shortcut is given back. False when it was not standing by.
pub fn end(ui: &MainWindow) -> bool {
    let Some(standby) = ACTIVE.with(|active| active.borrow_mut().take()) else { return false };
    let Some(tray) = standby.tray else { return false };
    let _ = tray.hide();
    let _ = ui.show();
    ui.window().set_minimized(false);
    let folder = with_state(|st| {
        let s = &st.settings;
        if s.standby.into_series {
            crate::screenshot::series::folder(s, chrono::Local::now())
        } else {
            s.screenshot.folder.clone()
        }
    });
    let folder = folder.display().to_string();
    match (standby.error, standby.series) {
        (Some(error), _) => ui.set_info_text(error.into()),
        (None, Some(series)) if standby.saved == 0 => ui.set_info_note(series),
        _ => ui.set_info_note(tr(ui).invoke_standby_ended(standby.saved, folder.into())),
    }
    true
}
