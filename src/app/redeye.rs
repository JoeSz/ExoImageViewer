// Red-eye removal in the window (round 3, task 37): while the panel is open, a click on a red pupil (or a frame drawn
// around it with the right button) makes it dark at once; every eye is one step of the undo history.

use super::*;
use crate::edit::{find_pupil, EyeAt};

pub fn connect(ui: &MainWindow) {
    ui.on_open_redeye(action(ui, |ui| {
        if panels::again(ui, Panel::RedEye) || ui.get_modal() {
            return;
        }
        tone::settle(ui);
        if with_state(|st| st.waiting.is_some() || st.current_image().is_none()) {
            return;
        }
        if ui.get_picker_mode() {
            set_picker(ui, false);
        }
        with_state(|st| {
            st.selection = None;
            redraw(ui, st);
        });
        ui.set_redeye_count(0);
        ui.set_redeye_missed(false);
        ui.set_redeye_open(true);
    }));
    ui.on_redeye_undo(action(ui, |ui| {
        let count = ui.get_redeye_count();
        if ui.get_redeye_open() && count > 0 {
            ui.set_redeye_count(count - 1);
            ui.set_redeye_missed(false);
            edit(ui, |history| {
                history.undo();
            });
        }
    }));
    ui.on_redeye_closed(action(ui, |ui| {
        ui.set_redeye_open(false);
        ui.invoke_focus_canvas();
    }));
}

/// What the released mouse button pointed at while the panel is open.
pub fn target(st: &mut AppState, press: &Press, point: (f64, f64)) -> Option<EyeAt> {
    match press.gesture {
        Gesture::Select { .. } if press.moved => st.selection.take().map(EyeAt::Frame),
        Gesture::Pan { .. } if !press.moved && press.button == LEFT => {
            let view = st.view.as_ref()?;
            let (x, y) = view.screen_to_image(point.0, point.1);
            let inside = x >= 0.0 && y >= 0.0 && x < f64::from(view.img_w) && y < f64::from(view.img_h);
            inside.then_some(EyeAt::Point(x as u32, y as u32))
        }
        _ => None,
    }
}

pub fn fix(ui: &MainWindow, at: EyeAt) {
    let pupil = with_state(|st| st.current_image().and_then(|img| find_pupil(img, at)));
    ui.set_redeye_missed(pupil.is_none());
    match pupil {
        Some(pupil) => {
            ui.set_redeye_count(ui.get_redeye_count() + 1);
            edit(ui, |history| history.push(EditOp::RedEye(pupil)));
        }
        // The frame is gone.
        None => with_state(|st| redraw(ui, st)),
    }
}
