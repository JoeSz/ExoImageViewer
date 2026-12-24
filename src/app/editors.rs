// "Edit" (round 3, task 26): other programs for the shown file, chosen by its type, and noticing when one of them (or
// anything else) changed the file.

use super::*;
use crate::settings::Program;
use crate::ProgramRow;
use slint::Model;
use std::sync::{Mutex, PoisonError};

thread_local! {
    /// The rows of the settings window.
    static ROWS: RefCell<Option<std::rc::Rc<VecModel<ProgramRow>>>> = const { RefCell::new(None) };
    /// The programs offered for the shown file: their places in the settings.
    static OFFERED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// Instead of a place in the settings: any program, chosen in the list of the system.
const CHOOSE: usize = usize::MAX;

pub fn connect(ui: &MainWindow) {
    ui.on_open_external(when_free(ui, |ui| edit_with(ui, 0)));
    let weak = ui.as_weak();
    ui.on_open_with(move |place| {
        if let Some(ui) = weak.upgrade() {
            if !is_saving() && !ui.get_modal() {
                if let Ok(place) = usize::try_from(place) {
                    edit_with(&ui, place);
                } else if with_state(|st| current_file(st)).is_some() {
                    guarded(&ui, AfterAsk::EditWith(CHOOSE));
                }
            }
        }
    });
    start_watching();
}

/// The programs for the file on the screen, for the menu and the button.
pub fn offer(ui: &MainWindow, st: &AppState) {
    let file = match (&st.pdf, &st.video) {
        (Some(pdf), _) => Some(pdf.path().to_path_buf()),
        (_, Some(video)) => Some(video.path().to_path_buf()),
        _ => st.shown.as_ref().map(|s| s.loaded.path.clone()),
    };
    let fitting: Vec<usize> = match &file {
        Some(file) => {
            (0..st.settings.programs.len()).filter(|i| st.settings.programs[*i].opens(file)).collect()
        }
        None => Vec::new(),
    };
    let names: Vec<SharedString> = fitting.iter().map(|i| st.settings.programs[*i].title().into()).collect();
    OFFERED.with(|o| *o.borrow_mut() = fitting);
    ui.set_editors(ModelRc::new(VecModel::from(names)));
    toolbar::update(ui);
}

/// `place`: which of the offered programs. The other program gets the file, so unsaved changes are asked about first.
fn edit_with(ui: &MainWindow, place: usize) {
    let Some(program) = OFFERED.with(|o| o.borrow().get(place).copied()) else {
        if with_state(|st| current_file(st)).is_some() {
            // None is set for this type: that is where to do it.
            ui.set_info_note(tr(ui).invoke_editor_not_set());
            open_settings(ui);
            SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_programs()));
        }
        return;
    };
    guarded(ui, AfterAsk::EditWith(program));
}

/// After the question about unsaved changes.
pub fn start_program(ui: &MainWindow, program: usize) {
    if program == CHOOSE {
        if let Some(path) = with_state(|st| current_file(st)) {
            choose_program(ui, path);
        }
        return;
    }
    let found =
        with_state(|st| Some((current_file(st)?, st.settings.programs.get(program)?.command.clone())));
    let Some((path, command)) = found else { return };
    if let Err(err) = with_state(|st| st.platform.open_with(&command, &path)) {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
    }
}

/// "Open with": the system shows its programs for this file and starts the chosen one.
#[cfg(windows)]
fn choose_program(ui: &MainWindow, path: PathBuf) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{SHOpenWithDialog, OAIF_EXEC, OPENASINFO};
    // (0x800704C7: closed without choosing.)
    const CANCELLED: i32 = 0x8007_04C7_u32 as i32;
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let info = OPENASINFO { pcszFile: file.as_ptr(), pcszClass: std::ptr::null(), oaifInFlags: OAIF_EXEC };
    let owner = crate::screen::main_window_number().map_or(0, |number| number.get());
    // SAFETY: `file` and `info` live until the dialog is closed; the owner is a window of this program.
    let result = unsafe { SHOpenWithDialog(owner as _, &info) };
    if result < 0 && result != CANCELLED {
        choose_file(ui, &path);
    }
}

#[cfg(target_os = "linux")]
fn choose_program(ui: &MainWindow, path: PathBuf) {
    let weak = ui.as_weak();
    crate::screen::centre_newest();
    // The desktop may need a moment to answer.
    std::thread::spawn(move || {
        if crate::portal::open_with(&path).is_err() {
            let _ = weak.upgrade_in_event_loop(move |ui| choose_file(&ui, &path));
        }
    });
}

#[cfg(not(any(windows, target_os = "linux")))]
fn choose_program(ui: &MainWindow, path: PathBuf) {
    choose_file(ui, &path);
}

/// Where the system has no such list: the file of the program itself.
fn choose_file(ui: &MainWindow, path: &Path) {
    let Some(program) = dialogs::file_dialog().pick_file() else { return };
    if let Err(err) = with_state(|st| st.platform.open_with(&program.display().to_string(), path)) {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The list in the settings window

pub fn fill_settings(window: &SettingsWindow) {
    let rows: Vec<ProgramRow> = with_state(|st| {
        let row = |p: &Program| ProgramRow {
            name: p.name.as_str().into(),
            command: p.command.as_str().into(),
            types: p.types.as_str().into(),
        };
        st.settings.programs.iter().map(row).collect()
    });
    let model = std::rc::Rc::new(VecModel::from(rows));
    window.set_programs(ModelRc::from(model.clone()));
    ROWS.with(|r| *r.borrow_mut() = Some(model));
}

pub fn connect_settings(window: &SettingsWindow) {
    fn with_rows(f: impl FnOnce(&VecModel<ProgramRow>)) {
        let rows = ROWS.with(|r| r.borrow().clone());
        if let Some(rows) = rows {
            f(&rows);
        }
    }
    window.on_add_program(|| with_rows(|rows| rows.push(ProgramRow::default())));
    window.on_remove_program(|index| {
        with_rows(|rows| {
            if (index as usize) < rows.row_count() {
                rows.remove(index as usize);
            }
        })
    });
    window.on_program_up(|index| {
        with_rows(|rows| {
            if index > 0 && (index as usize) < rows.row_count() {
                rows.swap(index as usize, index as usize - 1);
            }
        })
    });
    window.on_browse_program(|index| {
        // No state is borrowed while the system's dialog is open.
        let Some(file) = dialogs::file_dialog().pick_file() else { return };
        with_rows(|rows| {
            if let Some(mut row) = rows.row_data(index as usize) {
                row.command = file.display().to_string().into();
                rows.set_row_data(index as usize, row);
            }
        });
    });
}

/// The list as edited; rows without a command are left out.
pub fn from_settings_window() -> Option<Vec<Program>> {
    let rows = ROWS.with(|r| r.borrow().clone())?;
    let program = |row: ProgramRow| Program {
        name: row.name.trim().into(),
        command: row.command.trim().into(),
        types: row.types.trim().into(),
    };
    Some(rows.iter().map(program).filter(|p| !p.command.is_empty()).collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Changes of the file from outside

struct Watched {
    path: PathBuf,
    modified: SystemTime,
    size: u64,
}

static WATCHED: Mutex<Option<Watched>> = Mutex::new(None);

fn watched() -> std::sync::MutexGuard<'static, Option<Watched>> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From now on this file is looked at (as it was when it was loaded).
pub fn watch(loaded: &crate::image_io::LoadedImage) {
    watch_file(&loaded.path, loaded.modified, loaded.file_size);
}

pub fn watch_file(path: &Path, modified: SystemTime, size: u64) {
    *watched() = Some(Watched { path: path.to_path_buf(), modified, size });
}

/// The program itself wrote the file: that is no change from outside.
pub fn saved(path: &Path) {
    let meta = std::fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    if let (Some(w), Some(meta)) = (watched().as_mut().filter(|w| w.path == path), meta) {
        (w.modified, w.size) = meta;
    }
}

/// Looks once a second, on its own thread: a sleeping network drive must not stop the window.
fn start_watching() {
    let spawned = std::thread::Builder::new().name("file-watch".into()).spawn(|| {
        let mut last: Option<(PathBuf, SystemTime, u64)> = None;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let Some(path) = watched().as_ref().map(|w| w.path.clone()) else { continue };
            let Some((modified, size)) =
                std::fs::metadata(&path).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
            else {
                continue;
            };
            let differs = watched()
                .as_ref()
                .is_some_and(|w| w.path == path && (w.modified, w.size) != (modified, size));
            let now = Some((path.clone(), modified, size));
            // The same twice: the other program is done with writing.
            if differs && size > 0 && last == now {
                let _ = slint::invoke_from_event_loop(move || changed_outside(path, modified, size));
            }
            last = now;
        }
    });
    if let Err(err) = spawned {
        eprintln!("exoimageviewer: changes by other programs are not noticed: {err}");
    }
}

/// The main window, for work that comes back from another thread.
pub fn window() -> Option<MainWindow> {
    WINDOW.with(|cell| cell.borrow().as_ref().and_then(slint::Weak::upgrade))
}

fn changed_outside(path: PathBuf, modified: SystemTime, size: u64) {
    let Some(ui) = window() else { return };
    // The program wrote it itself while this was on its way.
    if watched().as_ref().is_none_or(|w| w.path != path || (w.modified, w.size) == (modified, size)) {
        return;
    }
    // Later: it is reported again every second.
    if is_saving() || ui.get_modal() || with_state(|st| st.waiting.is_some()) {
        return;
    }
    let (ours, dirty) = with_state(|st| {
        let ours = match &st.pdf {
            Some(pdf) => pdf.path() == path && !pdf.is_same(&path, modified, size),
            None => st.shown.as_ref().is_some_and(|s| {
                s.loaded.path == path && (s.loaded.modified, s.loaded.file_size) != (modified, size)
            }),
        };
        (ours, st.is_dirty())
    });
    if !ours {
        return;
    }
    // Asked or done once for this change.
    if let Some(w) = watched().as_mut().filter(|w| w.path == path) {
        (w.modified, w.size) = (modified, size);
    }
    if dirty {
        with_state(|st| ask(&ui, st, Asking::Changed(path)));
    } else {
        load_again(&ui, &path);
    }
}

/// The file as it is now; zoom and place stay if the image kept its size.
pub fn load_again(ui: &MainWindow, path: &Path) {
    if ui.get_video_open() {
        // (It is being written, for example: the next look at it shows the new one.)
        return;
    }
    if ui.get_pdf_open() {
        pdf::load_again(ui, path.to_path_buf());
        ui.set_info_note(tr(ui).invoke_changed_outside(file_name(path).into()));
        return;
    }
    with_state(|st| {
        st.edit = None;
        st.keep_view = st.view.clone().map(|view| (path.to_path_buf(), view, st.fit_mode));
    });
    open_path(ui, path);
    ui.set_info_note(tr(ui).invoke_changed_outside(file_name(path).into()));
}
