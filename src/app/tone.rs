// The "Adjust" tab of the sidebar (round 3, task 30): levels, curves and colour correction, live on the canvas. What
// is set there stays undecided until "Apply" (one step of the undo history) or "Discard"; everything else that
// changes the image, and saving, takes it over first. Until then every change can be taken back alone (Ctrl+Z, Ctrl+Y or
// the buttons): only the values are kept, not pictures.

use slint::{Rgba8Pixel, SharedPixelBuffer};
use tiny_skia::{Color, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use super::*;
use crate::edit::tone::{
    apply_tone, auto_contrast, auto_levels, chart, samples, Curve, Levels, Tone, ToneTables, CHANNELS,
};

/// Columns of the histogram.
const BINS: usize = 90;
/// How near to a point of the curve the mouse takes hold of it, logical pixels.
const GRAB: f32 = 11.0;
/// Free margin round the curve, so its end points are not cut off; the same in adjust_tab.slint.
const MARGIN: f32 = 7.0;

#[derive(Default)]
pub struct ToneEdit {
    tone: Tone,
    /// 0 all three, 1 red, 2 green, 3 blue.
    channel: usize,
    /// `tone` ready for pixels; None: nothing set.
    tables: Option<ToneTables>,
    /// "Original" is held down.
    original: bool,
    /// The point of the curve in the hand.
    held: Option<usize>,
    /// Colours of the image, for the charts and the automatic levels.
    samples: Vec<[u8; 3]>,
    /// The image is another one than `samples` were taken from.
    stale: bool,
    steps: Steps,
}

/// The settings before and after the present ones.
#[derive(Default)]
struct Steps {
    past: Vec<Tone>,
    future: Vec<Tone>,
    /// What is being changed: pulling one slider is one step, until it is let go.
    running: Option<Part>,
    /// How many steps of the image's own history were taken back after the last one here.
    deeper: usize,
}

/// What a change is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Slider number ...
    Slider(usize),
    Auto,
    Curve,
}

impl Steps {
    /// The settings were `before` until now.
    fn note(&mut self, before: Tone, part: Part) {
        if self.running != Some(part) {
            self.past.push(before);
        }
        self.running = Some(part);
        self.future.clear();
        self.deeper = 0;
    }

    fn go(&mut self, back: bool, now: &mut Tone) -> bool {
        self.running = None;
        let (from, to) =
            if back { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        let Some(other) = from.pop() else { return false };
        to.push(std::mem::replace(now, other));
        true
    }
}

impl ToneEdit {
    pub fn is_pending(&self) -> bool {
        self.tables.is_some()
    }

    /// For the canvas.
    pub fn shown(&self) -> Option<&ToneTables> {
        self.tables.as_ref().filter(|_| !self.original)
    }

    pub fn image_changed(&mut self) {
        self.stale = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.steps.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.steps.future.is_empty()
    }

    fn update(&mut self) {
        self.tables = (!self.tone.is_identity()).then(|| self.tone.tables());
    }
}

/// Something else is being changed. (The drawing is no hindrance: the tab works on the image below it.)
fn is_blocked(ui: &MainWindow) -> bool {
    ui.get_locked() || ui.get_effect_open()
}

/// `action` for the controls of the tab.
fn when_usable(ui: &MainWindow, f: impl Fn(&MainWindow) + 'static) -> impl Fn() + 'static {
    action(ui, move |ui| {
        if !is_blocked(ui) {
            f(ui);
        }
    })
}

/// True while the tab is on the screen.
fn visible(ui: &MainWindow) -> bool {
    ui.get_show_sidebar() && ui.get_sidebar_tab() == 1
}

/// Runs `f` on the settings and shows the result; `f` says what it changed.
fn change(ui: &MainWindow, f: impl FnOnce(&mut ToneEdit) -> Part) {
    with_state(|st| {
        if st.current_image().is_none() {
            return;
        }
        take_samples(st);
        let before = st.tone.tone.clone();
        let part = f(&mut st.tone);
        if st.tone.tone != before {
            st.tone.steps.note(before, part);
        }
        show_change(ui, st);
    });
}

fn show_change(ui: &MainWindow, st: &mut AppState) {
    st.tone.update();
    redraw(ui, st);
    show(ui, st);
    show_history_buttons(ui, st);
}

/// One change of the tab back or forward. False: there is none.
fn step(ui: &MainWindow, back: bool) -> bool {
    with_state(|st| {
        let edit = &mut st.tone;
        edit.held = None;
        let gone = edit.steps.go(back, &mut edit.tone);
        if gone {
            show_change(ui, st);
        }
        gone
    })
}

/// The "Darker" and "Lighter" buttons and menu items: opens the tab and moves the brightness, one step each.
pub fn brighter(ui: &MainWindow, by: i16) {
    if is_blocked(ui) {
        return;
    }
    if !visible(ui) {
        ui.invoke_open_adjust();
    }
    change(ui, |edit| {
        let brightness = &mut edit.tone.adjust.brightness;
        *brightness = (*brightness + by).clamp(-100, 100);
        edit.steps.running = None;
        Part::Auto
    });
}

/// Ctrl+Z: first the changes of the tab one by one, then the steps of the image.
pub fn undo(ui: &MainWindow) {
    if step(ui, true) {
        return;
    }
    in_history(ui, 1, |history| {
        history.undo();
    });
}

/// Ctrl+Y: the way back.
pub fn redo(ui: &MainWindow) {
    if with_state(|st| st.tone.steps.deeper == 0) && step(ui, false) {
        return;
    }
    in_history(ui, -1, |history| {
        history.redo();
    });
}

/// Undo or redo of the image below a drawing. False: only something not yet applied in the tab went back.
pub fn image_step(ui: &MainWindow, back: bool) -> bool {
    if back && step(ui, true) {
        return false;
    }
    // (A pending change of the tab cuts the way forward.)
    if !back && with_state(|st| st.tone.is_pending()) {
        return false;
    }
    in_history(ui, if back { 1 } else { -1 }, |history| {
        if back {
            history.undo();
        } else {
            history.redo();
        }
    });
    true
}

/// A step of the image's history that leaves the ones of the tab alone.
fn in_history(ui: &MainWindow, way: isize, f: impl FnOnce(&mut History)) {
    let mut steps = with_state(|st| std::mem::take(&mut st.tone.steps));
    edit(ui, f);
    if !steps.future.is_empty() {
        steps.deeper = steps.deeper.saturating_add_signed(way);
    }
    with_state(|st| {
        st.tone.steps = steps;
        show(ui, st);
        show_history_buttons(ui, st);
    });
}

fn take_samples(st: &mut AppState) {
    if st.tone.stale || st.tone.samples.is_empty() {
        st.tone.samples = st.current_image().map(samples).unwrap_or_default();
        st.tone.stale = false;
    }
}

pub fn connect(ui: &MainWindow) {
    ui.on_open_adjust(action(ui, |ui| {
        if is_blocked(ui) {
            return;
        }
        ui.set_sidebar_tab(1);
        if !ui.get_show_sidebar() {
            ui.set_show_sidebar(true);
            with_state(|st| st.settings.show_sidebar = true);
        }
        with_state(|st| {
            st.info_path = None;
            redraw(ui, st);
        });
    }));
    ui.on_sidebar_tab_chosen(action(ui, |ui| {
        // The sidebar is used: it stays. An effect being set ends with its tab.
        with_state(|st| {
            if std::mem::take(&mut st.effect_sidebar) {
                st.settings.show_sidebar = true;
            }
            st.info_path = None;
        });
        if ui.get_effect_open() && ui.get_sidebar_tab() != 2 {
            effects::close(ui);
        }
        with_state(|st| {
            refresh(ui, st);
            redraw(ui, st);
        });
    }));
    ui.on_tone_changed(when_usable(ui, |ui| {
        let gamma = |log: f32| ((10f32.powf(log) * 100.0).round() / 100.0).clamp(0.1, 5.0);
        let (mut black, mut white) =
            (ui.get_tone_black().round().clamp(0.0, 254.0), ui.get_tone_white().round().clamp(1.0, 255.0));
        let mid = gamma(ui.get_tone_mid());
        let adjust = adjustments_of(ui);
        change(ui, |edit| {
            let levels = &mut edit.tone.levels[edit.channel];
            let (a, b) = (&adjust, &edit.tone.adjust);
            let moved = [
                black != f32::from(levels.black),
                white != f32::from(levels.white),
                mid != levels.gamma,
                a.brightness != b.brightness,
                a.contrast != b.contrast,
                a.gamma != b.gamma,
                a.saturation != b.saturation,
                a.hue != b.hue,
                a.red != b.red,
                a.green != b.green,
                a.blue != b.blue,
            ]; // The one that was moved pushes the other along.
            if black >= white {
                if black != f32::from(levels.black) {
                    white = black + 1.0;
                } else {
                    black = white - 1.0;
                }
            }
            *levels = Levels { black: black as u8, white: white as u8, gamma: mid };
            edit.tone.adjust = adjust;
            Part::Slider(moved.iter().position(|moved| *moved).unwrap_or(moved.len()))
        });
    }));
    // The mouse let go of a slider: the next pull is another step.
    ui.on_tone_released(action(ui, |_| with_state(|st| st.tone.steps.running = None)));
    ui.on_tone_undo(when_usable(ui, |ui| {
        step(ui, true);
    }));
    ui.on_tone_redo(when_usable(ui, |ui| {
        step(ui, false);
    }));
    let weak = ui.as_weak();
    ui.on_tone_channel_chosen(move |channel| {
        let Some(ui) = weak.upgrade() else { return };
        with_state(|st| {
            st.tone.channel = channel.clamp(0, CHANNELS as i32 - 1) as usize;
            st.tone.held = None;
            st.tone.steps.running = None;
            show(&ui, st);
        });
    });
    let weak = ui.as_weak();
    ui.on_tone_auto(move |per_channel| {
        let Some(ui) = weak.upgrade() else { return };
        if is_saving() || is_blocked(&ui) {
            return;
        }
        let mut same = false;
        change(&ui, |edit| {
            let levels = if per_channel { auto_levels(&edit.samples) } else { auto_contrast(&edit.samples) };
            same = levels == [Levels::default(); CHANNELS];
            edit.tone.levels = levels;
            edit.steps.running = None;
            Part::Auto
        });
        if same {
            ui.set_info_note(tr(&ui).invoke_nothing_to_stretch());
        }
    });
    let weak = ui.as_weak();
    ui.on_tone_brighter(move |by| {
        let Some(ui) = weak.upgrade() else { return };
        if !is_saving() {
            brighter(&ui, by.clamp(-100, 100) as i16);
        }
    });
    ui.on_tone_apply(when_usable(ui, settle));
    ui.on_tone_discard(when_usable(ui, |ui| {
        with_state(|st| {
            reset(ui, st);
            redraw(ui, st);
            show_history_buttons(ui, st);
        });
    }));
    let weak = ui.as_weak();
    ui.on_tone_original(move |held| {
        let Some(ui) = weak.upgrade() else { return };
        with_state(|st| {
            st.tone.original = held;
            redraw(&ui, st);
        });
    });
    // The curve: places are parts of its box, (0, 0) bottom left.
    let reach = |ui: &MainWindow| GRAB / (ui.get_curve_side() - 2.0 * MARGIN).max(1.0);
    for (on, step) in [
        (MainWindow::on_curve_pressed as fn(&MainWindow, _), 0),
        (MainWindow::on_curve_dragged, 1),
        (MainWindow::on_curve_removed, 2),
    ] {
        let weak = ui.as_weak();
        let f: Box<dyn Fn(f32, f32)> = Box::new(move |x, y| {
            let Some(ui) = weak.upgrade() else { return };
            if is_saving() || is_blocked(&ui) {
                return;
            }
            let near = reach(&ui);
            change(&ui, |edit| {
                let curve = &mut edit.tone.curves[edit.channel];
                match (step, edit.held) {
                    (0, _) => edit.held = curve.press((x, y), near),
                    (1, Some(held)) => curve.drag(held, (x, y)),
                    (2, _) => {
                        curve.remove((x, y), near);
                        edit.held = None;
                    }
                    _ => {}
                }
                Part::Curve
            });
        });
        on(ui, f);
    }
    let weak = ui.as_weak();
    ui.on_curve_released(move || {
        if weak.upgrade().is_some() {
            with_state(|st| {
                st.tone.held = None;
                st.tone.steps.running = None;
            });
        }
    });
    ui.on_curve_reset(when_usable(ui, |ui| {
        change(ui, |edit| {
            edit.tone.curves[edit.channel] = Curve::default();
            edit.steps.running = None;
            Part::Curve
        });
        with_state(|st| st.tone.steps.running = None);
    }));
}

/// The colour correction values of the sliders (gamma rounded like it is shown).
fn adjustments_of(ui: &MainWindow) -> Adjustments {
    slider_values(
        [ui.get_adj_brightness(), ui.get_adj_contrast(), ui.get_adj_saturation(), ui.get_adj_hue()],
        ui.get_adj_gamma_log(),
        [ui.get_adj_red(), ui.get_adj_green(), ui.get_adj_blue()],
    )
}

/// `light`: brightness, contrast, saturation, hue.
pub fn slider_values(light: [f32; 4], gamma_log: f32, [red, green, blue]: [f32; 3]) -> Adjustments {
    let int = |v: f32| v.round().clamp(-100.0, 100.0) as i16;
    let gamma = (10f32.powf(gamma_log) * 100.0).round() / 100.0;
    Adjustments {
        brightness: int(light[0]),
        contrast: int(light[1]),
        gamma: gamma.clamp(0.1, 5.0),
        saturation: int(light[2]),
        hue: light[3].round().clamp(-180.0, 180.0) as i16,
        red: int(red),
        green: int(green),
        blue: int(blue),
    }
}

/// Everything back to the start, without drawing the canvas.
pub fn reset(ui: &MainWindow, st: &mut AppState) {
    st.tone.tone = Tone::default();
    st.tone.tables = None;
    st.tone.held = None;
    st.tone.original = false;
    st.tone.steps = Steps::default();
    show(ui, st);
}

/// The undecided settings, for the undo history; the tab starts again.
pub fn take(ui: &MainWindow, st: &mut AppState) -> Option<Tone> {
    let tone = st.tone.is_pending().then(|| st.tone.tone.clone());
    reset(ui, st);
    tone
}

/// "Apply", and before everything that works on the finished image: the settings become one step.
pub fn settle(ui: &MainWindow) {
    if with_state(|st| !st.tone.is_pending()) {
        return;
    }
    let selection = with_state(|st| st.selection);
    edit(ui, |_| {});
    with_state(|st| {
        st.selection = selection;
        update_overlay(ui, st);
    });
    draw::image_changed(ui);
}

/// The image as it is shown, with the undecided settings.
pub fn finished_image(st: &AppState) -> Option<image::DynamicImage> {
    let image = st.current_image()?;
    Some(if st.tone.is_pending() { apply_tone(image, &st.tone.tone) } else { image.clone() })
}

/// The tab came up, or shows another image.
pub fn refresh(ui: &MainWindow, st: &mut AppState) {
    if visible(ui) {
        take_samples(st);
        show(ui, st);
    }
}

/// `redraw` calls this: the charts of another image.
pub fn refresh_if_stale(ui: &MainWindow, st: &mut AppState) {
    if st.tone.stale && visible(ui) {
        refresh(ui, st);
    }
}

/// Fills the tab from the settings.
fn show(ui: &MainWindow, st: &AppState) {
    let edit = &st.tone;
    let levels = edit.tone.levels[edit.channel];
    let a = &edit.tone.adjust;
    ui.set_tone_pending(edit.is_pending());
    ui.set_tone_can_undo(edit.can_undo());
    ui.set_tone_can_redo(edit.can_redo() && edit.steps.deeper == 0);
    ui.set_tone_channel(edit.channel as i32);
    ui.set_tone_black(f32::from(levels.black));
    ui.set_tone_white(f32::from(levels.white));
    ui.set_tone_mid(levels.gamma.log10());
    ui.set_adj_brightness(f32::from(a.brightness));
    ui.set_adj_contrast(f32::from(a.contrast));
    ui.set_adj_gamma_log(a.gamma.log10());
    ui.set_adj_saturation(f32::from(a.saturation));
    ui.set_adj_hue(f32::from(a.hue));
    ui.set_adj_red(f32::from(a.red));
    ui.set_adj_green(f32::from(a.green));
    ui.set_adj_blue(f32::from(a.blue));
    if !visible(ui) {
        return;
    }
    let model = |values: Vec<f32>| ModelRc::new(VecModel::from(values));
    let before =
        if edit.samples.is_empty() { Vec::new() } else { chart(&edit.samples, edit.channel, None, BINS) };
    let after = match &edit.tables {
        Some(tables) if !edit.samples.is_empty() => chart(&edit.samples, edit.channel, Some(tables), BINS),
        _ => Vec::new(),
    };
    ui.set_tone_before(model(before));
    ui.set_tone_after(model(after));
    let curve = &edit.tone.curves[edit.channel];
    ui.set_curve_straight(curve.is_straight());
    let side = (ui.get_curve_side() * (place::scale(ui.window()) as f32)).round().clamp(16.0, 4000.0) as u32;
    let dark = is_dark(ui.get_canvas_background().color());
    ui.set_curve_picture(slint::Image::from_rgba8(curve_picture(
        curve,
        edit.channel,
        side,
        place::scale(ui.window()) as f32,
        dark,
    )));
}

/// Grid, diagonal, line and points of the curve on a transparent ground.
fn curve_picture(
    curve: &Curve,
    channel: usize,
    side: u32,
    scale: f32,
    dark: bool,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    buffer.make_mut_bytes().fill(0);
    let Some(mut canvas) = PixmapMut::from_bytes(buffer.make_mut_bytes(), side, side) else { return buffer };
    let margin = MARGIN * scale;
    let size = side as f32 - 2.0 * margin;
    let place = |p: (f32, f32)| (margin + p.0 * size, margin + (1.0 - p.1) * size);
    let color = |c: [u8; 4]| {
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
        paint
    };
    let mut line = |points: &[(f32, f32)], paint: &Paint, width: f32| {
        let mut path = PathBuilder::new();
        for (i, p) in points.iter().map(|p| place(*p)).enumerate() {
            if i == 0 {
                path.move_to(p.0, p.1);
            } else {
                path.line_to(p.0, p.1);
            }
        }
        if let Some(path) = path.finish() {
            let stroke = Stroke { width: width * scale, ..Stroke::default() };
            canvas.stroke_path(&path, paint, &stroke, Transform::identity(), None);
        }
    };
    let grid = color([128, 128, 128, 90]);
    for at in [0.0, 0.25, 0.5, 0.75, 1.0] {
        line(&[(at, 0.0), (at, 1.0)], &grid, 1.0);
        line(&[(0.0, at), (1.0, at)], &grid, 1.0);
    }
    line(&[(0.0, 0.0), (1.0, 1.0)], &grid, 1.0);
    let ink = color(match (channel, dark) {
        (1, _) => [226, 60, 60, 255],
        (2, _) => [40, 165, 70, 255],
        (3, _) => [60, 120, 235, 255],
        (_, true) => [235, 235, 235, 255],
        (_, false) => [40, 40, 40, 255],
    });
    let count = side.max(2) as usize;
    let values = curve.values(count);
    let points: Vec<(f32, f32)> =
        values.iter().enumerate().map(|(i, v)| (i as f32 / (count - 1) as f32, *v)).collect();
    line(&points, &ink, 2.0);
    for p in curve.points() {
        let (x, y) = place(*p);
        if let Some(dot) = PathBuilder::from_circle(x, y, 4.5 * scale) {
            canvas.fill_path(&dot, &ink, tiny_skia::FillRule::Winding, Transform::identity(), None);
        }
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bright(brightness: i16) -> Tone {
        Tone { adjust: Adjustments { brightness, ..Adjustments::default() }, ..Tone::default() }
    }

    #[test]
    fn one_pull_is_one_step() {
        let (mut steps, mut now) = (Steps::default(), Tone::default());
        let set = |steps: &mut Steps, now: &mut Tone, value, part| {
            steps.note(std::mem::replace(now, bright(value)), part);
        };
        for value in [5, 10, 20] {
            set(&mut steps, &mut now, value, Part::Slider(3));
        }
        // Let go, and pulled once more.
        steps.running = None;
        set(&mut steps, &mut now, 30, Part::Slider(3));
        set(&mut steps, &mut now, 40, Part::Auto);
        let mut seen = Vec::new();
        while steps.go(true, &mut now) {
            seen.push(now.adjust.brightness);
        }
        assert_eq!(seen, [30, 20, 0]);
        assert!(steps.go(false, &mut now) && steps.go(false, &mut now));
        assert_eq!(now, bright(30));
        // Something new: the way forward is gone.
        set(&mut steps, &mut now, 1, Part::Curve);
        assert!(!steps.go(false, &mut now));
    }
}
