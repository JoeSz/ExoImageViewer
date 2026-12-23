// Screenshots by keyboard shortcut: the window goes away, an icon next to the clock stays, and every press of the
// shortcut saves a picture. A click on the icon brings the window back and ends it.

use super::*;
use crate::hotkey::{self, Answer, Listening, Refused, Shortcut, Wish};
use crate::ScreenshotTray;

struct Standby {
    _listening: Listening,
    /// None until the shortcut works.
    tray: Option<ScreenshotTray>,
    saved: i32,
    /// Why the last picture failed.
    error: Option<String>,
    /// As the desktop calls them; empty: as in the settings.
    keys: String,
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

/// Listens for the shortcut; the window goes when that works.
pub fn start(ui: &MainWindow) {
    if ACTIVE.with(|active| active.borrow().is_some()) {
        return;
    }
    let t = tr(ui);
    let (settings, options, shortcut, what, kde, round) = with_state(|st| {
        let s = &st.settings;
        let options = crate::screenshot::save_options(s);
        (
            s.screenshot.clone(),
            options,
            s.standby.shortcut.clone(),
            s.standby.what,
            st.platform.name() == "linux-kde",
            s.standby.next_round(),
        )
    });
    // Nobody is there to answer questions: only with everything that is needed for saving.
    let named = !settings.folder.as_os_str().is_empty() && !settings.name_pattern.trim().is_empty();
    let shortcut = Shortcut::parse(&shortcut);
    let (true, true, Some(shortcut)) = (settings.save_to_file, named, shortcut) else {
        open_settings(ui);
        SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_screenshots()));
        ui.set_info_text(t.invoke_standby_needs_saving());
        return;
    };
    let choice = crate::screenshot::screen_choice(kde);
    let mode = if choice { shot_mode(i32::from(what)) } else { ShotMode::AllScreens };

    // The pictures are taken one after the other on a thread of their own: no press is lost while one is saved.
    let (press, presses) = std::sync::mpsc::channel::<()>();
    let worker = move || {
        for () in presses {
            let result = crate::screenshot::capture(mode, kde).and_then(|shot| {
                let path = crate::screenshot::file_for(&settings, chrono::Local::now());
                crate::screenshot::save(&shot.image, &path, &options).map(|()| shot.image)
            });
            let _ = slint::invoke_from_event_loop(move || taken(result));
        }
    };
    let asked = shortcut.to_string();
    let ready = move |answer| {
        let _ = slint::invoke_from_event_loop(move || listening(&asked, answer));
    };
    let pressed = move || {
        let _ = press.send(());
    };
    let started = std::thread::Builder::new()
        .name("standby".into())
        .spawn(worker)
        .map_err(|err| err.to_string())
        .map(|worker| WORKER.with(|w| *w.borrow_mut() = Some(worker)))
        .and_then(|()| {
            let what = t.invoke_standby_what().into();
            hotkey::listen(Wish { shortcut, what, kde_round: kde.then_some(round) }, ready, pressed)
        });
    match started {
        Ok(listening) => {
            let standby =
                Standby { _listening: listening, tray: None, saved: 0, error: None, keys: String::new() };
            ACTIVE.with(|active| *active.borrow_mut() = Some(standby));
        }
        Err(err) => ui.set_info_text(t.invoke_standby_failed(cfg!(target_os = "linux"), err.into())),
    }
}

/// The system has answered: the shortcut works, or why not.
fn listening(asked: &str, answer: Answer) {
    let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else { return };
    if let Some(round) = answer.kde_round {
        with_state(|st| {
            st.settings.standby.asked_keys = asked.to_string();
            st.settings.standby.asked_round = round;
        });
    }
    let tray = answer.result.and_then(|keys| Ok((tray(&ui)?, keys.unwrap_or_default())));
    match tray {
        Ok((tray, keys)) => {
            let there = ACTIVE.with(|active| {
                let mut active = active.borrow_mut();
                active
                    .as_mut()
                    .map(|standby| {
                        standby.tray = Some(tray);
                        standby.keys = keys;
                    })
                    .is_some()
            });
            if there {
                show_state(&ui);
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
            let t = tr(&ui);
            ui.set_info_text(match err {
                Refused::Declined => t.invoke_standby_declined(),
                Refused::Failed(err) => t.invoke_standby_failed(cfg!(target_os = "linux"), err.into()),
            });
        }
    }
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
    let Some(ui) = WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade)) else { return };
    let result = result.and_then(|image| {
        let copy = with_state(|st| st.settings.screenshot.to_clipboard);
        let copied = if copy { with_state(|st| st.clipboard.copy_image(&image)) } else { Ok(()) };
        copied.map_err(|err| err.to_string())
    });
    let failed = result.as_ref().err().map(|err| tr(&ui).invoke_screenshot_failed(err.as_str().into()));
    if let Some(text) = &failed {
        // There is no window to say it in.
        let text = text.to_string();
        let _ = std::thread::Builder::new().spawn(move || crate::portal::notify(&text));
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
    let shortcut = with_state(|st| Shortcut::parse(&st.settings.standby.shortcut));
    let shortcut = shortcut.map(|shortcut| shortcut.to_string()).unwrap_or_default();
    ACTIVE.with(|active| {
        let active = active.borrow();
        let Some(Standby { tray: Some(tray), saved, error, keys, .. }) = active.as_ref() else { return };
        let keys = if keys.is_empty() { shortcut } else { keys.clone() };
        tray.set_state(match error {
            Some(error) => error.as_str().into(),
            None => tr(ui).invoke_standby_state(keys.into(), *saved),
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
    let folder = with_state(|st| st.settings.screenshot.folder.display().to_string());
    match standby.error {
        Some(error) => ui.set_info_text(error.into()),
        None => ui.set_info_note(tr(ui).invoke_standby_ended(standby.saved, folder.into())),
    }
    true
}
