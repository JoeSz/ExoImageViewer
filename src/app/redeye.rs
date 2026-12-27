// Red-eye removal in the window (round 3, task 37): while the panel is open, a click on a red pupil (or a frame drawn
// around it with the right button) makes it dark at once; every eye is one step of the undo history. "Automatic": a plugin says
// where eyes are, and the red ones are done one after the other.

use super::*;
use crate::edit::{find_pupil, EyeAt};
use crate::plugins::Answer;

/// What the panel says after a search without a result (`redeye-missed`).
const NOTHING_THERE: i32 = 1;
const NO_FACE: i32 = 2;
const NO_RED_EYE: i32 = 3;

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
        ui.set_redeye_missed(0);
        ui.set_redeye_open(true);
    }));
    ui.on_redeye_automatic(action(ui, automatic));
    ui.on_redeye_undo(action(ui, |ui| {
        let count = ui.get_redeye_count();
        if ui.get_redeye_open() && count > 0 {
            ui.set_redeye_count(count - 1);
            ui.set_redeye_missed(0);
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
    ui.set_redeye_missed(if pupil.is_none() { NOTHING_THERE } else { 0 });
    match pupil {
        Some(pupil) => {
            ui.set_redeye_count(ui.get_redeye_count() + 1);
            edit(ui, |history| history.push(EditOp::RedEye(pupil)));
        }
        // The frame is gone.
        None => with_state(|st| redraw(ui, st)),
    }
}

/// Looks for faces, and in them for red pupils; without the model: where it can be loaded.
fn automatic(ui: &MainWindow) {
    if !ui.get_redeye_open() {
        return;
    }
    let Some((plugin, place)) = plugins::eye_finder() else {
        return plugins::show_settings(ui, crate::plugins::IMAGE_AI);
    };
    let Some(image) = with_state(|st| plugins::shown_image(st)) else { return };
    let seen = Arc::clone(&image);
    plugins::start(ui, &plugin, place, Some(image), move |ui, title, result| {
        let same = ui.get_redeye_open()
            && with_state(|st| {
                let now = plugins::shown_image(st).filter(|_| st.waiting.is_none());
                now.is_some_and(|now| Arc::ptr_eq(&now, &seen))
            });
        match result {
            Ok((Answer::Data(eyes), _)) if same => {
                let eyes = places(&eyes);
                let pupils: Vec<_> = eyes.iter().filter_map(|eye| find_pupil(&seen, *eye)).collect();
                ui.set_redeye_missed(match (eyes.is_empty(), pupils.is_empty()) {
                    (true, _) => NO_FACE,
                    (_, true) => NO_RED_EYE,
                    _ => 0,
                });
                if !pupils.is_empty() {
                    ui.set_redeye_count(ui.get_redeye_count() + pupils.len() as i32);
                    edit(ui, |history| {
                        pupils.into_iter().for_each(|pupil| history.push(EditOp::RedEye(pupil)));
                    });
                }
            }
            // The panel was closed meanwhile, or it is another image.
            Ok(_) => {}
            Err(problem) => plugins::tell(ui, title, problem),
        }
    });
}

/// The eyes in the answer of the plugin: a list, for each the place of its middle and how far from there the pupil can be.
fn places(answer: &serde_json::Value) -> Vec<EyeAt> {
    let eye = |eye: &serde_json::Value| {
        // (None: also an eye beyond the edge of the picture.)
        let number = |name: &str| u32::try_from(eye[name].as_i64()?).ok();
        Some(EyeAt::Found { x: number("x")?, y: number("y")?, reach: number("reach")? })
    };
    answer.as_array().map(|all| all.iter().filter_map(eye).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_read() {
        let eyes = places(&serde_json::json!([
            { "x": 12, "y": 34, "reach": 5 },
            { "x": -3, "y": 20, "reach": 5 },
            { "x": 1 },
            { "x": 70, "y": 80, "reach": 9, "later": true }
        ]));
        assert_eq!(eyes, [EyeAt::Found { x: 12, y: 34, reach: 5 }, EyeAt::Found { x: 70, y: 80, reach: 9 }]);
        assert!(places(&serde_json::Value::Null).is_empty());
    }
}
