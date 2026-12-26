// Straightening a photographed paper in the window (round 3, task 29): four corners on the image, a magnifier while
// one is dragged, the panel under the canvas with a small picture of the result.

use slint::{Rgba8Pixel, SharedPixelBuffer};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Rect, Stroke, Transform};

use super::*;
use crate::edit::document::{
    find_paper, inset, is_usable, output_size, straighten_to, PaperLook, PaperRatio, Quad, Straighten,
    StraightenSettings,
};
use crate::plugins::Answer;

// Order of the buttons in the panel.
const RATIOS: [PaperRatio; 4] =
    [PaperRatio::Auto, PaperRatio::A4Portrait, PaperRatio::A4Landscape, PaperRatio::Free];
const LOOKS: [PaperLook; 3] = [PaperLook::Photo, PaperLook::Color, PaperLook::BlackWhite];

/// How near to a corner the mouse takes hold of it, logical pixels.
const GRAB: f64 = 18.0;
/// Radius of the magnifier, logical pixels.
const LENS: f64 = 80.0;
/// The small picture in the panel, pixels.
const SMALL: (f64, f64) = (320.0, 200.0);

/// While the panel is open.
pub struct StraightenEdit {
    corners: Quad,
    /// The corners and the choices when the panel was opened.
    start: Option<(Quad, StraightenSettings)>,
    /// The corner in the hand, and how far beside it the mouse took hold.
    held: Option<(usize, (f64, f64))>,
    /// Physical pixels per logical pixel.
    scale: f64,
    /// Small copy of the image and its scale, for the picture in the panel.
    small: Option<(image::DynamicImage, f64)>,
    /// The page was flattened while the panel is open: this is the result (taken back by "Cancel").
    flat: Option<Arc<image::DynamicImage>>,
    /// The canvas without the corners, for this view.
    base: Option<(ViewState, SharedPixelBuffer<Rgba8Pixel>)>,
}

pub fn connect(ui: &MainWindow) {
    ui.on_open_straighten(action(ui, open));
    ui.on_straighten_find(action(ui, |ui| {
        with_state(|st| {
            find(ui, st);
            repaint(ui, st);
            show_result(ui, st);
        });
        ui.invoke_focus_canvas();
    }));
    ui.on_straighten_changed(action(ui, |ui| {
        with_state(|st| {
            let settings = &mut st.settings.straighten;
            settings.ratio = RATIOS[ui.get_straighten_ratio().clamp(0, 3) as usize];
            settings.look = LOOKS[ui.get_straighten_look().clamp(0, 2) as usize];
            let side = |text: SharedString| text.trim().replace(',', ".").parse::<f32>().ok();
            if let (Some(w), Some(h)) = (side(ui.get_straighten_free_w()), side(ui.get_straighten_free_h())) {
                if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
                    settings.free = (w, h);
                }
            }
            show_result(ui, st);
        });
    }));
    ui.on_straighten_flatten(action(ui, flatten));
    ui.on_straighten_accepted(action(ui, accept));
    ui.on_straighten_cancelled(action(ui, |ui| {
        close(ui);
        ui.invoke_focus_canvas();
    }));
}

fn open(ui: &MainWindow) {
    // Not while another image is on its way: the corners would then be on that one.
    if panels::again(ui, Panel::Straighten)
        || ui.get_modal()
        || !with_state(|st| st.waiting.is_none() && st.current_image().is_some())
    {
        return;
    }
    tone::settle(ui);
    if ui.get_picker_mode() {
        set_picker(ui, false);
    }
    with_state(|st| {
        let small = small_one(st);
        st.selection = None;
        st.straighten = Some(StraightenEdit {
            corners: inset(1, 1, 0.0),
            start: None,
            held: None,
            scale: place::scale(ui.window()),
            small,
            flat: None,
            base: None,
        });
        find(ui, st);
        let settings = &st.settings.straighten;
        if let Some(edit) = st.straighten.as_mut() {
            edit.start = Some((edit.corners, *settings));
        }
        ui.set_straighten_ratio(RATIOS.iter().position(|r| *r == settings.ratio).unwrap_or(0) as i32);
        ui.set_straighten_look(LOOKS.iter().position(|l| *l == settings.look).unwrap_or(0) as i32);
        ui.set_straighten_free_w(settings.free.0.to_string().into());
        ui.set_straighten_free_h(settings.free.1.to_string().into());
        ui.set_straighten_open(true);
        redraw(ui, st);
        show_result(ui, st);
    });
    ui.invoke_focus_canvas();
}

/// A small copy of the image, and its scale.
fn small_one(st: &AppState) -> Option<(image::DynamicImage, f64)> {
    let (small, img) = small_copy(st, 500.0, 500.0, [255; 4]).zip(st.current_image())?;
    let scale = f64::from(small.width()) / f64::from(img.width());
    Some((image::DynamicImage::ImageRgba8(small), scale))
}

/// "Flatten a bent page": the plugin for images makes a flat one of it; its corners are then those of the image.
fn flatten(ui: &MainWindow) {
    if !ui.get_straighten_open() || ui.get_straighten_busy() {
        return;
    }
    let Some((plugin, place)) = plugins::flattener() else {
        // The model is loaded there.
        ui.invoke_manage_models();
        return;
    };
    let Some(image) = with_state(|st| plugins::shown_image(st)) else { return };
    let given = Some(Arc::clone(&image));
    ui.set_straighten_busy(plugins::start(ui, &plugin, place, given, move |ui, title, result| {
        ui.set_straighten_busy(false);
        let same = ui.get_straighten_open()
            && with_state(|st| {
                st.waiting.is_none() && plugins::shown_image(st).is_some_and(|now| Arc::ptr_eq(&now, &image))
            });
        match result {
            Ok((Answer::Image(answer), used)) if same => {
                let answer = Arc::new(answer);
                edit(ui, |history| history.push(EditOp::Replace(Arc::clone(&answer))));
                with_state(|st| {
                    let small = small_one(st);
                    if let Some(edit) = st.straighten.as_mut() {
                        edit.corners = inset(answer.width(), answer.height(), 0.0);
                        edit.small = small;
                        edit.flat = plugins::shown_image_of(st.edit.as_ref());
                        edit.base = None;
                    }
                    ui.set_straighten_flat(true);
                    redraw(ui, st);
                    show_result(ui, st);
                });
                ui.set_info_note(plugins::done_note(ui, title, used));
            }
            // The panel was closed meanwhile.
            Ok(_) => {}
            Err(problem) => plugins::tell(ui, title, problem),
        }
    }));
}

/// Puts the corners on the paper, or a little inside the image if no paper can be told apart.
fn find(ui: &MainWindow, st: &mut AppState) {
    let Some((found, w, h)) = st.current_image().map(|img| (find_paper(img), img.width(), img.height()))
    else {
        return;
    };
    ui.set_straighten_found(found.is_some());
    if let Some(edit) = st.straighten.as_mut() {
        edit.corners = found.unwrap_or_else(|| inset(w, h, 0.08));
    }
}

fn values(st: &AppState) -> Option<Straighten> {
    let settings = &st.settings.straighten;
    st.straighten.as_ref().map(|edit| Straighten {
        corners: edit.corners,
        aspect: settings.aspect(),
        look: settings.look,
    })
}

/// The small picture in the panel, and whether OK is possible.
fn show_result(ui: &MainWindow, st: &AppState) {
    let (Some(edit), Some(mut s), Some(img)) = (&st.straighten, values(st), st.current_image()) else {
        return;
    };
    let usable = is_usable(&s.corners);
    ui.set_straighten_usable(usable);
    let Some((small, scale)) = edit.small.as_ref().filter(|_| usable) else { return };
    let (w, h) = output_size(&s.corners, s.aspect, img.width(), img.height());
    ui.set_straighten_size(format!("{w} × {h}").into());
    let (w, h) = (f64::from(w), f64::from(h));
    let fit = (SMALL.0 / w).min(SMALL.1 / h).min(1.0);
    s.corners = s.corners.map(|p| (p.0 * scale, p.1 * scale));
    let out = straighten_to(small, &s, (w * fit).round() as u32, (h * fit).round() as u32);
    ui.set_straighten_preview(slint_image(&out.to_rgba8()));
}

/// OK: one step of the undo history.
fn accept(ui: &MainWindow) {
    let Some(s) = with_state(|st| values(st).filter(|s| is_usable(&s.corners))) else { return };
    with_state(|st| st.straighten = None);
    ui.set_straighten_open(false);
    ui.set_straighten_flat(false);
    ui.invoke_focus_canvas();
    // A flattened page that is taken as it is needs nothing more.
    let whole = with_state(|st| {
        st.current_image().is_some_and(|img| s.corners == inset(img.width(), img.height(), 0.0))
    });
    if whole && s.aspect.is_none() && s.look == PaperLook::Photo {
        return with_state(|st| redraw(ui, st));
    }
    edit(ui, |history| history.push(EditOp::Straighten(s)));
}

/// Nothing was changed since the panel was opened.
pub fn untouched(st: &AppState) -> bool {
    st.straighten
        .as_ref()
        .is_some_and(|edit| edit.flat.is_none() && edit.start == Some((edit.corners, st.settings.straighten)))
}

pub fn close(ui: &MainWindow) {
    ui.set_straighten_open(false);
    ui.set_straighten_flat(false);
    if ui.get_straighten_busy() {
        ui.set_straighten_busy(false);
        plugins::cancel();
    }
    let flat = with_state(|st| {
        let flat = st.straighten.take().map(|edit| {
            redraw(ui, st);
            edit.flat
        });
        let now = plugins::shown_image_of(st.edit.as_ref());
        flat.flatten().zip(now).is_some_and(|(flat, now)| Arc::ptr_eq(&flat, &now))
    });
    // It belongs to what was cancelled.
    if flat {
        edit(ui, |history| {
            history.undo();
        });
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Mouse

fn corner_at(st: &AppState, point: (f64, f64)) -> Option<usize> {
    let (edit, view) = (st.straighten.as_ref()?, st.view.as_ref()?);
    let away = |i: usize| {
        let (x, y) = view.image_to_screen(edit.corners[i].0, edit.corners[i].1);
        (x - point.0).hypot(y - point.1)
    };
    (0..4).min_by(|a, b| away(*a).total_cmp(&away(*b))).filter(|i| away(*i) <= GRAB * edit.scale)
}

/// Left button on the canvas: true if it took hold of a corner (otherwise the image is moved).
pub fn pressed(ui: &MainWindow, st: &mut AppState, point: (f64, f64)) -> bool {
    let Some(corner) = corner_at(st, point) else { return false };
    if let (Some(edit), Some(view)) = (st.straighten.as_mut(), st.view.as_ref()) {
        let place = view.screen_to_image(point.0, point.1);
        let at = edit.corners[corner];
        edit.held = Some((corner, (at.0 - place.0, at.1 - place.1)));
    }
    repaint(ui, st);
    true
}

pub fn dragged(ui: &MainWindow, st: &mut AppState, point: (f64, f64)) {
    if let (Some(edit), Some(view)) = (st.straighten.as_mut(), st.view.as_ref()) {
        if let Some((corner, beside)) = edit.held {
            let place = view.screen_to_image(point.0, point.1);
            edit.corners[corner] = (
                (place.0 + beside.0).clamp(0.0, f64::from(view.img_w)),
                (place.1 + beside.1).clamp(0.0, f64::from(view.img_h)),
            );
        }
    }
    repaint(ui, st);
    show_result(ui, st);
}

pub fn released(ui: &MainWindow, st: &mut AppState) {
    if let Some(edit) = st.straighten.as_mut() {
        edit.held = None;
    }
    repaint(ui, st);
}

/// The mouse cursor over the canvas while the panel is open.
pub fn cursor(st: &AppState, point: (f64, f64)) -> Option<i32> {
    st.straighten.as_ref()?;
    Some(if corner_at(st, point).is_some() { CURSOR_MOVE } else { CURSOR_DEFAULT })
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing on the canvas

/// `redraw` made a new picture: kept without the corners.
pub fn keep_base(st: &mut AppState, base: Option<(ViewState, SharedPixelBuffer<Rgba8Pixel>)>) {
    if let Some(edit) = st.straighten.as_mut() {
        edit.base = base;
    }
}

/// Only a corner moved: draws on the kept picture, or everything if the view is another one.
fn repaint(ui: &MainWindow, st: &mut AppState) {
    let (Some(edit), Some(view)) = (&st.straighten, &st.view) else { return };
    let Some(mut buffer) = edit.base.as_ref().filter(|(of, _)| of == view).map(|(_, b)| b.clone()) else {
        redraw(ui, st);
        return;
    };
    preview(ui, st, view, &mut buffer);
    st.pan_buffer = None;
    set_canvas_shift(ui, 0.0, 0.0);
    ui.set_canvas_image(slint::Image::from_rgba8(buffer));
}

/// The corners, and the magnifier while one is dragged.
pub fn preview(ui: &MainWindow, st: &AppState, view: &ViewState, buffer: &mut SharedPixelBuffer<Rgba8Pixel>) {
    let Some(edit) = &st.straighten else { return };
    let usable = is_usable(&edit.corners);
    draw_corners(&edit.corners, usable, view, edit.scale, true, buffer);
    if let (Some((corner, _)), Some(mips)) = (edit.held, st.current_mips()) {
        let bg = ui.get_canvas_background().color();
        let r = (LENS * edit.scale).round();
        let at = edit.corners[corner];
        let zoom = (view.zoom * 4.0).clamp(1.0, 8.0).max(view.zoom);
        let lens = ViewState {
            zoom,
            offset_x: at.0 - r / zoom,
            offset_y: at.1 - r / zoom,
            view_w: 2.0 * r,
            view_h: 2.0 * r,
            ..view.clone()
        };
        let mut picture = render_view(mips, &lens, [bg.red(), bg.green(), bg.blue(), 255], under(st));
        draw_corners(&edit.corners, usable, &lens, edit.scale, false, &mut picture);
        put_lens(&picture, view.image_to_screen(at.0, at.1), edit.scale, buffer);
    }
}

fn paint(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(Color::from_rgba8(r, g, b, a));
    paint
}

/// The four sides; on the canvas also a shade over what will be cut off, and a ring round every corner.
fn draw_corners(
    corners: &Quad,
    usable: bool,
    view: &ViewState,
    scale: f64,
    whole: bool,
    buffer: &mut SharedPixelBuffer<Rgba8Pixel>,
) {
    let (w, h) = (buffer.width(), buffer.height());
    let Some(mut canvas) = PixmapMut::from_bytes(buffer.make_mut_bytes(), w, h) else { return };
    let points = corners.map(|p| {
        let (x, y) = view.image_to_screen(p.0, p.1);
        (x as f32, y as f32)
    });
    let sides = |path: &mut PathBuilder| {
        path.move_to(points[0].0, points[0].1);
        points[1..].iter().for_each(|p| path.line_to(p.0, p.1));
        path.close();
    };
    let line = if usable { paint(30, 144, 255, 255) } else { paint(230, 40, 40, 255) };
    let light = paint(255, 255, 255, 200);
    let scale = scale as f32;
    let place = Transform::identity();
    if whole && usable {
        let mut path = PathBuilder::new();
        if let Some(all) = Rect::from_xywh(0.0, 0.0, w as f32, h as f32) {
            path.push_rect(all);
        }
        sides(&mut path);
        if let Some(path) = path.finish() {
            canvas.fill_path(&path, &paint(0, 0, 0, 90), FillRule::EvenOdd, place, None);
        }
    }
    let mut stroke = |path: PathBuilder, width: f32| {
        let Some(path) = path.finish() else { return };
        for (paint, width) in [(&light, width + 2.0), (&line, width)] {
            let stroke = Stroke { width: width * scale, ..Stroke::default() };
            canvas.stroke_path(&path, paint, &stroke, place, None);
        }
    };
    let mut path = PathBuilder::new();
    sides(&mut path);
    stroke(path, 1.5);
    if whole {
        for p in points {
            let mut ring = PathBuilder::new();
            ring.push_circle(p.0, p.1, 9.0 * scale);
            stroke(ring, 2.5);
        }
    }
}

/// The round magnifier beside the corner, on the side where the middle of the canvas is.
fn put_lens(
    picture: &SharedPixelBuffer<Rgba8Pixel>,
    corner: (f64, f64),
    scale: f64,
    buffer: &mut SharedPixelBuffer<Rgba8Pixel>,
) {
    let (w, h) = (f64::from(buffer.width()), f64::from(buffer.height()));
    let r = f64::from(picture.width()) / 2.0;
    let away = r + 30.0 * scale;
    let side = |at: f64, size: f64| {
        let at = if at < size / 2.0 { at + away } else { at - away };
        at.clamp(r, (size - r).max(r)).round()
    };
    let (cx, cy) = (side(corner.0, w), side(corner.1, h));
    let (stride, size) = (buffer.width() as usize, picture.width() as usize);
    let rows = buffer.height() as usize;
    let out = buffer.make_mut_slice();
    for (y, row) in picture.as_slice().chunks_exact(size).enumerate() {
        for (x, px) in row.iter().enumerate() {
            let (dx, dy) = (x as f64 + 0.5 - r, y as f64 + 0.5 - r);
            let d = dx.hypot(dy);
            let (tx, ty) = (cx as i64 + x as i64 - r as i64, cy as i64 + y as i64 - r as i64);
            if d > r || tx < 0 || ty < 0 || tx as usize >= stride || ty as usize >= rows {
                continue;
            }
            let border = d > r - 2.0 * scale;
            // A cross that leaves the exact place itself free.
            let near = dx.abs().min(dy.abs()) < 0.6 * scale;
            let cross = near && d > 5.0 * scale && d < 16.0 * scale;
            out[ty as usize * stride + tx as usize] = if border || cross {
                let c = if border { 255 } else { 230 };
                Rgba8Pixel {
                    r: c,
                    g: if border { 255 } else { 40 },
                    b: if border { 255 } else { 40 },
                    a: 255,
                }
            } else {
                *px
            };
        }
    }
}
