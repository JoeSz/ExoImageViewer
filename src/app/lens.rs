// The magnifier (round 3, task 31): while Z is held, or switched on in the menu, a round or square glass at the
// mouse shows the original pixels of the image 1:1, 2 or 4 times as large. The wheel changes the enlargement.

use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::*;

/// Half the side of the glass, logical pixels.
const RADIUS: f64 = 130.0;
/// Screen pixels per image pixel.
const FACTORS: [f64; 3] = [1.0, 2.0, 4.0];

#[derive(Default)]
pub struct Lens {
    /// The key is down.
    held: bool,
}

pub fn connect(ui: &MainWindow) {
    let settings = with_state(|st| st.settings.magnifier);
    ui.set_magnifier_square(settings.square);
    let weak = ui.as_weak();
    ui.on_magnifier_held(move |held| {
        let Some(ui) = weak.upgrade() else { return };
        with_state(|st| {
            if st.lens.held != held {
                st.lens.held = held;
                refresh(&ui, st);
            }
        });
    });
    let weak = ui.as_weak();
    ui.on_magnifier_changed(move || {
        let Some(ui) = weak.upgrade() else { return };
        with_state(|st| {
            st.settings.magnifier.square = ui.get_magnifier_square();
            refresh(&ui, st);
        });
    });
}

/// The enlargements that show more than the canvas does already.
fn useful(view_zoom: f64) -> Vec<f64> {
    let useful: Vec<f64> = FACTORS.into_iter().filter(|f| *f > view_zoom * 1.05).collect();
    if useful.is_empty() {
        vec![(view_zoom * 2.0).min(crate::view::MAX_ZOOM * 2.0)]
    } else {
        useful
    }
}

/// The enlargement shown for the chosen one, `steps` further (wheel up = larger).
fn factor(chosen: f64, view_zoom: f64, steps: i32) -> f64 {
    let useful = useful(view_zoom);
    let at = useful.iter().position(|f| *f >= chosen).unwrap_or(useful.len() - 1);
    useful[(at as i32 + steps).clamp(0, useful.len() as i32 - 1) as usize]
}

/// Whether the glass is to be seen now. Not over dialogs, and not where the canvas shows something else than the
/// image (turned preview, text preview) or has a magnifier of its own (straightening).
fn wanted(ui: &MainWindow, st: &AppState) -> bool {
    let over_image =
        !ui.get_modal() || (ui.get_info_text().is_empty() && (ui.get_draw_open() || ui.get_effect_open()));
    (st.lens.held || ui.get_magnifier_on()) && over_image && !ui.get_ask_open()
}

/// The wheel over the canvas while the glass is there. False: it is not there.
pub fn wheel(ui: &MainWindow, steps: i32) -> bool {
    with_state(|st| {
        if !ui.get_lens_visible() {
            return false;
        }
        let Some(zoom) = st.view.as_ref().map(|view| view.zoom) else { return false };
        st.settings.magnifier.factor = factor(st.settings.magnifier.factor, zoom, steps);
        refresh(ui, st);
        true
    })
}

/// Draws the glass for the current place of the mouse, or takes it away.
pub fn refresh(ui: &MainWindow, st: &AppState) {
    let shown = wanted(ui, st) && draw(ui, st).is_some();
    if ui.get_lens_visible() != shown {
        ui.set_lens_visible(shown);
    }
}

fn draw(ui: &MainWindow, st: &AppState) -> Option<()> {
    let (view, mips, mouse) = (st.view.as_ref()?, st.current_mips()?, st.pointer?);
    if mouse.0 < 0.0 || mouse.1 < 0.0 || mouse.0 >= view.view_w || mouse.1 >= view.view_h {
        return None;
    }
    let scale = f64::from(ui.window().scale_factor());
    let side = (2.0 * RADIUS * scale).min(view.view_w * 0.9).min(view.view_h * 0.9).floor().max(1.0);
    let zoom = factor(st.settings.magnifier.factor, view.zoom, 0);
    let (lens, place) = lens_view(view, mouse, side, zoom);
    let mut buffer = render_shown(st, mips, &lens, ui.get_canvas_background().color());
    effects::preview(st, &lens, &mut buffer);
    draw::preview(ui, st, &lens, &mut buffer);
    cut_out(&mut buffer, scale, st.settings.magnifier.square);
    ui.set_lens_image(slint::Image::from_rgba8(buffer));
    ui.set_lens_x((place.0 / scale) as f32);
    ui.set_lens_y((place.1 / scale) as f32);
    ui.set_lens_label(format!("{}×", (zoom * 10.0).round() / 10.0).into());
    Some(())
}

/// What the glass shows, and its top left corner on the canvas. It is around the mouse, but always wholly on the
/// canvas; the image point under the mouse stays under the mouse.
fn lens_view(view: &ViewState, mouse: (f64, f64), side: f64, zoom: f64) -> (ViewState, (f64, f64)) {
    let place = |mouse: f64, canvas: f64| (mouse - side / 2.0).clamp(0.0, (canvas - side).max(0.0)).round();
    let (x, y) = (place(mouse.0, view.view_w), place(mouse.1, view.view_h));
    let at = view.screen_to_image(mouse.0, mouse.1);
    let lens = ViewState {
        zoom,
        offset_x: at.0 - (mouse.0 - x) / zoom,
        offset_y: at.1 - (mouse.1 - y) / zoom,
        view_w: side,
        view_h: side,
        ..view.clone()
    };
    (lens, (x, y))
}

/// The rim (white, with a thin dark line outside, to be seen on every image) and, for the round one, nothing outside
/// of it.
fn cut_out(buffer: &mut SharedPixelBuffer<Rgba8Pixel>, scale: f64, square: bool) {
    let side = buffer.width() as usize;
    let r = side as f64 / 2.0;
    for (y, row) in buffer.make_mut_slice().chunks_exact_mut(side).enumerate() {
        for (x, px) in row.iter_mut().enumerate() {
            let (dx, dy) = ((x as f64 + 0.5 - r).abs(), (y as f64 + 0.5 - r).abs());
            // How far inside the edge.
            let inside = r - if square { dx.max(dy) } else { dx.hypot(dy) };
            if inside <= 0.0 {
                *px = Rgba8Pixel { r: 0, g: 0, b: 0, a: 0 };
            } else if inside < scale {
                *px = Rgba8Pixel { r: 0, g: 0, b: 0, a: (inside / scale * 160.0) as u8 };
            } else if inside < 3.0 * scale {
                *px = Rgba8Pixel { r: 255, g: 255, b: 255, a: 255 };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_enlargements_that_help() {
        // A big photo fitted to the window: 1:1 is already a magnifier.
        assert_eq!(factor(1.0, 0.2, 0), 1.0);
        assert_eq!(factor(1.0, 0.2, 1), 2.0);
        assert_eq!(factor(4.0, 0.2, 1), 4.0);
        assert_eq!(factor(2.0, 0.2, -5), 1.0);
        // At 100% the smallest useful one is 2x, however 1:1 is chosen.
        assert_eq!(factor(1.0, 1.0, 0), 2.0);
        // Closer than 4x: twice what the canvas shows.
        assert_eq!(factor(1.0, 8.0, 0), 16.0);
        assert_eq!(factor(1.0, 8.0, 1), 16.0);
    }

    #[test]
    fn point_under_the_mouse_stays() {
        let view = ViewState::new(4000, 3000, 800.0, 600.0);
        for mouse in [(400.0, 300.0), (3.0, 598.0), (799.0, 0.0)] {
            let (lens, place) = lens_view(&view, mouse, 260.0, 2.0);
            assert!(place.0 >= 0.0 && place.1 >= 0.0 && place.0 <= 540.0 && place.1 <= 340.0, "{place:?}");
            let (wanted, got) = (
                view.screen_to_image(mouse.0, mouse.1),
                lens.screen_to_image(mouse.0 - place.0, mouse.1 - place.1),
            );
            assert!((wanted.0 - got.0).abs() < 1e-6 && (wanted.1 - got.1).abs() < 1e-6);
        }
    }

    #[test]
    fn round_glass_has_no_corners() {
        let full = Rgba8Pixel { r: 9, g: 9, b: 9, a: 255 };
        for (square, corner) in [(false, 0), (true, 80)] {
            let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(100, 100);
            buffer.make_mut_slice().fill(full);
            cut_out(&mut buffer, 1.0, square);
            let px = buffer.as_slice();
            assert_eq!(px[0].a, corner);
            assert_eq!(px[50 * 100 + 50], full);
            assert_eq!(px[50 * 100 + 1].r, 255);
        }
    }
}
