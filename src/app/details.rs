// Changing the camera data of a photo in the "Details" card of the properties panel, and taking the position or everything out
// of the file. Reading and writing them: src/image_io/details.rs.

use super::*;
use crate::image_io::{clean_file, moved, write_details, Clean, DetailsError, Place, SaveError, Shown};
use crate::DetailRow;

struct Editing {
    path: PathBuf,
    /// As they are in the file.
    old: Vec<Shown>,
    rows: Rc<VecModel<DetailRow>>,
}

thread_local! {
    static EDITING: RefCell<Option<Editing>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow) {
    ui.on_details_edit(when_free(ui, edit));
    ui.on_details_save(action(ui, save));
    ui.on_details_cancel(action(ui, end));
    ui.on_details_edited(|place, text| {
        EDITING.with_borrow(|editing| {
            let Some(rows) = editing.as_ref().map(|editing| &editing.rows) else { return };
            if let Some(mut row) = rows.row_data(place as usize) {
                (row.text, row.wrong) = (text, false);
                rows.set_row_data(place as usize, row);
            }
        });
    });
    let weak = ui.as_weak();
    ui.on_details_move_hours(move |place, hours| {
        if let Some(ui) = weak.upgrade() {
            replace(&ui, place, |text| moved(text, i64::from(hours)));
        }
    });
    let weak = ui.as_weak();
    ui.on_details_file_date(move |place| {
        if let Some(ui) = weak.upgrade() {
            let path = EDITING.with_borrow(|editing| editing.as_ref().map(|editing| editing.path.clone()));
            let time = path.and_then(|path| std::fs::metadata(path).ok()?.modified().ok());
            let time =
                time.map(|time| chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M:%S"));
            replace(&ui, place, |_| time.map(|time| time.to_string()));
        }
    });
    let weak = ui.as_weak();
    ui.on_details_clean(move |all| {
        let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) else { return };
        if notes::keep_open(&ui) || keep_open(&ui) {
            return;
        }
        let clean = if all { Clean::All } else { Clean::Gps };
        with_state(|st| {
            if let Some(path) = st.info_path.clone() {
                ask(&ui, st, Asking::Clean { path, clean });
            }
        });
    });
}

/// Which buttons the card has for this file; None: there is no picture file.
pub fn show(ui: &MainWindow, file: Option<&Path>) {
    let edited = EDITING.with_borrow(|editing| editing.as_ref().map(|editing| editing.path.clone()));
    if edited.is_some() && edited.as_deref() != file {
        // Another picture without asking (the file is gone, another program sent one).
        end(ui);
    }
    let editable = file.is_some_and(|path| crate::sealed::place(path) == Place::File);
    ui.set_details_editable(editable);
    ui.set_details_has_position(
        editable && file.is_some_and(|path| crate::info::gps_position(path).is_some()),
    );
}

/// The groups of the window: heading and the fields under it.
const GROUPS: [(&str, &[&str]); 4] = [
    ("exposure", &["taken", "exposure-time", "aperture", "iso", "focal-length", "focal-length-35"]),
    ("gps", &["position", "altitude"]),
    ("camera", &["make", "model", "lens", "camera-owner", "camera-number"]),
    ("description", &["comment", "software", "date-changed"]),
];

fn edit(ui: &MainWindow) {
    if notes::keep_open(ui) {
        return;
    }
    let Some(path) = with_state(|st| st.info_path.clone().filter(|_| st.pdf.is_none())) else { return };
    // Read anew: another program may have changed them.
    let Some(old) = crate::sealed::read_details(&path) else {
        ui.set_info_text(tr(ui).invoke_details_damaged(file_name(&path).into()));
        return;
    };
    let mut rows = Vec::new();
    let row = |field: &Shown| DetailRow {
        key: field.key.as_str().into(),
        name: field.name.as_str().into(),
        text: field.text.as_str().into(),
        ..DetailRow::default()
    };
    for (heading, keys) in GROUPS {
        rows.push(DetailRow { key: heading.into(), heading: true, ..DetailRow::default() });
        rows.extend(keys.iter().filter_map(|key| old.iter().find(|field| field.key == *key)).map(row));
    }
    let others = old.iter().filter(|field| !field.name.is_empty());
    rows.extend(others.map(|field| DetailRow { other: true, ..row(field) }));
    ui.set_details_others(rows.iter().filter(|row| row.other).count() as i32);
    let rows = Rc::new(VecModel::from(rows));
    ui.set_details_rows(ModelRc::from(rows.clone()));
    EDITING.set(Some(Editing { path, old, rows }));
    ui.set_details_editing(true);
}

/// Puts another text into a field; the button did not work if there is none.
fn replace(ui: &MainWindow, place: i32, new: impl FnOnce(&str) -> Option<String>) {
    let changed = EDITING.with_borrow_mut(|editing| {
        let editing = editing.as_mut()?;
        let mut rows: Vec<DetailRow> = editing.rows.iter().collect();
        let row = rows.get_mut(usize::try_from(place).ok()?)?;
        match new(&row.text) {
            Some(text) => row.text = text.into(),
            None => row.wrong = true,
        }
        // (A new list: a field in which the user has typed does not follow the old one any more.)
        editing.rows = Rc::new(VecModel::from(rows));
        Some(editing.rows.clone())
    });
    if let Some(rows) = changed {
        ui.set_details_rows(ModelRc::from(rows));
    }
}

fn changes() -> Option<(PathBuf, Vec<(String, String)>)> {
    EDITING.with_borrow(|editing| {
        let editing = editing.as_ref()?;
        let rows = editing.rows.iter().filter(|row| !row.heading);
        let changed = rows.filter_map(|row| {
            let old = editing.old.iter().find(|field| field.key == row.key.as_str())?;
            (old.text != row.text.trim()).then(|| (old.key.clone(), row.text.trim().to_string()))
        });
        Some((editing.path.clone(), changed.collect()))
    })
}

fn save(ui: &MainWindow) {
    let Some((path, changes)) = changes() else { return };
    if changes.is_empty() {
        return end(ui);
    }
    let lost = |why| DetailsError::Save(SaveError::Encode(why));
    let change = move |path: &Path| crate::sealed::edit(path, |place| write_details(place, &changes), lost);
    sealed::on_file(ui, path, change, |ui, path, result| {
        let name: SharedString = file_name(path).into();
        match result {
            Ok(()) => {
                ui.set_info_note(tr(ui).invoke_details_saved(name));
                end(ui);
                file_changed(ui, path);
            }
            Err(DetailsError::NotUnderstood(keys)) => {
                // The fields stay open, these are marked.
                EDITING.with_borrow(|editing| {
                    let Some(rows) = editing.as_ref().map(|editing| &editing.rows) else { return };
                    for place in 0..rows.row_count() {
                        let wrong = |row: &DetailRow| keys.iter().any(|key| row.key == key.as_str());
                        if let Some(mut row) = rows.row_data(place).filter(wrong) {
                            row.wrong = true;
                            rows.set_row_data(place, row);
                        }
                    }
                });
            }
            Err(DetailsError::Save(err)) => {
                ui.set_info_text(tr(ui).invoke_details_failed(name, err.to_string().into()));
            }
        }
    });
}

/// The question was answered with yes.
pub fn clean(ui: &MainWindow, path: &Path, clean: Clean) {
    let change = move |path: &Path| {
        crate::sealed::edit(path, |place| clean_file(place, clean).map(|_| ()), SaveError::Encode)
            .map_err(|err| err.to_string())
    };
    sealed::on_file(ui, path.to_path_buf(), change, move |ui, path, result| {
        let name: SharedString = file_name(path).into();
        match result {
            Ok(()) => ui.set_info_note(tr(ui).invoke_details_cleaned(name, clean == Clean::All)),
            Err(why) => ui.set_info_text(tr(ui).invoke_details_failed(name, why.into())),
        }
        file_changed(ui, path);
    });
}

/// The file is another one now, the picture in it the same.
fn file_changed(ui: &MainWindow, path: &Path) {
    // No change by another program; and coming back to it later must not find the old size.
    editors::saved(path);
    with_state(|st| {
        st.prefetch.forget(path);
        strip::changed(path);
        st.info_path = None;
        update_info_panel(ui, st);
        update_status(ui, st);
    });
}

/// Closes the fields without writing anything.
fn end(ui: &MainWindow) {
    EDITING.set(None);
    ui.set_details_editing(false);
    // The main window takes the keyboard back.
    let fields = ui.global::<crate::NumberEditing>();
    fields.set_left(fields.get_left() + 1);
}

/// Whether something typed would be lost by going to another picture or closing the program. Says so then.
pub fn keep_open(ui: &MainWindow) -> bool {
    let Some((_, changes)) = changes() else { return false };
    if changes.is_empty() {
        end(ui);
        return false;
    }
    if !ui.get_show_sidebar() || ui.get_sidebar_tab() != 0 {
        ui.set_show_sidebar(true);
        ui.set_sidebar_tab(0);
        ui.invoke_sidebar_tab_chosen();
    }
    ui.set_info_note(tr(ui).invoke_notes_unsaved());
    true
}
