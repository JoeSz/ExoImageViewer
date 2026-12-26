// "Only the picture": one click hides the menu bar, the toolbar, the status bar, the side panels and the strip, the next one
// brings back those that were there. What was there is in the settings, so it also works after the next start.

use slint::ComponentHandle;
use std::time::Duration;

use super::{action, effects, fit_window_to_image, redraw, with_state, FitMode, MainWindow};

/// In the order of `Shown`; these names are in the settings file.
const NAMES: [&str; 6] = ["menu-bar", "toolbar", "status-bar", "properties", "thumbnails", "folders"];
type Shown = [bool; 6];

fn remembered(hidden: &[String]) -> Shown {
    NAMES.map(|name| hidden.iter().any(|key| key == name))
}

/// True while a bar that "Only the picture" has hidden is still away.
fn waiting(shown: Shown, hidden: &[String]) -> bool {
    remembered(hidden).iter().zip(shown).any(|(was, is)| *was && !is)
}

/// What a click does: the bars afterwards, and those to remember.
fn toggled(shown: Shown, hidden: &[String]) -> (Shown, Vec<String>) {
    if waiting(shown, hidden) {
        let was = remembered(hidden);
        return (std::array::from_fn(|bar| shown[bar] || was[bar]), Vec::new());
    }
    if shown == [false; 6] {
        // All of them were switched off one by one.
        return ([true, true, true, false, false, false], Vec::new());
    }
    let hidden = NAMES.iter().zip(shown).filter(|(_, is)| *is).map(|(name, _)| name.to_string()).collect();
    ([false; 6], hidden)
}

fn shown(ui: &MainWindow) -> Shown {
    [
        ui.get_show_menubar(),
        ui.get_show_toolbar(),
        ui.get_show_statusbar(),
        ui.get_show_sidebar(),
        ui.get_show_strip(),
        ui.get_show_tree(),
    ]
}

/// The button and the menus say whether the bars go or come back.
pub fn refresh(ui: &MainWindow) {
    ui.set_only_picture(with_state(|st| waiting(shown(ui), &st.settings.hidden_bars)));
}

pub fn connect(ui: &MainWindow) {
    // Windows takes the room of its menu bar from the picture area while a frame is on its way: that frame still has the
    // old size and leaves a strip of the picture under the menu until the next one. So another one follows.
    let weak = ui.as_weak();
    ui.on_menubar_moved(move || {
        for wait in [40, 250] {
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(wait), move || {
                if let Some(ui) = weak.upgrade() {
                    ui.window().request_redraw();
                }
            });
        }
    });
    ui.on_only_picture_toggled(action(ui, |ui| {
        // A side panel that is only there for an effect does not count.
        effects::close(ui);
        let before = shown(ui);
        let (after, hidden) = with_state(|st| toggled(before, &st.settings.hidden_bars));
        let [menubar, toolbar, statusbar, sidebar, strip, tree] = after;
        ui.set_show_menubar(menubar);
        ui.set_show_toolbar(toolbar);
        ui.set_show_statusbar(statusbar);
        ui.set_show_sidebar(sidebar);
        ui.set_show_strip(strip);
        ui.set_show_tree(tree);
        with_state(|st| {
            let s = &mut st.settings;
            [s.show_menubar, s.show_toolbar, s.show_statusbar, s.show_sidebar, s.show_strip, s.show_tree] =
                after;
            s.hidden_bars = hidden;
            st.info_path = None; // fill the panel again
            redraw(ui, st);
        });
        refresh(ui);
        ui.invoke_focus_canvas();
        // Where the window follows the image: its size was counted with the bars. (The side panel slides for 200 ms.)
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(260), move || {
            if let Some(ui) = weak.upgrade() {
                with_state(|st| {
                    if st.fit_mode == FitMode::Window {
                        fit_window_to_image(&ui, st);
                    }
                });
            }
        });
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_come_back_as_they_were() {
        let before = [true, false, true, true, true, true];
        let (none, hidden) = toggled(before, &[]);
        assert_eq!(none, [false; 6]);
        assert_eq!(hidden, ["menu-bar", "status-bar", "properties", "thumbnails", "folders"]);
        assert!(waiting(none, &hidden) && !waiting(before, &[]));
        assert_eq!(toggled(none, &hidden), (before, vec![]));
        // One was brought back by hand (F10), one more switched on: the others follow.
        assert_eq!(toggled([true, true, false, false, false, false], &hidden), ([true; 6], vec![]));
        // All of them brought back by hand: the next click hides again.
        assert_eq!(toggled(before, &hidden), ([false; 6], hidden));
    }

    #[test]
    fn nothing_to_remember() {
        assert_eq!(toggled([false; 6], &[]), ([true, true, true, false, false, false], vec![]));
        assert_eq!(toggled([false; 6], &["nonsense".to_string()]).0, [true, true, true, false, false, false]);
    }
}
