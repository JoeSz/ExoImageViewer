// The strip with the small pictures of the folder (ui/strip.slint): gives it those that are to be seen. It is made when
// it is switched on, and all of it goes when it is switched off.

use super::*;
use crate::thumbs::{side_for, Thumbs};
use crate::StripPicture;

/// Memory for the small pictures.
const BUDGET: usize = 48_000_000;
pub const SMALLEST: u32 = 48;
pub const LARGEST: u32 = 400;

struct Strip {
    thumbs: Thumbs,
    /// The places in the folder that are to be seen: the first one and how many.
    seen: (usize, usize),
    /// What the window has now, and in which size.
    given: Vec<(PathBuf, Option<u32>)>,
    from: usize,
    side: u32,
    model: Rc<VecModel<StripPicture>>,
    wait: slint::Timer,
}

thread_local! {
    static STRIP: RefCell<Option<Strip>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow, settings: &Settings) {
    ui.set_show_strip(settings.show_strip);
    ui.set_strip_side(settings.strip_side.clamp(SMALLEST, LARGEST) as f32);
    ui.on_strip_toggled(action(ui, |ui| {
        with_state(|st| {
            st.settings.show_strip = ui.get_show_strip();
            follow(ui, st);
        });
        bars::refresh(ui);
        ui.invoke_focus_canvas();
    }));
    let weak = ui.as_weak();
    ui.on_strip_seen(move |first, count| {
        let Some(ui) = weak.upgrade() else { return };
        STRIP.with_borrow_mut(|strip| {
            if let Some(strip) = strip {
                strip.seen = (first.max(0) as usize, count.max(0) as usize);
            }
        });
        with_state(|st| follow(&ui, st));
    });
    ui.on_strip_gone(action(ui, |ui| with_state(|st| follow(ui, st))));
    let weak = ui.as_weak();
    ui.on_strip_side_dragged(move || {
        // Sharper pictures when the mouse rests for a moment.
        let weak = weak.clone();
        STRIP.with_borrow(|strip| {
            let Some(strip) = strip else { return };
            strip.wait.start(slint::TimerMode::SingleShot, Duration::from_millis(150), move || {
                if let Some(ui) = weak.upgrade() {
                    with_state(|st| follow(&ui, st));
                }
            });
        });
    });
    ui.on_strip_side_chosen(action(ui, |ui| {
        with_state(|st| {
            st.settings.strip_side = ui.get_strip_side().round() as u32;
            follow(ui, st);
        });
        ui.invoke_focus_canvas();
    }));
    let weak = ui.as_weak();
    ui.on_strip_chosen(move |place| {
        let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) else { return };
        let path = with_state(|st| st.folder.as_ref()?.part(place.max(0) as usize, 1).first().cloned());
        if let Some(path) = path {
            guarded(&ui, AfterAsk::Pick(path));
        }
        ui.invoke_focus_canvas();
    });
}

/// The strip shows the folder as it is now. Costs nothing when nothing has changed.
pub fn follow(ui: &MainWindow, st: &AppState) {
    let folder = st.folder.as_ref().filter(|folder| !folder.is_empty());
    STRIP.with_borrow_mut(|strip| {
        // (It keeps its pictures until it has slid out.)
        if !ui.get_show_strip() && !ui.get_strip_there() {
            if strip.take().is_some() {
                ui.set_strip_pictures(ModelRc::default());
                ui.set_strip_count(0);
            }
            return;
        }
        let strip = strip.get_or_insert_with(|| Strip::new(ui));
        let count = folder.map_or(0, FolderList::len);
        let current = folder.map_or(0, |folder| folder.position() - 1);
        ui.set_strip_count(count as i32);
        ui.set_strip_current(current as i32);
        // Saved by this program or by another one: the picture is an old one.
        if let Some(shown) = &st.shown {
            if strip.thumbs.is_old(&shown.loaded.path, shown.loaded.modified) {
                strip.thumbs.forget(&shown.loaded.path);
                strip.side = 0;
            }
        }
        let paths = folder.map_or(&[][..], |folder| folder.part(strip.seen.0, strip.seen.1));
        let side = side_for(f64::from(ui.get_strip_side()) * place::scale(ui.window()));
        let same = strip.given.len() == paths.len()
            && strip.given.iter().zip(paths).all(|((given, _), path)| given == path);
        if same && strip.side == side && strip.from == strip.seen.0 {
            return;
        }
        strip.side = side;
        if !same || strip.from != strip.seen.0 {
            strip.from = strip.seen.0;
            strip.given = paths.iter().map(|path| (path.clone(), None)).collect();
            let row = |path: &PathBuf| StripPicture { name: file_name(path).into(), ..Default::default() };
            strip.model = Rc::new(VecModel::from_iter(paths.iter().map(row)));
            strip.fill();
            ui.set_strip_pictures_from(strip.from as i32);
            ui.set_strip_pictures(strip.model.clone().into());
        }
        // Those on the screen first, then those beside them.
        let mut wanted = paths.to_vec();
        if let Some(folder) = folder {
            let (first, count) = strip.seen;
            wanted.extend_from_slice(folder.part(first + count, count / 2));
            let before = first.saturating_sub(count / 2);
            wanted.extend_from_slice(folder.part(before, first - before));
        }
        strip.thumbs.want(&wanted, side);
    });
}

/// A small one of this encrypted picture: it is there already, and needs not be decrypted once more.
pub fn give(path: &Path, picture: &image::DynamicImage) {
    STRIP.with_borrow_mut(|strip| {
        let Some(strip) = strip else { return };
        let small = crate::sealed::with_sign(picture, LARGEST);
        let small = slint::SharedPixelBuffer::clone_from_slice(small.as_raw(), small.width(), small.height());
        let modified = std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
        strip.thumbs.put(path, small, modified);
        strip.fill();
    });
}

/// The file was written by this program.
pub fn changed(path: &Path) {
    STRIP.with_borrow_mut(|strip| {
        if let Some(strip) = strip {
            strip.thumbs.forget(path);
            strip.side = 0;
        }
    });
}

/// The encrypted ones without a picture are tried again.
pub fn unlock() {
    STRIP.with_borrow_mut(|strip| {
        if let Some(strip) = strip {
            strip.thumbs.forget_padlocks();
            strip.side = 0;
        }
    });
}

/// Everything again from the disk.
pub fn forget_all() {
    STRIP.with_borrow_mut(|strip| {
        if let Some(strip) = strip {
            strip.thumbs.forget_all();
            strip.side = 0;
        }
    });
}

impl Strip {
    fn new(ui: &MainWindow) -> Strip {
        let side = f64::from(ui.get_strip_side()) + 6.0;
        let fitting = (f64::from(ui.get_canvas_width()) / side).ceil() as usize + 1;
        Strip {
            thumbs: Thumbs::new(BUDGET, || {
                let _ = slint::invoke_from_event_loop(arrived);
            }),
            seen: (0, fitting),
            given: Vec::new(),
            from: 0,
            side: 0,
            model: Rc::default(),
            wait: slint::Timer::default(),
        }
    }

    /// Puts what is ready into the row.
    fn fill(&mut self) {
        for (row, (path, had)) in self.given.iter_mut().enumerate() {
            let Some((picture, side)) = self.thumbs.get(path) else { continue };
            if *had == Some(side) {
                continue;
            }
            *had = Some(side);
            let Some(mut item) = self.model.row_data(row) else { continue };
            item.ready = picture.is_some();
            item.broken = picture.is_none();
            item.picture = picture.map(slint::Image::from_rgba8).unwrap_or_default();
            self.model.set_row_data(row, item);
        }
    }
}

fn arrived() {
    STRIP.with_borrow_mut(|strip| {
        if let Some(strip) = strip {
            strip.fill();
        }
    });
}
