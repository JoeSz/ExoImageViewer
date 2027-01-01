// The settings window: what stands on its pages, and what is kept with "OK". The window itself is the common one of the Exo programs
// (../exocommon, docs/use.en.md there); what only the viewer has, it draws in ui/settings_window.slint.

use std::collections::BTreeMap;

use exocommon::settings::Maker;
use exocommon::storage::{Pressed, StoragePage};
use exocommon::{words, Event, Kind, Settings as Lines, Value};
use slint::Model;

use super::*;
use crate::settings::{ScreenshotSettings, SeriesSettings, SHOT_KINDS};
use crate::{ExoSettings, SettingsText};

thread_local! {
    static OPTIONS: RefCell<Option<ExoSettings>> = const { RefCell::new(None) };
    /// What the page "Storage" remembers while the window is open.
    static STORAGE: RefCell<StoragePage> = RefCell::default();
}

/// In the order of the list; "" = that of the system.
const LANGUAGES: [(&str, &str); 4] = [("", ""), ("en", "English"), ("hu", "Magyar"), ("de", "Deutsch")];

/// White, black and grey of the list "Around the image" (between "as the program" and an own colour).
const CANVAS_COLORS: [[u8; 3]; 3] = [[255, 255, 255], [0, 0, 0], [128, 128, 128]];
const OWN_CANVAS: usize = CANVAS_COLORS.len() + 1;

const PNG_LEVELS: [PngLevel; 3] = [PngLevel::Fast, PngLevel::Default, PngLevel::Best];

/// Before the name of a plugin: the key of its page.
const PLUGIN: &str = "plugin:";

/// (Empty until the window has been opened the first time.)
pub fn shown() -> Option<ExoSettings> {
    OPTIONS.with_borrow(Clone::clone)
}

fn window() -> Option<SettingsWindow> {
    SETTINGS_WINDOW.with_borrow(|window| window.as_ref().map(SettingsWindow::clone_strong))
}

/// `page`: "" = the one that was open the last time.
pub fn open(ui: &MainWindow, page: &str) {
    let window = match window() {
        Some(window) => window,
        None => match SettingsWindow::new() {
            Ok(window) => {
                connect(&window);
                SETTINGS_WINDOW.set(Some(window.clone_strong()));
                window
            }
            Err(err) => {
                eprintln!("exoimageviewer: cannot open the settings window: {err}");
                return;
            }
        },
    };
    // The current values every time it opens (a cancelled edit is forgotten).
    let settings = with_state(|st| st.settings.clone());
    skins::begin();
    editors::fill_settings(&window);
    toolbar::fill_settings(&settings.toolbar);
    window.invoke_begin();
    let keys = SHOT_KINDS.iter().map(|kind| settings.standby.keys.get(*kind).map_or("", String::as_str));
    let keys: Vec<SharedString> = keys.map(SharedString::from).collect();
    window.set_standby_keys(ModelRc::new(VecModel::from(keys)));
    window.set_types(type_rows(&settings));
    window.set_video_tour(settings.video_tour);
    assistant::fill(&window);
    image_editor::fill(&window);
    ollama::fill(&window);
    plugins::fill_settings(&window, &plugins::switched(&settings));
    let options = shown().unwrap_or_else(|| {
        let options = ExoSettings::new(&window, Lines::with_ok(&shown_language()), hear);
        OPTIONS.set(Some(options.clone()));
        options
    });
    relist();
    if !page.is_empty() {
        options.edit(|all| all.open(page));
    }
    dialogs::show_centred(ui, &window, (980.0, 720.0));
    let _ = options.show();
    status::look(ui);
}

/// The page of a plugin; without one of this name that of all of them.
pub fn open_plugin(ui: &MainWindow, id: &str) {
    open(ui, "plugins");
    show_plugin(id);
}

fn show_plugin(id: &str) {
    if let Some(options) = shown() {
        let _ = options.open(&if id.is_empty() { "plugins".to_string() } else { page_of(id) });
    }
}

fn page_of(plugin: &str) -> String {
    format!("{PLUGIN}{plugin}")
}

fn connect(window: &SettingsWindow) {
    let weak = window.as_weak();
    window.on_types_all(move |tab, on| {
        let Some(types) = weak.upgrade().map(|window| window.get_types()) else { return };
        for place in 0..types.row_count() {
            if let Some(mut row) = types.row_data(place).filter(|row| row.tab == tab) {
                row.on = on;
                types.set_row_data(place, row);
            }
        }
    });
    let weak = window.as_weak();
    window.on_types_typed(move |text| {
        if let Some(window) = weak.upgrade() {
            window.set_types_known(filetypes::known_ones(&text).join(", ").into());
        }
    });
    window.on_keys_caught(|text, ctrl, alt, shift, logo| {
        let caught = crate::hotkey::Shortcut::pressed(&text, [ctrl, alt, shift, logo]);
        caught.map(|keys| keys.to_string()).unwrap_or_default().into()
    });
    let weak = window.as_weak();
    window.on_browse(move |field| {
        let Some(window) = weak.upgrade() else { return };
        let common = field == 5;
        let old = if common { window.get_common_models() } else { window.get_models_folder() };
        if let Some(folder) = choose_folder(&old, None) {
            if common {
                window.set_common_models(folder.into());
            } else {
                window.set_models_folder(folder.into());
            }
            window.invoke_models_folder_edited();
        }
    });
    let weak = window.as_weak();
    window.on_open_plugin(move |index| {
        let row =
            weak.upgrade().and_then(|window| window.get_plugins().row_data(usize::try_from(index).ok()?));
        show_plugin(row.map(|row| row.id).unwrap_or_default().as_str());
    });
    skins::dress(window);
    editors::connect_settings(window);
    status::connect_settings(window);
    plugins::connect_settings(window);
    models::connect_settings(window);
    assistant::connect_settings(window);
    image_editor::connect_settings(window);
    cloud::connect_settings(window);
    ollama::connect_settings(window);
    toolbar::connect_settings(window);
}

fn type_rows(settings: &Settings) -> ModelRc<TypeRow> {
    let row = |of: &filetypes::FileType| TypeRow {
        tab: of.kind as i32,
        name: of.name.into(),
        types: of.endings.join(" ").into(),
        more: settings.types_more.get(of.name).map(String::as_str).unwrap_or_default().into(),
        on: of.is_on(&settings.types_off, &settings.types_on),
    };
    ModelRc::new(VecModel::from(filetypes::FILE_TYPES.iter().map(row).collect::<Vec<_>>()))
}

// ---------------------------------------------------------------------------------------------------------------
// What stands on the pages

/// Lists everything anew: another language, or other plugins. What is not kept yet stays.
pub fn relist() {
    let (Some(options), Some(window), Some(ui)) = (shown(), window(), editors::window()) else { return };
    let settings = with_state(|st| st.settings.clone());
    options.edit(|all| {
        all.language = words::language(&shown_language());
        let open = all.page_key().to_string();
        all.again(|all| list(all, &ui, &window, &settings, &open));
        follow(all);
    });
    show_integration_state(&ui);
    skins::fill(&options);
}

/// The plugins in the window are others now, or one was switched.
pub fn plugins_changed(window: &SettingsWindow) {
    let Some(options) = shown() else { return };
    let before = options.read(|all| all.page_key().to_string());
    relist();
    let Some(id) = before.strip_prefix(PLUGIN) else { return };
    match window.get_plugins().iter().position(|row| row.id == id) {
        Some(place) => window.invoke_plugin_opened(place as i32),
        None => _ = options.edit(|all| all.open("plugins")),
    }
}

/// `open`: the key of the page that is shown.
fn list(all: &mut Lines, ui: &MainWindow, window: &SettingsWindow, now: &Settings, open: &str) {
    let t = window.global::<SettingsText>();
    let on_linux = cfg!(target_os = "linux");
    let language = now.language.as_deref().unwrap_or_default();
    let spoken = words::language(&shown_language());
    all.common("general")
        .list(
            "language",
            t.get_language(),
            "",
            &LANGUAGES
                .map(|(code, name)| if code.is_empty() { t.get_system_language() } else { name.into() }),
            LANGUAGES.iter().position(|(code, _)| *code == language).unwrap_or(0),
        )
        .pills(
            "sort",
            t.get_order(),
            "",
            &[t.get_by_name(), t.get_by_time()],
            usize::from(now.sort == SortOrder::Modified),
        )
        .list(
            "wheel_zooms",
            t.get_wheel(),
            "",
            &[t.get_wheel_pages(), t.get_wheel_zooms()],
            usize::from(now.wheel_zooms),
        )
        .number("prefetch_mb", t.get_memory(), t.get_memory_what(), 128..=16384, now.prefetch_mb as i32)
        .step(128)
        .folder(
            "image_browser",
            t.get_browser(),
            t.get_browser_what(),
            "photo-browser",
            now.image_browser.as_deref().unwrap_or_default(),
        )
        .switch("wrap_around", t.get_again(), "", now.wrap_around)
        .switch("escape_quits", t.get_esc(), "", now.escape_quits)
        .letters(spoken, now.letters)
        .tray_usually(spoken, now.tray, Some(now.tray_stays), false)
        .tray_look(spoken, &now.tray_look, now.tray)
        .windows(spoken, !now.single_instance, now.tray);
    SEVERAL.set(!now.single_instance);
    // (Told at once: other lines depend on them, see `follow_tray`.)
    for key in ["tray", "windows"] {
        if let Some(line) = all.line_mut(key) {
            line.checked = true;
        }
    }

    let looks = looks(now);
    let place = looks.iter().position(|look| *look == now.look).map_or(0, |place| place + 1);
    let names: Vec<SharedString> =
        std::iter::once(t.get_as_system()).chain(looks.iter().map(SharedString::from)).collect();
    let page = skins::page(all).before("skins");
    if !looks.is_empty() {
        page.list("look", t.get_look(), "", &names, place).switch(
            "see_through_menus",
            t.get_see_through(),
            "",
            now.see_through_menus,
        );
    }

    let canvas = match now.canvas_color {
        None => 0,
        Some(color) => CANVAS_COLORS.iter().position(|c| *c == color).map_or(OWN_CANVAS, |place| place + 1),
    };
    let usual = crate::described::usual().map(|file| file.display().to_string()).unwrap_or_default();
    all.common("view")
        .head(t.get_window())
        .list(
            "window_mode",
            t.get_window_size(),
            "",
            &[t.get_window_fits(), t.get_window_stays()],
            usize::from(now.window_mode == WindowMode::Fixed),
        )
        .checked()
        // (The smallest width is a larger one: `take_over` sees to that.)
        .pair("least_canvas", t.get_least(), t.get_least_what(), 100..=4000, pair(now.least_canvas))
        .step(20)
        .unit("px")
        .switch("show_menubar", t.get_menubar(), "", ui.get_show_menubar())
        .switch("show_toolbar", t.get_toolbar(), "", ui.get_show_toolbar())
        .switch("show_statusbar", t.get_statusbar(), "", ui.get_show_statusbar())
        .switch("show_strip", t.get_strip(), "", ui.get_show_strip())
        .head(t.get_image())
        .switch("colour_profiles", t.get_exact(), t.get_exact_what(), now.colour_profiles)
        .list(
            "canvas",
            t.get_around(),
            "",
            &[t.get_as_program(), t.get_white(), t.get_black(), t.get_grey(), t.get_own_colour()],
            canvas,
        )
        .checked()
        .color("canvas_color", t.get_own_colour(), "", &color_hex(now.canvas_color.unwrap_or([64, 64, 64])))
        .list(
            "transparency",
            t.get_transparent(),
            "",
            &[t.get_squares(), t.get_white(), t.get_black(), t.get_as_around()],
            TRANSPARENCIES.iter().position(|one| *one == now.transparency).unwrap_or(0),
        )
        .number("magnifier", t.get_magnifier(), t.get_magnifier_what(), 100..=800, now.magnifier.size as i32)
        .step(20)
        .unit("px")
        .switch("hud_position", t.get_hud_position(), "", now.hud_position)
        .switch("hud_date", t.get_hud_date(), "", now.hud_date)
        .head(t.get_sidebar())
        .switch("described", t.get_described(), t.get_described_what(), now.described)
        .checked()
        .folder(
            "describe_file",
            t.get_describe_file(),
            t.get_describe_file_what(),
            &usual,
            now.describe_file.as_deref().unwrap_or_default(),
        );

    let mut page = all.common("favourites").note(t.get_favourites_what());
    for number in 1..=10 {
        let slot = number % 10;
        let folder = now.favorites[number - 1].as_ref().map(|folder| folder.display().to_string());
        let key = format!("favorites.{number}");
        page = page.folder(&key, slot.to_string(), "", "", &folder.unwrap_or_default()).wide(380);
    }
    all.common("programs").own("programs").also(&[&t.get_programs_edit()]);
    system_page(all.common("system"), &t, now);

    all.page("toolbar", t.get_page_toolbar(), "toolbar")
        .group()
        .switch("show_toolbar", t.get_toolbar(), "", ui.get_show_toolbar())
        .own("toolbar")
        .also(&[&t.get_tools_names(), &t.get_tools_add()]);
    all.page("types", t.get_page_types(), "types").own("types").also(&[
        &t.get_types_more(),
        "RAW",
        &t.get_types_videos(),
        &t.get_types_documents(),
    ]);
    all.page("saving", t.get_page_saving(), "saving")
        .switch("ask_save_options", t.get_ask(), t.get_ask_what(), now.ask_save_options)
        .number("jpeg_quality", t.get_jpeg(), t.get_jpeg_what(), 1..=100, now.jpeg_quality.into())
        .pills(
            "png_compression",
            t.get_png(),
            t.get_png_what(),
            &[t.get_fast(), t.get_normal(), t.get_best()],
            PNG_LEVELS.iter().position(|level| *level == now.png_compression).unwrap_or(1),
        )
        .switch("webp_lossless", t.get_webp_lossless(), "", now.webp_lossless)
        .checked()
        .number("webp_quality", t.get_webp(), "", 0..=100, now.webp_quality.round() as i32);
    screenshot_page(all.page("screenshot", t.get_page_screenshot(), "screenshot"), &t, now, on_linux);

    all.page("plugins", t.get_page_plugins(), "plugins")
        .group()
        .own("plugins")
        .also(&[&t.get_plugins_folder()]);
    for row in window.get_plugins().iter() {
        // (The one that is open stays, also when it was just switched off.)
        let key = page_of(&row.id);
        if row.has_page && (row.on || open == key) {
            all.page(&key, row.name, plugin_icon(&row.id)).below().own("plugin");
        }
    }
    storage_page(all, &t, spoken);
    all.common("status").own("status").also(&["mpv"]);
}

/// It counts at once, without "OK": the page itself asks, and the change is made at the next start.
fn storage_page(all: &mut Lines, t: &SettingsText, spoken: usize) {
    let (settings, data) = (t.get_storage_settings(), t.get_storage_data());
    crate::storage::with(|storage| {
        STORAGE.with_borrow(|page| {
            page.list(all.common("storage").group(), spoken, storage, [settings.as_str(), data.as_str()]);
        });
    });
}

fn storage_pressed(ui: &MainWindow, key: &str, button: usize) {
    if key == "storage-take:data" && button < 2 {
        image_editor::stays_where_it_is();
    }
    let done =
        crate::storage::with(|storage| STORAGE.with_borrow_mut(|page| page.pressed(key, button, storage)));
    if done == Pressed::Restart {
        guarded(ui, AfterAsk::Restart);
    } else {
        relist();
    }
}

/// The styles of Qt (Linux). A chosen one that is not there now stays chosen.
fn looks(now: &Settings) -> Vec<String> {
    let mut looks = crate::theme::looks();
    if !now.look.is_empty() && !looks.contains(&now.look) {
        looks.push(now.look.clone());
    }
    looks
}

fn system_page(page: Maker, t: &SettingsText, now: &Settings) {
    page.button("integration", "", "", "")
        .text("settings_file", t.get_settings_file(), "", "", &Settings::path().display().to_string())
        .wide(330)
        .read_only()
        .buttons(&[&t.get_open_folder()])
        .head(t.get_stand_by())
        .note(t.get_stand_by_what())
        .own("keys")
        .note(t.get_stand_by_examples())
        .switch("standby_into_series", t.get_stand_by_series(), "", now.standby.into_series)
        .note(t.get_stand_by_timed());
}

fn screenshot_page(page: Maker, t: &SettingsText, now: &Settings, on_linux: bool) {
    let (shot, series) = (&now.screenshot, &now.series);
    let [x, y, w, h] = shot.rect;
    page.list(
        "method",
        t.get_by(),
        "",
        &[t.get_by_itself(), t.get_by_kwin(), "Spectacle".into(), t.get_by_portal(), t.get_by_program()],
        ShotMethod::ALL.iter().position(|method| *method == shot.method).unwrap_or(0),
    )
    .checked()
    .shown(on_linux)
    .folder("command", t.get_command(), t.get_command_what(), "grim {file}", &shot.command)
    .switch("pointer", t.get_pointer(), "", shot.pointer)
    .number("delay_s", t.get_wait(), t.get_wait_what(), 1..=3600, shot.delay_s as i32)
    .head(t.get_after())
    .switch("open_in_viewer", t.get_show(), "", shot.open_in_viewer)
    .switch("to_clipboard", t.get_copy(), "", shot.to_clipboard)
    .switch("save_to_file", t.get_save(), "", shot.save_to_file)
    .pills(
        "format",
        t.get_file_type(),
        t.get_file_type_what(),
        &["PNG", "JPEG", "WebP"],
        ShotFormat::ALL.iter().position(|format| *format == shot.format).unwrap_or(0),
    )
    .folder("folder", t.get_folder(), "", "", &shot.folder.display().to_string())
    .text("name_pattern", t.get_file_name(), t.get_file_name_what(), "", &shot.name_pattern)
    .wide(300)
    .add(Kind::Head, "rect", t.get_rect(), "", Value::None)
    .buttons(&[&t.get_rect_button()])
    .add(Kind::Note, "rect_note", "", t.get_rect_what(), Value::None)
    .pair("rect_place", t.get_rect_place(), "", 0..=100_000, pair([x, y]))
    .pair("rect_size", t.get_rect_size(), "", 0..=100_000, pair([w, h]))
    .head(t.get_series())
    .note(t.get_series_what())
    .folder("series_folder", t.get_series_folder(), "", "", &series.folder.display().to_string())
    .text("series_name", t.get_file_name(), t.get_series_name_what(), "", &series.name_pattern)
    .wide(300);
}

fn pair(numbers: [u32; 2]) -> (i32, i32) {
    let [a, b] = numbers.map(|number| i32::try_from(number).unwrap_or(i32::MAX));
    (a, b)
}

/// The icon of the page of a plugin.
fn plugin_icon(plugin: &str) -> &'static str {
    use crate::plugins::{ASSISTANT, CLOUD, DOCUMENTS, IMAGE_AI, IMAGE_EDIT, LAYERS, SECRET, TEXTS, VIDEOS};
    match plugin {
        VIDEOS => "video",
        IMAGE_AI => "spark",
        ASSISTANT => "words",
        IMAGE_EDIT => "brush",
        CLOUD => "cloud",
        SECRET => "lock",
        DOCUMENTS | TEXTS => "texts",
        LAYERS => "layers",
        _ => "plugins",
    }
}

/// Lines that depend on another one.
fn follow(all: &mut Lines) {
    let at = |all: &Lines, key: &str| all.get(key).map_or(0, Value::at);
    let fits = at(all, "window_mode") == 0;
    all.enable("least_canvas", fits);
    let described = all.get("described").is_some_and(Value::is_on);
    all.enable("describe_file", described);
    let own = at(all, "canvas") == OWN_CANVAS;
    all.show("canvas_color", own);
    let program =
        cfg!(target_os = "linux") && ShotMethod::ALL.get(at(all, "method")) == Some(&ShotMethod::Command);
    all.show("command", program);
    let lossless = all.get("webp_lossless").is_some_and(Value::is_on);
    all.enable("webp_quality", !lossless);
    follow_tray(all);
}

thread_local! {
    /// "Several windows at once" as it was chosen: with the icon beside the clock there is only one, and the line says so.
    static SEVERAL: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn follow_tray(all: &mut Lines) {
    let is_on = |all: &Lines, key: &str| all.get(key).is_some_and(Value::is_on);
    let tray = is_on(all, "tray");
    if all.line_mut("windows").is_some_and(|line| line.enabled) {
        SEVERAL.set(is_on(all, "windows"));
    }
    all.enable("tray-stays", tray);
    all.enable("tray-look", tray);
    all.enable("windows", !tray);
    all.set("windows", !tray && SEVERAL.get());
    // Its explanation is another one then.
    let mut fresh = Lines::new("en");
    fresh.common("general").windows(words::language(&shown_language()), SEVERAL.get(), tray);
    let what = fresh.line_mut("windows").map(|line| line.what.clone());
    if let (Some(line), Some(what)) = (all.line_mut("windows"), what) {
        line.what = what;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// What the user does

fn hear(options: &ExoSettings, event: Event) {
    let (Some(ui), Some(window)) = (editors::window(), window()) else { return };
    skins::hear(&ui, options, &event);
    match event {
        Event::Draft { .. } => options.edit(follow),
        Event::Changed { key, value } if key.starts_with("storage") => {
            crate::storage::with(|storage| {
                STORAGE.with_borrow_mut(|page| page.changed(&key, &value, storage));
            });
            relist();
        }
        Event::Browse { key } if key.starts_with("storage") => {
            let Some(kind) = STORAGE.with_borrow(|page| page.browses(&key)) else { return };
            let now = crate::storage::with(|storage| storage.folder(kind).display().to_string());
            if let Some(folder) = choose_folder(&now, None) {
                crate::storage::with(|storage| {
                    STORAGE.with_borrow_mut(|page| page.named(kind, &folder, storage));
                });
                relist();
            }
        }
        Event::Pressed { key, button } if key.starts_with("storage") => storage_pressed(&ui, &key, button),
        Event::Close => _ = STORAGE.take(),
        Event::Browse { key } => browse(options, &key),
        Event::Pressed { key, button } => match key.as_str() {
            "integration" => toggle_integration(&ui),
            "settings_file" => open_folder(Settings::path().parent()),
            "skins-folder" if button == 0 => skins::open_folder(),
            "rect" => take_selection(options, &window),
            _ => {}
        },
        Event::Opened { page } => {
            let place = page
                .strip_prefix(PLUGIN)
                .and_then(|id| window.get_plugins().iter().position(|row| row.id == id));
            if let Some(place) = place {
                window.invoke_plugin_opened(place as i32);
            }
            // (The page of a plugin that was switched off goes when it is left.)
            relist();
        }
        Event::Kept(changed) => keep(&ui, &window, &changed),
        _ => {}
    }
}

fn open_folder(folder: Option<&Path>) {
    if let Some(folder) = folder {
        let _ = with_state(|st| st.platform.open_url(&folder.display().to_string()));
    }
}

/// `other`: where to begin if there is no old one.
fn choose_folder(old: &str, other: Option<PathBuf>) -> Option<String> {
    let old = crate::settings::expand_home(old);
    // (A folder that will be made later: the one above it.)
    let start = old.ancestors().find(|dir| dir.is_dir()).map(Path::to_path_buf).or(other);
    let dialog = dialogs::file_dialog();
    let dialog = if let Some(start) = start { dialog.set_directory(start) } else { dialog };
    dialog.pick_folder().map(|dir| dir.display().to_string())
}

fn browse(options: &ExoSettings, key: &str) {
    let program = || dialogs::file_dialog().pick_file().map(|file| file.display().to_string());
    let chosen = match key {
        "image_browser" | "describe_file" => program(),
        "command" => program().map(|program| format!("\"{program}\" {{file}}")),
        _ => {
            let old =
                options.read(|all| all.get(key).map_or(String::new(), |value| value.text().to_string()));
            // An empty favourite starts in the folder of the shown image.
            let shown =
                with_state(|st| current_file(st).and_then(|file| file.parent().map(Path::to_path_buf)));
            choose_folder(&old, shown)
        }
    };
    if let Some(chosen) = chosen {
        options.enter(key, chosen);
    }
}

/// The fixed rectangle from the selection in the picture.
fn take_selection(options: &ExoSettings, window: &SettingsWindow) {
    let t = window.global::<SettingsText>();
    let selection = with_state(|st| st.selection);
    options.edit(|all| {
        if let Some(line) = all.line_mut("rect_note") {
            line.what = if selection.is_some() { t.get_rect_what() } else { t.get_rect_none() }.into();
            line.bad = selection.is_none();
        }
    });
    if let Some(s) = selection {
        options.enter("rect_place", pair([s.x, s.y]));
        options.enter("rect_size", pair([s.w, s.h]));
    }
}

/// The line and the button of the integration on the page "System".
fn show_integration_state(ui: &MainWindow) {
    use crate::integrate::{self, IntegrationState};
    let (Some(options), Some(window)) = (shown(), window()) else { return };
    let (t, texts) = (tr(ui), window.global::<SettingsText>());
    let available = integrate::available();
    let (installed, status) = match integrate::state(&integrate::program_file()) {
        IntegrationState::Installed => (true, t.invoke_integration_installed()),
        IntegrationState::OtherLocation(path) => {
            (false, t.invoke_integration_elsewhere(path.display().to_string().into()))
        }
        IntegrationState::NotInstalled => (false, t.invoke_integration_missing()),
    };
    let system = match (available, cfg!(windows)) {
        (false, _) => "none",
        (_, true) => "windows",
        _ => "linux",
    };
    let button = if installed { texts.get_integrate_remove() } else { texts.get_integrate() };
    options.edit(|all| {
        if let Some(line) = all.line_mut("integration") {
            line.name = if available { status } else { texts.get_integrate() }.into();
            line.what = t.invoke_integration_info(system.into()).into();
            line.buttons = if available { vec![button.into()] } else { Vec::new() };
        }
    });
}

/// Integrate, or remove the integration (acts at once).
fn toggle_integration(ui: &MainWindow) {
    use crate::integrate;
    let exe = integrate::program_file();
    let result = if integrate::state(&exe) == integrate::IntegrationState::Installed {
        integrate::remove()
    } else {
        integrate::install(&exe)
    };
    if let Err(err) = result {
        ui.set_info_text(tr(ui).invoke_file_op_failed(err.to_string().into()));
    }
    show_integration_state(ui);
}

// ---------------------------------------------------------------------------------------------------------------
// "OK"

/// What was changed on the pages, into the settings. (The look is in `skins`, the viewer's own parts in `keep`.)
fn take_over(changed: &[(String, Value)], s: &mut Settings) {
    for (key, value) in changed {
        let number = u32::try_from(value.number()).unwrap_or(0);
        let two = if let Value::Pair(a, b) = value { [*a, *b].map(|one| one.max(0) as u32) } else { [0; 2] };
        let text = value.text().trim();
        let folder =
            |usual: PathBuf| if text.is_empty() { usual } else { crate::settings::expand_home(text) };
        let name = |usual: String| if text.is_empty() { usual } else { text.to_string() };
        match key.as_str() {
            "language" => {
                let code = LANGUAGES.get(value.at()).map_or("", |(code, _)| code);
                s.language = (!code.is_empty()).then(|| code.to_string());
            }
            "sort" => s.sort = if value.at() == 1 { SortOrder::Modified } else { SortOrder::Name },
            "wheel_zooms" => s.wheel_zooms = value.at() == 1,
            // (From the next start: the size of the cache is fixed.)
            "prefetch_mb" => s.prefetch_mb = number.max(128),
            "image_browser" => s.image_browser = (!text.is_empty()).then(|| text.to_string()),
            "wrap_around" => s.wrap_around = value.is_on(),
            "escape_quits" => s.escape_quits = value.is_on(),
            // (With the icon there is nothing to choose, and what was chosen stays.)
            "windows" => s.single_instance = !SEVERAL.get(),
            "tray" => s.tray = value.is_on(),
            "tray-stays" => s.tray_stays = value.is_on(),
            "tray-look" => {
                s.tray_look = exocommon::tray::LOOKS.get(value.at()).copied().unwrap_or("auto").to_string();
            }
            "letters" => {
                let (least, most) = (*exocommon::LETTERS.start(), *exocommon::LETTERS.end());
                s.letters = value.number().clamp(least, most);
            }
            "see_through_menus" => s.see_through_menus = value.is_on(),
            "window_mode" => {
                s.window_mode = if value.at() == 1 { WindowMode::Fixed } else { WindowMode::FitImage }
            }
            "least_canvas" => s.least_canvas = [two[0].clamp(480, 4000), two[1].clamp(100, 4000)],
            "show_menubar" => s.show_menubar = value.is_on(),
            "show_toolbar" => s.show_toolbar = value.is_on(),
            "show_statusbar" => s.show_statusbar = value.is_on(),
            "show_strip" => s.show_strip = value.is_on(),
            "colour_profiles" => s.colour_profiles = value.is_on(),
            "transparency" => s.transparency = TRANSPARENCIES.get(value.at()).copied().unwrap_or_default(),
            "magnifier" => s.magnifier.size = number,
            "hud_position" => s.hud_position = value.is_on(),
            "hud_date" => s.hud_date = value.is_on(),
            "described" => s.described = value.is_on(),
            "describe_file" => s.describe_file = (!text.is_empty()).then(|| text.to_string()),
            "ask_save_options" => s.ask_save_options = value.is_on(),
            "jpeg_quality" => s.jpeg_quality = number.clamp(1, 100) as u8,
            "png_compression" => s.png_compression = PNG_LEVELS.get(value.at()).copied().unwrap_or_default(),
            "webp_lossless" => s.webp_lossless = value.is_on(),
            "webp_quality" => s.webp_quality = number.min(100) as f32,
            "method" => s.screenshot.method = ShotMethod::ALL.get(value.at()).copied().unwrap_or_default(),
            "command" => s.screenshot.command = text.to_string(),
            "pointer" => s.screenshot.pointer = value.is_on(),
            "delay_s" => s.screenshot.delay_s = number.max(1),
            "open_in_viewer" => s.screenshot.open_in_viewer = value.is_on(),
            "to_clipboard" => s.screenshot.to_clipboard = value.is_on(),
            "save_to_file" => s.screenshot.save_to_file = value.is_on(),
            "format" => s.screenshot.format = ShotFormat::ALL.get(value.at()).copied().unwrap_or_default(),
            "folder" => s.screenshot.folder = folder(ScreenshotSettings::default().folder),
            "name_pattern" => s.screenshot.name_pattern = name(ScreenshotSettings::default().name_pattern),
            "rect_place" => s.screenshot.rect[..2].copy_from_slice(&two),
            "rect_size" => s.screenshot.rect[2..].copy_from_slice(&two),
            "series_folder" => s.series.folder = folder(SeriesSettings::default().folder),
            "series_name" => s.series.name_pattern = name(SeriesSettings::default().name_pattern),
            "standby_into_series" => s.standby.into_series = value.is_on(),
            key => {
                let number = key.strip_prefix("favorites.").and_then(|number| number.parse::<usize>().ok());
                if let Some(slot) = number.and_then(|number| s.favorites.get_mut(number.wrapping_sub(1))) {
                    *slot = (!text.is_empty()).then(|| PathBuf::from(text));
                }
            }
        }
    }
}

/// The colour around the image; it is made of two lines. `old`: what stays if the typed one is none.
fn canvas_color(all: &Lines, old: Option<[u8; 3]>) -> Option<[u8; 3]> {
    match all.get("canvas").map_or(0, Value::at) {
        0 => None,
        place if place < OWN_CANVAS => Some(CANVAS_COLORS[place - 1]),
        _ => exocommon::skin::Rgb::typed(all.get("canvas_color")?.text()).map(|color| color.0).or(old),
    }
}

/// Takes over the values, applies what can be applied at once, and saves.
fn keep(ui: &MainWindow, window: &SettingsWindow, changed: &[(String, Value)]) {
    // With the form of a button still open: it counts, too.
    if window.get_own_open() {
        window.invoke_own_done();
    }
    let Some(options) = shown() else { return };
    let old = with_state(|st| st.settings.clone());
    let typed: Vec<String> = window.get_standby_keys().iter().map(String::from).collect();
    let (keys, wrong) = typed_keys(&typed, &old.standby.keys);
    match wrong {
        Some(WrongKeys::None(keys)) => ui.set_info_text(tr(ui).invoke_no_shortcut(keys.into())),
        Some(WrongKeys::Twice(keys)) => ui.set_info_text(tr(ui).invoke_shortcut_twice(keys.into())),
        None => {}
    }
    let (off, on, more) = chosen_types(window);
    filetypes::choose(&off, &on, &more);
    let videos_changed = plugins::take_settings(ui, window);
    let (tools, own_buttons) = toolbar::from_settings_window(ui);
    let programs = editors::from_settings_window();
    let canvas = options.read(|all| canvas_color(all, old.canvas_color));
    let looks = looks(&old);
    let look = options.read(|all| all.get("look").map_or(0, Value::at));
    let theme = skins::keep();
    let new = with_state(|st| {
        let s = &mut st.settings;
        // (These may have been changed in the menu.)
        (s.show_menubar, s.show_toolbar) = (ui.get_show_menubar(), ui.get_show_toolbar());
        (s.show_statusbar, s.show_strip) = (ui.get_show_statusbar(), ui.get_show_strip());
        take_over(changed, s);
        s.canvas_color = canvas;
        s.standby.keys = keys;
        (s.types_off, s.types_on, s.types_more) = (off, on, more);
        (s.toolbar, s.own_buttons) = (tools, own_buttons);
        s.video_tour = window.get_video_tour();
        if let Some(programs) = programs {
            s.programs = programs;
        }
        if !looks.is_empty() {
            s.look = look.checked_sub(1).and_then(|place| looks.get(place).cloned()).unwrap_or_default();
        }
        s.theme = theme;
        if let Err(err) = s.save() {
            eprintln!("exoimageviewer: could not save the settings: {err:#}");
        }
        s.clone()
    });
    apply(ui, &old, &new, videos_changed);
}

type Added = BTreeMap<String, String>;

/// The endings that are switched off, those switched on, and the added ones. (Only what is other than usual.)
fn chosen_types(window: &SettingsWindow) -> (Vec<String>, Vec<String>, Added) {
    let (mut off, mut on, mut more) = (Vec::new(), Vec::new(), Added::new());
    for (row, of) in window.get_types().iter().zip(filetypes::FILE_TYPES) {
        if row.on == of.quiet {
            let list = if row.on { &mut on } else { &mut off };
            list.extend(of.endings.iter().map(|ending| ending.to_string()));
        }
        let added = filetypes::cleaned(&row.more);
        if !added.is_empty() {
            more.insert(of.name.to_string(), added);
        }
    }
    (off, on, more)
}

fn apply(ui: &MainWindow, old: &Settings, new: &Settings, videos_changed: bool) {
    with_state(|st| editors::offer(ui, st));
    let looks =
        |s: &Settings| (s.theme, s.look.clone(), s.skin.clone(), s.icons.clone(), s.own_colors.clone());
    if looks(new) != looks(old) || new.letters != old.letters {
        set_theme(ui, new.theme);
    }
    set_transparency(ui, new.transparency);
    ui.set_show_menubar(new.show_menubar);
    ui.set_show_toolbar(new.show_toolbar);
    ui.set_show_statusbar(new.show_statusbar);
    ui.set_show_strip(new.show_strip);
    crate::theme::see_through_menus(new.see_through_menus);
    show_canvas_color(ui, new.canvas_color);
    with_state(|st| strip::follow(ui, st));
    let kde = with_state(|st| {
        crate::screenshot::use_settings(&st.settings.screenshot);
        st.platform.name() == "linux-kde"
    });
    ui.set_screenshot_wait(new.screenshot.delay_s as i32);
    ui.set_screenshot_area_enabled(crate::screenshot::area_available(kde));
    apply_language(new.language.as_deref());
    tray::show(ui);
    if new.tray || new.single_instance {
        listen_for_starts();
    }
    plugins::offer(ui);
    if new.favorites != old.favorites {
        tree::refresh(ui, true);
    }
    bars::refresh(ui);
    ui.set_show_hud_position(new.hud_position);
    ui.set_show_hud_date(new.hud_date);
    if (new.described, &new.describe_file) != (old.described, &old.describe_file) {
        with_state(|st| {
            st.info_path = None; // fill the panel again
            update_info_panel(ui, st);
        });
    }
    if new.window_mode == WindowMode::FitImage && old.window_mode != WindowMode::FitImage {
        if with_state(|st| st.work_area.is_none()) {
            let (area, _) = find_work_area(ui, new.window_cache.as_ref());
            with_state(|st| st.work_area = area);
        }
        with_state(|st| place_window_for_image(ui, st, true));
    }
    let types = |s: &Settings| (s.types_off.clone(), s.types_on.clone(), s.types_more.clone());
    if new.sort != old.sort || types(new) != types(old) || videos_changed {
        // Read the folder again in the new order; the current image stays (it comes from the cache). With unsaved
        // changes the list is only sorted: no question for a setting, and nothing is lost.
        if with_state(|st| st.is_dirty()) {
            with_state(|st| {
                if let Some(folder) = st.folder.as_mut() {
                    folder.set_sort(new.sort);
                }
                update_status(ui, st);
            });
        } else {
            run_action(ui, AfterAsk::Reorder);
        }
    }
}

#[derive(Debug, PartialEq)]
enum WrongKeys {
    /// No key combination: the old one stays.
    None(String),
    /// Already used by one above it: the lower one gets none.
    Twice(String),
}

type KeysOfKinds = BTreeMap<String, String>;

/// The keys of the stand-by as typed, one for each of `SHOT_KINDS` ("" = none), and what was wrong with them.
fn typed_keys(typed: &[String], old: &KeysOfKinds) -> (KeysOfKinds, Option<WrongKeys>) {
    let (mut keys, mut wrong) = (KeysOfKinds::new(), None);
    for (kind, text) in SHOT_KINDS.iter().zip(typed) {
        if text.trim().is_empty() {
            continue;
        }
        let new = match crate::hotkey::Shortcut::parse(text) {
            Some(shortcut) => shortcut.to_string(),
            None => {
                wrong = Some(WrongKeys::None(text.clone()));
                let Some(old) = old.get(*kind) else { continue };
                old.clone()
            }
        };
        if keys.values().any(|used| *used == new) {
            wrong = Some(WrongKeys::Twice(new));
        } else {
            keys.insert(kind.to_string(), new);
        }
    }
    (keys, wrong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_typed_in_the_settings() {
        let typed = |texts: [&str; 7]| texts.map(String::from);
        let map = |pairs: &[(&str, &str)]| -> KeysOfKinds {
            pairs.iter().map(|(kind, keys)| (kind.to_string(), keys.to_string())).collect()
        };
        let old = map(&[("all", "Ctrl+Print"), ("window", "F9")]);
        let (keys, wrong) = typed_keys(&typed(["ctrl+print", "", "f8", "", "", "", "F7"]), &old);
        assert_eq!((keys, wrong), (map(&[("all", "Ctrl+Print"), ("window", "F8"), ("series", "F7")]), None));
        let (keys, wrong) = typed_keys(&typed(["F6", "x", "y", "", "F6", "", ""]), &old);
        assert_eq!(keys, map(&[("all", "F6"), ("window", "F9")]));
        assert_eq!(wrong, Some(WrongKeys::Twice("F6".into())));
        assert!(typed_keys(&typed([""; 7]), &old).0.is_empty());
    }

    #[test]
    fn what_was_changed_is_kept() {
        let change = |key: &str, value: Value| (key.to_string(), value);
        let mut s = Settings::default();
        take_over(
            &[
                change("language", Value::At(3)),
                change("sort", Value::At(1)),
                change("least_canvas", Value::Pair(100, 5000)),
                change("webp_quality", Value::Number(77)),
                change("png_compression", Value::At(2)),
                change("rect_size", Value::Pair(640, 480)),
                change("name_pattern", " ".into()),
                change("favorites.10", "/pictures".into()),
                change("skin", Value::At(2)),
            ],
            &mut s,
        );
        assert_eq!((s.language.as_deref(), s.sort), (Some("de"), SortOrder::Modified));
        assert_eq!((s.least_canvas, s.webp_quality), ([480, 4000], 77.0));
        assert_eq!((s.png_compression, s.screenshot.rect), (PngLevel::Best, [0, 0, 640, 480]));
        // Without a name the usual one; what is not named here is left alone.
        assert_eq!(s.screenshot.name_pattern, Settings::default().screenshot.name_pattern);
        assert_eq!(s.favorites[9], Some(PathBuf::from("/pictures")));
        assert_eq!((s.skin.as_str(), s.jpeg_quality), ("", 90));
        take_over(&[change("language", Value::At(0)), change("favorites.10", "".into())], &mut s);
        assert_eq!((s.language, s.favorites[9].clone()), (None, None));
    }

    #[test]
    fn around_the_image() {
        let mut all = Lines::with_ok("en");
        all.page("view", "", "view").list("canvas", "", "", &[""; 5], 0).color(
            "canvas_color",
            "",
            "",
            "#102030",
        );
        let old = Some([1, 2, 3]);
        assert_eq!(canvas_color(&all, old), None);
        all.set("canvas", 2_usize);
        assert_eq!(canvas_color(&all, old), Some([0, 0, 0]));
        all.set("canvas", OWN_CANVAS);
        assert_eq!(canvas_color(&all, old), Some([16, 32, 48]));
        all.set("canvas_color", "blue");
        assert_eq!(canvas_color(&all, old), old);
    }
}
