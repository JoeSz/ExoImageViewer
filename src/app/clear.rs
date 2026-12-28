// Taking something out of the picture (task 50), or drawing something else there: while the panel is open, the left button
// paints over it or goes around it, and a plugin draws what could be behind it, or what the user has asked for. Every time is one step of the undo history. The strokes: edit/marks.rs.

use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::*;
use crate::edit::marks::{mask_of, with_marks, without_marks, Mark};
use crate::plugins::{Answer, Plugin};

/// The colour of what is marked, and how much of it lies over the image (of 255).
const COLOR: [u32; 3] = [235, 30, 60];
const OVER: u32 = 125;

/// While the panel is open.
pub struct ClearEdit {
    plugin: Arc<Plugin>,
    /// The number of the action in the plugin.
    place: usize,
    marks: Vec<Mark>,
    /// What shall be there (only the AI image editor asks for it).
    pub wish: String,
    /// The canvas without the marks, for this view.
    base: Option<(ViewState, SharedPixelBuffer<Rgba8Pixel>)>,
}

pub fn connect(ui: &MainWindow) {
    ui.on_clear_accepted(action(ui, accept));
    ui.on_clear_serve(action(ui, image_editor::serve));
    ui.on_clear_undo(action(ui, |ui| {
        if !ui.get_clear_open() || ui.get_clear_busy() {
            return;
        }
        let taken = with_state(|st| st.clear.as_mut().is_some_and(|edit| edit.marks.pop().is_some()));
        if !taken && ui.get_clear_count() > 0 {
            ui.set_clear_count(ui.get_clear_count() - 1);
            edit(ui, |history| {
                history.undo();
            });
        }
        with_state(|st| repaint(ui, st));
    }));
    ui.on_clear_closed(action(ui, |ui| {
        close(ui);
        ui.invoke_focus_canvas();
    }));
}

pub fn open(ui: &MainWindow, plugin: &Arc<Plugin>, place: usize) {
    if ui.get_modal() || !ui.get_is_picture() {
        return;
    }
    tone::settle(ui);
    if with_state(|st| st.waiting.is_some() || st.current_image().is_none()) {
        return;
    }
    if ui.get_picker_mode() {
        set_picker(ui, false);
    }
    ui.set_clear_count(0);
    ui.set_clear_busy(false);
    ui.set_clear_marked(false);
    ui.set_clear_changes(plugin.id == crate::plugins::IMAGE_EDIT);
    ui.set_clear_place(with_state(|st| st.settings.image_editor.place.as_str().into()));
    ui.set_clear_open(true);
    if ui.get_clear_changes() {
        image_editor::watch(ui);
    }
    with_state(|st| {
        st.selection = None;
        st.clear = Some(ClearEdit {
            plugin: Arc::clone(plugin),
            place,
            marks: Vec::new(),
            wish: String::new(),
            base: None,
        });
        redraw(ui, st);
    });
    ui.invoke_focus_canvas();
}

pub fn close(ui: &MainWindow) {
    ui.set_clear_open(false);
    with_state(|st| {
        if st.clear.take().is_some() {
            redraw(ui, st);
        }
    });
    if ui.get_clear_busy() {
        ui.set_clear_busy(false);
        plugins::cancel();
    }
}

/// Enter: what is marked goes; without marks the work is done.
fn accept(ui: &MainWindow) {
    if !ui.get_clear_open() || ui.get_clear_busy() {
        return;
    }
    let ready = with_state(|st| {
        let edit = st.clear.as_ref()?;
        Some((Arc::clone(&edit.plugin), edit.place, edit.marks.clone()))
    });
    let Some((plugin, place, marks)) = ready else { return };
    if marks.is_empty() {
        close(ui);
        ui.invoke_focus_canvas();
        return;
    }
    if ui.get_clear_changes() {
        if ui.get_clear_server() != 1 {
            ui.set_info_note(tr(ui).invoke_editor_not_running());
            return;
        }
        let wish = ui.get_clear_wish().trim().to_string();
        if wish.is_empty() {
            ui.set_info_note(tr(ui).invoke_no_wish());
            return;
        }
        with_state(|st| st.clear.iter_mut().for_each(|edit| edit.wish = wish.clone()));
    }
    let image = with_state(|st| plugins::shown_image(st));
    let Some(image) = image else { return };
    let marked = with_marks(&image, &marks).map(|marked| Arc::new(image::DynamicImage::ImageRgba8(marked)));
    let Some(marked) = marked else {
        // All of it lies beside the image.
        with_state(|st| {
            st.clear.iter_mut().for_each(|edit| edit.marks.clear());
            repaint(ui, st);
        });
        return;
    };
    ui.set_clear_busy(plugins::start(ui, &plugin, place, Some(marked), move |ui, title, result| {
        let mine = ui.get_clear_open() && ui.get_clear_busy();
        ui.set_clear_busy(false);
        let same = with_state(|st| {
            st.waiting.is_none() && plugins::shown_image(st).is_some_and(|now| Arc::ptr_eq(&now, &image))
        });
        match result {
            Ok((Answer::Image(answer), used)) if mine && same => {
                with_state(|st| st.clear.iter_mut().for_each(|edit| edit.marks.clear()));
                ui.set_clear_count(ui.get_clear_count() + 1);
                let answer = Arc::new(without_marks(&image, &answer));
                edit(ui, |history| history.push(EditOp::Replace(answer)));
                ui.set_info_note(plugins::done_note(ui, title, used));
                with_state(|st| repaint(ui, st));
            }
            // The panel was closed meanwhile.
            Ok(_) => {}
            // (The reasons of the servers with models: src/app/assistant.rs has the words for them.)
            Err(problem @ crate::plugins::Problem::Said(_)) if ui.get_clear_changes() => {
                ui.set_info_text(image_editor::problem(ui, problem));
            }
            Err(problem) => plugins::tell(ui, title, problem),
        }
    }));
}

// ---------------------------------------------------------------------------------------------------------------
// Mouse

/// Left button on the canvas: true if a stroke starts there.
pub fn pressed(ui: &MainWindow, st: &mut AppState, point: (f64, f64)) -> bool {
    if ui.get_clear_busy() {
        return false;
    }
    let (Some(edit), Some(view)) = (st.clear.as_mut(), st.view.as_ref()) else { return false };
    let size = f64::from(ui.get_clear_size()) * place::scale(ui.window()) / view.zoom;
    edit.marks.push(Mark { points: vec![view.screen_to_image(point.0, point.1)], size });
    repaint(ui, st);
    true
}

pub fn dragged(ui: &MainWindow, st: &mut AppState, point: (f64, f64)) {
    if let (Some(edit), Some(view)) = (st.clear.as_mut(), st.view.as_ref()) {
        if let Some(mark) = edit.marks.last_mut() {
            let place = view.screen_to_image(point.0, point.1);
            // (Points nearer than a pixel or two of the screen only make it slower.)
            let near = |last: &(f64, f64)| (last.0 - place.0).hypot(last.1 - place.1) < 1.5 / view.zoom;
            if mark.points.last().is_some_and(near) {
                return;
            }
            mark.points.push(place);
        }
    }
    repaint(ui, st);
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing on the canvas

/// `redraw` made a new picture: kept without the marks.
pub fn keep_base(st: &mut AppState, base: Option<(ViewState, SharedPixelBuffer<Rgba8Pixel>)>) {
    if let Some(edit) = st.clear.as_mut() {
        edit.base = base;
    }
}

/// Only the marks have changed: draws on the kept picture, or everything if the view is another one.
fn repaint(ui: &MainWindow, st: &mut AppState) {
    let (Some(edit), Some(view)) = (&st.clear, &st.view) else { return };
    ui.set_clear_marked(!edit.marks.is_empty());
    let Some(mut buffer) = edit.base.as_ref().filter(|(of, _)| of == view).map(|(_, b)| b.clone()) else {
        redraw(ui, st);
        return;
    };
    preview(st, view, &mut buffer);
    st.pan_buffer = None;
    set_canvas_shift(ui, 0.0, 0.0);
    ui.set_canvas_image(slint::Image::from_rgba8(buffer));
}

pub fn preview(st: &AppState, view: &ViewState, buffer: &mut SharedPixelBuffer<Rgba8Pixel>) {
    let Some(edit) = st.clear.as_ref().filter(|edit| !edit.marks.is_empty()) else { return };
    let (width, height) = (buffer.width(), buffer.height());
    let Some(mask) = mask_of(&edit.marks, width, height, view.zoom, (view.offset_x, view.offset_y)) else {
        return;
    };
    for (pixel, share) in buffer.make_mut_slice().iter_mut().zip(mask.data()) {
        if *share > 0 {
            let over = u32::from(*share) * OVER / 255;
            let mix = |old: u8, new: u32| ((u32::from(old) * (255 - over) + new * over) / 255) as u8;
            (pixel.r, pixel.g, pixel.b) =
                (mix(pixel.r, COLOR[0]), mix(pixel.g, COLOR[1]), mix(pixel.b, COLOR[2]));
        }
    }
}
