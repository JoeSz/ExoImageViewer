// The panels at the bottom: the button (menu entry, key) that opened one also closes it again. Like "Cancel", but nothing
// is lost that way: a panel somebody has changed something in stays, and the drawing asks.

use super::*;

/// A second press this soon after the one that closed a panel is a double click (or an impatient one, while the computer
/// was busy) and does not open it again.
const DOUBLE_PRESS: Duration = Duration::from_millis(500);

thread_local! {
    static CLOSED: std::cell::Cell<Option<(Panel, Instant)>> = const { std::cell::Cell::new(None) };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Draw,
    Rotate,
    /// Text (true) or watermark.
    Overlay(bool),
    Straighten,
    RedEye,
    Develop,
}

fn is_open(ui: &MainWindow, panel: Panel) -> bool {
    match panel {
        Panel::Draw => ui.get_draw_open(),
        Panel::Rotate => ui.get_rotate_open(),
        Panel::Overlay(text) => ui.get_overlay_open() && text == (ui.get_overlay_form().mode == 0),
        Panel::Straighten => ui.get_straighten_open(),
        Panel::RedEye => ui.get_redeye_open(),
        Panel::Develop => ui.get_develop_open(),
    }
}

/// Closes `panel` if it is open and nothing was changed in it. True: it was open, so it is not to be opened.
pub fn again(ui: &MainWindow, panel: Panel) -> bool {
    if !is_open(ui, panel) {
        return CLOSED.get().is_some_and(|(closed, when)| closed == panel && when.elapsed() < DOUBLE_PRESS);
    }
    // A question or a message is in front of it.
    if ui.get_ask_open() || !ui.get_info_text().is_empty() || is_saving() {
        return true;
    }
    match panel {
        Panel::Draw => draw::cancel(ui),
        // Every eye is a step of the undo history already.
        Panel::RedEye => ui.invoke_redeye_closed(),
        Panel::Rotate if ui.get_rotate_angle() == 0.0 => leave(ui),
        Panel::Overlay(_) if with_state(|st| overlay_untouched(st, &ui.get_overlay_form())) => leave(ui),
        Panel::Straighten if with_state(|st| straighten::untouched(st)) => leave(ui),
        Panel::Develop if with_state(|st| develop::untouched(ui, st)) => leave(ui),
        _ => (),
    }
    if !is_open(ui, panel) {
        CLOSED.set(Some((panel, Instant::now())));
    }
    true
}

fn leave(ui: &MainWindow) {
    close_dialogs(ui);
    ui.invoke_focus_canvas();
}

fn overlay_untouched(st: &AppState, form: &OverlayForm) -> bool {
    st.overlay.as_ref().is_some_and(|overlay| overlay.start == (form.clone(), overlay.manual))
}
