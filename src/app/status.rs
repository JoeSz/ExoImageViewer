// The "Status" tab of the settings: what the program takes from the system, whether it is there, and how to get it.

use super::*;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    /// mpv is being loaded: the sign to stop.
    static LOADING: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    /// The package manager is at work.
    static INSTALLING: Cell<bool> = const { Cell::new(false) };
}

const MPV_PAGE: &str = "https://github.com/mpv-player/mpv/releases";

pub fn connect_settings(window: &SettingsWindow) {
    window.on_status_check(check_again);
    window.on_mpv_load(load_mpv);
    window.on_mpv_stop(|| {
        LOADING.with_borrow(|loading| loading.iter().for_each(|stop| stop.store(true, Ordering::Relaxed)));
    });
    window.on_mpv_install(install_mpv);
    window.on_mpv_copy(|| {
        with_state(|st| {
            let _ = st.clipboard.copy_text(&install_line());
        });
    });
    window.on_status_copy(|| {
        let text = with_window(|window| {
            let rows = window.get_status_rows();
            let line = |row: StatusRow| {
                let mark = ["+ ", "- ", ""][row.state.clamp(0, 2) as usize];
                format!("{mark}{}: {}\n", row.name, row.text)
            };
            rows.iter().map(line).collect::<String>()
        });
        if let Some(text) = text {
            with_state(|st| {
                let _ = st.clipboard.copy_text(&text);
            });
        }
    });
    window.on_open_mpv_folder(|| {
        if let Some(folder) = crate::video::own_folder("mpv") {
            if std::fs::create_dir_all(&folder).is_ok() {
                let _ = with_state(|st| st.platform.open_url(&folder.display().to_string()));
            }
        }
    });
    window.on_open_mpv_page(|| {
        let _ = with_state(|st| st.platform.open_url(MPV_PAGE));
    });
}

fn check_again() {
    let Some(ui) = editors::window() else { return };
    #[cfg(target_os = "linux")]
    crate::packages::ask_again();
    let other = plugins::offer(&ui);
    look(&ui);
    if other {
        // The videos of the folder come or go.
        with_state(|st| {
            if let Some(folder) = st.folder.as_mut() {
                let _ = folder.refresh();
            }
            strip::follow(&ui, st);
        });
    }
    video::try_again(&ui);
}

/// Linux: what installs mpv here, or with mpv the video formats that the system leaves out. Empty when nothing is missing
/// or the package manager is not known.
#[cfg(target_os = "linux")]
fn install_commands() -> Vec<Vec<String>> {
    use crate::packages;
    match crate::video::missing() {
        None => return packages::missing_formats(),
        Some(crate::video::Missing::Plugin) => return Vec::new(),
        Some(crate::video::Missing::Library) => {}
    }
    let names = [crate::video::library_name().unwrap_or_default()];
    // (Not asked whether pacman knows it: that takes time, and mpv is in the main packages of Arch.)
    let command = packages::install_command(&names, &packages::in_path, &|_| true);
    if command.is_empty() {
        Vec::new()
    } else {
        vec![command]
    }
}

#[cfg(target_os = "linux")]
fn install_line() -> String {
    crate::packages::command_lines(&install_commands())
}

#[cfg(not(target_os = "linux"))]
fn install_line() -> String {
    String::new()
}

#[cfg(not(target_os = "linux"))]
fn install_mpv() {}

/// Installs mpv or the formats; the system asks for the password itself. It goes on when the settings are closed.
#[cfg(target_os = "linux")]
fn install_mpv() {
    let (Some(ui), commands) = (editors::window(), install_commands()) else { return };
    if commands.is_empty() || INSTALLING.replace(true) {
        return;
    }
    with_window(|window| {
        window.set_mpv_installing(true);
        window.set_mpv_problem(SharedString::new());
    });
    let work = move || crate::packages::install_all(&commands);
    in_thread(&ui, work, |ui, result| {
        INSTALLING.set(false);
        check_again();
        // (126: the user has closed the question for the password.)
        let failed = match result {
            Ok(status) => !status.success() && status.code() != Some(126),
            Err(_) => true,
        };
        let problem = if failed && !install_commands().is_empty() {
            tr(ui).invoke_status_text("install-failed".into(), SharedString::new())
        } else {
            SharedString::new()
        };
        with_window(|window| {
            window.set_mpv_installing(false);
            window.set_mpv_problem(problem);
        });
    });
}

/// Loads mpv into its folder, in the background; it goes on when the settings are closed.
fn load_mpv() {
    let (Some(ui), Some(file), Some(folder)) =
        (editors::window(), crate::video::to_load(), crate::video::own_folder("mpv"))
    else {
        return;
    };
    if LOADING.with_borrow(Option::is_some) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    LOADING.set(Some(Arc::clone(&stop)));
    show_percent(0, "");
    let work = move || {
        let shown = std::cell::Cell::new(0);
        let report = |loaded: u64| {
            let percent = (loaded * 100 / file.load_size().max(1)) as i32;
            if shown.replace(percent) != percent {
                let _ = slint::invoke_from_event_loop(move || {
                    if LOADING.with_borrow(Option::is_some) {
                        show_percent(percent, "");
                    }
                });
            }
        };
        crate::models::load_file(&file, &folder, &report, &stop)
    };
    in_thread(&ui, work, |_, result| {
        LOADING.set(None);
        let problem = result.err().filter(|err| err != crate::models::STOPPED).unwrap_or_default();
        show_percent(-1, &problem);
        check_again();
    });
}

fn show_percent(percent: i32, problem: &str) {
    with_window(|window| {
        window.set_mpv_percent(percent);
        window.set_mpv_problem(problem.into());
    });
}

fn with_window<R>(work: impl FnOnce(&SettingsWindow) -> R) -> Option<R> {
    SETTINGS_WINDOW.with(|cell| cell.borrow().as_ref().map(work))
}

/// Fills the tab; asking mpv for its version takes a moment, so that comes later.
pub fn look(ui: &MainWindow) {
    fill(ui, None);
    if crate::video::is_available() {
        in_thread(ui, crate::video::version, |ui, version| fill(ui, Some(version)));
    }
}

fn fill(ui: &MainWindow, version: Option<Result<String, String>>) {
    let t = tr(ui);
    let text = |key: &str, detail: &str| t.invoke_status_text(key.into(), detail.into());
    let row = |name: &str, state: i32, value: SharedString, help: SharedString| StatusRow {
        name: text(name, ""),
        state,
        text: value,
        help,
    };
    let none = SharedString::new;
    let mut rows = Vec::new();
    let missing = crate::video::missing();
    let place = crate::video::library().map(|path| path.display().to_string());
    let mpv_help = if cfg!(windows) {
        "mpv-windows"
    } else if cfg!(target_os = "macos") {
        "mpv-macos"
    } else {
        "mpv-linux"
    };
    rows.push(match (&place, version) {
        _ if missing == Some(crate::video::Missing::Plugin) => {
            // Is it there, but switched off?
            let there = crate::plugins::all().iter().any(|found| found.id == crate::plugins::VIDEOS);
            row("videos", 1, text(if there { "video-off" } else { "video-absent" }, ""), none())
        }
        (None, _) => row("videos", 1, text("missing", ""), text(mpv_help, "")),
        (Some(place), None) => row("videos", 2, text("looking", ""), place.into()),
        (Some(place), Some(Ok(version))) => row("videos", 0, version.into(), place.into()),
        (Some(place), Some(Err(err))) => row("videos", 1, text("unusable", &err), place.into()),
    });
    if with_state(|st| st.platform.name() == "linux-kde") {
        let there = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|folder| folder.join("spectacle").is_file())
        });
        rows.push(if there {
            row("screenshots", 0, "Spectacle".into(), none())
        } else {
            row("screenshots", 1, text("missing", ""), text("spectacle-help", ""))
        });
    }
    rows.push(row("system", 2, system().into(), none()));
    let program = format!("{} ({})", env!("CARGO_PKG_VERSION"), crate::integrate::program_file().display());
    rows.push(row("program", 2, program.into(), none()));
    let folder = crate::video::own_folder("mpv")
        .filter(|_| cfg!(windows) && missing == Some(crate::video::Missing::Library));
    with_window(|window| {
        window.set_status_rows(ModelRc::new(VecModel::from(rows)));
        let size = crate::video::to_load().map(|file| models::format_size(file.load_size()));
        window.set_mpv_size(size.unwrap_or_default().into());
        if LOADING.with_borrow(Option::is_some) && window.get_mpv_percent() < 0 {
            window.set_mpv_percent(0);
        }
        window.set_mpv_command(install_line().into());
        window.set_mpv_formats(missing.is_none());
        window.set_mpv_installing(INSTALLING.get());
        window.set_mpv_folder(folder.map(|folder| folder.display().to_string()).unwrap_or_default().into());
    });
}

/// "linux x86_64, KDE, wayland"
fn system() -> String {
    let mut parts = vec![format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)];
    if cfg!(target_os = "linux") {
        parts.extend(
            ["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"].iter().filter_map(|name| std::env::var(name).ok()),
        );
    }
    parts.retain(|part| !part.is_empty());
    parts.join(", ")
}
