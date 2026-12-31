// The icon beside the clock (it is that of all Exo programs: exocommon). Off at first. While it is there the program has
// one window: a new picture opens in it, and it comes up from there. When it is closed the program stays, if the user wants
// that, and the next picture is there faster. The icon of the screenshots by keyboard shortcut is another one (standby.rs).

use super::*;
use crate::ExoTrayIcon;
use exocommon::tray::{self, Entry};
use exocommon::Tray;

thread_local! {
    static ICON: RefCell<Option<ExoTrayIcon>> = const { RefCell::new(None) };
    /// The window is closed, only the icon is there.
    static HIDDEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the panel with the clock was dark when it was asked last, and the timer that asks again: the user can change it at any
    /// time, and the desktop does not tell it.
    static PANEL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static ASKING: slint::Timer = slint::Timer::default();
}

/// The icon of the program in its own colours.
const COLOURED: &str = include_str!("../../ui/icons/own/exoimageviewer.svg");

/// As the settings say: at the start, and whenever they, the language or the colours of the system have changed.
pub fn show(ui: &MainWindow) {
    let (on, look, language) = with_state(|st| {
        let s = &st.settings;
        (s.tray, s.tray_look.clone(), s.language.clone())
    });
    if !on && ICON.with_borrow(Option::is_none) {
        return;
    }
    let language = language.or_else(sys_locale::get_locale).unwrap_or_default();
    let programs = ui.global::<crate::Theme>().get_is_dark();
    let dark = PANEL.get().unwrap_or_else(|| tray::on_dark(programs));
    PANEL.set(Some(dark));
    ask_again(on && look == "auto");
    let drawing = tray::dressed(&look, dark, tray::VIEWER, COLOURED);
    let picture = slint::Image::load_from_svg_data(drawing.as_bytes()).unwrap_or_default();
    let texts = tr(ui);
    let entries = vec![
        Entry::new("open", texts.invoke_tray_open().as_str()),
        Entry::new("settings", texts.invoke_tray_settings().as_str()),
    ];
    ICON.with_borrow_mut(|icon| {
        let icon = icon.get_or_insert_with(|| {
            ExoTrayIcon::new("ExoImageViewer", &language, |what| {
                // (Not while the icon itself is being changed.)
                let _ = slint::invoke_from_event_loop(move || chosen(&what));
            })
        });
        icon.language(&language);
        if let Err(error) = icon.show(on, picture) {
            eprintln!("exoimageviewer: no icon beside the clock: {error}");
        }
        icon.entries(entries);
    });
    if !on && HIDDEN.get() {
        // Nobody could find the window again.
        come(ui, None);
    }
}

fn ask_again(wanted: bool) {
    ASKING.with(|timer| {
        if !wanted {
            timer.stop();
        } else if !timer.running() {
            timer.start(slint::TimerMode::Repeated, Duration::from_secs(4), || {
                let Some(ui) = editors::window() else { return };
                let programs = ui.global::<crate::Theme>().get_is_dark();
                in_thread(
                    &ui,
                    move || tray::on_dark(programs),
                    |ui, dark| {
                        if PANEL.replace(Some(dark)) != Some(dark) {
                            show(ui);
                        }
                    },
                );
            });
        }
    });
}

fn chosen(what: &Tray) {
    let Some(ui) = editors::window().filter(|_| !is_saving()) else { return };
    come(&ui, None);
    match what {
        Tray::Quit => guarded(&ui, AfterAsk::Quit),
        Tray::Chosen(key) if key == "open" => ui.invoke_open_file(),
        Tray::Chosen(_) => ui.invoke_open_settings(),
        Tray::Window => {}
    }
}

/// The window, in front of the others; also when only the icon was there until now. `token`: with it Wayland lets the start that
/// has handed something over pass on its right to be in front.
pub fn come(ui: &MainWindow, token: Option<&str>) {
    standby::end(ui);
    if HIDDEN.replace(false) {
        if let Err(error) = ui.show() {
            eprintln!("exoimageviewer: {error}");
        }
    }
    ui.window().set_minimized(false);
    crate::theme::to_the_front(token.unwrap_or_default());
    crate::screen::to_the_front();
}

/// The window is being closed. True: the program stays, as an icon, and the window only has to be hidden.
pub fn stays(ui: &MainWindow) -> bool {
    let wanted = with_state(|st| st.settings.tray && st.settings.tray_stays);
    let there = ICON.with_borrow(|icon| icon.as_ref().is_some_and(ExoTrayIcon::is_shown));
    // (Without a place for icons nobody could find it again.)
    if !(wanted && there && tray::place()) {
        return false;
    }
    // (What is open works on this picture, or belongs to its window.)
    close_dialogs(ui);
    video::pause(ui);
    close_others();
    // (As when the program ends: nobody leaves encrypted pictures open by closing the window.)
    if crate::sealed::has_passwords() {
        sealed::forget(ui);
    }
    with_state(|st| {
        // The picture that is shown stays, what was loaded ahead gives its memory back.
        let shown = st.folder.as_ref().and_then(|folder| folder.current()).map(Path::to_path_buf);
        st.prefetch.set_wanted(&[]);
        st.prefetch.forget_all(|path| Some(path) != shown.as_deref());
        if let Err(error) = st.settings.save() {
            eprintln!("exoimageviewer: could not save the settings: {error:#}");
        }
    });
    crate::memory::give_back();
    HIDDEN.set(true);
    true
}

/// The other windows, each as if its own close button had been pressed.
fn close_others() {
    press_close(COLOR_WINDOW.with_borrow(|window| window.as_ref().map(ComponentHandle::as_weak)));
    press_close(SETTINGS_WINDOW.with_borrow(|window| window.as_ref().map(ComponentHandle::as_weak)));
    animation_window::close_window();
    batch_window::close_window();
    hex_window::close_window();
    plugins::close_window();
    secret::close_window();
    document_ai::close_window();
}

pub fn press_close<W: ComponentHandle>(window: Option<slint::Weak<W>>) {
    let window = window.and_then(|window| window.upgrade());
    if let Some(window) = window.filter(|window| window.window().is_visible()) {
        let _ = window.window().dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested);
    }
}
