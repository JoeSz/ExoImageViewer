// The panels at the bottom: the button (menu entry, key) that opened one also closes it again. Like "Cancel", but nothing
// is lost that way: a panel somebody has changed something in stays, and the drawing asks.

use super::*;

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

/// Closes `panel` if it is open and nothing was changed in it. True: it was open, so it is not to be opened.
pub fn again(ui: &MainWindow, panel: Panel) -> bool {
    let open = match panel {
        Panel::Draw => ui.get_draw_open(),
        Panel::Rotate => ui.get_rotate_open(),
        Panel::Overlay(text) => ui.get_overlay_open() && text == (ui.get_overlay_form().mode == 0),
        Panel::Straighten => ui.get_straighten_open(),
        Panel::RedEye => ui.get_redeye_open(),
        Panel::Develop => ui.get_develop_open(),
    };
    if !open {
        return false;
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
    true
}

fn leave(ui: &MainWindow) {
    close_dialogs(ui);
    ui.invoke_focus_canvas();
}

fn overlay_untouched(st: &AppState, form: &OverlayForm) -> bool {
    st.overlay.as_ref().is_some_and(|overlay| overlay.start == (form.clone(), overlay.manual))
}
