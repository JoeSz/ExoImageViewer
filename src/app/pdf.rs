// A PDF in the window (round 3, task 35): the pages one below the other on the same canvas as the images. The pages
// are drawn in a thread (pdf/worker.rs); here they are put together, scrolled and zoomed. At the end of a PDF the next
// one of the folder follows.

use super::*;
use crate::image_io::{encode, SaveOptions};
use crate::pdf::{page_picture, with_dpi, Event, Fit, Layout, PdfError, PdfFile, PdfInfo, Tile, Worker};

/// Resolution of a page on the clipboard.
const COPY_DPI: f64 = 150.0;
/// For reading the letters of a page from its picture.
const READ_DPI: f64 = 200.0;
/// Pages of a document that the system cannot print itself.
#[cfg(not(windows))]
const PRINT_PICTURE_DPI: f64 = 200.0;
/// Of a page printed as a picture (Windows).
#[cfg(windows)]
const PRINT_DPI: f64 = 300.0;
/// One notch of the wheel, and an arrow key: logical pixels.
const NOTCH: f64 = 100.0;
const LINE: f64 = 60.0;
/// At the end of a PDF: a new turn of the wheel after this pause, or this much further turning, opens the next one.
const PAUSE: Duration = Duration::from_millis(350);
const PUSH: f64 = 6.0 * NOTCH;
/// Drawn pieces are kept up to this size (all together, bytes).
const KEEP: usize = 300 << 20;

pub struct PdfView {
    id: u64,
    file: PdfFile,
    file_size: u64,
    modified: SystemTime,
    worker: Option<Worker>,
    info: PdfInfo,
    /// None until the file is open.
    layout: Option<Layout>,
    /// How to begin.
    start: (Fit, Start),
    /// In the order they were drawn; also of an earlier zoom, until the new ones are there.
    pieces: Vec<(Tile, image::RgbaImage)>,
    /// Pages that cannot be drawn.
    failed: Vec<usize>,
    last_wheel: Instant,
    /// How far the wheel was turned at the end.
    pushed: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    Top,
    /// Scrolled back from the next PDF.
    End,
    /// The file changed: the same place again.
    At(f64),
}

pub enum Zoom {
    Fit(Fit),
    /// 1.0 = size on paper.
    To(f64),
    /// Steps of the keys.
    Steps(i32),
    /// Steps of the wheel, around a point (physical pixels).
    Around(i32, (f64, f64)),
    /// 100%, and once more: the whole page.
    FullOrPage,
}

impl PdfView {
    pub fn path(&self) -> &Path {
        &self.file.path
    }

    pub fn zoom(&self) -> Option<f64> {
        self.layout.as_ref().map(Layout::zoom)
    }

    pub fn is_same(&self, path: &Path, modified: SystemTime, size: u64) -> bool {
        self.path() == path && (self.modified, self.file_size) == (modified, size)
    }
}

pub fn connect(ui: &MainWindow) {
    let weak = ui.as_weak();
    ui.on_pdf_key(move |key| {
        if let Some(ui) = weak.upgrade() {
            if !is_saving() && !ui.get_modal() {
                scroll_key(&ui, key);
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_pdf_go(move |page| {
        if let Some(ui) = weak.upgrade() {
            on_layout(&ui, |layout| layout.go_to(usize::try_from(page - 1).unwrap_or(0)));
            ui.invoke_focus_canvas();
        }
    });
    let weak = ui.as_weak();
    ui.on_pdf_scrolled(move |part| {
        if let Some(ui) = weak.upgrade() {
            on_layout(&ui, |layout| layout.scroll_to(f64::from(part) * layout.height()));
        }
    });
    let weak = ui.as_weak();
    ui.on_pdf_password_accepted(move |password| {
        let Some(ui) = weak.upgrade() else { return };
        ui.set_pdf_password_open(false);
        ui.set_pdf_password(SharedString::new());
        ui.invoke_focus_canvas();
        if sealed::accepted(&ui, &password) {
            return;
        }
        let path = with_state(|st| {
            let path = st.pdf.as_ref()?.path().to_path_buf();
            st.pdf_passwords.insert(path.clone(), password.into());
            Some(path)
        });
        if let Some(path) = path {
            show(&ui, path, Start::Top);
        }
    });
    let weak = ui.as_weak();
    ui.on_pdf_save_accepted(move |jpeg| {
        if let Some(ui) = weak.upgrade() {
            ui.set_pdf_save_open(false);
            ui.invoke_focus_canvas();
            save_page(&ui, jpeg);
        }
    });
}

/// Opens a PDF of the folder. What is on the screen stays until its first page is there.
pub fn show(ui: &MainWindow, path: PathBuf, start: Start) {
    let meta = std::fs::metadata(&path).ok();
    let modified = meta.as_ref().and_then(|m| m.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH);
    let file_size = meta.map_or(0, |m| m.len());
    let started = with_state(|st| {
        leave_image(ui, st);
        video::close(ui, st);
        st.requested_at = Instant::now();
        st.next_pdf += 1;
        let id = st.next_pdf;
        // The zoom goes with the reader from one PDF to the next.
        let fit = st.pdf.take().and_then(|pdf| pdf.layout).map_or(Fit::Start, |layout| layout.fit());
        let password = st.pdf_passwords.get(&path).cloned().unwrap_or_default();
        let report = move |event| {
            let _ = slint::invoke_from_event_loop(move || arrived(id, event));
        };
        let worker = Worker::start(path.clone(), password.clone(), report);
        let failed = worker.as_ref().err().map(ToString::to_string);
        st.pdf = Some(PdfView {
            id,
            file: PdfFile { path: path.as_path().into(), password },
            file_size,
            modified,
            worker: worker.ok(),
            info: PdfInfo::default(),
            layout: None,
            start: (fit, start),
            pieces: Vec::new(),
            failed: Vec::new(),
            last_wheel: Instant::now(),
            pushed: 0.0,
        });
        editors::watch_file(&path, modified, file_size);
        editors::offer(ui, st);
        hex_window::follow();
        ui.set_has_image(true);
        ui.set_pdf_open(true);
        failed.map_or(Ok(id), Err)
    });
    match started {
        Err(err) => refuse(ui, &PdfError::Io(err)),
        Ok(id) => {
            let weak = ui.as_weak();
            slint::Timer::single_shot(Duration::from_millis(150), move || {
                let Some(ui) = weak.upgrade() else { return };
                let opening = |st: &mut AppState| {
                    st.pdf.as_ref().is_some_and(|pdf| pdf.id == id && pdf.layout.is_none())
                };
                if with_state(opening) && ui.get_canvas_message().is_empty() {
                    ui.set_loading_text(tr(&ui).invoke_loading(file_name(&path).into()));
                    ui.set_loading(true);
                }
            });
        }
    }
}

/// An image comes, or nothing at all.
pub fn close(ui: &MainWindow, st: &mut AppState) {
    if st.pdf.take().is_some() {
        ui.set_pdf_open(false);
        ui.set_pdf_pages(0);
    }
}

fn arrived(id: u64, event: Event) {
    let Some(ui) = editors::window() else { return };
    // Of a PDF that is no longer there.
    if with_state(|st| st.pdf.as_ref().is_none_or(|pdf| pdf.id != id)) {
        return;
    }
    match event {
        Event::Opened(Ok(info)) => {
            ui.set_loading(false);
            ui.set_canvas_message(SharedString::new());
            let size = canvas_physical_size(&ui);
            let density = place::scale(ui.window());
            with_state(|st| {
                let Some(pdf) = st.pdf.as_mut() else { return };
                let (fit, start) = pdf.start;
                let mut layout = Layout::new(info.pages.clone(), size, density, fit);
                match start {
                    Start::Top => {}
                    Start::End => layout.scroll_to(f64::INFINITY),
                    Start::At(y) => layout.scroll_to(y),
                }
                ui.set_pdf_pages(layout.page_count() as i32);
                (pdf.layout, pdf.info) = (Some(layout), info);
                st.info_path = None;
                redraw(&ui, st);
            });
        }
        Event::Opened(Err(err)) => refuse(&ui, &err),
        Event::Drawn(tile, picture) => with_state(|st| {
            let Some(pdf) = st.pdf.as_mut() else { return };
            if let Some(worker) = &pdf.worker {
                worker.taken(tile);
            }
            match picture {
                Some(picture) => pdf.pieces.push((tile, picture)),
                None if !pdf.failed.contains(&tile.page) => pdf.failed.push(tile.page),
                None => {}
            }
            redraw(&ui, st);
        }),
    }
}

/// The file cannot be shown: says why, or asks for the password.
fn refuse(ui: &MainWindow, err: &PdfError) {
    ui.set_loading(false);
    ui.set_pdf_pages(0);
    let t = tr(ui);
    let name: SharedString =
        with_state(|st| st.pdf.as_ref().map(|pdf| file_name(pdf.path())).unwrap_or_default()).into();
    ui.set_canvas_message(match err {
        PdfError::Io(detail) => t.invoke_load_failed(name.clone(), t.invoke_cannot_read(detail.into())),
        other => t.invoke_pdf_error(name.clone(), error_key(other).into()),
    });
    with_state(|st| redraw(ui, st));
    if *err == PdfError::Password {
        let tried = with_state(|st| {
            let path = st.pdf.as_ref().map(|pdf| pdf.path().to_path_buf());
            path.is_some_and(|path| st.pdf_passwords.remove(&path).is_some())
        });
        ui.set_pdf_password_file(name);
        ui.set_pdf_password_wrong(tried);
        ui.set_password_for_picture(false);
        ui.set_pdf_password(SharedString::new());
        if !ui.get_dialog_open() {
            ui.set_pdf_password_open(true);
        }
    }
}

fn error_key(err: &PdfError) -> &'static str {
    match err {
        PdfError::Password => "password",
        PdfError::Encryption => "encryption",
        PdfError::TooLarge => "too-large",
        PdfError::NoPlugin => "no-plugin",
        PdfError::Damaged | PdfError::Io(_) | PdfError::Gone => "damaged",
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The picture

/// Called by `redraw`: the pages in the window, and what is still missing is asked for.
pub fn draw(ui: &MainWindow, st: &mut AppState) {
    let size = canvas_physical_size(ui);
    let background = ui.get_canvas_background().color();
    let picture = st.pdf.as_mut().and_then(|pdf| {
        let layout = pdf.layout.as_mut()?;
        layout.resize(size);
        let (seen, near) = layout.tiles();
        let there = |tile: &Tile| pdf.pieces.iter().any(|(piece, _)| piece == tile);
        // A page that is complete in the new zoom needs no pieces of the old one.
        let complete: Vec<usize> = layout
            .visible()
            .filter(|page| seen.iter().filter(|tile| tile.page == *page).all(there))
            .collect();
        let missing: Vec<Tile> = seen
            .iter()
            .chain(&near)
            .filter(|tile| !there(tile) && !pdf.failed.contains(&tile.page))
            .copied()
            .collect();
        pdf.pieces.retain(|(tile, _)| {
            !complete.contains(&tile.page) || (tile.page_w, tile.page_h) == layout.page_size(tile.page)
        });
        let kept: usize = pdf.pieces.iter().map(|(_, picture)| picture.as_raw().len()).sum();
        if kept > KEEP {
            let pages: Vec<usize> = layout.visible().collect();
            pdf.pieces.retain(|(tile, _)| {
                pages.contains(&tile.page) && (tile.page_w, tile.page_h) != layout.page_size(tile.page)
                    || seen.contains(tile)
                    || near.contains(tile)
            });
        }
        if let Some(worker) = &pdf.worker {
            worker.want(missing.into_iter());
        }
        Some(compose(layout, &pdf.pieces, &pdf.failed, size, background))
    });
    ui.set_canvas_image(picture.map(slint::Image::from_rgba8).unwrap_or_default());
    if let Some(layout) = st.pdf.as_ref().and_then(|pdf| pdf.layout.as_ref()) {
        ui.set_pdf_page(layout.current_page() as i32 + 1);
        ui.set_pdf_scroll_at((layout.y() / layout.height()) as f32);
        ui.set_pdf_scroll_size((size.1 / layout.height()) as f32);
    } else {
        ui.set_pdf_scroll_size(1.0);
    }
}

type Buffer = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

fn compose(
    layout: &Layout,
    pieces: &[(Tile, image::RgbaImage)],
    failed: &[usize],
    size: (f64, f64),
    background: slint::Color,
) -> Buffer {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let mut buffer = Buffer::new(width as u32, height as u32);
    let mut canvas = Canvas { pixels: buffer.make_mut_bytes(), width, height };
    let colour = background.to_argb_u8();
    let whole = (0, 0, width as i64, height as i64);
    canvas.fill(whole, [colour.red, colour.green, colour.blue, colour.alpha]);
    for page in layout.visible() {
        let (left, top) = layout.page_place(page);
        let (w, h) = layout.page_size(page);
        let (w, h) = (i64::from(w), i64::from(h));
        // A thin edge, so that white pages are seen on a white window.
        canvas.fill((left - 1, top - 1, w + 2, h + 2), [150, 150, 150, 255]);
        let paper = if failed.contains(&page) { 225 } else { 255 };
        canvas.fill((left, top, w, h), [paper, paper, paper, 255]);
        let current = |tile: &Tile| (i64::from(tile.page_w), i64::from(tile.page_h)) == (w, h);
        let mut own = pieces.iter().filter(|(tile, _)| tile.page == page).collect::<Vec<_>>();
        // Those of an earlier zoom first, the right ones above them.
        own.sort_by_key(|(tile, _)| current(tile));
        for (tile, picture) in own {
            let place = |at: u32, now: i64, then: u32| i64::from(at) * now / i64::from(then);
            let x0 = place(tile.x, w, tile.page_w);
            let y0 = place(tile.y, h, tile.page_h);
            let x1 = place(tile.x + tile.w, w, tile.page_w);
            let y1 = place(tile.y + tile.h, h, tile.page_h);
            canvas.put(picture, (left + x0, top + y0, x1 - x0, y1 - y0));
        }
    }
    buffer
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
    width: usize,
    height: usize,
}

impl Canvas<'_> {
    /// The part of `x, y, width, height` that is in the window.
    fn inside(&self, (x, y, w, h): (i64, i64, i64, i64)) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let cut = |from: i64, length: i64, limit: usize| {
            let limit = limit as i64;
            from.clamp(0, limit) as usize..(from + length).clamp(0, limit) as usize
        };
        (cut(x, w, self.width), cut(y, h, self.height))
    }

    fn fill(&mut self, area: (i64, i64, i64, i64), colour: [u8; 4]) {
        let (columns, rows) = self.inside(area);
        for row in rows {
            let line = &mut self.pixels[(row * self.width + columns.start) * 4..][..columns.len() * 4];
            line.as_chunks_mut::<4>().0.fill(colour);
        }
    }

    /// Puts a picture into an area; of another size (an earlier zoom) in a quick and rough way.
    fn put(&mut self, picture: &image::RgbaImage, area: (i64, i64, i64, i64)) {
        let (columns, rows) = self.inside(area);
        if columns.is_empty() || rows.is_empty() {
            return;
        }
        let (x, y, w, h) = area;
        let (from_w, from_h) = (i64::from(picture.width()), i64::from(picture.height()));
        let source = picture.as_raw();
        let same = (w, h) == (from_w, from_h);
        let places: Vec<usize> = columns.clone().map(|c| ((c as i64 - x) * from_w / w) as usize).collect();
        for row in rows {
            let from = ((row as i64 - y) * from_h / h) as usize * from_w as usize * 4;
            let line = &mut self.pixels[(row * self.width + columns.start) * 4..][..columns.len() * 4];
            if same {
                line.copy_from_slice(&source[from + places[0] * 4..][..line.len()]);
            } else {
                for (pixel, place) in line.as_chunks_mut::<4>().0.iter_mut().zip(&places) {
                    pixel.copy_from_slice(&source[from + place * 4..][..4]);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Scrolling and zooming

fn on_layout(ui: &MainWindow, change: impl FnOnce(&mut Layout)) {
    with_state(|st| {
        if let Some(layout) = st.pdf.as_mut().and_then(|pdf| pdf.layout.as_mut()) {
            change(layout);
            redraw(ui, st);
        }
    });
}

/// False if there is no PDF in the window.
pub fn zoom(ui: &MainWindow, zoom: Zoom) -> bool {
    if with_state(|st| st.pdf.is_none()) {
        return false;
    }
    let (w, h) = canvas_physical_size(ui);
    let middle = (w / 2.0, h / 2.0);
    // The steps are the same as those of images.
    let stepped = |zoom: f64, step: fn(&mut ViewState, f64, f64, i32), steps: i32| {
        let mut view = ViewState::new(1000, 1000, 1000.0, 1000.0);
        view.zoom = zoom;
        step(&mut view, 500.0, 500.0, steps);
        view.zoom
    };
    on_layout(ui, |layout| match zoom {
        Zoom::Fit(fit) => layout.set_fit(fit),
        Zoom::To(zoom) => layout.zoom_to(zoom, middle),
        Zoom::Steps(steps) => layout.zoom_to(stepped(layout.zoom(), ViewState::zoom_step, steps), middle),
        Zoom::Around(steps, point) => {
            layout.zoom_to(stepped(layout.zoom(), ViewState::zoom_fine, steps * 2), point);
        }
        Zoom::FullOrPage if (layout.zoom() - 1.0).abs() < 1e-6 => layout.set_fit(Fit::Page),
        Zoom::FullOrPage => layout.zoom_to(1.0, middle),
    });
    true
}

/// The pages follow the mouse (physical pixels).
pub fn drag(ui: &MainWindow, st: &mut AppState, dx: f64, dy: f64) {
    if let Some(layout) = st.pdf.as_mut().and_then(|pdf| pdf.layout.as_mut()) {
        if layout.scroll(-dx, -dy) {
            redraw(ui, st);
        }
    }
}

/// `delta` as Slint gives it: up is positive.
pub fn wheel(ui: &MainWindow, delta: f32) {
    let distance = -f64::from(delta / WHEEL_NOTCH) * NOTCH;
    let density = place::scale(ui.window());
    let now = Instant::now();
    let on = with_state(|st| {
        let pdf = st.pdf.as_mut()?;
        let pause = now.duration_since(pdf.last_wheel) > PAUSE;
        pdf.last_wheel = now;
        let moved = pdf.layout.as_mut()?.scroll(0.0, distance * density);
        if moved {
            pdf.pushed = 0.0;
            redraw(ui, st);
            return None;
        }
        pdf.pushed = if pdf.pushed * distance < 0.0 { distance } else { pdf.pushed + distance };
        (pause || pdf.pushed.abs() > PUSH).then_some(distance > 0.0)
    });
    if let Some(forward) = on {
        next_pdf(ui, forward);
    }
}

/// ±1: a line, ±2: a windowful, ±3: the start and the end.
fn scroll_key(ui: &MainWindow, key: i32) {
    let forward = key > 0;
    let (_, height) = canvas_physical_size(ui);
    let density = place::scale(ui.window());
    let moved = with_state(|st| {
        let Some(layout) = st.pdf.as_mut().and_then(|pdf| pdf.layout.as_mut()) else { return true };
        let distance = match key.abs() {
            1 => LINE * density,
            // A little of what was read stays in the window.
            2 => (height - LINE * density).max(height / 2.0),
            _ => f64::INFINITY,
        };
        let moved = layout.scroll(0.0, if forward { distance } else { -distance });
        redraw(ui, st);
        moved || key.abs() == 3
    });
    if !moved {
        next_pdf(ui, forward);
    }
}

/// Reading on: the next PDF of the folder (images are passed over); at the last one nothing happens.
fn next_pdf(ui: &MainWindow, forward: bool) {
    let next = with_state(|st| {
        let current = st.pdf.as_ref()?.path().to_path_buf();
        let folder = st.folder.as_mut()?;
        let next = folder.next_pdf(&current, forward)?;
        folder.select(&next);
        Some(next)
    });
    if let Some(path) = next {
        show(ui, path, if forward { Start::Top } else { Start::End });
    }
}

/// The same file again after another program changed it.
pub fn load_again(ui: &MainWindow, path: PathBuf) {
    let y = with_state(|st| st.pdf.as_ref().and_then(|pdf| pdf.layout.as_ref()).map(Layout::y));
    show(ui, path, y.map_or(Start::Top, Start::At));
}

// ---------------------------------------------------------------------------------------------------------------
// Texts

pub fn show_status(ui: &MainWindow, st: &AppState, pdf: &PdfView) {
    let name = file_name(pdf.path());
    let place = st.folder.as_ref().map(place_in);
    let mut left = vec![("name", name.clone())];
    left.extend(place.clone().map(|place| ("place", place)));
    left.push(("size", human_size(pdf.file_size)));
    if let Some(layout) = &pdf.layout {
        let page = layout.current_page();
        left.push(("paper", paper_size(pdf.info.pages[page])));
        if pdf.failed.contains(&page) {
            left.push(("", tr(ui).invoke_pdf_page_failed(page as i32 + 1).into()));
        }
    }
    left.push(("date", format_time(pdf.modified)));
    set_status_parts(ui, left);
    ui.set_status_right(SharedString::new());
    let kind = short_type(pdf.path());
    ui.set_hud_position(format!("{kind} {}", place.unwrap_or_default()).trim().into());
    ui.set_hud_date(format_minutes(pdf.modified).into());
    ui.set_hud_edited(false);
    ui.set_is_dirty(false);
    ui.set_window_title(format!("{name} - ExoImageViewer").into());
}

/// "210 × 297 mm"
fn paper_size((w, h): (f64, f64)) -> String {
    let mm = |points: f64| (points / 72.0 * 25.4).round();
    format!("{} × {} mm", mm(w), mm(h))
}

/// For the properties panel.
pub fn info_lines(pdf: &PdfView) -> Vec<InfoLine> {
    let line = |key, value: String| InfoLine { key, value, heading: false };
    let path = pdf.path();
    let mut lines = vec![
        InfoLine { key: "file", value: String::new(), heading: true },
        line("name", file_name(path)),
        line("folder", path.parent().map(|p| p.display().to_string()).unwrap_or_default()),
        line("size", human_size(pdf.file_size)),
        line("modified", format_time(pdf.modified)),
        line("format", crate::filetypes::type_of(path).map_or("PDF", |of| of.name).into()),
    ];
    if let Some(first) = pdf.info.pages.first() {
        lines.push(line("pages", pdf.info.pages.len().to_string()));
        lines.push(line("page-size", paper_size(*first)));
    }
    for (key, value) in [("title", &pdf.info.title), ("author", &pdf.info.author)] {
        if !value.is_empty() {
            lines.push(line(key, value.clone()));
        }
    }
    lines
}

// ---------------------------------------------------------------------------------------------------------------
// A page as a picture, and printing

/// The file and the page being read; None without an open PDF.
fn current_page(st: &AppState) -> Option<(PdfFile, usize)> {
    let pdf = st.pdf.as_ref()?;
    Some((pdf.file.clone(), pdf.layout.as_ref()?.current_page()))
}

fn picture_of(file: &PdfFile, page: usize, dpi: f64) -> Option<image::RgbaImage> {
    page_picture(file.open().ok()?.as_ref(), page, dpi)
}

pub fn copy_page(ui: &MainWindow) {
    let Some((file, page)) = with_state(|st| current_page(st)) else { return };
    in_thread(
        ui,
        move || picture_of(&file, page, COPY_DPI),
        move |ui, picture| {
            let t = tr(ui);
            let Some(picture) = picture else {
                return ui.set_info_text(t.invoke_pdf_page_failed(page as i32 + 1));
            };
            match with_state(|st| st.clipboard.copy_image(&picture)) {
                Ok(()) => ui.set_info_note(t.invoke_pdf_page_copied(page as i32 + 1)),
                Err(err) => ui.set_info_text(t.invoke_file_op_failed(err.into())),
            }
        },
    );
}

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Page,
    Whole,
}

/// The texts of these pages: what the file has itself; pages without a text are read by the plugin for images, if it can (`look`:
/// in any case). And how many have none. `begun` gets each page (from 0) before it is read.
fn texts_of(
    file: &PdfFile,
    pages: Option<usize>,
    look: bool,
    reader: Option<&plugins::Reader>,
    progress: &Arc<crate::plugins::Progress>,
    begun: impl Fn(usize, usize),
) -> Result<(Vec<(usize, String)>, i32), crate::plugins::Problem> {
    use crate::plugins::{Problem, Progress};
    let document = file.open().map_err(|_| Problem::Ended)?;
    let pages = pages.map_or(0..document.info().pages.len(), |page| page..page + 1);
    let (first, count) = (pages.start, pages.len());
    let mut texts = Vec::new();
    let mut empty = 0;
    for page in pages {
        if progress.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Problem::Cancelled);
        }
        let (before, share) = ((page - first) as f32 / count as f32, 1.0 / count as f32);
        (progress.report)(before);
        begun(page - first, count);
        let own = if look { None } else { document.text(page) };
        let text = match (own, reader) {
            (Some(text), _) => text,
            (None, Some(reader)) => {
                let Some(picture) = page_picture(document.as_ref(), page, READ_DPI) else { continue };
                let whole = Arc::clone(progress);
                let inside = Progress {
                    report: Box::new(move |part| (whole.report)(before + part * share)),
                    cancelled: Arc::clone(&progress.cancelled),
                    used: Default::default(),
                    other: None,
                };
                reader(picture, &inside)?
            }
            (None, None) => String::new(),
        };
        if text.trim().is_empty() {
            empty += 1;
        } else {
            texts.push((page, text.trim().to_string()));
        }
    }
    Ok((texts, empty))
}

/// File, page (from 0) and number of pages of the document that is open.
pub fn open_document(st: &AppState) -> Option<(PathBuf, usize, usize)> {
    let (file, page) = current_page(st)?;
    Some((file.path.to_path_buf(), page, st.pdf.as_ref()?.info.pages.len()))
}

/// Pages with their number (from 1) and text, and how many have none.
pub type Pages = Result<(Vec<(usize, String)>, i32), crate::plugins::Problem>;

/// Reads the open document in the background for somebody else; `only`: this page (from 1), 0: all. False: it was not started.
pub fn read_pages(
    ui: &MainWindow,
    path: &Path,
    only: usize,
    begun: impl Fn(usize, usize) + Send + Copy + 'static,
    then: impl FnOnce(&MainWindow, Pages) + Send + 'static,
) -> bool {
    let Some((file, _)) = with_state(|st| current_page(st)).filter(|(file, _)| *file.path == *path) else {
        return false;
    };
    let title = tr(ui).invoke_document_text(only as i32);
    let reader = plugins::text_reader();
    let work = move |progress: &Arc<crate::plugins::Progress>| {
        let begun = |page: usize, count: usize| {
            let _ = slint::invoke_from_event_loop(move || begun(page + 1, count));
        };
        texts_of(&file, only.checked_sub(1), false, reader.as_ref(), progress, begun)
    };
    plugins::in_background(ui, &title, work, move |ui, _, result: Pages| {
        then(
            ui,
            result.map(|(texts, empty)| {
                (texts.into_iter().map(|(page, text)| (page + 1, text)).collect(), empty)
            }),
        )
    })
}

/// The text of the page, or of the whole document, in a window. `look`: read it from the picture in any case.
pub fn read_text(ui: &MainWindow, part: Part, look: bool) {
    let Some((file, page)) = with_state(|st| current_page(st)) else { return };
    let title = tr(ui).invoke_document_text(if part == Part::Page { page as i32 + 1 } else { 0 });
    let reader = plugins::text_reader();
    let can_read = reader.is_some();
    let heading = tr(ui).invoke_document_page_mark("{}".into()).to_string();
    let work = move |progress: &Arc<crate::plugins::Progress>| {
        let only = (part == Part::Page).then_some(page);
        let (texts, empty) = texts_of(&file, only, look, reader.as_ref(), progress, |_, _| ())?;
        let marked = |(page, text): (usize, String)| match part {
            Part::Whole => format!("{}\n\n{text}", heading.replace("{}", &(page + 1).to_string())),
            Part::Page => text,
        };
        Ok((texts.into_iter().map(marked).collect::<Vec<_>>().join("\n\n"), empty))
    };
    plugins::in_background(ui, &title, work, move |ui, title, result| match result {
        Ok((text, 0)) => plugins::show_text(ui, title, &text),
        Ok((text, empty)) => {
            if !text.is_empty() {
                plugins::show_text(ui, title, &text);
            }
            let t = tr(ui);
            // Nothing in the file, and nobody who could read the picture: say how that is changed.
            ui.set_info_note(if can_read {
                t.invoke_plugin_no_text(title.into())
            } else {
                t.invoke_document_no_text(empty)
            });
        }
        Err(problem) => plugins::tell(ui, title, problem),
    });
}

/// The small dialog before the system's: format and resolution.
pub fn open_save(ui: &MainWindow) {
    if with_state(|st| current_page(st)).is_some() {
        ui.set_pdf_save_open(true);
    }
}

fn save_page(ui: &MainWindow, jpeg: bool) {
    let Some((file, page)) = with_state(|st| current_page(st)) else { return };
    let dpi = f64::from(ui.get_pdf_dpi().clamp(20, 1200));
    let (name, extension) = if jpeg { ("JPEG", "jpg") } else { ("PNG", "png") };
    let stem = file.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut dialog = dialogs::file_dialog()
        .set_title(tr(ui).invoke_save_as_title().as_str())
        .set_file_name(format!("{stem}-{:03}.{extension}", page + 1))
        .add_filter(name, &[extension]);
    if let Some(folder) = file.path.parent() {
        dialog = dialog.set_directory(folder);
    }
    let Some(mut target) = dialog.save_file() else { return };
    // The format was chosen before: another extension would be a lie.
    let fits = crate::image_io::format_for_path(&target);
    let format = if jpeg { image::ImageFormat::Jpeg } else { image::ImageFormat::Png };
    if fits != Some(format) {
        target.as_mut_os_string().push(format!(".{extension}"));
        // The system asked only about the name without it.
        if target.exists() {
            ui.set_info_text(tr(ui).invoke_file_op_failed(FileOpError::Exists(target).to_string().into()));
            return;
        }
    }
    let options = with_state(|st| SaveOptions {
        format,
        jpeg_quality: st.settings.jpeg_quality,
        png_compression: st.settings.png_compression,
        webp_lossless: true,
        webp_quality: 100.0,
        background: [255; 3],
    });
    ui.set_info_note(tr(ui).invoke_saving(file_name(&target).into(), -1));
    let shown = file_name(&target);
    in_thread(
        ui,
        move || {
            let picture = picture_of(&file, page, dpi).ok_or(None)?;
            // No transparency in it, so without the fourth channel.
            let picture = image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(picture).to_rgb8());
            let data = encode(&picture, &options).map_err(|err| Some(err.to_string()))?;
            crate::image_io::write_atomic(&target, &with_dpi(data, format, dpi))
                .map_err(|err| Some(err.to_string()))
        },
        move |ui, result: Result<(), Option<String>>| {
            let t = tr(ui);
            match result {
                Ok(()) => ui.set_info_note(t.invoke_saved_note(shown.into(), false)),
                Err(None) => ui.set_info_text(t.invoke_pdf_page_failed(page as i32 + 1)),
                Err(Some(err)) => ui.set_info_text(t.invoke_save_failed(shown.into(), err.into())),
            }
        },
    );
}

/// The system's print dialog: Linux and macOS get the file itself, Windows its pages as pictures.
pub fn print(ui: &MainWindow) {
    let found = with_state(|st| {
        let (file, page) = current_page(st)?;
        let pdf = st.pdf.as_ref()?;
        Some((file, pdf.info.pages.clone(), page))
    });
    let Some((file, pages, page)) = found else { return };
    in_thread(
        ui,
        move || {
            let title = file_name(&file.path);
            #[cfg(windows)]
            return crate::print::print_pages(&pages, page, &title, |document_page| {
                picture_of(&file, document_page, PRINT_DPI)
            });
            #[cfg(not(windows))]
            {
                let _ = page;
                let landscape = pages.first().is_some_and(|(w, h)| w > h);
                let mut start = [0; 5];
                let is_pdf = std::fs::File::open(&file.path)
                    .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut start))
                    .is_ok_and(|()| &start == b"%PDF-");
                if is_pdf {
                    return crate::print::print_pdf(&file.path, landscape, &title);
                }
                // Another kind of document: its pages as pictures.
                let document = file.open().map_err(|_| title.clone())?;
                let picture = |page| page_picture(document.as_ref(), page, PRINT_PICTURE_DPI);
                let made = crate::print::pages_as_pdf(&pages, picture)?;
                let path =
                    std::env::temp_dir().join(format!("exoimageviewer-pages-{}.pdf", std::process::id()));
                std::fs::write(&path, made).map_err(|err| err.to_string())?;
                let result = crate::print::print_pdf(&path, landscape, &title);
                // (Preview of macOS still needs it.)
                if cfg!(target_os = "linux") {
                    let _ = std::fs::remove_file(&path);
                }
                result
            }
        },
        |ui, result| {
            use crate::print::PrintOutcome;
            match result {
                Ok(PrintOutcome::Printed) => ui.set_info_note(tr(ui).invoke_print_sent()),
                Ok(PrintOutcome::Cancelled) => {}
                Err(err) => ui.set_info_text(tr(ui).invoke_print_failed(err.into())),
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_put_together() {
        let layout = Layout::new(vec![(75.0, 75.0); 2], (120.0, 150.0), 1.0, Fit::Free(1.0));
        let grey = slint::Color::from_rgb_u8(9, 9, 9);
        let (seen, _) = layout.tiles();
        assert_eq!((seen.len(), layout.page_size(0)), (2, (100, 100)));
        let red = image::RgbaImage::from_pixel(100, 100, image::Rgba([255, 0, 0, 255]));
        // The first page as it should be, the second one only from half the zoom, and blue.
        let old = Tile { page: 1, page_w: 50, page_h: 50, x: 0, y: 0, w: 50, h: 50 };
        let blue = image::RgbaImage::from_pixel(50, 50, image::Rgba([0, 0, 255, 255]));
        let pieces = [(seen[0], red), (old, blue)];
        let buffer = compose(&layout, &pieces, &[], (120.0, 150.0), grey);
        let at = |x: usize, y: usize| {
            let pixel = buffer.as_slice()[y * 120 + x];
            [pixel.r, pixel.g, pixel.b]
        };
        assert_eq!(at(2, 2), [9, 9, 9]);
        assert_eq!(at(9, 50), [150, 150, 150], "the edge of the paper");
        assert_eq!((at(10, 10), at(109, 109)), ([255, 0, 0], [255, 0, 0]));
        assert_eq!((at(10, 120), at(109, 149)), ([0, 0, 255], [0, 0, 255]));
        let empty = compose(&layout, &[], &[1], (120.0, 150.0), grey);
        assert_eq!(empty.as_slice()[60 * 120 + 60].r, 255, "white until it is drawn");
        assert_eq!(empty.as_slice()[140 * 120 + 60].r, 225, "a page that cannot be drawn");
    }

    #[test]
    fn paper_in_millimetres() {
        assert_eq!(paper_size((595.276, 841.89)), "210 × 297 mm");
    }
}
