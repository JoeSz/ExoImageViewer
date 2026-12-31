// The card of the properties panel with what only the database of photo-describe knows (src/described.rs).

use super::*;
use crate::image_io::{Notes, Seen};

/// Looks for it in the background: the database may lie on a slow drive, or be written just now.
pub fn show(ui: &MainWindow, st: &AppState, path: &Path, notes: &Notes, seen: &Seen) {
    hide(ui);
    if !st.settings.described {
        return;
    }
    let typed = st.settings.describe_file.as_deref().map(crate::settings::expand_home);
    let language = st.settings.language.clone().unwrap_or_else(system_language);
    let (path, notes, seen) = (path.to_path_buf(), notes.clone(), seen.clone());
    std::thread::spawn(move || {
        let file = crate::described::file_for(&path, typed.as_deref());
        let Some(row) = file.and_then(|file| crate::described::read(&file, &path)) else { return };
        let has_position = gps_position(&path).is_some();
        let lines = crate::described::lines(&row, &notes, &seen, has_position, &language);
        let _ = slint::invoke_from_event_loop(move || {
            // The user may have paged on meanwhile.
            let here = with_state(|st| st.info_path.as_ref() == Some(&path));
            if let Some(ui) = editors::window().filter(|_| here) {
                ui.set_described(rows(&lines));
            }
        });
    });
}

pub fn hide(ui: &MainWindow) {
    if ui.get_described().row_count() > 0 {
        ui.set_described(ModelRc::default());
    }
}

pub fn rows(lines: &[InfoLine]) -> ModelRc<InfoRow> {
    let row = |l: &InfoLine| InfoRow { key: l.key.into(), value: l.value.clone().into(), heading: l.heading };
    ModelRc::new(VecModel::from(lines.iter().map(row).collect::<Vec<_>>()))
}
