// The toolbar (task 43): its buttons in the main window, as many as fit, and the list in the settings.

use super::*;
use crate::own_buttons::{self, OwnButton};
use crate::toolbar::{self, Row};
use crate::{ToolEntry, ToolRow};
use slint::Model;
use std::collections::HashMap;

thread_local! {
    /// The chosen buttons and lines.
    static CHOSEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// How many of them are on the window, and whether the arrow beside "edit" is there.
    static SHOWN: RefCell<Option<(usize, bool)>> = const { RefCell::new(None) };
    /// The rows of the settings window.
    static ROWS: std::rc::Rc<VecModel<ToolRow>> = std::rc::Rc::default();
    /// The buttons of the user: those in use, and (while the settings are open) as they are there.
    static OWN: RefCell<Vec<OwnButton>> = const { RefCell::new(Vec::new()) };
    static EDITED: RefCell<Vec<OwnButton>> = const { RefCell::new(Vec::new()) };
    /// Their pictures, by their numbers.
    static ICONS: RefCell<HashMap<u32, image::RgbaImage>> = RefCell::default();
    /// The picture in the form of the settings.
    static FORM_ICON: RefCell<Option<image::RgbaImage>> = const { RefCell::new(None) };
}

/// The pictures are kept beside the settings: the start does not look into programs, and they are there after a move to
/// another computer.
fn icon_file(id: u32) -> Option<PathBuf> {
    Some(Settings::path().parent()?.join("toolbar-icons").join(format!("{id}.png")))
}

fn keys(own: &[OwnButton]) -> Vec<String> {
    own.iter().map(OwnButton::key).collect()
}

fn picture_of(id: u32) -> slint::Image {
    ICONS.with_borrow(|icons| icons.get(&id).map(slint_image).unwrap_or_default())
}

fn find<'a>(own: &'a [OwnButton], key: &str) -> Option<&'a OwnButton> {
    own.iter().find(|button| button.key() == key)
}

pub fn connect(ui: &MainWindow, saved: &[String], own: &[OwnButton]) {
    for button in own {
        let kept =
            icon_file(button.id).and_then(|file| image::open(file).ok()).map(|image| image.into_rgba8());
        if let Some(icon) = kept {
            ICONS.with_borrow_mut(|icons| icons.insert(button.id, icon));
        }
    }
    OWN.set(own.to_vec());
    use_buttons(ui, saved);
    let weak = ui.as_weak();
    ui.on_run_own(move |key| {
        let Some(ui) = weak.upgrade().filter(|_| !is_saving()) else { return };
        let Some((id, needs_file)) =
            OWN.with_borrow(|own| find(own, &key).map(|button| (button.id, button.needs_file())))
        else {
            return;
        };
        if needs_file {
            // The program gets the file as it is on the disk.
            guarded(&ui, AfterAsk::OwnButton(id));
        } else {
            start_own(&ui, id);
        }
    });
    ui.on_open_toolbar_settings(when_free(ui, |ui| {
        open_settings(ui);
        SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_tools()));
    }));
}

/// Starts the program of a button; after the question about unsaved changes if it gets the file.
pub fn start_own(ui: &MainWindow, id: u32) {
    let file = with_state(|st| current_file(st));
    let button = OWN.with_borrow(|own| own.iter().find(|button| button.id == id).cloned());
    let Some((program, arguments)) = button.and_then(|button| button.command(file.as_deref())) else {
        return;
    };
    if let Err(err) = std::process::Command::new(&program).args(arguments).spawn() {
        ui.set_info_text(tr(ui).invoke_file_op_failed(format!("{program}: {err}").into()));
    }
}

fn use_buttons(ui: &MainWindow, saved: &[String]) {
    let own = OWN.with_borrow(|own| keys(own));
    let buttons = toolbar::without_idle_lines(&toolbar::chosen(saved, &own));
    CHOSEN.with(|cell| *cell.borrow_mut() = buttons);
    SHOWN.with(|cell| *cell.borrow_mut() = None);
    update(ui);
}

/// After another width of the window, or other programs for "edit". (No `with_state` here: some callers are in it.)
pub fn update(ui: &MainWindow) {
    let size = place::size(ui.window());
    // Before the window is there: everything.
    let room = if size.0 > 1.0 { size.0 as f32 } else { f32::MAX };
    let programs = ui.get_editors().row_count() > 1;
    let (shown, more) = CHOSEN.with(|cell| toolbar::split(&cell.borrow(), room, programs));
    let now = Some((shown.len(), programs));
    if SHOWN.with(|cell| cell.replace(now)) == now {
        return;
    }
    let entry = |key: String| {
        OWN.with_borrow(|own| match find(own, &key) {
            Some(button) => ToolEntry {
                own: true,
                name: button.title().into(),
                picture: picture_of(button.id),
                needs_file: button.needs_file(),
                key: key.into(),
            },
            None => ToolEntry { key: key.into(), ..ToolEntry::default() },
        })
    };
    let model =
        |keys: Vec<String>| ModelRc::new(VecModel::from(keys.into_iter().map(entry).collect::<Vec<_>>()));
    ui.set_tools(model(shown));
    ui.set_tools_more(model(more));
    // The window can be made as narrow as with the usual buttons; more of them do not make it wider.
    let least = CHOSEN.with(|cell| toolbar::width(&cell.borrow(), false));
    ui.set_toolbar_least(least.min(toolbar::width(&toolbar::usual(), false)));
}

fn row_of(row: Row) -> ToolRow {
    EDITED.with_borrow(|own| {
        let button = find(own, &row.key);
        ToolRow {
            own: button.is_some(),
            name: button.map(OwnButton::title).unwrap_or_default().into(),
            picture: button.map(|button| picture_of(button.id)).unwrap_or_default(),
            key: row.key.into(),
            shown: row.shown,
        }
    })
}

/// The rows of the settings: as they are used now.
pub fn fill_settings(saved: &[String]) {
    EDITED.set(OWN.with_borrow(Clone::clone));
    show_rows(saved);
}

fn show_rows(saved: &[String]) {
    let own = EDITED.with_borrow(|own| keys(own));
    let rows: Vec<ToolRow> =
        toolbar::rows(&toolbar::chosen(saved, &own), &own).into_iter().map(row_of).collect();
    ROWS.with(|model| model.set_vec(rows));
}

pub fn connect_settings(window: &SettingsWindow) {
    let model = ROWS.with(std::rc::Rc::clone);
    window.set_tools(ModelRc::from(model.clone()));
    let rows = model.clone();
    window.on_tool_move(move |from, to| move_row(&rows, from, to));
    let rows = model.clone();
    window.on_tool_line(move |index| {
        let place = (index.max(-1) + 1).min(rows.row_count() as i32);
        rows.insert(place as usize, row_of(Row { key: toolbar::LINE.into(), shown: true }));
        place
    });
    // A line, or a button of the user (nothing else can be removed).
    window.on_tool_remove(move |index| {
        let Some((index, row)) =
            usize::try_from(index).ok().and_then(|index| Some((index, model.row_data(index)?)))
        else {
            return;
        };
        if row.own || row.key == toolbar::LINE {
            model.remove(index);
            EDITED.with_borrow_mut(|own| own.retain(|button| button.key() != row.key.as_str()));
        }
    });
    // (The buttons of the user stay in the list, switched off.)
    window.on_tools_usual(|| show_rows(&[]));
    connect_form(window);
}

/// The form for a button of the user.
fn connect_form(window: &SettingsWindow) {
    let show_icon = |window: &SettingsWindow, icon: Option<image::RgbaImage>| {
        window.set_own_picture(icon.as_ref().map(slint_image).unwrap_or_default());
        FORM_ICON.set(icon);
    };
    let with = |work: fn(&SettingsWindow)| {
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                work(&window);
            }
        }
    };
    fn typed(window: &SettingsWindow) -> OwnButton {
        OwnButton {
            id: 0,
            name: window.get_own_name().trim().into(),
            program: window.get_own_program().trim().into(),
            arguments: window.get_own_arguments().trim().into(),
            icon: window.get_own_icon().trim().into(),
        }
    }
    let weak = window.as_weak();
    window.on_own_edit(move |index| {
        let Some(window) = weak.upgrade() else { return };
        let row = usize::try_from(index).ok().and_then(|index| window.get_tools().row_data(index));
        let known = row.and_then(|row| EDITED.with_borrow(|own| find(own, &row.key).cloned()));
        let icon =
            known.as_ref().and_then(|button| ICONS.with_borrow(|icons| icons.get(&button.id).cloned()));
        window.set_own_row(if known.is_some() { index } else { -1 });
        let button =
            known.unwrap_or_else(|| OwnButton { arguments: "{file}".into(), ..OwnButton::default() });
        window.set_own_name(button.name.into());
        window.set_own_program(button.program.into());
        window.set_own_arguments(button.arguments.into());
        window.set_own_icon(button.icon.into());
        show_icon(&window, icon);
        window.set_own_open(true);
    });
    window.on_own_browse_program(with(|window| {
        let Some(file) = dialogs::file_dialog().pick_file() else { return };
        let found = own_buttons::look_at(&file);
        window.set_own_program(found.program.into());
        window.set_own_arguments(found.arguments.into());
        if window.get_own_name().trim().is_empty() {
            window.set_own_name(found.name.into());
        }
        window.invoke_own_changed();
    }));
    let weak = window.as_weak();
    window.on_own_changed(move || {
        if let Some(window) = weak.upgrade() {
            show_icon(&window, typed(&window).find_icon());
        }
    });
    window.on_own_browse_icon(with(|window| {
        let filter = image_endings().into_iter().chain(["ico".to_string()]).collect::<Vec<_>>();
        let Some(file) = dialogs::file_dialog().add_filter("Images", &filter).pick_file() else { return };
        window.set_own_icon(file.display().to_string().into());
        window.invoke_own_changed();
    }));
    window.on_own_done(with(|window| {
        window.set_own_open(false);
        let mut button = typed(window);
        if button.program.is_empty() {
            return;
        }
        let rows = ROWS.with(std::rc::Rc::clone);
        let row = usize::try_from(window.get_own_row()).ok();
        let old = row.and_then(|row| rows.row_data(row));
        let id = old.and_then(|row| EDITED.with_borrow(|own| find(own, &row.key).map(|button| button.id)));
        button.id = id.unwrap_or_else(|| {
            let last = |own: &Vec<OwnButton>| own.iter().map(|button| button.id).max().unwrap_or(0);
            EDITED.with_borrow(last).max(OWN.with_borrow(last)) + 1
        });
        let icon = FORM_ICON.take();
        ICONS.with_borrow_mut(|icons| match icon {
            Some(icon) => icons.insert(button.id, icon),
            None => icons.remove(&button.id),
        });
        let key = button.key();
        EDITED.with_borrow_mut(|own| {
            own.retain(|known| known.id != button.id);
            own.push(button);
        });
        // A new one comes to the end; from there it is dragged to its place.
        let place = match row.filter(|_| id.is_some()) {
            Some(row) => {
                let shown = rows.row_data(row).is_none_or(|row| row.shown);
                rows.set_row_data(row, row_of(Row { key, shown }));
                row
            }
            None => {
                rows.push(row_of(Row { key, shown: true }));
                rows.row_count() - 1
            }
        };
        window.invoke_choose_tool(place as i32);
    }));
}

/// The row at `from` comes to `to`, those between move up or down by one. Returns where it is then. The rows stay, only
/// their contents move: the mouse still holds its row.
fn move_row(rows: &VecModel<ToolRow>, from: i32, to: i32) -> i32 {
    let count = rows.row_count() as i32;
    if !(0..count).contains(&from) || !(0..count).contains(&to) {
        return from;
    }
    let step = if to < from { -1 } else { 1 };
    let mut at = from;
    while at != to {
        rows.swap(at as usize, (at + step) as usize);
        at += step;
    }
    to
}

/// OK in the settings: shows the chosen buttons; the result is for the settings file. (No `with_state` here.)
pub fn from_settings_window(ui: &MainWindow) -> (Vec<String>, Vec<OwnButton>) {
    let own = EDITED.with_borrow(Clone::clone);
    keep_icons(&own);
    OWN.set(own.clone());
    let rows: Vec<Row> =
        ROWS.with(|model| model.iter().map(|row| Row { key: row.key.into(), shown: row.shown }).collect());
    let saved = toolbar::saved(&rows);
    use_buttons(ui, &saved);
    (saved, own)
}

/// Writes the pictures of these buttons, and removes those of the ones that are gone.
fn keep_icons(own: &[OwnButton]) {
    let gone: Vec<u32> = OWN.with_borrow(|before| {
        before.iter().map(|button| button.id).filter(|id| own.iter().all(|button| button.id != *id)).collect()
    });
    for id in gone {
        ICONS.with_borrow_mut(|icons| icons.remove(&id));
    }
    let ids = OWN.with_borrow(|before| before.iter().chain(own).map(|button| button.id).collect::<Vec<_>>());
    for id in ids {
        let Some(file) = icon_file(id) else { continue };
        let written = ICONS.with_borrow(|icons| match icons.get(&id) {
            Some(icon) => {
                let folder = file.parent().map(std::fs::create_dir_all).transpose();
                folder.is_ok() && icon.save(&file).is_ok()
            }
            None => std::fs::remove_file(&file).is_ok() || !file.exists(),
        });
        if !written {
            eprintln!("exoimageviewer: cannot write {}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_move_over_others() {
        let rows = VecModel::from_iter(["a", "b", "c", "d"].map(|key| ToolRow {
            key: key.into(),
            shown: key != "b",
            ..ToolRow::default()
        }));
        let keys = || rows.iter().map(|row| row.key.to_string()).collect::<String>();
        assert_eq!((move_row(&rows, 0, 2), keys()), (2, "bcad".into()));
        assert_eq!((move_row(&rows, 3, 0), keys()), (0, "dbca".into()));
        assert!(!rows.row_data(1).is_some_and(|row| row.shown), "the tick goes along");
        assert_eq!((move_row(&rows, 0, 4), move_row(&rows, 1, -1), keys()), (0, 1, "dbca".into()));
    }
}
