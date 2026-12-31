// The chosen skin on all windows, and the "Appearance" page of the settings. What a skin is: src/skin.rs, docs/skins.md.

use std::cell::Cell;
use std::collections::BTreeMap;

use slint::{Color, Global, Image};

use super::*;
use crate::{ExoSettings, Icons, SettingsText, SkinColors};
use exocommon::settings::Maker;
use exocommon::skin::{Colors, OwnColors, Rgb, Skin};
use exocommon::{CardSize, Event, Heard, Looks, Plain, Sample};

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

/// The icons in the small pictures of the list, and what they look like without a skin.
const SAMPLES: [(&str, &str); 4] = [
    ("document-open", include_str!("../../ui/icons/color/document-open.svg")),
    ("zoom-in", include_str!("../../ui/icons/color/zoom-in.svg")),
    ("object-rotate-right", include_str!("../../ui/icons/color/object-rotate-right.svg")),
    ("transform-crop", include_str!("../../ui/icons/color/transform-crop.svg")),
];

/// A folder, the search, saving, the settings: what the program's own icons look like, where they can be chosen.
const OWN_ICONS: [&str; 4] = [
    include_str!("../../ui/icons/color/folder.svg"),
    include_str!("../../ui/icons/color/magnifier.svg"),
    include_str!("../../ui/icons/color/document-save.svg"),
    include_str!("../../ui/icons/color/settings.svg"),
];

/// What the windows look like now; a window that is made later gets the same.
#[derive(Clone, Default)]
struct Dress {
    /// 0 as the system, 1 light, 2 dark.
    scheme: i32,
    /// Which colours of the skin are shown.
    dark: bool,
    colors: SkinColors,
    /// The same for the parts that all Exo programs have, and the size of the letters.
    common: Colors,
    letters: i32,
    icons: ModelRc<Image>,
}

thread_local! {
    static DRESS: RefCell<Dress> = RefCell::default();
    /// What is chosen in the settings while they are open: seen at once in all windows, but kept only with "OK".
    static TRIED: RefCell<Option<Looks>> = const { RefCell::new(None) };
    /// The colours are being changed: Qt then says that the system has changed.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn chosen() -> String {
    TRIED
        .with_borrow(|looks| looks.as_ref().map(|looks| looks.skin.clone()))
        .unwrap_or_else(|| with_state(|st| st.settings.skin.clone()))
}

fn own_colors() -> BTreeMap<String, OwnColors> {
    TRIED
        .with_borrow(|looks| looks.as_ref().map(|looks| looks.own.clone()))
        .unwrap_or_else(|| with_state(|st| st.settings.own_colors.clone()))
}

/// 0 as the system, 1 light, 2 dark.
fn chosen_scheme() -> usize {
    TRIED
        .with_borrow(|looks| looks.as_ref().map(|looks| looks.scheme))
        .unwrap_or_else(|| with_state(|st| THEMES.iter().position(|t| *t == st.settings.theme)).unwrap_or(0))
}

/// The colours of a skin (None: without) with those that the user has changed in it.
fn colors_of(id: &str, skin: Option<&Skin>, dark: bool) -> Colors {
    let colors = skin.map(|skin| skin.colors(dark)).unwrap_or_default();
    own_colors().get(id).map_or_else(|| colors.clone(), |own| colors.with(own.of(dark)))
}

/// Whose icons are shown, as in the settings file.
fn chosen_icons() -> String {
    TRIED
        .with_borrow(|looks| looks.as_ref().map(|looks| looks.icons.clone()))
        .unwrap_or_else(|| with_state(|st| st.settings.icons.clone()))
}

/// Without a skin and with the colours of the system: only the letters have to be told.
pub fn plain(ui: &MainWindow) {
    let letters = with_state(|st| st.settings.letters);
    crate::theme::set_letters(letters);
    DRESS.with_borrow_mut(|dress| dress.letters = letters);
    dress(ui);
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
    let id = chosen();
    let skin = crate::skin::open(&crate::plugins::folders("skins"), &id);
    let scheme = match skin.as_ref().and_then(Skin::always_dark) {
        Some(dark) => 1 + i32::from(dark),
        None => chosen_scheme() as i32,
    };
    // Light or dark first: with "as the system" only then it is known which colours of the skin are the right ones.
    DRESS.with_borrow_mut(|dress| dress.scheme = scheme);
    let dark = if cfg!(target_os = "linux") {
        crate::theme::apply_qt(scheme)
    } else {
        dress_all(ui);
        ui.global::<Theme>().get_is_dark()
    };
    let colors = colors_of(&id, skin.as_ref(), dark);
    let roles: Vec<[u32; 2]> =
        colors.qt_roles().into_iter().map(|(role, color)| [role, color.to_u32()]).collect();
    crate::theme::add_colors(&roles, colors.disabled().map(Rgb::to_u32));
    let from = match chosen_icons().as_str() {
        "" => skin,
        Looks::OWN => None,
        // (It is not there any more: those of the skin.)
        id => crate::skin::open(&crate::plugins::folders("skins"), id).or(skin),
    };
    let icons = from.map(|skin| icons_of(&skin, &ICONS, ink(&colors, dark))).unwrap_or_default();
    let letters = with_state(|st| st.settings.letters);
    crate::theme::set_letters(letters);
    DRESS.set(Dress { scheme, dark, colors: for_slint(&colors), common: colors.clone(), letters, icons });
    if let Some(options) = options::shown() {
        options.dress(&colors);
    }
    dress_all(ui);
    if cfg!(target_os = "linux") {
        crate::theme::see_through_menus(with_state(|st| st.settings.see_through_menus));
    }
    BUSY.set(false);
    tray::show(ui);
}

extern "C" fn system_changed() {
    if BUSY.get() {
        return;
    }
    let _ = slint::invoke_from_event_loop(|| {
        // (The icon beside the clock follows the panel.)
        if let Some(ui) = editors::window() {
            tray::show(&ui);
        }
        // (Without a skin the system's colours come by themselves.)
        if let Some(ui) = editors::window().filter(|_| !(chosen().is_empty() && chosen_icons().is_empty())) {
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
    W: crate::ExoDress,
{
    let dress = DRESS.with_borrow(Clone::clone);
    window.exo_dress(&dress.common, dress.letters);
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
fn icons_of(skin: &Skin, names: &[&'static str], ink: Rgb) -> ModelRc<Image> {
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
// The page "Appearance" of the settings

/// The settings are opened: from here on `TRIED` counts.
pub fn begin() {
    let settings = with_state(|st| st.settings.clone());
    let usual = USUAL.map(|colors| {
        let [window, text, field, button, accent, border, canvas] =
            colors.map(|color| Some(Rgb::from_u32(color)));
        Colors { window, text, field, button, accent, border, canvas }
    });
    let mut looks = Looks::new(&crate::plugins::folders("skins"), vec![Plain::new("", "", Some(usual))]);
    looks.scheme = THEMES.iter().position(|t| *t == settings.theme).unwrap_or(0);
    (looks.skin, looks.own) = (settings.skin, settings.own_colors);
    looks.icons = settings.icons;
    looks.own_icons = OWN_ICONS.map(String::from).to_vec();
    looks.folder = crate::plugins::own_folder_of("skins");
    looks.picture = Some((CardSize { width: 120, height: 72, around: false }, card));
    TRIED.set(Some(looks));
}

/// The lines of the page.
pub fn page(all: &mut exocommon::Settings) -> Maker<'_> {
    let (scheme, place) =
        TRIED.with_borrow(|looks| looks.as_ref().map_or((0, 0), |looks| (looks.scheme, looks.place())));
    all.appearance(scheme, &[], 0, place)
}

/// The skins and their colours into the page.
pub fn fill(options: &ExoSettings) {
    let texts = SETTINGS_WINDOW.with_borrow(|window| {
        let texts = window.as_ref()?.global::<SettingsText>();
        Some((texts.get_without_skin().to_string(), texts.get_around().to_string()))
    });
    let Some((without, around)) = texts else { return };
    // (Not while it is still borrowed: the window may ask for something.)
    let looks = TRIED.with_borrow_mut(|looks| {
        let looks = looks.as_mut()?;
        looks.plain[0].name = without;
        looks.canvas = Some(around);
        Some(looks.clone())
    });
    if let Some(looks) = looks {
        options.edit(|all| looks.fill(all, &shown_language(), shown_dark()));
    }
    // (`show` was there before the window. On Linux Qt has the colours for it, too, elsewhere nobody has.)
    let id = chosen();
    let skin = crate::skin::open(&crate::plugins::folders("skins"), &id);
    options.dress(&colors_of(&id, skin.as_ref(), shown_dark()));
}

/// What the user does in the settings: another look is shown at once.
pub fn hear(ui: &MainWindow, options: &ExoSettings, event: &Event) {
    let heard =
        TRIED.with_borrow_mut(|looks| looks.as_mut().map(|looks| looks.hear(event, true, shown_dark())));
    if heard == Some(Heard::Seen) {
        show(ui);
        fill(options);
    }
    if *event == Event::Dropped {
        TRIED.set(None);
    }
}

/// "OK": skin and colours into the settings; light or dark is given back.
pub fn keep() -> ThemeChoice {
    let looks = TRIED.take();
    with_state(|st| {
        let Some(looks) = looks else { return st.settings.theme };
        (st.settings.skin, st.settings.icons, st.settings.own_colors) = (looks.skin, looks.icons, looks.own);
        THEMES.get(looks.scheme).copied().unwrap_or_default()
    })
}

pub fn open_folder() {
    if let Some(folder) = crate::plugins::own_folder_of("skins") {
        if std::fs::create_dir_all(&folder).is_ok() {
            let _ = with_state(|st| st.platform.open_url(&folder.display().to_string()));
        }
    }
}

/// (Not by the colour of the window: that may just have been changed.)
fn shown_dark() -> bool {
    DRESS.with_borrow(|dress| dress.dark)
}

/// The small picture of a skin: the program with some icons, a picture and the panel beside it.
fn card(sample: &Sample) -> String {
    let usual = USUAL[usize::from(sample.dark)].map(Rgb::from_u32);
    let colors = sample.colors.all();
    let [window, text, field, button, accent, border, canvas] =
        std::array::from_fn(|place| colors[place].unwrap_or(usual[place]).text());
    let icon = |(place, (name, ours)): (i32, &(&'static str, &str))| {
        sample.icon(&names_of(name), ours, 6 + place * 22, 5, 16)
    };
    let icons: String = (0..).zip(&SAMPLES).map(icon).collect();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 72"><defs><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#7db7e8"/><stop offset=".55" stop-color="#cfe3ee"/><stop offset=".56" stop-color="#6d9a5b"/><stop offset="1" stop-color="#4d7a43"/></linearGradient></defs><rect width="120" height="72" fill="{window}"/>{icons}<rect y="26" width="71" height="46" fill="{canvas}"/><rect x="16" y="36" width="38" height="25" fill="url(#sky)"/><rect x="71" y="26" width="49" height="46" fill="{field}"/><rect x="71" y="30" width="49" height="9" fill="{accent}"/><rect x="75" y="44" width="36" height="2" fill="{text}"/><rect x="75" y="51" width="26" height="2" fill="{text}"/><rect x="91.5" y="59.5" width="23" height="8" rx="2" fill="{button}" stroke="{border}"/></svg>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Those of all Exo programs lie in the package that has the settings window.
    fn common_skins() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../exocommon/skins")
    }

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
        for (name, _) in SAMPLES {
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

    #[test]
    fn the_small_picture_of_a_skin() {
        let skin = crate::skin::open(&[common_skins()], "high-contrast");
        for skin in [None, skin.as_ref()] {
            let svg = card(&Sample { skin, colors: Colors::default(), dark: true });
            assert_eq!(svg.matches("<image ").count(), 4);
            let picture = Image::load_from_svg_data(svg.as_bytes()).unwrap();
            assert_eq!((picture.size().width, picture.size().height), (120, 72));
        }
    }

    /// The skins that come with the program: all can be read, and so can their icons.
    #[test]
    fn our_own_skins_are_right() {
        let folder = common_skins();
        let found = crate::skin::find(std::slice::from_ref(&folder));
        assert!(found.len() >= 17);
        for found in found {
            let skin = found.skin.unwrap_or_else(|problem| panic!("{}: {problem:?}", found.id));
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
            for name in ICONS {
                let svg = skin.icon(&names_of(name), Rgb([255; 3]));
                assert!(
                    svg.is_none_or(|svg| Image::load_from_svg_data(&svg).is_ok()),
                    "{}: {name}",
                    found.id
                );
            }
        }
    }
}
