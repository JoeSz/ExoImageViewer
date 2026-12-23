// The toolbar (task 43): its buttons in the main window, as many as fit, and the list in the settings.

use super::*;
use crate::toolbar::{self, Row};
use crate::ToolRow;
use slint::Model;

thread_local! {
    /// The chosen buttons and lines.
    static CHOSEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// How many of them are on the window, and whether the arrow beside "edit" is there.
    static SHOWN: RefCell<Option<(usize, bool)>> = const { RefCell::new(None) };
    /// The rows of the settings window.
    static ROWS: std::rc::Rc<VecModel<ToolRow>> = std::rc::Rc::default();
}

pub fn connect(ui: &MainWindow, saved: &[String]) {
    use_buttons(ui, saved);
    ui.on_open_toolbar_settings(when_free(ui, |ui| {
        open_settings(ui);
        SETTINGS_WINDOW.with(|w| w.borrow().iter().for_each(|w| w.invoke_show_tools()));
    }));
}

fn use_buttons(ui: &MainWindow, saved: &[String]) {
    let buttons = toolbar::without_idle_lines(&toolbar::chosen(saved));
    CHOSEN.with(|cell| *cell.borrow_mut() = buttons);
    SHOWN.with(|cell| *cell.borrow_mut() = None);
    update(ui);
}

/// After another width of the window, or other programs for "edit". (No `with_state` here: some callers are in it.)
pub fn update(ui: &MainWindow) {
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    // Before the window is there: everything.
    let room = if size.width > 1.0 { size.width } else { f32::MAX };
    let programs = ui.get_editors().row_count() > 1;
    let (shown, more) = CHOSEN.with(|cell| toolbar::split(&cell.borrow(), room, programs));
    let now = Some((shown.len(), programs));
    if SHOWN.with(|cell| cell.replace(now)) == now {
        return;
    }
    let model = |keys: Vec<String>| {
        ModelRc::new(VecModel::from(keys.into_iter().map(SharedString::from).collect::<Vec<_>>()))
    };
    ui.set_tools(model(shown));
    ui.set_tools_more(model(more));
    // The window can be made as narrow as with the usual buttons; more of them do not make it wider.
    let least = CHOSEN.with(|cell| toolbar::width(&cell.borrow(), false));
    ui.set_toolbar_least(least.min(toolbar::width(&toolbar::usual(), false)));
}

fn row_of(row: Row) -> ToolRow {
    ToolRow { key: row.key.into(), shown: row.shown }
}

pub fn fill_settings(saved: &[String]) {
    let rows: Vec<ToolRow> = toolbar::rows(&toolbar::chosen(saved)).into_iter().map(row_of).collect();
    ROWS.with(|model| model.set_vec(rows));
}

pub fn connect_settings(window: &SettingsWindow) {
    let model = ROWS.with(std::rc::Rc::clone);
    window.set_tools(ModelRc::from(model.clone()));
    let rows = model.clone();
    window.on_tool_move(move |index, by| {
        let to = index + by;
        let count = rows.row_count() as i32;
        if (0..count).contains(&index) && (0..count).contains(&to) {
            rows.swap(index as usize, to as usize);
            to
        } else {
            index
        }
    });
    let rows = model.clone();
    window.on_tool_line(move |index| {
        let place = (index.max(-1) + 1).min(rows.row_count() as i32);
        rows.insert(place as usize, ToolRow { key: toolbar::LINE.into(), shown: true });
        place
    });
    window.on_tool_remove(move |index| {
        let line = usize::try_from(index)
            .ok()
            .filter(|i| model.row_data(*i).is_some_and(|r| r.key == toolbar::LINE));
        if let Some(index) = line {
            model.remove(index);
        }
    });
    window.on_tools_usual(|| fill_settings(&[]));
}

/// OK in the settings: shows the chosen buttons; the result is for the settings file.
pub fn from_settings_window(ui: &MainWindow) -> Vec<String> {
    let rows: Vec<Row> =
        ROWS.with(|model| model.iter().map(|row| Row { key: row.key.into(), shown: row.shown }).collect());
    let saved = toolbar::saved(&rows);
    use_buttons(ui, &saved);
    saved
}
