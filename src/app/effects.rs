// Blur, pixelate, sharpen and the selective focus in the window (round 3, task 27): the "Effects" tab of the sidebar, the result on the
// canvas. The selection can be made or changed meanwhile.

use super::*;
use crate::edit::{effect_in, focus_on, Effect, EffectKind, EffectSettings};

/// Place of the tab in the sidebar.
const TAB: i32 = 2;

const KINDS: [EffectKind; 4] =
    [EffectKind::Blur, EffectKind::Pixelate, EffectKind::Sharpen, EffectKind::Focus];

fn last_value(settings: &mut EffectSettings, kind: EffectKind) -> &mut f32 {
    match kind {
        EffectKind::Blur => &mut settings.blur,
        EffectKind::Pixelate => &mut settings.pixelate,
        EffectKind::Sharpen => &mut settings.sharpen,
        EffectKind::Focus => &mut settings.focus,
    }
}

/// End of the slider: a big photo needs more pixels for the same look than a small picture.
fn largest(kind: EffectKind, longer_side: u32) -> f32 {
    let side = longer_side as f32;
    match kind {
        EffectKind::Blur | EffectKind::Focus => (side / 20.0).clamp(30.0, 300.0).round(),
        EffectKind::Pixelate => (side / 12.0).clamp(40.0, 400.0).round(),
        EffectKind::Sharpen => 200.0,
    }
}

pub fn connect(ui: &MainWindow) {
    let weak = ui.as_weak();
    ui.on_open_effect(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let Some(&kind) = KINDS.get(index.max(0) as usize) else { return };
        if is_saving() || ui.get_locked() || ui.get_pdf_open() || ui.get_video_open() {
            return;
        }
        // From one to the other without closing: the value set last is remembered.
        if ui.get_effect_open() {
            with_state(|st| {
                if let Some((kind, strength)) = st.effect {
                    *last_value(&mut st.settings.effect, kind) = strength;
                }
            });
        } else {
            tone::settle(&ui);
        }
        // Not while another image is on its way: the panel would then work on that one.
        let size = with_state(|st| match st.waiting {
            Some(_) => None,
            None => st.current_image().map(|img| img.width().max(img.height())),
        });
        let Some(size) = size else { return };
        if ui.get_picker_mode() {
            set_picker(&ui, false);
        }
        let max = largest(kind, size);
        ui.set_effect_kind(index);
        ui.set_effect_max(max);
        let hidden = !ui.get_show_sidebar();
        ui.set_sidebar_tab(TAB);
        ui.set_show_sidebar(true);
        with_state(|st| {
            st.effect_sidebar |= hidden;
            let strength = last_value(&mut st.settings.effect, kind).clamp(1.0, max);
            ui.set_effect_strength(strength);
            ui.set_effect_edge(st.settings.effect.edge.clamp(0.0, 200.0));
            ui.set_effect_open(true);
            st.effect = Some((kind, strength));
            redraw(&ui, st);
        });
    });
    ui.on_effect_changed(action(ui, |ui| {
        with_state(|st| {
            if let Some((_, strength)) = st.effect.as_mut() {
                *strength = ui.get_effect_strength().round();
                st.settings.effect.edge = ui.get_effect_edge().round();
                redraw(ui, st);
            }
        });
    }));
    ui.on_effect_accepted(action(ui, accept));
    ui.on_effect_cancelled(action(ui, |ui| {
        close(ui);
        ui.invoke_focus_canvas();
    }));
}

/// "Apply": one step of the undo history.
pub fn accept(ui: &MainWindow) {
    let effect = with_state(|st| {
        let (kind, strength) = st.effect.take()?;
        *last_value(&mut st.settings.effect, kind) = strength;
        let edge = st.settings.effect.edge;
        Some(Effect { kind, strength, edge, area: st.selection, shape: st.shape_in_use() })
    });
    close(ui);
    ui.invoke_focus_canvas();
    if let Some(effect) = effect {
        edit(ui, |history| history.push(EditOp::Effect(effect)));
        draw::image_changed(ui);
    }
}

/// Ends the setting; the canvas shows the image without the effect again. A sidebar that was opened for it goes too.
pub fn close(ui: &MainWindow) {
    ui.set_effect_open(false);
    with_state(|st| {
        if std::mem::take(&mut st.effect_sidebar) && ui.get_sidebar_tab() == TAB {
            ui.set_show_sidebar(false);
            ui.set_sidebar_tab(0);
        }
        if st.effect.take().is_some() {
            redraw(ui, st);
        }
    });
}

/// The effect of the open panel on the picture of the canvas.
pub fn preview(st: &AppState, view: &ViewState, buffer: &mut slint::SharedPixelBuffer<slint::Rgba8Pixel>) {
    let Some((kind, strength)) = st.effect else { return };
    let (w, h) = (buffer.width() as usize, buffer.height() as usize);
    let whole = Selection { x: 0, y: 0, w: view.img_w, h: view.img_h };
    let place = st.selection.unwrap_or(whole).screen_rect(view);
    let shape = st.shape_in_use();
    if kind == EffectKind::Focus {
        let sharp = st.selection.map(|_| (place, &shape));
        let values = (f64::from(strength), f64::from(st.settings.effect.edge));
        focus_on(buffer.make_mut_bytes(), w, h, values, whole.screen_rect(view), sharp, view.zoom);
        return;
    }
    effect_in(buffer.make_mut_bytes(), w, h, kind, f64::from(strength), place, view.zoom, &shape);
}
