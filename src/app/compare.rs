// Two images side by side, or in turn at the same place (round 3, task 32). Left the current image, right the next
// one; each side pages on its own, zoom and place are common unless switched off.
//
// The pictures come from the prefetcher like everywhere else; what it delivers is taken over in `arrived`.

use slint::Model;

use super::*;
use crate::view::Differences;
use crate::CompareSide;

struct Side {
    path: PathBuf,
    /// Asked for and not there yet; until then the old image stays.
    pending: Option<PathBuf>,
    prepared: Option<Arc<Prepared>>,
    view: Option<ViewState>,
    /// Follows the size of the window as a whole.
    fitted: bool,
    /// Why there is no image.
    error: SharedString,
    /// Exposure, ISO, ... of the photo.
    camera: Vec<InfoLine>,
}

impl Side {
    /// Its image is not on the screen any more.
    fn forget_full(&self) {
        if let Some(prepared) = &self.prepared {
            prepared.mips.forget_full();
        }
    }

    fn new(path: PathBuf) -> Side {
        Side {
            pending: Some(path.clone()),
            path,
            prepared: None,
            view: None,
            fitted: true,
            error: SharedString::new(),
            camera: Vec::new(),
        }
    }

    /// The file this side is about: the one on its way, or the shown one.
    fn target(&self) -> &Path {
        self.pending.as_deref().unwrap_or(&self.path)
    }
}

pub struct Compare {
    sides: [Side; 2],
    /// The side of the keys; in turn: the one to be seen.
    active: usize,
    linked: bool,
    single: bool,
    /// What differs is painted red.
    marking: bool,
    /// Between the two pictures that are there now; made when it is needed.
    differences: Option<Differences>,
}

pub fn connect(ui: &MainWindow) {
    ui.on_open_compare(when_free(ui, |ui| guarded(ui, AfterAsk::Compare)));
    ui.on_compare_closed(action(ui, |ui| {
        close(ui);
        ui.invoke_focus_canvas();
    }));
    ui.on_compare_resized(on_compare(ui, draw));
    ui.on_compare_fit(on_compare(ui, |ui, st| change(ui, st, None, true, ViewState::fit_window)));
    ui.on_compare_actual_size(on_compare(ui, |ui, st| change(ui, st, None, false, ViewState::actual_size)));
    ui.on_compare_switched(on_compare(ui, |ui, st| {
        if let Some(compare) = st.compare.as_mut() {
            compare.active = 1 - compare.active;
        }
        draw(ui, st);
    }));
    ui.on_compare_link_toggled(on_compare(ui, |ui, st| {
        let linked = st.compare.as_mut().map(|compare| {
            compare.linked = !compare.linked;
            compare.linked
        });
        // Together again: the other side comes to the place of this one.
        if linked == Some(true) {
            change(ui, st, None, false, |_| {});
        }
        draw(ui, st);
    }));
    ui.on_compare_marking_toggled(on_compare(ui, |ui, st| {
        if let Some(compare) = st.compare.as_mut() {
            compare.marking = !compare.marking;
        }
        draw(ui, st);
    }));
    ui.on_compare_tolerance_changed(on_compare(ui, draw));
    let weak = ui.as_weak();
    ui.on_compare_mode_chosen(move |single| {
        let Some(ui) = weak.upgrade() else { return };
        // First the property: the size of the pictures depends on it.
        ui.set_compare_single(single);
        with_state(|st| {
            if let Some(compare) = st.compare.as_mut() {
                compare.single = single;
            }
            draw(&ui, st);
        });
    });
    let weak = ui.as_weak();
    ui.on_compare_pressed(move |side| {
        if let Some(ui) = weak.upgrade() {
            with_state(|st| activate(&ui, st, index(side)));
        }
    });
    let weak = ui.as_weak();
    ui.on_compare_dragged(move |side, dx, dy| {
        let Some(ui) = weak.upgrade() else { return };
        let (dx, dy) = to_physical(&ui, dx, dy);
        with_state(|st| change(&ui, st, Some(index(side)), false, |view| view.pan_by(dx, dy)));
    });
    let weak = ui.as_weak();
    ui.on_compare_wheel(move |side, delta, ctrl, x, y| {
        let Some(ui) = weak.upgrade() else { return };
        let steps =
            with_state(|st| wheel_steps(&mut st.wheel_sum, &mut st.wheel_time, delta, Instant::now()));
        if steps == 0 {
            return;
        }
        if ctrl != with_state(|st| st.settings.wheel_zooms) {
            let (px, py) = to_physical(&ui, x, y);
            with_state(|st| {
                change(&ui, st, Some(index(side)), false, |view| {
                    view.zoom_fine(px, py, steps * zoom_steps_per_notch(view))
                })
            });
        } else {
            navigate(&ui, Some(index(side)), steps < 0);
        }
    });
    let weak = ui.as_weak();
    ui.on_compare_zoom(move |steps| {
        let Some(ui) = weak.upgrade() else { return };
        with_state(|st| {
            change(&ui, st, None, false, |view| view.zoom_step(view.view_w / 2.0, view.view_h / 2.0, steps))
        });
    });
    let weak = ui.as_weak();
    ui.on_compare_navigate(move |side, delta| {
        if let Some(ui) = weak.upgrade() {
            navigate(&ui, usize::try_from(side).ok().map(|side| side.min(1)), delta > 0);
        }
    });
    let weak = ui.as_weak();
    ui.on_compare_trash(move |side| {
        if let Some(ui) = weak.upgrade() {
            trash(&ui, usize::try_from(side).ok().map(|side| side.min(1)));
        }
    });
}

fn index(side: i32) -> usize {
    side.clamp(0, 1) as usize
}

/// A callback that only needs the state.
fn on_compare(ui: &MainWindow, f: impl Fn(&MainWindow, &mut AppState) + 'static) -> impl Fn() + 'static {
    let weak = ui.as_weak();
    move || {
        if let Some(ui) = weak.upgrade() {
            with_state(|st| f(&ui, st));
        }
    }
}

/// The current image and the next one of the folder (at the end: the one before).
pub fn open(ui: &MainWindow) {
    let pair = with_state(|st| {
        if st.waiting.is_some() {
            return None;
        }
        // (Not a PDF.)
        st.shown.as_ref()?;
        let left = current_file(st)?;
        let folder = st.folder.as_ref()?;
        let right =
            folder.beside(&left, true, false, None).or_else(|| folder.beside(&left, false, false, None));
        Some((left, right))
    });
    let Some((left, right)) = pair else { return };
    let Some(right) = right else {
        ui.set_info_note(tr(ui).invoke_nothing_to_compare());
        return;
    };
    if ui.get_picker_mode() {
        set_picker(ui, false);
    }
    ui.set_compare_single(false);
    ui.set_compare_open(true);
    with_state(|st| {
        st.compare = Some(Compare {
            sides: [Side::new(left), Side::new(right)],
            active: 1,
            linked: true,
            single: false,
            marking: false,
            differences: None,
        });
        fetch(ui, st);
        fit_window_to_image(ui, st);
        draw(ui, st);
    });
    ui.invoke_focus_canvas();
}

/// Back to one image: the left one.
pub fn close(ui: &MainWindow) {
    let Some(compare) = with_state(|st| st.compare.take()) else { return };
    ui.set_compare_open(false);
    ui.set_compare_sides(ModelRc::default());
    compare.sides.iter().for_each(Side::forget_full);
    let left = compare.sides[0].target().to_path_buf();
    if with_state(|st| st.folder.as_mut().is_some_and(|folder| folder.select(&left))) {
        show_path(ui, left);
    }
}

/// The size of the window's content: both images beside each other.
pub fn size(st: &AppState) -> Option<(f64, f64)> {
    st.compare.as_ref()?;
    st.current_image().map(|image| (f64::from(image.width()) * 2.0, f64::from(image.height())))
}

/// Takes the pictures that are there, asks for the others and for the neighbours of both sides.
fn fetch(ui: &MainWindow, st: &mut AppState) {
    let (Some(compare), Some(folder)) = (&st.compare, &st.folder) else { return };
    let mut wanted: Vec<PathBuf> = compare.sides.iter().map(|side| side.target().to_path_buf()).collect();
    for i in [1, 0] {
        for forward in [true, false] {
            let skip = Some(compare.sides[1 - i].target());
            wanted.extend(folder.beside(compare.sides[i].target(), forward, st.settings.wrap_around, skip));
        }
    }
    st.prefetch.set_wanted(&wanted);
    for (i, path) in wanted.into_iter().enumerate() {
        let priority = if i < 2 { Priority::Now } else { Priority::Soon };
        match (i < 2).then(|| st.prefetch.get(&path)).flatten() {
            Some(prepared) => take_over(ui, st, &path, Ok(prepared)),
            None => st.prefetch.request(path, priority),
        }
    }
}

/// The prefetcher has something: true if a side was waiting for it.
pub fn arrived(ui: &MainWindow, st: &mut AppState, path: &Path, error: Option<&LoadError>) -> bool {
    let waits = |side: &Side| side.pending.as_deref() == Some(path);
    if !st.compare.as_ref().is_some_and(|compare| compare.sides.iter().any(waits)) {
        return false;
    }
    let result = match error {
        Some(err) => {
            let t = tr(ui);
            Err(t.invoke_load_failed(file_name(path).into(), error_text(&t, err)))
        }
        None => match st.prefetch.get(path) {
            Some(prepared) => Ok(prepared),
            // Changed again in this moment: once more.
            None => {
                st.prefetch.request(path.to_path_buf(), Priority::Now);
                return true;
            }
        },
    };
    take_over(ui, st, path, result);
    draw(ui, st);
    true
}

fn take_over(ui: &MainWindow, st: &mut AppState, path: &Path, result: Result<Arc<Prepared>, SharedString>) {
    let (w, h) = pane_size(ui);
    let Some(compare) = st.compare.as_mut() else { return };
    for i in 0..2 {
        if compare.sides[i].pending.as_deref() != Some(path) {
            continue;
        }
        let other = (compare.linked).then(|| compare.sides[1 - i].view.clone()).flatten();
        let side = &mut compare.sides[i];
        side.pending = None;
        side.path = path.to_path_buf();
        side.camera = crate::info::camera_info(path);
        compare.differences = None;
        match &result {
            Ok(prepared) => {
                let img = &prepared.loaded.image;
                let (img_w, img_h) = (img.width(), img.height());
                let same = side.view.take().filter(|view| (view.img_w, view.img_h) == (img_w, img_h));
                let mut view = ViewState::new(img_w, img_h, w, h);
                match (other, same) {
                    (Some(other), _) => follow(&other, &mut view),
                    (None, Some(same)) => view = same,
                    (None, None) => side.fitted = true,
                }
                side.view = Some(view);
                side.forget_full();
                side.prepared = Some(Arc::clone(prepared));
                side.error = SharedString::new();
            }
            Err(message) => {
                side.view = None;
                side.forget_full();
                side.prepared = None;
                side.error = message.clone();
            }
        }
    }
}

/// Physical pixels of one picture.
fn pane_size(ui: &MainWindow) -> (f64, f64) {
    let scale = place::scale(ui.window());
    let px = |length: f32| (f64::from(length) * scale).floor().max(1.0);
    (px(ui.get_compare_pane_width()), px(ui.get_compare_pane_height()))
}

/// The zoom that makes the whole image fill the area.
fn whole(view: &ViewState) -> f64 {
    (view.view_w / f64::from(view.img_w)).min(view.view_h / f64::from(view.img_h))
}

/// Puts `to` at the same relative place of its image as `from`, equally large on the screen in relation to the whole
/// image (so a small and a large copy of one photo cover each other).
fn follow(from: &ViewState, to: &mut ViewState) {
    let middle = from.screen_to_image(from.view_w / 2.0, from.view_h / 2.0);
    let (rx, ry) = (middle.0 / f64::from(from.img_w), middle.1 / f64::from(from.img_h));
    let zoom = from.zoom * whole(to) / whole(from);
    to.zoom = zoom.clamp(crate::view::MIN_ZOOM, crate::view::MAX_ZOOM);
    to.offset_x = rx * f64::from(to.img_w) - to.view_w / 2.0 / to.zoom;
    to.offset_y = ry * f64::from(to.img_h) - to.view_h / 2.0 / to.zoom;
    to.clamp();
}

/// Changes the view of a side (None: the active one), and of the other one with it.
fn change(
    ui: &MainWindow,
    st: &mut AppState,
    side: Option<usize>,
    fitted: bool,
    f: impl FnOnce(&mut ViewState),
) {
    let Some(compare) = st.compare.as_mut() else { return };
    let i = side.unwrap_or(compare.active);
    let Some(view) = compare.sides[i].view.as_mut() else { return };
    f(view);
    let view = view.clone();
    compare.sides[i].fitted = fitted;
    if compare.linked {
        let other = &mut compare.sides[1 - i];
        other.fitted = fitted;
        if let Some(to) = other.view.as_mut() {
            follow(&view, to);
        }
    }
    draw(ui, st);
}

fn activate(ui: &MainWindow, st: &mut AppState, side: usize) {
    if let Some(compare) = st.compare.as_mut().filter(|compare| compare.active != side) {
        compare.active = side;
        draw(ui, st);
    }
}

/// The next / previous image on one side; the image of the other side is left out.
fn navigate(ui: &MainWindow, side: Option<usize>, forward: bool) {
    with_state(|st| {
        let wrap = st.settings.wrap_around;
        let (Some(compare), Some(folder)) = (st.compare.as_mut(), st.folder.as_ref()) else { return };
        let i = side.unwrap_or(compare.active);
        compare.active = i;
        // One after the other: what was asked for comes first.
        if compare.sides[i].pending.is_none() {
            let skip = Some(compare.sides[1 - i].target());
            if let Some(next) = folder.beside(&compare.sides[i].path, forward, wrap, skip) {
                compare.sides[i].pending = Some(next);
                fetch(ui, st);
            }
        }
        draw(ui, st);
    });
}

/// To the trash, like Delete elsewhere; the next image comes to its place. Without another one the comparison ends.
fn trash(ui: &MainWindow, side: Option<usize>) {
    let file = with_state(|st| {
        let compare = st.compare.as_ref()?;
        let side = &compare.sides[side.unwrap_or(compare.active)];
        (side.pending.is_none() && side.path.is_file()).then(|| side.path.clone())
    });
    let Some(path) = file else { return };
    if let Err(err) = with_state(|st| st.platform.trash(&path)) {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
        return;
    }
    ui.set_info_note(tr(ui).invoke_trashed(file_name(&path).into()));
    let goes_on = with_state(|st| {
        let (Some(compare), Some(folder)) = (st.compare.as_mut(), st.folder.as_mut()) else { return true };
        let Some(i) = compare.sides.iter().position(|side| side.path == path) else { return true };
        let skip = compare.sides[1 - i].target().to_path_buf();
        let next = folder
            .beside(&path, true, false, Some(&skip))
            .or_else(|| folder.beside(&path, false, false, Some(&skip)));
        folder.remove(&path);
        match next {
            Some(next) => {
                compare.sides[i].pending = Some(next);
                fetch(ui, st);
                draw(ui, st);
                true
            }
            None => {
                // Only the other one is left: it is what remains on the screen.
                compare.sides.swap(0, 1 - i);
                false
            }
        }
    });
    if !goes_on {
        close(ui);
        ui.invoke_focus_canvas();
    }
}

/// What differs between the two photos, for each side: "Exposure time: 1/250 s | ISO: 400".
fn differences(ui: &MainWindow, sides: &[Side; 2]) -> [String; 2] {
    let t = tr(ui);
    [0, 1].map(|i| {
        let other = &sides[1 - i].camera;
        let text = |line: &InfoLine| format!("{}: {}", t.invoke_info_label(line.key.into()), line.value);
        sides[i]
            .camera
            .iter()
            .filter(|line| !other.contains(line))
            .map(text)
            .collect::<Vec<_>>()
            .join(SEPARATOR)
    })
}

fn percent(share: f64) -> String {
    match share * 100.0 {
        0.0 => "0".into(),
        few if few < 0.1 => "< 0.1".into(),
        many => format!("{many:.1}"),
    }
}

/// Draws both sides (in turn: the one to be seen) and their texts.
pub fn draw(ui: &MainWindow, st: &mut AppState) {
    let (w, h) = pane_size(ui);
    let around = ui.get_canvas_background().color();
    let Some(mut compare) = st.compare.take() else { return };
    fit_to_pane(&mut compare, w, h);
    let old = ui.get_compare_sides();
    let different = differences(ui, &compare.sides);
    if let (true, None, [Some(a), Some(b)]) =
        (compare.marking, &compare.differences, [&compare.sides[0].prepared, &compare.sides[1].prepared])
    {
        compare.differences = Some(if a.loaded.colours == b.loaded.colours {
            Differences::between(&a.loaded.image, &b.loaded.image)
        } else {
            // The numbers mean different colours: compared is what is seen.
            Differences::between(&a.loaded.seen(), &b.loaded.seen())
        });
    }
    let marks = compare.differences.as_ref().filter(|_| compare.marking);
    let tolerance = (ui.get_compare_tolerance() * 2.55).round().clamp(0.0, 254.0) as u8;
    ui.set_compare_marking(compare.marking);
    ui.set_compare_share(marks.map(|marks| percent(marks.share(tolerance))).unwrap_or_default().into());
    let rows: Vec<CompareSide> = compare
        .sides
        .iter()
        .zip(different)
        .enumerate()
        .map(|(i, (side, different))| {
            let seen = !compare.single || i == compare.active;
            let picture = match (&side.prepared, side.view.as_ref()) {
                (Some(prepared), Some(view)) if seen => {
                    let mut picture = render_prepared(st, prepared, view, around);
                    if let Some(marks) = marks {
                        marks.mark(tolerance, view, &mut picture);
                    }
                    slint::Image::from_rgba8(picture)
                }
                (Some(_), _) => old.row_data(i).map(|row| row.picture).unwrap_or_default(),
                _ => slint::Image::default(),
            };
            let details = side.prepared.as_ref().map(|prepared| {
                let img = &prepared.loaded;
                let place =
                    st.folder.as_ref().and_then(|f| Some(format!("{}/{}", f.place(&side.path)?, f.len())));
                let size = format!("{} × {}", img.image.width(), img.image.height());
                let texts = [human_size(img.file_size), size, format_time(img.modified)];
                place.into_iter().chain(texts).collect::<Vec<_>>().join(SEPARATOR)
            });
            let message = match &side.pending {
                Some(path) if side.prepared.is_none() => tr(ui).invoke_loading(file_name(path).into()),
                _ => side.error.clone(),
            };
            CompareSide {
                picture,
                name: file_name(&side.path).into(),
                details: details.unwrap_or_default().into(),
                different: different.into(),
                message,
            }
        })
        .collect();
    let zooms: Vec<String> = compare
        .sides
        .iter()
        .filter_map(|side| side.view.as_ref())
        .map(|view| zoom_label(view.zoom))
        .collect();
    let zoom = match (compare.single, zooms.get(compare.active)) {
        (true, Some(zoom)) => zoom.clone(),
        _ => zooms.join(" / "),
    };
    ui.set_compare_zoom_text(zoom.into());
    ui.set_compare_active(compare.active as i32);
    ui.set_compare_linked(compare.linked);
    // The rows are kept: new ones would be new elements, and a running drag of the mouse would end.
    if old.row_count() == rows.len() {
        rows.into_iter().enumerate().for_each(|(i, row)| old.set_row_data(i, row));
    } else {
        ui.set_compare_sides(ModelRc::new(VecModel::from(rows)));
    }
    st.compare = Some(compare);
}

/// The views for a new size of the window.
fn fit_to_pane(compare: &mut Compare, w: f64, h: f64) {
    let mut resized = false;
    for side in &mut compare.sides {
        if let Some(view) = side.view.as_mut().filter(|view| (view.view_w, view.view_h) != (w, h)) {
            view.resize_view(w, h);
            if side.fitted {
                view.fit_window();
            }
            resized = true;
        }
    }
    if resized && compare.linked {
        if let Some(from) = compare.sides[compare.active].view.clone() {
            if let Some(to) = compare.sides[1 - compare.active].view.as_mut() {
                follow(&from, to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The part of the image that is seen, 0..1 of its width and height.
    fn seen(view: &ViewState) -> [f64; 4] {
        let (a, b) = (view.screen_to_image(0.0, 0.0), view.screen_to_image(view.view_w, view.view_h));
        let (w, h) = (f64::from(view.img_w), f64::from(view.img_h));
        [a.0 / w, a.1 / h, b.0 / w, b.1 / h]
    }

    #[test]
    fn same_relative_place_for_other_size() {
        let mut large = ViewState::new(6000, 4000, 700.0, 500.0);
        let mut small = ViewState::new(1500, 1000, 700.0, 500.0);
        large.zoom_at(600.0, 100.0, 1.0);
        follow(&large, &mut small);
        assert_eq!(small.zoom, 4.0);
        for (a, b) in seen(&large).into_iter().zip(seen(&small)) {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
        // And back again without drifting.
        let before = large.clone();
        follow(&small, &mut large);
        assert!((before.offset_x - large.offset_x).abs() < 1e-6 && before.zoom == large.zoom);
    }

    #[test]
    fn portrait_beside_landscape_is_whole_too() {
        let landscape = ViewState::new(6000, 4000, 700.0, 500.0);
        let mut portrait = ViewState::new(4000, 6000, 700.0, 500.0);
        portrait.zoom_at(10.0, 10.0, 3.0);
        follow(&landscape, &mut portrait);
        let mut fitted = portrait.clone();
        fitted.fit_window();
        assert!((portrait.zoom - fitted.zoom).abs() < 1e-9);
    }
}
