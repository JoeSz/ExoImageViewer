// Drawing on the image in the window (round 3, task 28): the panel under the canvas, the mouse and the keys. The
// elements stay movable until OK, then the whole drawing is one step of the undo history.

use slint::{Rgba8Pixel, SharedPixelBuffer};
use tiny_skia::{PixmapMut, PixmapRef};

use super::*;
use crate::edit::{
    draw_items, draw_selection, fill_area, Board, Change, DrawSettings, Item, Picture, Tool, ToolStyle,
    Under as Hovered,
};

/// The drawing while the panel is open.
pub struct DrawEdit {
    board: Board,
    /// Image pixels per step of the thickness slider: on a big photo a "4" is as thick as on a screenshot.
    unit: f32,
    /// Physical pixels per logical pixel.
    scale: f64,
    /// The canvas without the drawing, for this view: only the elements are drawn again while the mouse moves.
    base: Option<(ViewState, SharedPixelBuffer<Rgba8Pixel>)>,
    /// The same with the elements that lie below the one being changed: a drawing with many elements stays fast.
    settled: Option<(Vec<Item>, SharedPixelBuffer<Rgba8Pixel>)>,
    /// The canvas without the image for the view of `base`: seen where something is erased.
    behind: Option<SharedPixelBuffer<Rgba8Pixel>>,
    /// This filled area got another tolerance and has to be looked for again.
    refill: Option<usize>,
}

thread_local! {
    /// Looking for the area takes a moment on a large photo: only when the slider rests.
    static REFILL: slint::Timer = slint::Timer::default();
}

/// Slider range of a tool.
fn size_range(tool: Tool) -> (f32, f32) {
    match tool {
        Tool::Marker => (6.0, 80.0),
        Tool::Text | Tool::Number | Tool::Bubble => (10.0, 160.0),
        Tool::Eraser => (4.0, 200.0),
        Tool::Fill => (0.0, 100.0),
        _ => (1.0, 40.0),
    }
}

fn style_of(settings: &DrawSettings, tool: Tool) -> ToolStyle {
    let mut style = settings.styles.get(&tool).copied().unwrap_or(ToolStyle::default_for(tool));
    let (min, max) = size_range(tool);
    style.size = if style.size.is_finite() { style.size.clamp(min, max) } else { min };
    style.opacity = match style.opacity {
        0 => ToolStyle::default_for(tool).opacity,
        percent => percent.clamp(10, 100),
    };
    style.head = style.head.clamp(50, 300);
    style
}

/// Number of the tool in the panel; 0: none, 13: a picture (it has no button to draw with).
fn tool_index(tool: Option<Tool>) -> i32 {
    if tool == Some(Tool::Picture) {
        return Tool::ALL.len() as i32 + 1;
    }
    tool.and_then(|tool| Tool::ALL.iter().position(|t| *t == tool)).map_or(0, |i| i as i32 + 1)
}

fn color_of(color: [u8; 3]) -> slint::Color {
    slint::Color::from_rgb_u8(color[0], color[1], color[2])
}

pub fn connect(ui: &MainWindow) {
    ui.on_open_draw(action(ui, open));
    let weak = ui.as_weak();
    ui.on_draw_tool_chosen(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let tool = usize::try_from(index - 1).ok().and_then(|i| Tool::ALL.get(i)).copied();
        with_state(|st| {
            fill_again(st);
            let Some(draw) = st.draw.as_mut() else { return };
            draw.board.choose_tool(tool);
            ui.set_draw_area(false);
            if let Some(tool) = tool {
                st.settings.drawing.tool = tool;
            }
        });
        refresh(&ui);
        ui.invoke_focus_canvas();
    });
    let weak = ui.as_weak();
    ui.on_draw_color_chosen(move |color| {
        if let Some(ui) = weak.upgrade() {
            let color = [color.red(), color.green(), color.blue()];
            change(&ui, Change::Color, |style| style.color = color);
        }
    });
    let weak = ui.as_weak();
    ui.on_draw_color_typed(move |text| {
        if let (Some(ui), Some([r, g, b, _])) = (weak.upgrade(), parse_hex_color(&text)) {
            change(&ui, Change::Color, |style| style.color = [r, g, b]);
        }
    });
    ui.on_draw_size_changed(action(ui, |ui| {
        let size = ui.get_draw_size().round();
        change(ui, Change::Size, |style| style.size = size);
    }));
    ui.on_draw_opacity_changed(action(ui, |ui| {
        let opacity = ui.get_draw_opacity().round() as u8;
        change(ui, Change::Opacity, |style| style.opacity = opacity);
    }));
    ui.on_draw_head_changed(action(ui, |ui| {
        let head = ui.get_draw_head().round() as u16;
        change(ui, Change::Head, |style| style.head = head);
    }));
    ui.on_draw_fill_changed(action(ui, |ui| {
        let fill = ui.get_draw_fill();
        change(ui, Change::Fill, |style| style.fill = fill);
    }));
    ui.on_draw_shadow_changed(action(ui, |ui| {
        let shadow = ui.get_draw_shadow();
        change(ui, Change::Shadow, |style| style.shadow = shadow);
    }));
    ui.on_draw_angle_changed(action(ui, |ui| {
        let angle = f64::from(ui.get_draw_angle());
        // (Only when it was typed: what is shown is rounded.)
        with_board(|board| {
            if board.selected().is_some_and(|item| shown_angle(item) != ui.get_draw_angle()) {
                board.change(Change::Angle, |item| *item = item.turned(angle));
            }
        });
        refresh(ui);
    }));
    ui.on_draw_text_edited(action(ui, |ui| {
        let text = ui.get_draw_text().to_string();
        with_board(|board| board.change(Change::Text, |item| item.text = text));
        refresh(ui);
    }));
    ui.on_draw_text_done(action(ui, |ui| {
        with_board(Board::deselect);
        refresh(ui);
        ui.invoke_focus_canvas();
    }));
    for (on, step) in [
        (MainWindow::on_draw_undo as fn(&MainWindow, _), (|ui| step(ui, true)) as fn(&MainWindow)),
        (MainWindow::on_draw_redo, |ui| step(ui, false)),
        (MainWindow::on_draw_delete, |_| with_board(Board::delete_selected)),
        (MainWindow::on_draw_area_toggled, |ui| {
            ui.set_draw_area(!ui.get_draw_area());
            with_board(Board::deselect);
        }),
    ] {
        let f: Box<dyn Fn()> = Box::new(action(ui, move |ui| {
            step(ui);
            refresh(ui);
            ui.invoke_focus_canvas();
        }));
        on(ui, f);
    }
    ui.on_draw_insert_picture(action(ui, choose_pictures));
    ui.on_draw_accepted(action(ui, accept));
    ui.on_draw_cancelled(action(ui, cancel));
}

/// Whole degrees for the panel.
fn shown_angle(item: &Item) -> i32 {
    item.direction().round() as i32
}

/// Undo and redo: the drawing, and what was applied to the image meanwhile, in the order it was done.
fn step(ui: &MainWindow, back: bool) {
    let of_image = with_state(|st| {
        fill_again(st);
        st.draw.as_ref().is_some_and(|draw| draw.board.is_image_next(back))
    });
    if of_image && !tone::image_step(ui, back) {
        return;
    }
    with_board(if back { Board::undo } else { Board::redo });
}

/// An effect (or the "Adjust" tab) was applied to the image below the drawing.
pub fn image_changed(ui: &MainWindow) {
    with_state(|st| {
        if let Some(draw) = st.draw.as_mut() {
            draw.board.image_step();
            show_values(ui, st);
        }
    });
}

fn with_board(f: impl FnOnce(&mut Board)) {
    with_state(|st| {
        fill_again(st);
        if let Some(draw) = st.draw.as_mut() {
            f(&mut draw.board);
        }
    });
}

fn open(ui: &MainWindow) {
    // (An effect may be open: it goes on below the drawing.)
    if panels::again(ui, Panel::Draw) || ui.get_locked() {
        return;
    }
    // Not while another image is on its way: the drawing would then be on that one.
    let ready = with_state(|st| st.waiting.is_none() && st.current_image().is_some());
    if !ready {
        return;
    }
    tone::settle(ui);
    if ui.get_picker_mode() {
        set_picker(ui, false);
    }
    with_state(|st| {
        let Some(side) = st.current_image().map(|img| img.width().max(img.height())) else { return };
        st.draw = Some(DrawEdit {
            board: Board::new(Some(st.settings.drawing.tool)),
            unit: (side as f32 / 2000.0).max(1.0),
            scale: place::scale(ui.window()),
            base: None,
            settled: None,
            behind: None,
            refill: None,
        });
        ui.set_draw_area(false);
        ui.set_draw_open(true);
        redraw(ui, st);
        show_values(ui, st);
    });
    ui.invoke_focus_canvas();
}

/// Ctrl+V while drawing: the picture on the clipboard, or the picture files copied in a file manager.
pub fn paste(ui: &MainWindow) {
    if let Some(picture) = with_state(|st| st.clipboard.paste_image()) {
        return insert_pictures(ui, vec![picture]);
    }
    let files = with_state(|st| st.clipboard.paste_files());
    if files.is_empty() {
        ui.set_info_note(tr(ui).invoke_no_clipboard_image());
    } else {
        insert_files(ui, &files);
    }
}

fn choose_pictures(ui: &MainWindow) {
    let folder = with_state(|st| current_file(st).and_then(|file| file.parent().map(Path::to_path_buf)));
    let t = tr(ui);
    let mut dialog = dialogs::file_dialog()
        .set_title(t.invoke_insert_picture_title().as_str())
        .add_filter(t.invoke_images_filter().as_str(), &image_endings())
        .add_filter(t.invoke_all_files_filter().as_str(), &["*"]);
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    if let Some(files) = dialog.pick_files() {
        insert_files(ui, &files);
    }
    ui.invoke_focus_canvas();
}

/// Lays picture files on the image (chosen, pasted or dropped).
pub fn insert_files(ui: &MainWindow, files: &[PathBuf]) {
    let mut pictures = Vec::new();
    let mut failed = None;
    for file in files {
        match crate::image_io::load_image(file) {
            Ok(loaded) => pictures.push(loaded.seen().to_rgba8()),
            Err(err) => failed = Some(format!("{}: {err}", file.display())),
        }
    }
    insert_pictures(ui, pictures);
    if let Some(failed) = failed {
        ui.set_info_note(failed.into());
    }
}

/// Where a new picture of this size goes: the middle of what is seen, in its own size, but not over more than 60 %
/// of the visible part.
fn place_for(view: &ViewState, size: (u32, u32), step: f64) -> [(f64, f64); 2] {
    let (l, t) = view.screen_to_image(0.0, 0.0);
    let (r, b) = view.screen_to_image(view.view_w, view.view_h);
    let (l, t) = (l.max(0.0), t.max(0.0));
    let (r, b) = (r.min(f64::from(view.img_w)).max(l + 1.0), b.min(f64::from(view.img_h)).max(t + 1.0));
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let part = ((r - l) * 0.6 / w).min((b - t) * 0.6 / h).min(1.0);
    let (w, h) = ((w * part).round().max(1.0), (h * part).round().max(1.0));
    let (x, y) = (((l + r - w) / 2.0 + step).round(), ((t + b - h) / 2.0 + step).round());
    [(x, y), (x + w, y + h)]
}

fn insert_pictures(ui: &MainWindow, pictures: Vec<image::RgbaImage>) {
    with_state(|st| {
        fill_again(st);
        let (Some(draw), Some(view)) = (st.draw.as_mut(), st.view.as_ref()) else { return };
        let style = style_of(&st.settings.drawing, Tool::Picture);
        // Several of them: each a little lower to the right, so none hides another.
        let before = draw.board.items().iter().filter(|item| item.tool == Tool::Picture).count();
        for (number, picture) in pictures.into_iter().filter_map(Picture::new).enumerate() {
            let step = ((before + number) % 8) as f64 * 24.0 * draw.scale / view.zoom;
            draw.board.choose_tool(None);
            let style = ToolStyle { size: 8.0 * draw.unit, ..style };
            let points = place_for(view, picture.size(), step).to_vec();
            let item = Item::new(Tool::Picture, points, &style);
            draw.board.insert(Item { picture: Some(picture), ..item });
        }
    });
    refresh(ui);
    ui.invoke_focus_canvas();
}

/// Another look: for the selected element, and for the next ones of this tool.
fn change(ui: &MainWindow, what: Change, f: impl Fn(&mut ToolStyle)) {
    with_state(|st| {
        let Some(draw) = st.draw.as_mut() else { return };
        let Some(tool) = draw.board.selected().map(|item| item.tool).or(draw.board.tool()) else { return };
        let mut style = style_of(&st.settings.drawing, tool);
        f(&mut style);
        st.settings.drawing.styles.insert(tool, style);
        let unit = unit_of(draw, tool);
        draw.board.change(what, |item| match what {
            Change::Color => {
                item.color = style.color;
                if tool == Tool::Fill {
                    item.picture = item.picture.as_ref().and_then(|area| area.tinted(style.color));
                }
            }
            Change::Size => item.size = style.size * unit,
            Change::Shadow => item.shadow = style.shadow,
            Change::Opacity => item.opacity = style.opacity,
            Change::Head => item.head = style.head,
            Change::Fill => item.fill = style.fill,
            Change::Text | Change::Angle => {}
        });
        if (tool, what) == (Tool::Fill, Change::Size) {
            draw.refill = draw.board.selected_index();
            let ui = ui.as_weak();
            let again = move || {
                with_state(fill_again);
                if let Some(ui) = ui.upgrade() {
                    refresh(&ui);
                }
            };
            let pause = std::time::Duration::from_millis(150);
            REFILL.with(|timer| timer.start(slint::TimerMode::SingleShot, pause, again));
        }
    });
    refresh(ui);
}

/// Image pixels per step of the size slider (for filling it is a tolerance).
fn unit_of(draw: &DrawEdit, tool: Tool) -> f32 {
    if tool == Tool::Fill {
        1.0
    } else {
        draw.unit
    }
}

/// Fills the area around the click.
fn fill(st: &mut AppState, seed: (f64, f64), style: ToolStyle) {
    let Some(items) = st.draw.as_ref().map(|draw| draw.board.items()) else { return };
    let found = st.current_image().and_then(|img| fill_area(img, items, seed, style.size, style.color));
    if let (Some((picture, [from, to])), Some(draw)) = (found, st.draw.as_mut()) {
        let item = Item::new(Tool::Fill, vec![from, to, seed], &style);
        draw.board.insert(Item { picture: Some(picture), ..item });
    }
}

/// Looks for the area with the new tolerance, if that is still to be done.
fn fill_again(st: &mut AppState) {
    let Some(index) = st.draw.as_mut().and_then(|draw| draw.refill.take()) else { return };
    let Some(items) = st.draw.as_ref().map(|draw| draw.board.items()) else { return };
    let Some(item) = items.get(index).filter(|item| item.tool == Tool::Fill) else { return };
    let Some(seed) = item.points.last().copied() else { return };
    let below = &items[..index];
    let found = st.current_image().and_then(|img| fill_area(img, below, seed, item.size, item.color));
    if let (Some((picture, [from, to])), Some(draw)) = (found, st.draw.as_mut()) {
        draw.board.follow_up(index, |item| {
            item.points = vec![from, to, seed];
            item.picture = Some(picture);
        });
    }
}

/// The canvas and the panel after a change of the elements.
fn refresh(ui: &MainWindow) {
    with_state(|st| {
        repaint(ui, st);
        show_values(ui, st);
    });
}

/// Fills the panel: the look of the selected element, or of the next one.
fn show_values(ui: &MainWindow, st: &AppState) {
    let Some(draw) = &st.draw else { return };
    let selected = draw.board.selected();
    let tool = selected.map(|item| item.tool).or(draw.board.tool());
    ui.set_draw_tool(tool_index(draw.board.tool()));
    ui.set_draw_kind(tool_index(tool));
    ui.set_draw_has_selected(selected.is_some());
    ui.set_draw_can_turn(selected.is_some_and(Item::is_turnable));
    ui.set_draw_can_undo(draw.board.has_undo());
    ui.set_draw_can_redo(draw.board.has_redo());
    let Some(tool) = tool else { return };
    let mut style = style_of(&st.settings.drawing, tool);
    let (min, max) = size_range(tool);
    if let Some(item) = selected {
        style = ToolStyle {
            color: item.color,
            size: item.size / unit_of(draw, tool),
            shadow: item.shadow,
            opacity: item.opacity,
            head: item.head,
            fill: item.fill,
        };
        ui.set_draw_angle(shown_angle(item));
        if ui.get_draw_text() != item.text.as_str() {
            ui.set_draw_text(item.text.as_str().into());
        }
    }
    ui.set_draw_color(color_of(style.color));
    // Not over the colour that is being typed ("#f00" is already "#ff0000").
    let typed = parse_hex_color(&ui.get_draw_color_text()).map(|c| [c[0], c[1], c[2]]);
    if typed != Some(style.color) {
        ui.set_draw_color_text(color_hex(style.color).into());
    }
    ui.set_draw_size_min(min);
    ui.set_draw_size_max(max);
    ui.set_draw_size(style.size.clamp(min, max));
    ui.set_draw_shadow(style.shadow);
    ui.set_draw_opacity(f32::from(style.opacity));
    ui.set_draw_head(f32::from(style.head));
    ui.set_draw_fill(style.fill);
}

/// The drawing on the picture of the canvas.
pub fn preview(ui: &MainWindow, st: &AppState, view: &ViewState, buffer: &mut SharedPixelBuffer<Rgba8Pixel>) {
    let Some(draw) = &st.draw else { return };
    let items = draw.board.items();
    let behind = is_erased(items).then(|| behind(ui, st, view));
    draw_on_canvas(items, 0, view, buffer, behind.as_ref());
    draw_frame(draw, view, buffer);
}

fn is_erased(items: &[Item]) -> bool {
    items.iter().any(|item| item.tool == Tool::Eraser)
}

fn behind(ui: &MainWindow, st: &AppState, view: &ViewState) -> SharedPixelBuffer<Rgba8Pixel> {
    let around = ui.get_canvas_background().color();
    render_behind(view, [around.red(), around.green(), around.blue(), 255], under(st))
}

/// Frame and handles of the selected element.
fn draw_frame(draw: &DrawEdit, view: &ViewState, buffer: &mut SharedPixelBuffer<Rgba8Pixel>) {
    let Some(item) = draw.board.selected() else { return };
    let (w, h) = (buffer.width(), buffer.height());
    if let Some(mut canvas) = PixmapMut::from_bytes(buffer.make_mut_bytes(), w, h) {
        draw_selection(&mut canvas, item, view.zoom, (view.offset_x, view.offset_y), draw.scale as f32);
    }
}

/// The elements from number `from` on.
fn draw_on_canvas(
    items: &[Item],
    from: usize,
    view: &ViewState,
    buffer: &mut SharedPixelBuffer<Rgba8Pixel>,
    behind: Option<&SharedPixelBuffer<Rgba8Pixel>>,
) {
    if from >= items.len() {
        return;
    }
    let clean = buffer.clone();
    let (w, h) = (buffer.width(), buffer.height());
    let bytes = buffer.make_mut_bytes();
    if let Some(mut canvas) = PixmapMut::from_bytes(bytes, w, h) {
        let behind = behind.and_then(|b| PixmapRef::from_bytes(b.as_bytes(), b.width(), b.height()));
        draw_items(&mut canvas, items, from, view.zoom, (view.offset_x, view.offset_y), behind);
    }
    // Beside the image nothing will be saved: there the canvas stays as it was.
    let (l, t) = view.image_to_screen(0.0, 0.0);
    let (r, b) = view.image_to_screen(f64::from(view.img_w), f64::from(view.img_h));
    let edge = |v: f64, max: u32| v.round().clamp(0.0, f64::from(max)) as usize;
    let (l, t, r, b) = (edge(l, w), edge(t, h), edge(r, w), edge(b, h));
    let stride = w as usize * 4;
    if stride > 0 {
        let rows = bytes.chunks_exact_mut(stride).zip(clean.as_bytes().chunks_exact(stride));
        for (y, (row, before)) in rows.enumerate() {
            if y < t || y >= b {
                row.copy_from_slice(before);
            } else {
                row[..l * 4].copy_from_slice(&before[..l * 4]);
                row[r * 4..].copy_from_slice(&before[r * 4..]);
            }
        }
    }
}
/// `redraw` made a new picture: kept without the drawing.
pub fn keep_base(st: &mut AppState, base: Option<(ViewState, SharedPixelBuffer<Rgba8Pixel>)>) {
    if let Some(draw) = st.draw.as_mut() {
        draw.base = base;
        draw.settled = None;
        draw.behind = None;
    }
}

/// Only the elements changed: draws them on the kept picture, or everything if the view is another one.
fn repaint(ui: &MainWindow, st: &mut AppState) {
    let missing = st.draw.as_ref().is_some_and(|draw| draw.behind.is_none() && is_erased(draw.board.items()));
    if let (true, Some(view)) = (missing, &st.view) {
        let behind = behind(ui, st, view);
        if let Some(draw) = st.draw.as_mut() {
            draw.behind = Some(behind);
        }
    }
    let (Some(draw), Some(view)) = (st.draw.as_mut(), st.view.as_ref()) else { return };
    let Some(base) = draw.base.as_ref().filter(|(of, _)| of == view).map(|(_, buffer)| buffer.clone()) else {
        redraw(ui, st);
        return;
    };
    let items = draw.board.items();
    // The changing element, or the newest one.
    let from = draw.board.selected_index().unwrap_or(items.len().saturating_sub(1));
    let mut buffer = match &draw.settled {
        Some((below, buffer)) if below[..] == items[..from] => buffer.clone(),
        _ => {
            let mut buffer = base;
            draw_on_canvas(&items[..from], 0, view, &mut buffer, draw.behind.as_ref());
            draw.settled = Some((items[..from].to_vec(), buffer.clone()));
            buffer
        }
    };
    draw_on_canvas(items, from, view, &mut buffer, draw.behind.as_ref());
    draw_frame(draw, view, &mut buffer);
    st.pan_buffer = None;
    set_canvas_shift(ui, 0.0, 0.0);
    ui.set_canvas_image(slint::Image::from_rgba8(buffer));
}
// ---------------------------------------------------------------------------------------------------------------
// Mouse (called from pointer_down / _moved / _up)

/// How far beside an element the mouse still finds it, in image pixels.
fn slack(draw: &DrawEdit, view: &ViewState) -> f64 {
    6.0 * draw.scale / view.zoom
}

/// Left button on the canvas.
pub fn pressed(st: &mut AppState, point: (f64, f64)) {
    fill_again(st);
    let (Some(draw), Some(view)) = (st.draw.as_mut(), st.view.as_ref()) else { return };
    let place = view.screen_to_image(point.0, point.1);
    let near = slack(draw, view);
    let mut style = style_of(&st.settings.drawing, draw.board.tool().unwrap_or(Tool::Arrow));
    let tool = draw.board.tool();
    style.size *= unit_of(draw, tool.unwrap_or(Tool::Arrow));
    draw.board.press(place, near, style);
    if tool == Some(Tool::Fill) {
        fill(st, place, style);
    }
}

/// After `pressed`: the panel shows the element, a text is ready for typing.
pub fn after_press(ui: &MainWindow) {
    refresh(ui);
    let text = with_state(|st| {
        st.draw.as_ref().and_then(|d| d.board.selected()).is_some_and(|item| item.tool.has_text())
    });
    // (Away from the field of another element first.)
    ui.invoke_focus_canvas();
    if text {
        ui.set_draw_text_focus(ui.get_draw_text_focus().wrapping_add(1));
    }
}

pub fn dragged(ui: &MainWindow, st: &mut AppState, point: (f64, f64)) {
    let (Some(draw), Some(view)) = (st.draw.as_mut(), st.view.as_ref()) else { return };
    let place = view.screen_to_image(point.0, point.1);
    if draw.board.drag(place, ui.get_shift_held(), 2.0 * draw.scale / view.zoom) {
        repaint(ui, st);
    }
}

pub fn released(ui: &MainWindow, st: &mut AppState) {
    let (Some(draw), Some(view)) = (st.draw.as_mut(), st.view.as_ref()) else { return };
    draw.board.release(4.0 * draw.scale / view.zoom);
    repaint(ui, st);
    show_values(ui, st);
}

/// The mouse cursor over the canvas while drawing.
pub fn cursor(st: &AppState, point: (f64, f64)) -> Option<i32> {
    let (draw, view) = (st.draw.as_ref()?, st.view.as_ref()?);
    let place = view.screen_to_image(point.0, point.1);
    Some(match draw.board.under(place, slack(draw, view)) {
        Hovered::Handle => CURSOR_RESIZE,
        Hovered::Turning => CURSOR_GRAB,
        Hovered::Element => CURSOR_MOVE,
        Hovered::Nothing if draw.board.tool().is_some() => CURSOR_CROSS,
        Hovered::Nothing => CURSOR_DEFAULT,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// The end

/// OK: the drawing becomes one step of the undo history.
pub fn accept(ui: &MainWindow) {
    // What is seen is what comes out: also the effect that is still being set.
    if ui.get_draw_open() && ui.get_effect_open() {
        effects::accept(ui);
    }
    let finished = with_state(|st| {
        fill_again(st);
        st.draw.take()
    });
    let Some(draw) = finished else { return };
    ui.set_draw_open(false);
    ui.invoke_focus_canvas();
    let items = draw.board.finish();
    if items.is_empty() {
        with_state(|st| redraw(ui, st));
    } else {
        edit(ui, |history| history.push(EditOp::Draw(items)));
    }
}

/// Throws the drawing away.
pub fn discard(ui: &MainWindow) {
    ui.set_draw_open(false);
    with_state(|st| {
        if st.draw.take().is_some() {
            redraw(ui, st);
        }
    });
}

/// Cancel: asks if there is something to lose.
pub fn cancel(ui: &MainWindow) {
    let empty = with_state(|st| st.draw.as_ref().is_none_or(|draw| draw.board.is_empty()));
    if empty {
        discard(ui);
        ui.invoke_focus_canvas();
    } else {
        with_state(|st| ask(ui, st, Asking::DropDrawing));
    }
}

/// Esc: first only the selected element, then the selected area, then like Cancel.
pub fn escape(ui: &MainWindow) {
    let had_selection = with_state(|st| {
        fill_again(st);
        let Some(draw) = st.draw.as_mut() else { return false };
        let had = draw.board.selected().is_some();
        draw.board.deselect();
        had
    });
    if had_selection {
        refresh(ui);
    } else if ui.get_draw_area() || with_state(|st| st.selection.is_some()) {
        ui.set_draw_area(false);
        with_state(|st| {
            st.selection = None;
            selection_changed(ui, st);
        });
    } else {
        cancel(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_picture_is_seen_whole() {
        let mut view = ViewState::new(4000, 2000, 1000.0, 500.0);
        // Small: in its own size, in the middle. Large: 60 % of the image.
        assert_eq!(place_for(&view, (400, 200), 0.0), [(1800.0, 900.0), (2200.0, 1100.0)]);
        assert_eq!(place_for(&view, (8000, 4000), 0.0), [(800.0, 400.0), (3200.0, 1600.0)]);
        // Zoomed in on the upper left corner: there.
        (view.zoom, view.offset_x, view.offset_y) = (1.0, 0.0, 0.0);
        assert_eq!(place_for(&view, (100, 100), 0.0), [(450.0, 200.0), (550.0, 300.0)]);
    }
}
