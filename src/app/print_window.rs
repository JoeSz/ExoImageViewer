// The print window (round 2, task 18; round 4, task 42): how the image is laid on the paper, then the system's print
// dialog (or quick print) on a worker thread.

use super::*;
use crate::print::{Layout, PageSetup, Placement as OnPaper, PrintFit, PrintOutcome};
use crate::{PaperRect, PrintPreview, PrintWindow};

const MM_PER_INCH: f64 = 25.4;

/// What can stand below the image.
#[derive(Default)]
struct Texts {
    name: String,
    date: String,
}

thread_local! {
    /// Created on first use, then hidden / shown.
    static PRINT_WINDOW: RefCell<Option<PrintWindow>> = const { RefCell::new(None) };
    static TEXTS: RefCell<Texts> = RefCell::default();
}

pub fn connect(ui: &MainWindow) {
    ui.on_open_print(action(ui, |ui| {
        if ui.get_modal() || ui.get_video_open() {
            return;
        }
        if ui.get_pdf_open() {
            pdf::print(ui);
            return;
        }
        open(ui);
    }));
    ui.on_print_raise(|| {
        with_window(|window| {
            let _ = window.show();
        });
    });
}

pub fn dress() {
    with_window(skins::dress);
}

/// Closes the window; nothing is printed.
pub fn close(ui: &MainWindow) {
    if ui.get_print_open() {
        ui.set_print_open(false);
        with_window(|window| {
            let _ = window.hide();
        });
    }
}

fn with_window<R>(f: impl FnOnce(&PrintWindow) -> R) -> Option<R> {
    PRINT_WINDOW.with(|cell| cell.borrow().as_ref().map(f))
}

fn open(ui: &MainWindow) {
    tone::settle(ui);
    let found = with_state(|st| {
        st.current_image()?;
        let path = st.shown.as_ref().map(|shown| shown.loaded.path.clone());
        Some((st.settings.clone(), path))
    });
    let Some((settings, path)) = found else { return };
    if with_window(|_| ()).is_none() {
        match create(ui) {
            Ok(window) => PRINT_WINDOW.with(|cell| *cell.borrow_mut() = Some(window)),
            Err(err) => {
                eprintln!("exoimageviewer: cannot open the print window: {err}");
                return;
            }
        }
    }
    let texts = path.as_ref().map(|path| Texts {
        name: file_name(path),
        // When the photo was taken, else the date of the file.
        date: crate::batch::read_facts(path)
            .date(crate::batch::naming::DateSource::ExifOrModified)
            .format("%Y-%m-%d")
            .to_string(),
    });
    TEXTS.with(|cell| *cell.borrow_mut() = texts.unwrap_or_default());
    let dpi = path.and_then(|path| crate::print::file_dpi(&path)).unwrap_or(crate::print::DEFAULT_DPI);
    let print = &settings.print;
    with_window(|window| {
        let inches = print.inches.unwrap_or_else(crate::print::inches_usual);
        let fit = crate::print::ALL_FITS.iter().position(|fit| *fit == settings.print_fit).unwrap_or(1);
        window.set_fit_index(fit as i32);
        window.set_dpi_text(format!("{}", (dpi * 10.0).round() / 10.0).into());
        window.set_orientation(0);
        window.set_place(i32::from(print.place[1]) * 3 + i32::from(print.place[0]));
        window.set_inches(inches);
        set_margins(window, print.margins_mm, inches);
        window.set_own_width(length_text(print.width_mm, inches).into());
        window.set_caption_name(print.caption_name);
        window.set_caption_date(print.caption_date);
        window.set_copies(1);
        // (macOS: the copies are chosen in Preview.)
        window.set_copies_available(!cfg!(target_os = "macos"));
        window.set_quick_available(crate::print::quick_print_available());
        let paper = crate::print::PAPERS.iter().position(|paper| paper.key == settings.print_paper);
        list_papers(ui, window);
        window.set_paper_index(paper.map_or(0, |index| index as i32 + 1));
        follow(window, false);
        update(ui, window);
    });
    ui.set_print_open(true);
    with_window(|window| dialogs::show_centred(ui, window, (860.0, 600.0)));
    crate::theme::keep_above("print", "main");
    // The paper of the printer may have been changed since the last time.
    let weak = ui.as_weak();
    let _ = std::thread::Builder::new().name("paper".into()).spawn(move || {
        crate::print::ask_system_paper();
        let _ = weak.upgrade_in_event_loop(|ui| {
            if ui.get_print_open() {
                with_window(|window| {
                    let index = window.get_paper_index();
                    list_papers(&ui, window);
                    window.set_paper_index(index);
                    update(&ui, window);
                });
            }
        });
    });
}

fn create(ui: &MainWindow) -> Result<PrintWindow, slint::PlatformError> {
    crate::theme::name_window(ui.window(), "");
    let window = PrintWindow::new()?;
    crate::theme::name_window(window.window(), "print");
    skins::dress(&window);

    // Runs `f` with both windows.
    let both = |f: fn(&MainWindow, &PrintWindow)| {
        let (main, window) = (ui.as_weak(), window.as_weak());
        move || {
            if let (Some(ui), Some(window)) = (main.upgrade(), window.upgrade()) {
                f(&ui, &window);
            }
        }
    };
    window.on_changed(both(update));
    let (by_width, by_height) = (
        both(|ui, window| {
            follow(window, false);
            update(ui, window);
        }),
        both(|ui, window| {
            follow(window, true);
            update(ui, window);
        }),
    );
    window.on_sized(move |height| if height { by_height() } else { by_width() });
    let (centimetres, inches) =
        (both(|ui, window| change_unit(ui, window, false)), both(|ui, window| change_unit(ui, window, true)));
    window.on_unit_chosen(move |wanted| if wanted { inches() } else { centimetres() });
    let (dialog, quick) =
        (both(|ui, window| start(ui, window, false)), both(|ui, window| start(ui, window, true)));
    window.on_print(move |at_once| {
        if !is_saving() {
            if at_once {
                quick();
            } else {
                dialog();
            }
        }
    });
    window.on_cancelled(both(|ui, _| close(ui)));
    let weak = ui.as_weak();
    window.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_print_open(false);
        }
        slint::CloseRequestResponse::HideWindow
    });
    Ok(window)
}

/// The papers for the drop-down list: the one of the printer, then all others.
fn list_papers(ui: &MainWindow, window: &PrintWindow) {
    let own = crate::print::paper_name(&crate::print::system_paper());
    let mut names = vec![tr(ui).invoke_printer_paper(own.into())];
    names.extend(crate::print::PAPERS.iter().map(|paper| paper.name.into()));
    window.set_papers(ModelRc::new(VecModel::from(names)));
}

// ---------------------------------------------------------------------------------------------------------------
// Lengths: typed in centimetres or inches, kept in millimetres

/// "2.5", "2,5"; None: no sensible number.
fn number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse::<f64>().ok().filter(|number| number.is_finite())
}

fn length(text: &str, inches: bool) -> Option<f64> {
    number(text).map(|value| value * if inches { MM_PER_INCH } else { 10.0 })
}

/// For the fields: exact enough to come back unchanged from the other unit.
fn length_text(mm: f64, inches: bool) -> String {
    rounded(mm, inches, if inches { 1000.0 } else { 100.0 })
}

fn rounded(mm: f64, inches: bool, steps: f64) -> String {
    let value = mm / if inches { MM_PER_INCH } else { 10.0 };
    format!("{}", (value * steps).round() / steps)
}

fn set_margins(window: &PrintWindow, margins: [f64; 4], inches: bool) {
    let [left, top, right, bottom] = margins.map(|mm| length_text(mm, inches).into());
    window.set_margin_left(left);
    window.set_margin_top(top);
    window.set_margin_right(right);
    window.set_margin_bottom(bottom);
}

/// Left, top, right, bottom; a field without a number counts as 0.
fn margins_of(window: &PrintWindow) -> [f64; 4] {
    let range = crate::settings::PrintSettings::MARGIN;
    [window.get_margin_left(), window.get_margin_top(), window.get_margin_right(), window.get_margin_bottom()]
        .map(|text| length(&text, window.get_inches()).unwrap_or(0.0).clamp(*range.start(), *range.end()))
}

fn image_size() -> Option<(u32, u32)> {
    with_state(|st| st.current_image().map(|img| (img.width(), img.height())))
}

/// The own size keeps the shape of the image: the other field follows the typed one.
fn follow(window: &PrintWindow, height_typed: bool) {
    let Some((w, h)) = image_size() else { return };
    let shape = f64::from(w) / f64::from(h.max(1));
    let inches = window.get_inches();
    if height_typed {
        if let Some(height) = length(&window.get_own_height(), inches).filter(|mm| *mm > 0.0) {
            window.set_own_width(length_text(height * shape, inches).into());
        }
    } else if let Some(width) = length(&window.get_own_width(), inches).filter(|mm| *mm > 0.0) {
        window.set_own_height(length_text(width / shape, inches).into());
    }
}

/// The typed lengths stay the same, only their numbers change.
fn change_unit(ui: &MainWindow, window: &PrintWindow, inches: bool) {
    if window.get_inches() != inches {
        let (margins, width) = (margins_of(window), own_width_of(window));
        window.set_inches(inches);
        set_margins(window, margins, inches);
        window.set_own_width(length_text(width, inches).into());
        follow(window, false);
        update(ui, window);
    }
}

fn own_width_of(window: &PrintWindow) -> f64 {
    let range = crate::settings::PrintSettings::WIDTH;
    length(&window.get_own_width(), window.get_inches())
        .filter(|mm| *mm > 0.0)
        .map_or(100.0, |mm| mm.clamp(*range.start(), *range.end()))
}

// ---------------------------------------------------------------------------------------------------------------
// The layout and its preview

fn layout_of(window: &PrintWindow) -> Layout {
    let paper = usize::try_from(window.get_paper_index() - 1).ok();
    let place = window.get_place().clamp(0, 8) as u8;
    Layout {
        // The default when the field holds no sensible number.
        dpi: number(&window.get_dpi_text())
            .filter(|dpi| (1.0..=10000.0).contains(dpi))
            .unwrap_or(crate::print::DEFAULT_DPI),
        fit: crate::print::ALL_FITS.get(window.get_fit_index().max(0) as usize).copied().unwrap_or_default(),
        landscape: match window.get_orientation() {
            0 => image_size().is_some_and(|(w, h)| w > h),
            chosen => chosen == 2,
        },
        paper: paper.and_then(|index| crate::print::PAPERS.get(index)),
        place: [place % 3, place / 3],
        margins: margins_of(window),
        own_width: own_width_of(window),
        copies: window.get_copies().max(1) as u32,
    }
}

fn caption_of(window: &PrintWindow) -> Option<image::RgbaImage> {
    let text = TEXTS.with(|cell| {
        let texts = cell.borrow();
        let wanted = [(window.get_caption_name(), &texts.name), (window.get_caption_date(), &texts.date)];
        let parts: Vec<&str> = wanted.iter().filter(|(on, _)| *on).map(|(_, text)| text.as_str()).collect();
        parts.join("   ")
    });
    crate::print::caption_picture(&text)
}

/// The preview and the printed size.
fn update(ui: &MainWindow, window: &PrintWindow) {
    let Some(size) = image_size() else { return };
    let layout = layout_of(window);
    let page = layout.page();
    let caption = caption_of(window);
    let places = layout.arrange(size, caption.as_ref().map(image::RgbaImage::dimensions), &page);
    let picture = with_state(|st| small_picture(st, size, places.picture.crop));
    if let Some(picture) = picture {
        window.set_preview(PrintPreview {
            picture: slint_image(&picture),
            ratio: (page.width_mm / page.height_mm) as f32,
            place: on_page(&places.picture, &page),
            area: part_of(
                &page,
                (page.margin_left_mm, page.margin_top_mm),
                (
                    page.width_mm - page.margin_left_mm - page.margin_right_mm,
                    page.height_mm - page.margin_top_mm - page.margin_bottom_mm,
                ),
            ),
            caption: caption
                .zip(places.caption)
                .map(|(text, place)| small_text(&text, &place, &page))
                .unwrap_or_default(),
            caption_place: places.caption.map(|place| on_page(&place, &page)).unwrap_or_default(),
        });
    }
    let inches = window.get_inches();
    let picture = places.picture;
    let smaller = matches!(layout.fit, PrintFit::OriginalSize | PrintFit::OwnSize)
        && layout.wished(size).0 > picture.w_mm + 0.05;
    let text = |mm: f64| rounded(mm, inches, 100.0).into();
    window.set_size_text(tr(ui).invoke_print_size(text(picture.w_mm), text(picture.h_mm), inches, smaller));
}

/// The caption about as small as it is shown: letters made smaller while they are drawn cannot be read.
fn small_text(text: &image::RgbaImage, place: &OnPaper, page: &PageSetup) -> slint::Image {
    let longer_side = page.width_mm.max(page.height_mm);
    let width = (place.w_mm / longer_side * 1000.0).round().max(1.0) as u32;
    let height = (place.h_mm / longer_side * 1000.0).round().max(1.0) as u32;
    slint_image(&image::imageops::resize(text, width, height, image::imageops::FilterType::Triangle))
}

fn on_page(place: &OnPaper, page: &PageSetup) -> PaperRect {
    part_of(page, (place.x_mm, place.y_mm), (place.w_mm, place.h_mm))
}

fn part_of(page: &PageSetup, at: (f64, f64), size: (f64, f64)) -> PaperRect {
    PaperRect {
        x: (at.0 / page.width_mm) as f32,
        y: (at.1 / page.height_mm) as f32,
        w: (size.0.max(0.0) / page.width_mm) as f32,
        h: (size.1.max(0.0) / page.height_mm) as f32,
    }
}

/// The part of the image that will be printed, small. Paper is white.
fn small_picture(st: &AppState, (w, h): (u32, u32), crop: (u32, u32, u32, u32)) -> Option<image::RgbaImage> {
    // Twice the size it is shown in, for high resolution screens.
    let small = small_copy(st, 1000.0, 1000.0, [255; 4])?;
    let (cx, cy, cw, ch) = crop;
    let scaled =
        |v: u32, small: u32, full: u32| (f64::from(v) * f64::from(small) / f64::from(full)).round() as u32;
    let (sw, sh) = small.dimensions();
    let part = image::imageops::crop_imm(
        &small,
        scaled(cx, sw, w),
        scaled(cy, sh, h),
        scaled(cw, sw, w).max(1),
        scaled(ch, sh, h).max(1),
    );
    Some(part.to_image())
}

fn start(ui: &MainWindow, window: &PrintWindow, quick: bool) {
    let layout = layout_of(window);
    let caption = caption_of(window);
    let used = crate::settings::PrintSettings {
        place: layout.place,
        margins_mm: layout.margins,
        width_mm: layout.own_width,
        inches: Some(window.get_inches()),
        caption_name: window.get_caption_name(),
        caption_date: window.get_caption_date(),
    };
    close(ui);
    let job = with_state(|st| {
        st.settings.print_fit = layout.fit;
        st.settings.print_paper = layout.paper.map(|paper| paper.key.to_string()).unwrap_or_default();
        st.settings.print = used;
        let (img, own) = (st.current_image()?.clone(), super::colours::of_shown(st).cloned());
        let title =
            st.shown.as_ref().map(|s| file_name(&s.loaded.path)).unwrap_or_else(|| "ExoImageViewer".into());
        Some((img, own, title))
    });
    let Some((img, own, title)) = job else { return };
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new().name("print".into()).spawn(move || {
        let rgba = super::colours::usual(img, own.as_ref()).to_rgba8();
        let result = if quick {
            crate::print::quick_print(&rgba, caption.as_ref(), layout, &title).map(|()| PrintOutcome::Printed)
        } else {
            crate::print::print_with_dialog(&rgba, caption.as_ref(), layout, &title)
        };
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(PrintOutcome::Printed) => ui.set_info_note(tr(&ui).invoke_print_sent()),
            Ok(PrintOutcome::Cancelled) => {}
            Err(err) => ui.set_info_text(tr(&ui).invoke_print_failed(err.into())),
        });
    });
    if let Err(err) = spawned {
        ui.set_info_text(tr(ui).invoke_print_failed(err.to_string().into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_lengths() {
        assert_eq!(length("2,5", false), Some(25.0));
        assert_eq!(length(" 0.5 ", true), Some(12.7));
        assert_eq!(length("", false), None);
        assert_eq!(length("inf", false), None);
        assert_eq!(length_text(25.0, false), "2.5");
        assert_eq!(length_text(100.0, false), "10");
        assert_eq!(length_text(12.7, true), "0.5");
        // Back and forth in the other unit.
        for mm in [5.0, 89.0, 150.0, 297.0] {
            let there = length(&length_text(mm, true), true).unwrap();
            assert_eq!(length_text(there, false), length_text(mm, false));
        }
    }
}
