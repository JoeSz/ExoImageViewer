// The chosen skin on all windows, and the "Appearance" page of the settings. What a skin is: src/skin.rs, docs/skins.md.

use std::cell::Cell;

use slint::{Color, Global, Image};

use super::*;
use crate::skin::{Colors, Problem, Rgb, Skin};
use crate::{Icons, SkinColors, SkinRow};

/// The names of the icons that a skin can bring, in the order of `Icons` in ui/icons.slint.
pub const ICONS: [&str; 65] = [
    "batch",
    "color-picker",
    "document-edit",
    "document-open",
    "document-print",
    "document-save",
    "document-save-as",
    "draw-area",
    "draw-arrow",
    "draw-bubble",
    "draw-ellipse",
    "draw-eraser",
    "draw-fill",
    "draw-line",
    "draw-marker",
    "draw-number",
    "draw-pen",
    "draw-picture",
    "draw-rect",
    "draw-redact",
    "draw-select",
    "draw-text",
    "drive",
    "edit-delete",
    "edit-redo",
    "edit-undo",
    "folder",
    "folder-favorite",
    "folder-home",
    "folder-pictures",
    "folder-tree",
    "go-next",
    "go-previous",
    "image-draw",
    "magnifier",
    "state-no",
    "object-flip-horizontal",
    "object-flip-vertical",
    "object-rotate-left",
    "object-rotate-right",
    "only-picture",
    "open-picture",
    "pencil",
    "place-here",
    "place-internet",
    "place-network",
    "program",
    "screenshot-all-monitors",
    "select-shape",
    "settings",
    "show-menubar",
    "sidebar",
    "thumbnail-strip",
    "transform-crop",
    "transform-rotate",
    "transform-scale",
    "view-compare",
    "view-fullscreen",
    "view-refresh",
    "state-yes",
    "zoom-fit-best",
    "zoom-fit-width",
    "zoom-in",
    "zoom-original",
    "zoom-out",
];

/// What the icon sets of Linux call them, where that is another name; the first one that is there is taken.
const ALSO: [(&str, &[&str]); 28] = [
    ("color-picker", &["color-select"]),
    ("draw-area", &["select-rectangular"]),
    ("draw-bubble", &["edit-comment"]),
    ("draw-fill", &["fill-color", "color-fill"]),
    ("draw-marker", &["draw-highlight"]),
    ("draw-pen", &["draw-freehand"]),
    ("draw-picture", &["insert-image"]),
    ("draw-rect", &["draw-rectangle"]),
    ("draw-select", &["tool-pointer", "cursor-arrow"]),
    ("draw-text", &["insert-text"]),
    ("drive", &["drive-harddisk"]),
    ("folder-favorite", &["folder-favorites", "folder-bookmark"]),
    ("folder-home", &["user-home", "go-home"]),
    ("folder-tree", &["view-list-tree", "view-sidetree"]),
    ("image-draw", &["draw-brush"]),
    ("magnifier", &["edit-find"]),
    ("only-picture", &["image-x-generic"]),
    ("pencil", &["edit-rename"]),
    ("program", &["application-x-executable", "system-run"]),
    ("screenshot-all-monitors", &["applets-screenshooter", "camera-photo"]),
    ("select-shape", &["edit-select-lasso"]),
    ("settings", &["settings-configure", "configure", "preferences-system"]),
    ("show-menubar", &["application-menu", "show-menu", "open-menu"]),
    ("sidebar", &["sidebar-show-right", "view-right-pane"]),
    ("thumbnail-strip", &["view-preview"]),
    ("transform-crop", &["image-crop"]),
    ("transform-scale", &["image-resize"]),
    ("view-compare", &["view-split-left-right", "view-dual"]),
];

/// The icons in the small pictures of the list (`built-in-sample` in ui/icons.slint).
const SAMPLES: [&str; 4] = ["document-open", "zoom-in", "object-rotate-right", "transform-crop"];

/// What the windows look like now; a window that is made later gets the same.
#[derive(Clone, Default)]
struct Dress {
    /// 0 as the system, 1 light, 2 dark.
    scheme: i32,
    colors: SkinColors,
    icons: ModelRc<Image>,
}

thread_local! {
    static DRESS: RefCell<Dress> = RefCell::default();
    /// Chosen in the settings, which are still open.
    static TRIED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The folders of the skins in the list, "" = without.
    static LIST: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The colours are being changed: Qt then says that the system has changed.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn chosen() -> String {
    TRIED.with_borrow(Clone::clone).unwrap_or_else(|| with_state(|st| st.settings.skin.clone()))
}

/// The skin and light / dark on all windows.
pub fn show(ui: &MainWindow) {
    static LISTENING: std::sync::Once = std::sync::Once::new();
    LISTENING.call_once(|| {
        crate::theme::on_system_change(system_changed);
        ui.on_system_colors_changed(|| {
            // (On Linux these are the colours that were set just now; there Qt tells it.)
            if !cfg!(target_os = "linux") {
                system_changed();
            }
        });
    });
    BUSY.set(true);
    let theme = with_state(|st| st.settings.theme);
    let skin = crate::skin::open(&crate::plugins::folders("skins"), &chosen());
    let scheme = match skin.as_ref().and_then(Skin::always_dark) {
        Some(dark) => 1 + i32::from(dark),
        None => THEMES.iter().position(|t| *t == theme).unwrap_or(0) as i32,
    };
    // Light or dark first: with "as the system" only then it is known which colours of the skin are the right ones.
    DRESS.with_borrow_mut(|dress| dress.scheme = scheme);
    let dark = if cfg!(target_os = "linux") {
        crate::theme::apply_qt(scheme)
    } else {
        dress_all(ui);
        ui.global::<Theme>().get_is_dark()
    };
    let colors = skin.as_ref().map(|skin| skin.colors(dark)).unwrap_or_default();
    let roles: Vec<[u32; 2]> =
        colors.qt_roles().into_iter().map(|(role, color)| [role, color.to_u32()]).collect();
    crate::theme::add_colors(&roles, colors.disabled().map(Rgb::to_u32));
    let icons = skin.as_ref().map(|skin| icons(skin, &ICONS, ink(&colors, dark))).unwrap_or_default();
    DRESS.set(Dress { scheme, colors: for_slint(&colors), icons });
    dress_all(ui);
    if cfg!(target_os = "linux") {
        crate::theme::see_through_menus(with_state(|st| st.settings.see_through_menus));
    }
    BUSY.set(false);
}

extern "C" fn system_changed() {
    if BUSY.get() {
        return;
    }
    let _ = slint::invoke_from_event_loop(|| {
        // (Without a skin the system's colours come by themselves.)
        if let Some(ui) = editors::window().filter(|_| !chosen().is_empty()) {
            show(&ui);
        }
    });
}

fn dress_all(ui: &MainWindow) {
    dress(ui);
    COLOR_WINDOW.with_borrow(|window| window.iter().for_each(dress));
    SETTINGS_WINDOW.with_borrow(|window| window.iter().for_each(dress));
    animation_window::dress();
    batch_window::dress();
    hex_window::dress();
    plugins::dress();
    print_window::dress();
    secret::dress();
    document_ai::dress();
}

/// Also for a window that is just being made.
pub fn dress<W>(window: &W)
where
    W: ComponentHandle,
    for<'a> Theme<'a>: Global<'a, W>,
    for<'a> Icons<'a>: Global<'a, W>,
{
    let dress = DRESS.with_borrow(Clone::clone);
    let theme = window.global::<Theme>();
    // (On Linux Qt has light and dark for all windows.)
    if !cfg!(target_os = "linux") {
        theme.invoke_apply(dress.scheme);
    }
    theme.set_skin(dress.colors);
    window.global::<Icons>().set_skin(dress.icons);
}

fn color(rgb: Rgb) -> Color {
    let [r, g, b] = rgb.0;
    Color::from_rgb_u8(r, g, b)
}

fn for_slint(colors: &Colors) -> SkinColors {
    // (The usual colour of Slint is transparent: not in the skin.)
    let shown = |rgb: Option<Rgb>| rgb.map(color).unwrap_or_default();
    SkinColors {
        window: shown(colors.window),
        text: shown(colors.text),
        alternate: shown(colors.alternate()),
        button: shown(colors.button),
        accent: shown(colors.accent),
        accent_text: shown(colors.accent.map(Rgb::ink)),
        accent_ink: shown(colors.accent_ink()),
        border: shown(colors.border),
        canvas: shown(colors.canvas),
    }
}

/// About the usual colours, light and dark: for the small pictures and for icons in the colour of the text.
const USUAL: [[u32; 7]; 2] = [
    [0xeff0f1, 0x232629, 0xffffff, 0xfcfcfc, 0x3daee9, 0xb9bcbe, 0xf7f7f7],
    [0x202326, 0xfcfcfc, 0x141618, 0x292c30, 0x3daee9, 0x4c5257, 0x1d1f22],
];

fn ink(colors: &Colors, dark: bool) -> Rgb {
    colors.text.unwrap_or(Rgb::from_u32(USUAL[usize::from(dark)][1]))
}

/// The name of an icon, and what else its file may be called.
fn names_of(name: &'static str) -> Vec<&'static str> {
    let also = ALSO.iter().find(|(own, _)| *own == name).map_or(&[] as &[&str], |(_, also)| also);
    std::iter::once(name).chain(also.iter().copied()).collect()
}

/// An empty image where the skin has none that can be used.
fn icons(skin: &Skin, names: &[&'static str], ink: Rgb) -> ModelRc<Image> {
    let load = |name: &&'static str| {
        let image = Image::load_from_svg_data(&skin.icon(&names_of(name), ink)?);
        if image.is_err() {
            eprintln!("exoimageviewer: the icon {name} of the skin is damaged");
        }
        image.ok()
    };
    let images: Vec<Image> = names.iter().map(|name| load(name).unwrap_or_default()).collect();
    ModelRc::new(VecModel::from(images))
}

// ---------------------------------------------------------------------------------------------------------------
// The page of the settings

pub fn connect_settings(window: &SettingsWindow) {
    window.on_open_skin_folder(|| {
        if let Some(folder) = crate::plugins::own_folder_of("skins") {
            if std::fs::create_dir_all(&folder).is_ok() {
                let _ = with_state(|st| st.platform.open_url(&folder.display().to_string()));
            }
        }
    });
    let weak = window.as_weak();
    window.on_skin_chosen(move |index| {
        let id = LIST.with_borrow(|list| list.get(index.max(0) as usize).cloned());
        let (Some(ui), Some(window), Some(id)) = (editors::window(), weak.upgrade(), id) else { return };
        TRIED.set(Some(id));
        show(&ui);
        mark_chosen(&window);
    });
    let weak = window.as_weak();
    window.on_look_for_skins(move || {
        if let (Some(ui), Some(window)) = (editors::window(), weak.upgrade()) {
            // (The files of the shown one may be others now, too.)
            show(&ui);
            fill_settings(&window);
        }
    });
}

/// The end of the settings. `keep`: with "OK". True: another skin than before was kept.
pub fn leave_settings(keep: bool) -> bool {
    let Some(tried) = TRIED.take() else { return false };
    let other = with_state(|st| {
        let other = tried != st.settings.skin;
        if keep {
            st.settings.skin = tried;
        }
        other
    });
    if let Some(ui) = editors::window().filter(|_| other && !keep) {
        show(&ui);
    }
    other
}

pub fn fill_settings(window: &SettingsWindow) {
    let dark = editors::window().is_some_and(|ui| is_dark(ui.global::<Theme>().get_background().color()));
    let language = shown_language();
    let mut rows = vec![row(window.invoke_without_skin(), &Colors::default(), dark, ModelRc::default())];
    let (mut ids, mut problems) = (vec![String::new()], Vec::<SharedString>::new());
    for found in crate::skin::find(&crate::plugins::folders("skins")) {
        match found.skin {
            Ok(skin) => {
                let dark = skin.always_dark().unwrap_or(dark);
                let colors = skin.colors(dark);
                let samples = icons(&skin, &SAMPLES, ink(&colors, dark));
                rows.push(row(skin.name(&language).into(), &colors, dark, samples));
                ids.push(found.id);
            }
            Err(problem) => {
                let (too_new, why) = match problem {
                    Problem::TooNew => (true, String::new()),
                    Problem::Wrong(why) => (false, why),
                };
                problems.push(window.invoke_skin_problem(found.id.into(), too_new, why.into()));
            }
        }
    }
    window.set_skins(ModelRc::new(VecModel::from(rows)));
    window.set_skin_problems(ModelRc::new(VecModel::from(problems)));
    LIST.set(ids);
    let folder = crate::plugins::own_folder_of("skins").map(|folder| folder.display().to_string());
    window.set_skin_folder(folder.unwrap_or_default().into());
    mark_chosen(window);
}

fn mark_chosen(window: &SettingsWindow) {
    let id = chosen();
    // (One that is no longer there: as without.)
    let index = LIST.with_borrow(|list| list.iter().position(|other| *other == id)).unwrap_or(0);
    window.set_skin_index(index as i32);
    let skin = crate::skin::open(&crate::plugins::folders("skins"), &id);
    window.set_skin_always(skin.and_then(|skin| skin.always_dark()).map_or(0, |dark| 1 + i32::from(dark)));
}

fn row(name: SharedString, colors: &Colors, dark: bool, icons: ModelRc<Image>) -> SkinRow {
    let usual = USUAL[usize::from(dark)].map(Rgb::from_u32);
    let or = |given: Option<Rgb>, place: usize| color(given.unwrap_or(usual[place]));
    SkinRow {
        name,
        window: or(colors.window, 0),
        text: or(colors.text, 1),
        field: or(colors.field, 2),
        button: or(colors.button, 3),
        accent: or(colors.accent, 4),
        border: or(colors.border, 5),
        canvas: or(colors.canvas, 6),
        icons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names that only ExoImageBrowser and ExoMotion use: our skins have these icons, too (docs/skins.md).
    const SISTERS: [&str; 36] = [
        "edit-find",
        "folder-new",
        "folder-subfolders",
        "go-up",
        "journal",
        "list-add",
        "marked",
        "quick-sort",
        "rating",
        "rating-empty",
        "similar-pictures",
        "theme-dark",
        "theme-light",
        "view-columns",
        "view-grid",
        "view-list",
        "view-more",
        "view-panes",
        "view-rows",
        "view-sort",
        "window-close",
        "audio-volume-high",
        "audio-volume-muted",
        "audio-x-generic",
        "media-playback-pause",
        "media-playback-start",
        "media-playback-stop",
        "media-playlist-repeat",
        "media-playlist-repeat-song",
        "media-playlist-shuffle",
        "media-record",
        "media-seek-backward",
        "media-seek-forward",
        "media-skip-backward",
        "media-skip-forward",
        "view-media-playlist",
    ];

    /// The number of an icon in ui/icons.slint is its place in the list here.
    #[test]
    fn the_two_lists_of_icons_agree() {
        let ui = include_str!("../../ui/icons.slint");
        for (place, name) in ICONS.iter().enumerate() {
            assert!(ui.contains(&format!("> {name}: root.pick({place}, ")), "{place} {name}");
        }
        let plain = ui.lines().filter(|line| line.contains("-plain: root.pick(")).count();
        assert_eq!(ui.matches("root.pick(").count(), ICONS.len() + plain);
        for name in SAMPLES {
            assert!(ICONS.contains(&name), "{name}");
        }
        // The description for those who make skins has all of them, too, with their other names.
        let about = include_str!("../../docs/skins.md");
        for name in ICONS {
            let names = names_of(name).iter().map(|name| format!("`{name}`")).collect::<Vec<_>>();
            let line = about.lines().find(|line| line.starts_with(&format!("| {} |", names[0])));
            assert!(line.is_some_and(|line| names.iter().all(|name| line.contains(name))), "{name}");
        }
        assert!(SISTERS.iter().all(|name| about.contains(&format!("| `{name}` |"))));
        // One file is one icon.
        let mut all: Vec<&str> = ICONS.iter().flat_map(|name| names_of(name)).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!((all.len(), ALSO.iter().all(|(own, _)| ICONS.contains(own))), (count, true));
    }

    /// The skins that come with the program: all can be read, and every icon in them is one of the program.
    #[test]
    fn our_own_skins_are_right() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("skins");
        let found = crate::skin::find(std::slice::from_ref(&folder));
        assert_eq!(found.len(), 16);
        for found in found {
            let skin = found.skin.unwrap_or_else(|problem| panic!("{}: {problem:?}", found.id));
            // (Those that are named after their icon set have the same name everywhere.)
            let named = folder.join(&found.id).join("LICENSE.txt").is_file() && found.id != "line-icons";
            assert!(named || skin.name("hu") != skin.name("en") && skin.name("de") != skin.name("en"));
            for dark in [false, true] {
                let colors = skin.colors(dark);
                // Everything or nothing, and texts that can be read.
                assert_eq!(for_slint(&colors).window.alpha(), for_slint(&colors).canvas.alpha());
                let readable =
                    |a: Option<Rgb>, b: Option<Rgb>| a.zip(b).is_none_or(|(a, b)| a.contrast(b) >= 7.0);
                for below in [colors.window, colors.field, colors.button, colors.canvas] {
                    assert!(readable(colors.text, below), "{}: {below:?}", found.id);
                }
            }
            let Ok(files) = std::fs::read_dir(folder.join(&found.id).join("icons")) else { continue };
            for file in files.flatten() {
                let name = file.path().file_stem().unwrap().to_string_lossy().into_owned();
                assert!(ICONS.contains(&name.as_str()) || SISTERS.contains(&name.as_str()), "{name}");
                let svg = skin.icon(&[&name], Rgb([255; 3])).unwrap();
                assert!(Image::load_from_svg_data(&svg).is_ok(), "{name}");
            }
        }
    }
}
