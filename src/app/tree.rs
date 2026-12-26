// The left sidebar: the folder tree (ui/tree.slint). A click on a folder shows its pictures. It is only for choosing where to
// look; nothing is moved or deleted here. The folders themselves: src/tree.rs.

use super::*;
use crate::tree::{Kind, Row, Tree};
use crate::TreeRow;

pub const WIDTHS: (u32, u32) = (140, 600);

#[derive(Default)]
struct Shown {
    tree: Tree,
    /// The rows that the window has.
    rows: Vec<Row>,
    /// The beginnings are being looked for.
    starting: bool,
    started: bool,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::default();
}

pub fn connect(ui: &MainWindow, settings: &Settings) {
    ui.set_show_tree(settings.show_tree);
    ui.set_tree_slides_in(settings.show_tree);
    ui.set_tree_width(settings.tree_width.clamp(WIDTHS.0, WIDTHS.1) as f32);
    ui.on_tree_toggled(action(ui, |ui| {
        with_state(|st| {
            st.settings.show_tree = ui.get_show_tree();
            follow(ui, st);
        });
        bars::refresh(ui);
        ui.invoke_focus_canvas();
    }));
    ui.on_tree_width_chosen(action(ui, |ui| {
        with_state(|st| st.settings.tree_width = ui.get_tree_width().round() as u32);
        ui.invoke_focus_canvas();
    }));
    let weak = ui.as_weak();
    ui.on_tree_opened(move |place| {
        let Some(ui) = weak.upgrade() else { return };
        SHOWN.with_borrow_mut(|shown| {
            if let Some(row) = shown.rows.get(place.max(0) as usize).filter(|row| row.open.is_some()) {
                let (root, path) = (row.root, row.path.clone());
                shown.tree.toggle(root, &path);
            }
        });
        show(&ui, false);
        ui.invoke_focus_canvas();
    });
    let weak = ui.as_weak();
    ui.on_tree_chosen(move |place| {
        let Some(ui) = weak.upgrade().filter(|ui| !is_saving() && !ui.get_modal()) else { return };
        let row = SHOWN.with_borrow(|shown| shown.rows.get(place.max(0) as usize).cloned());
        if let Some(row) = row {
            // (The row is marked by `follow` when the folder is really shown: the user may want to save first.)
            guarded(&ui, AfterAsk::Folder(row.root, row.path));
        }
        ui.invoke_focus_canvas();
    });
}

/// The user has gone into this folder through this beginning of the tree.
pub fn go(ui: &MainWindow, root: usize, path: &Path) {
    SHOWN.with_borrow_mut(|shown| shown.tree.choose(root, path));
    open_path(ui, path);
    show(ui, false);
}

/// The tree goes with the folder that is shown. Costs nothing when it is still the same one.
pub fn follow(ui: &MainWindow, st: &AppState) {
    if !ui.get_show_tree() {
        return;
    }
    let first =
        SHOWN.with_borrow_mut(|shown| !shown.started && !std::mem::replace(&mut shown.starting, true));
    if first {
        begin(ui, st.settings.favorites.iter().flatten().cloned().collect());
    }
    let Some(folder) = st.folder.as_ref().and_then(|folder| std::path::absolute(folder.dir()).ok()) else {
        return;
    };
    if SHOWN.with_borrow_mut(|shown| shown.started && shown.tree.follow(&folder)) {
        show(ui, true);
    }
}

/// Looks for drives and favourites, in the background.
fn begin(ui: &MainWindow, favorites: Vec<PathBuf>) {
    in_thread(
        ui,
        move || crate::tree::roots(&favorites),
        |ui, roots| {
            SHOWN.with_borrow_mut(|shown| {
                *shown = Shown { tree: Tree::new(roots), started: true, ..Shown::default() };
            });
            show(ui, true);
            with_state(|st| follow(ui, st));
        },
    );
}

/// F5, and other favourites in the settings: everything is read again.
pub fn refresh(ui: &MainWindow, other_roots: bool) {
    SHOWN.with_borrow_mut(|shown| {
        if other_roots {
            *shown = Shown::default();
        } else {
            shown.tree.forget();
        }
    });
    if other_roots {
        with_state(|st| follow(ui, st));
    } else {
        read_missing(ui);
    }
}

/// Reads what is open and not known yet; the rows come when it is there.
fn read_missing(ui: &MainWindow) {
    for folder in SHOWN.with_borrow_mut(|shown| shown.tree.wanted()) {
        let work = move || (crate::tree::read_folder(&folder), folder);
        in_thread(ui, work, |ui, (children, folder)| {
            SHOWN.with_borrow_mut(|shown| shown.tree.filled(&folder, children));
            show(ui, true);
        });
    }
}

/// `to_chosen`: the marked row is brought into view if it is at another place than before.
fn show(ui: &MainWindow, to_chosen: bool) {
    let chosen = |rows: &[Row]| rows.iter().position(|row| row.chosen);
    let (rows, before) = SHOWN.with_borrow_mut(|shown| {
        let rows = shown.tree.rows();
        let before = chosen(&shown.rows);
        if shown.rows == rows {
            return (None, before);
        }
        shown.rows.clone_from(&rows);
        (Some(rows), before)
    });
    if let Some(rows) = rows {
        let now = chosen(&rows);
        let row = |(place, row): (usize, &Row)| TreeRow {
            name: row.name.as_str().into(),
            path: row.path.display().to_string().into(),
            level: row.level as i32,
            kind: match row.kind {
                Kind::Folder => 0,
                Kind::Favorite => 1,
                Kind::Home => 2,
                Kind::Pictures => 3,
                Kind::Drive => 4,
            },
            state: row.open.map_or(0, |open| 1 + i32::from(open)),
            chosen: row.chosen,
            // A line between the favourites and the rest.
            line: place > 0
                && row.level == 0
                && (row.kind != Kind::Favorite)
                && rows[place - 1].root != row.root
                && rows.iter().any(|other| other.root + 1 == row.root && other.kind == Kind::Favorite),
        };
        let model: Vec<TreeRow> = rows.iter().enumerate().map(row).collect();
        ui.set_tree_rows(ModelRc::new(VecModel::from(model)));
        if let Some(now) = now.filter(|now| to_chosen && Some(*now) != before) {
            ui.invoke_tree_show_row(now as i32);
        }
    }
    read_missing(ui);
}
