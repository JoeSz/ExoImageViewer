// Developing a camera RAW file (round 3, task 36): the panel under the canvas; meanwhile the canvas shows a small
// developed copy. "OK" develops the whole photo in a thread; the result is one step of the undo history.

use super::*;
use crate::raw::{Negative, Settings as Development};

pub struct Develop {
    id: u64,
    path: PathBuf,
    /// None while the file is read.
    negative: Option<(Arc<Negative>, Negative)>,
    settings: Development,
    /// The settings when the panel was opened.
    start: Development,
    /// The small copy with the settings.
    picture: Option<MipChain>,
}

pub fn connect(ui: &MainWindow) {
    ui.on_open_develop(action(ui, |ui| {
        if !panels::again(ui, Panel::Develop) && !ui.get_modal() {
            open(ui);
        }
    }));
    ui.on_develop_changed(action(ui, |ui| {
        with_state(|st| {
            let Some(develop) = st.develop.as_mut() else { return };
            develop.settings = read_settings(ui);
            develop.try_out();
            redraw(ui, st);
        });
    }));
    ui.on_develop_accepted(action(ui, accept));
    ui.on_develop_cancelled(action(ui, |ui| {
        close(ui);
        ui.invoke_focus_canvas();
    }));
}

impl Develop {
    fn try_out(&mut self) {
        let Some((_, small)) = &self.negative else { return };
        let picture = image::DynamicImage::ImageRgb8(small.develop(&self.settings));
        self.picture = Some(MipChain::build(Arc::new(picture)));
    }
}

fn read_settings(ui: &MainWindow) -> Development {
    Development {
        exposure: ui.get_develop_exposure(),
        warmth: ui.get_develop_warmth() / 100.0,
        tint: ui.get_develop_tint() / 100.0,
        shadows: ui.get_develop_shadows() / 100.0,
    }
}

fn open(ui: &MainWindow) {
    tone::settle(ui);
    if ui.get_picker_mode() {
        set_picker(ui, false);
    }
    let (w, h) = canvas_physical_size(ui);
    let longest = w.max(h).clamp(600.0, 2400.0) as u32;
    let started = with_state(|st| {
        // Not while another image is on its way.
        let shown =
            st.shown.as_ref().filter(|s| st.waiting.is_none() && s.loaded.format == FileFormat::Raw)?;
        let path = shown.loaded.path.clone();
        // The same photo again: where the user left it.
        let settings =
            st.developed.as_ref().filter(|(last, _)| *last == path).map(|(_, s)| *s).unwrap_or_default();
        ui.set_develop_exposure(settings.exposure);
        ui.set_develop_warmth(settings.warmth * 100.0);
        ui.set_develop_tint(settings.tint * 100.0);
        ui.set_develop_shadows(settings.shadows * 100.0);
        st.next_develop += 1;
        let id = st.next_develop;
        let start = read_settings(ui);
        st.develop = Some(Develop { id, path: path.clone(), negative: None, settings, start, picture: None });
        ui.set_develop_busy(true);
        ui.set_develop_open(true);
        Some((id, path))
    });
    let Some((id, path)) = started else { return };
    in_thread(
        ui,
        move || {
            let negative = Negative::open(&path)?;
            let small = negative.small(longest);
            Ok((Arc::new(negative), small))
        },
        move |ui, result: Result<_, LoadError>| {
            let failed = with_state(|st| {
                let develop = st.develop.as_mut().filter(|develop| develop.id == id)?;
                match result {
                    Ok(negative) => {
                        develop.negative = Some(negative);
                        develop.settings = read_settings(ui);
                        develop.try_out();
                        ui.set_develop_busy(false);
                        redraw(ui, st);
                        None
                    }
                    Err(err) => Some((file_name(&develop.path), error_text(&tr(ui), &err))),
                }
            });
            if let Some((name, text)) = failed {
                close(ui);
                ui.invoke_focus_canvas();
                ui.set_info_text(tr(ui).invoke_develop_failed(name.into(), text));
            }
        },
    );
}

fn accept(ui: &MainWindow) {
    if ui.get_develop_busy() {
        return;
    }
    let work = with_state(|st| {
        let develop = st.develop.as_mut()?;
        Some((develop.id, Arc::clone(&develop.negative.as_ref()?.0), develop.settings))
    });
    let Some((id, negative, settings)) = work else { return };
    ui.set_develop_busy(true);
    in_thread(
        ui,
        move || Arc::new(image::DynamicImage::ImageRgb8(negative.develop(&settings))),
        move |ui, photo| {
            // Closed meanwhile?
            let still = with_state(|st| {
                let develop = st.develop.take_if(|develop| develop.id == id)?;
                st.developed = Some((develop.path, settings));
                Some(())
            });
            if still.is_some() {
                ui.set_develop_open(false);
                ui.invoke_focus_canvas();
                edit(ui, |history| history.push(EditOp::Replace(photo)));
            }
        },
    );
}

/// Nothing was changed since the panel was opened.
pub fn untouched(ui: &MainWindow, st: &AppState) -> bool {
    st.develop.as_ref().is_some_and(|develop| develop.start == read_settings(ui))
}

/// Closes the panel; the canvas shows the image as it was.
pub fn close(ui: &MainWindow) {
    ui.set_develop_open(false);
    with_state(|st| {
        if st.develop.take().is_some() {
            redraw(ui, st);
        }
    });
}

/// While the panel is open: the developed copy, always whole. False: there is none (yet).
pub fn draw(ui: &MainWindow, st: &AppState) -> bool {
    let Some(mips) = st.develop.as_ref().and_then(|develop| develop.picture.as_ref()) else { return false };
    let (vw, vh) = canvas_physical_size(ui);
    let mut view = ViewState::new(mips.size().0, mips.size().1, vw, vh);
    view.fit_window();
    let colour = ui.get_canvas_background().color().to_argb_u8();
    let background = [colour.red, colour.green, colour.blue, colour.alpha];
    // (What is developed here is sRGB.)
    let buffer = match super::colours::change(st, None) {
        Some(change) => {
            let recolor = |row: &mut [u8]| change.premultiplied(row);
            render_view_with(mips, &view, background, Under::Canvas, Some(&recolor))
        }
        None => render_view(mips, &view, background, Under::Canvas),
    };
    ui.set_canvas_image(slint::Image::from_rgba8(buffer));
    true
}
