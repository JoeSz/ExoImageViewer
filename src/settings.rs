// Program settings, kept as a TOML file beside the program (exoimageviewer-settings-linux.toml). Where nothing can be
// written there (/usr/bin, /Applications): in the user's settings folder, ~/.config/exoimageviewer/settings.toml on Linux.
//
// Rules: a missing file or a missing key means "use the default"; unknown keys are ignored (an older program
// can read a newer file); a damaged file is kept as settings.toml.broken-<time> and the defaults are used.

pub use exoimage_core::image_io::PngLevel;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::Context;
use serde::{Deserialize, Serialize};

/// Order of the images in a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    /// Natural file name order, case-insensitive (img2 before img10).
    #[default]
    Name,
    /// Last modification time, oldest first.
    Modified,
}

/// How the window size follows the images (task 4b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowMode {
    /// Like the old JSImageViewer: the window takes the size of the image, at most the free part of the screen.
    #[default]
    FitImage,
    /// The window keeps the size the user gave it.
    Fixed,
}

/// What is behind transparent areas of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Transparency {
    #[default]
    Checker,
    White,
    Black,
    /// The colour around the image.
    Theme,
}

/// Light or dark windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

/// The file type of saved screenshots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShotFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
}

impl ShotFormat {
    /// In the order of the drop-down list.
    pub const ALL: [ShotFormat; 3] = [ShotFormat::Png, ShotFormat::Jpeg, ShotFormat::Webp];

    pub fn extension(self) -> &'static str {
        match self {
            ShotFormat::Png => "png",
            ShotFormat::Jpeg => "jpg",
            ShotFormat::Webp => "webp",
        }
    }
}

/// Linux: who takes the screenshots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShotMethod {
    /// The best way the desktop offers.
    #[default]
    Auto,
    /// KDE: directly from KWin, exact pixels of every monitor.
    Kwin,
    Spectacle,
    /// The desktop portal: KDE, GNOME, COSMIC, Hyprland …
    Portal,
    /// The program in `command`.
    Command,
}

impl ShotMethod {
    /// In the order of the drop-down list.
    pub const ALL: [ShotMethod; 5] =
        [ShotMethod::Auto, ShotMethod::Kwin, ShotMethod::Spectacle, ShotMethod::Portal, ShotMethod::Command];
}

/// What happens with a new screenshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenshotSettings {
    pub open_in_viewer: bool,
    pub to_clipboard: bool,
    pub save_to_file: bool,
    /// Also for the series.
    pub format: ShotFormat,
    pub folder: PathBuf,
    /// File name without extension, chrono strftime syntax.
    pub name_pattern: String,
    pub method: ShotMethod,
    /// For `ShotMethod::Command`: {file} = where to save, {what} = all, monitor, window or area.
    pub command: String,
    /// The mouse pointer is on the picture.
    pub pointer: bool,
    /// Seconds for "Wait … seconds first" in the menu.
    pub delay_s: u32,
    /// The fixed rectangle: x, y, width, height on the picture of all monitors.
    pub rect: [u32; 4],
}

impl ScreenshotSettings {
    pub const DELAYS: std::ops::RangeInclusive<u32> = 1..=3600;
}

impl Default for ScreenshotSettings {
    fn default() -> Self {
        Self {
            open_in_viewer: true,
            to_clipboard: false,
            save_to_file: false,
            format: ShotFormat::Png,
            folder: default_screenshot_folder(),
            name_pattern: "Screenshot_%Y-%m-%d_%H-%M-%S".to_string(),
            method: ShotMethod::Auto,
            command: String::new(),
            pointer: false,
            delay_s: 3,
            rect: [0; 4],
        }
    }
}

/// How the last image was printed (with `print_fit` and `print_paper`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintSettings {
    /// Across and down: 0 = left / top, 1 = middle, 2 = right / bottom.
    pub place: [u8; 2],
    /// Left, top, right, bottom.
    pub margins_mm: [f64; 4],
    /// Width of the own size.
    pub width_mm: f64,
    /// None: what is usual in the region.
    pub inches: Option<bool>,
    pub caption_name: bool,
    pub caption_date: bool,
}

impl PrintSettings {
    pub const MARGIN: std::ops::RangeInclusive<f64> = 0.0..=100.0;
    pub const WIDTH: std::ops::RangeInclusive<f64> = 1.0..=5000.0;
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            place: [1, 1],
            margins_mm: [5.0; 4],
            width_mm: 100.0,
            inches: None,
            caption_name: false,
            caption_date: false,
        }
    }
}

/// Another program for files of certain types ("Edit", task 26).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Program {
    /// "" = the name comes from the command.
    pub name: String,
    pub command: String,
    /// "jpg png"; "" = every type.
    pub types: String,
}

impl Program {
    pub fn title(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let first = crate::platform::split_command(&self.command).into_iter().next().unwrap_or_default();
        // Also a Windows path read on Linux: the last part.
        let last = first.rsplit(['/', '\\']).next().unwrap_or_default();
        last.strip_suffix(".exe").unwrap_or(last).to_string()
    }

    pub fn opens(&self, file: &Path) -> bool {
        // Two ways to write the same type.
        let plain = |ext: &str| match ext.trim_start_matches('.').to_lowercase().as_str() {
            "jpeg" => "jpg".to_string(),
            "tiff" => "tif".to_string(),
            other => other.to_string(),
        };
        let wanted = plain(&file.extension().unwrap_or_default().to_string_lossy());
        let mut types = self.types.split([' ', ',', ';']).filter(|t| !t.is_empty()).peekable();
        types.peek().is_none() || types.any(|t| plain(t) == wanted)
    }
}

/// The magnifier (task 31).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MagnifierSettings {
    /// Square instead of round.
    pub square: bool,
    /// Screen pixels per image pixel.
    pub factor: f64,
    /// Width of the glass, logical pixels.
    pub size: u32,
}

impl MagnifierSettings {
    pub const SIZES: std::ops::RangeInclusive<u32> = 100..=800;
}

impl Default for MagnifierSettings {
    fn default() -> Self {
        Self { square: false, factor: 1.0, size: 260 }
    }
}

/// The series of screenshots (task 22).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeriesSettings {
    /// The folder, with the date (chrono strftime): one per day.
    pub folder: PathBuf,
    /// File name without extension; ### = the number.
    pub name_pattern: String,
    /// Timed series: seconds between two pictures, how many (0 = until stopped), window out of the way.
    pub interval_s: u32,
    pub count: u32,
    pub minimize: bool,
    /// Its place in `SHOT_KINDS`.
    pub what: u8,
}

impl Default for SeriesSettings {
    fn default() -> Self {
        Self {
            folder: default_screenshot_folder().join("series-%Y-%m-%d"),
            name_pattern: "shot_###".to_string(),
            interval_s: 5,
            count: 0,
            minimize: true,
            what: 0,
        }
    }
}

/// What a key of the stand-by does, in the order of the lists of the window: all monitors, this monitor, active window,
/// active window without frame, area, fixed rectangle, start and stop the timed series.
pub const SHOT_KINDS: [&str; 7] = ["all", "monitor", "window", "content", "area", "rect", "series"];

/// Screenshots by keyboard shortcut, with an icon next to the clock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StandbyFile")]
pub struct StandbySettings {
    /// The pictures get a number in the folder of the series.
    pub into_series: bool,
    /// "all" = "Ctrl+Print": one of `SHOT_KINDS` and its keys.
    pub keys: BTreeMap<String, String>,
    /// KDE only.
    pub asked: BTreeMap<String, AskedKeys>,
}

/// The keys KDE was asked for last, and the number of the name they have there (`hotkey::Wish`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AskedKeys {
    pub keys: String,
    pub round: u32,
}

/// As it is in the file; up to version 0.6 there was one shortcut for one kind (0 to 2).
#[derive(Deserialize)]
struct StandbyFile {
    #[serde(default)]
    into_series: bool,
    keys: Option<BTreeMap<String, String>>,
    #[serde(default)]
    asked: BTreeMap<String, AskedKeys>,
    shortcut: Option<String>,
    what: Option<usize>,
    asked_keys: Option<String>,
    asked_round: Option<u32>,
}

impl From<StandbyFile> for StandbySettings {
    fn from(file: StandbyFile) -> Self {
        let StandbyFile { into_series, keys: Some(keys), asked, .. } = file else {
            let mut new = StandbySettings { into_series: file.into_series, ..StandbySettings::default() };
            if let Some(shortcut) = file.shortcut {
                let kind = SHOT_KINDS[file.what.unwrap_or(0).min(2)];
                new.keys = BTreeMap::from([(kind.to_string(), shortcut)]);
            }
            // (KDE knew it by the name that belongs to all monitors now.)
            let asked =
                AskedKeys { keys: file.asked_keys.unwrap_or_default(), round: file.asked_round.unwrap_or(0) };
            if asked != AskedKeys::default() {
                new.asked.insert(SHOT_KINDS[0].to_string(), asked);
            }
            return new;
        };
        StandbySettings { into_series, keys, asked }
    }
}

impl StandbySettings {
    /// The number for the next question: KDE gives a name it knows no other keys, so other keys need a new one.
    pub fn next_round(&self, kind: &str) -> u32 {
        let Some(asked) = self.asked.get(kind) else { return 0 };
        let others = !asked.keys.is_empty() && self.keys.get(kind) != Some(&asked.keys);
        asked.round.saturating_add(u32::from(others))
    }
}

impl Default for StandbySettings {
    fn default() -> Self {
        let keys = BTreeMap::from([(SHOT_KINDS[0].to_string(), "Ctrl+Print".to_string())]);
        Self { into_series: false, keys, asked: BTreeMap::new() }
    }
}

/// "~/Pictures" typed into a folder field: the home folder.
pub fn expand_home(path: &str) -> PathBuf {
    match (path.trim().strip_prefix("~/"), directories::BaseDirs::new()) {
        (Some(rest), Some(dirs)) => dirs.home_dir().join(rest),
        _ => PathBuf::from(path.trim()),
    }
}

/// All settings. `#[serde(default)]`: every key missing from the file gets its value from `Default`.
// Field order matters for TOML: plain values first, tables (favorites, screenshot) last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// UI language ("hu", "de", "en"); None = the system language.
    pub language: Option<String>,
    pub sort: SortOrder,
    /// Paging past the last image jumps to the first one.
    pub wrap_around: bool,
    /// JPEG quality when an image has to be re-encoded, 1..=100.
    pub jpeg_quality: u8,
    pub png_compression: PngLevel,
    /// WebP quality, 0.0..=100.0 (lossy WebP).
    pub webp_quality: f32,
    /// Save WebP without loss.
    pub webp_lossless: bool,
    /// Command of the external editor ("gimp"), None = not set.
    /// Before the list `programs` (read once, then moved there).
    pub external_editor: Option<String>,
    /// Command of the image browser (Ctrl+Shift+B), started with the image's folder, e.g. "photo-browser".
    pub image_browser: Option<String>,
    /// Memory for images loaded ahead, in MB.
    pub prefetch_mb: u32,
    /// Esc quits the program (after leaving full screen, the colour picker and the selection, one per press).
    pub escape_quits: bool,
    /// What the right mouse button draws.
    pub selection_shape: crate::view::ShapeKind,
    pub show_menubar: bool,
    pub show_toolbar: bool,
    /// Its buttons in their order, "-" is a line between groups; empty: the usual ones (`crate::toolbar`).
    pub toolbar: Vec<String>,
    pub show_statusbar: bool,
    /// A thin frame around the image (task 13).
    pub show_image_border: bool,
    /// The properties panel (file data, EXIF) on the right.
    pub show_sidebar: bool,
    /// The small pictures of the folder at the bottom, and how large they are (logical pixels).
    pub show_strip: bool,
    pub strip_side: u32,
    /// The folder tree on the left, and its width (logical pixels).
    pub show_tree: bool,
    pub tree_width: u32,
    /// A video while paging: the silent tour through it after a second.
    pub video_tour: bool,
    /// 0..=100
    pub video_volume: u8,
    pub video_muted: bool,
    /// The bars that "Only the picture" has hidden and brings back (`crate::app`, bars.rs); empty: none.
    pub hidden_bars: Vec<String>,
    /// On-image text like the old JSImageViewer: file type and position ("Jpg 12/345").
    pub hud_position: bool,
    /// On-image text: the file's date and time.
    pub hud_date: bool,
    /// The properties panel also shows what only the database of photo-describe knows; and where that lies (None: where the
    /// script keeps it).
    pub described: bool,
    pub describe_file: Option<String>,
    pub window_mode: WindowMode,
    /// In the mode "fits the image" the area for the image is at least this big (logical pixels).
    pub least_canvas: [u32; 2],
    /// The colour around the image; None = that of the program.
    pub canvas_color: Option<[u8; 3]>,
    /// Shows the colours as the profiles of the picture and of the monitor say.
    pub colour_profiles: bool,
    /// File types left out when paging through a folder ("cr2", "pdf"); a file opened by itself is always shown.
    pub types_off: Vec<String>,
    /// The same for types that are left out usually, because they lie everywhere ("txt"): these are paged through.
    pub types_on: Vec<String>,
    /// Further endings that the user has added to a type ("JPEG": "jps mpo").
    pub types_more: BTreeMap<String, String>,
    pub transparency: Transparency,
    pub theme: ThemeChoice,
    /// Linux: the style of buttons and lists, as Qt names it ("Breeze", "Fusion" …); "" = as the system.
    pub look: String,
    /// The folder of the skin (docs/skins.md); "" = without.
    pub skin: String,
    /// Whose icons are shown: "" = those of the skin, "*own" = those of the program, otherwise the folder of another skin.
    pub icons: String,
    /// The colours that the user has changed, by the folder of the skin.
    #[serde(rename = "own-colors")]
    pub own_colors: BTreeMap<String, crate::skin::OwnColors>,
    /// Linux: the menus let a little of what is behind them through.
    pub see_through_menus: bool,
    /// The wheel alone zooms and Ctrl + wheel pages (normally the other way round).
    pub wheel_zooms: bool,
    /// A second start opens its image in the window that is already running.
    pub single_instance: bool,
    /// "Save as" shows the format options (quality, compression); off = the values above are used as they are.
    pub ask_save_options: bool,
    /// Colour of the corners after a fine rotation, and of transparent areas saved as JPEG.
    pub fill_color: [u8; 3],
    /// Fine rotation leaves the corners transparent (formats with alpha; JPEG still gets `fill_color`).
    pub rotate_transparent: bool,
    /// Fine rotation cuts the slanting edges off.
    pub rotate_crop: bool,
    /// How the last printed image was laid on the paper (task 18).
    pub print_fit: crate::print::PrintFit,
    /// The paper chosen for printing (its key in crate::print::PAPERS); "" = what the printer has set.
    pub print_paper: String,
    /// Ten favourite folders (keys 1..9 and 0). Stored as a table, because TOML arrays cannot hold empty slots.
    #[serde(with = "favorites_table")]
    pub favorites: [Option<PathBuf>; 10],
    pub print: PrintSettings,
    pub screenshot: ScreenshotSettings,
    pub series: SeriesSettings,
    pub standby: StandbySettings,
    pub magnifier: MagnifierSettings,
    /// For "Edit": the first one that opens the type of the file is started.
    pub programs: Vec<Program>,
    /// The buttons that the user has added to the toolbar.
    pub own_buttons: Vec<crate::own_buttons::OwnButton>,
    /// The plugins that are switched on, by the name of their folder.
    pub plugins: Vec<String>,
    /// Those that came with the program and are switched off.
    pub plugins_off: Vec<String>,
    /// Where the models of the plugins are, relative to the folder of the program if it is in there; "": the usual one beside
    /// the program (src/models.rs).
    pub models_folder: String,
    /// The common folder of all AI programs (src/shared_models.rs); "": the one that is found, "-": none.
    pub common_models: String,
    /// The models are run on the processor, also if there is a graphics card.
    pub models_on_processor: bool,
    /// The last values of "Improve image".
    pub enhance: crate::edit::Enhance,
    /// The last strengths of blur, pixelate and sharpen.
    pub effect: crate::edit::EffectSettings,
    /// The last shape and look of a straightened paper.
    pub straighten: crate::edit::document::StraightenSettings,
    /// Descriptions from a language model.
    pub assistant: crate::assistant::AssistantSettings,
    /// The model that changes a painted part of the picture.
    pub image_editor: crate::image_editor::ImageEditorSettings,
    /// Drawing: the last tool, and colour, thickness and shadow of every tool.
    pub drawing: crate::edit::DrawSettings,
    /// The watermark saved with "Save as default" (task 16; the batch run uses it too).
    pub watermark: Option<crate::edit::Watermark>,
    /// The batch window's fields, kept for the next run (task 19).
    pub batch: crate::batch::BatchSettings,
    /// Saved settings of the batch window (task 38).
    pub batch_recipes: crate::batch::Recipes,
    /// The fields of the animation window (task 34).
    pub animation: crate::animation::AnimationSettings,
    /// Remembered by the program, not shown in the settings window.
    pub window_cache: Option<WindowCache>,
}

/// The free part of the screen and the window parts around the canvas, measured once (physical pixels), so the
/// window can open at the right size without being maximised first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowCache {
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: u32,
    pub work_h: u32,
    pub chrome_w: u32,
    pub chrome_h: u32,
    pub scale: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            sort: SortOrder::Name,
            wrap_around: false,
            jpeg_quality: 90,
            png_compression: PngLevel::Default,
            webp_quality: 90.0,
            webp_lossless: false,
            external_editor: None,
            image_browser: None,
            fill_color: [255, 255, 255],
            rotate_transparent: false,
            rotate_crop: false,
            print_fit: crate::print::PrintFit::FitPage,
            print_paper: String::new(),
            prefetch_mb: 1024,
            escape_quits: true,
            selection_shape: Default::default(),
            show_menubar: true,
            show_toolbar: true,
            toolbar: Vec::new(),
            show_statusbar: true,
            show_image_border: false,
            show_sidebar: false,
            show_strip: false,
            strip_side: 84,
            show_tree: false,
            tree_width: 240,
            video_tour: true,
            video_volume: 100,
            video_muted: false,
            hidden_bars: Vec::new(),
            hud_position: true,
            hud_date: true,
            described: false,
            describe_file: None,
            window_mode: WindowMode::FitImage,
            least_canvas: [480, 320],
            canvas_color: None,
            colour_profiles: true,
            types_off: Vec::new(),
            types_on: Vec::new(),
            types_more: BTreeMap::new(),
            transparency: Transparency::Checker,
            theme: ThemeChoice::System,
            look: String::new(),
            skin: String::new(),
            icons: String::new(),
            own_colors: BTreeMap::new(),
            see_through_menus: true,
            wheel_zooms: false,
            single_instance: false,
            ask_save_options: true,
            favorites: Default::default(),
            print: PrintSettings::default(),
            screenshot: ScreenshotSettings::default(),
            series: SeriesSettings::default(),
            standby: StandbySettings::default(),
            magnifier: MagnifierSettings::default(),
            programs: Vec::new(),
            own_buttons: Vec::new(),
            plugins: Vec::new(),
            plugins_off: Vec::new(),
            models_folder: String::new(),
            common_models: String::new(),
            models_on_processor: false,
            enhance: crate::edit::Enhance::default(),
            effect: crate::edit::EffectSettings::default(),
            straighten: Default::default(),
            assistant: Default::default(),
            image_editor: Default::default(),
            drawing: crate::edit::DrawSettings::default(),
            watermark: None,
            batch: crate::batch::BatchSettings::default(),
            batch_recipes: Default::default(),
            animation: crate::animation::AnimationSettings::default(),
            window_cache: None,
        }
    }
}

impl Settings {
    /// Where the settings file lives.
    pub fn path() -> PathBuf {
        static PLACE: OnceLock<PathBuf> = OnceLock::new();
        let find = || {
            // (For trials: not the settings of the user.)
            if let Some(path) = std::env::var_os("EXOIMAGEVIEWER_SETTINGS").filter(|path| !path.is_empty()) {
                return path.into();
            }
            let home = match directories::BaseDirs::new() {
                Some(dirs) => dirs.config_dir().join("exoimageviewer").join("settings.toml"),
                // No home directory (very unusual): fall back to the current directory.
                None => PathBuf::from("exoimageviewer-settings.toml"),
            };
            // macOS: the program lies inside its bundle, which stays as it was signed.
            if cfg!(any(test, target_os = "macos")) {
                return home;
            }
            crate::integrate::program_file().parent().and_then(|dir| beside(dir, &home)).unwrap_or(home)
        };
        PLACE.get_or_init(find).clone()
    }

    /// Loads the settings. Never fails: problems are reported on stderr and the defaults are used.
    pub fn load() -> Settings {
        let settings = load_from(&Self::path());
        *lock_base() = to_table(&settings);
        settings
    }

    /// Saves the settings (into a temporary file first, then renamed, so a crash never leaves half a file). Only what
    /// this program changed: another window may have saved other settings in the meantime.
    pub fn save(&self) -> anyhow::Result<()> {
        let mut base = lock_base();
        save_changes(self, base.as_ref(), &Self::path())?;
        *base = to_table(self);
        Ok(())
    }

    /// Keeps the numbers in their valid range (a hand-edited file may contain anything).
    fn sanitized(mut self) -> Settings {
        self.jpeg_quality = self.jpeg_quality.clamp(1, 100);
        self.webp_quality =
            if self.webp_quality.is_finite() { self.webp_quality.clamp(0.0, 100.0) } else { 90.0 };
        if !(1.0..=64.0).contains(&self.magnifier.factor) {
            self.magnifier.factor = 1.0;
        }
        let sizes = MagnifierSettings::SIZES;
        self.magnifier.size = self.magnifier.size.clamp(*sizes.start(), *sizes.end());
        let delays = ScreenshotSettings::DELAYS;
        self.screenshot.delay_s = self.screenshot.delay_s.clamp(*delays.start(), *delays.end());
        let own: Vec<String> = self.own_buttons.iter().map(|button| button.key()).collect();
        self.toolbar = crate::toolbar::known(&self.toolbar, &own);
        self.print.place = self.print.place.map(|step| step.min(2));
        for margin in &mut self.print.margins_mm {
            if !PrintSettings::MARGIN.contains(margin) {
                *margin = 5.0;
            }
        }
        if !PrintSettings::WIDTH.contains(&self.print.width_mm) {
            self.print.width_mm = 100.0;
        }
        self.least_canvas = [self.least_canvas[0].clamp(480, 4000), self.least_canvas[1].clamp(100, 4000)];
        // The one external editor of earlier versions is the first program of the list, for every type.
        if let Some(command) = self.external_editor.take().filter(|c| !c.trim().is_empty()) {
            if self.programs.iter().all(|p| p.command != command) {
                self.programs.insert(0, Program { command, ..Program::default() });
            }
        }
        self
    }
}

/// The settings file in the folder of the program; the first time it starts with the settings that were in `home`.
/// None: nothing can be written there. (Its name has the system in it: one folder may be used by two of them.)
fn beside(folder: &Path, home: &Path) -> Option<PathBuf> {
    let path = folder.join(format!("exoimageviewer-settings-{}.toml", std::env::consts::OS));
    if path.is_file() {
        return Some(path);
    }
    let part = folder.join(format!(".exoimageviewer-settings-{}", std::process::id()));
    let old = fs::read(home).ok();
    let made = fs::write(&part, old.as_deref().unwrap_or_default());
    let done = match (&made, old) {
        (Ok(()), Some(_)) => fs::rename(&part, &path),
        _ => made,
    };
    let _ = fs::remove_file(&part);
    done.ok().map(|()| path)
}

fn load_from(path: &Path) -> Settings {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        // First start: no file yet.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
        Err(err) => {
            eprintln!("exoimageviewer: cannot read {}: {err}", path.display());
            return Settings::default();
        }
    };
    let parsed = String::from_utf8(bytes)
        .map_err(|err| err.to_string())
        .and_then(|text| toml::from_str::<Settings>(&text).map_err(|err| err.to_string()));
    match parsed {
        Ok(settings) => settings.sanitized(),
        Err(err) => {
            // Keep the damaged file for the user, start with the defaults.
            let backup = broken_backup_path(path);
            eprintln!(
                "exoimageviewer: {} is damaged ({err}); kept as {}, using the defaults",
                path.display(),
                backup.display()
            );
            if let Err(err) = fs::rename(path, &backup) {
                eprintln!("exoimageviewer: could not rename it: {err}");
            }
            Settings::default()
        }
    }
}

/// The settings as they were when this program last read or wrote them.
fn lock_base() -> std::sync::MutexGuard<'static, Option<toml::Table>> {
    static BASE: std::sync::Mutex<Option<toml::Table>> = std::sync::Mutex::new(None);
    BASE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn to_table(settings: &Settings) -> Option<toml::Table> {
    toml::Table::try_from(settings).ok()
}

/// Puts the changes from `base` to `mine` onto what is in the file now.
fn save_changes(mine: &Settings, base: Option<&toml::Table>, path: &Path) -> anyhow::Result<()> {
    let disk = fs::read_to_string(path).ok().and_then(|text| text.parse::<toml::Table>().ok());
    let merged = match (base, to_table(mine), disk) {
        (Some(base), Some(mine), Some(mut disk)) => {
            merge(base, &mine, &mut disk);
            // Something in it that does not fit together: our own settings are complete and right.
            disk.try_into::<Settings>().ok()
        }
        _ => None,
    };
    save_to(merged.as_ref().unwrap_or(mine), path)
}

fn merge(base: &toml::Table, mine: &toml::Table, disk: &mut toml::Table) {
    for key in base.keys().chain(mine.keys().filter(|k| !base.contains_key(*k))) {
        match (base.get(key), mine.get(key)) {
            (old, new) if old == new => {}
            (Some(toml::Value::Table(old)), Some(toml::Value::Table(new))) => match disk.get_mut(key) {
                Some(toml::Value::Table(disk)) => merge(old, new, disk),
                _ => {
                    disk.insert(key.clone(), toml::Value::Table(new.clone()));
                }
            },
            (_, Some(new)) => {
                disk.insert(key.clone(), new.clone());
            }
            (_, None) => {
                disk.remove(key);
            }
        }
    }
}

fn save_to(settings: &Settings, path: &Path) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let text = toml::to_string_pretty(settings).context("cannot convert the settings to TOML")?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text).with_context(|| format!("cannot write {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("cannot replace {}", path.display()))?;
    Ok(())
}

/// settings.toml -> settings.toml.broken-20261221-153000
fn broken_backup_path(path: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".broken-{stamp}"));
    path.with_file_name(name)
}

fn default_screenshot_folder() -> PathBuf {
    let pictures = directories::UserDirs::new()
        .and_then(|dirs| dirs.picture_dir().map(Path::to_path_buf))
        .or_else(|| directories::BaseDirs::new().map(|dirs| dirs.home_dir().join("Pictures")))
        .unwrap_or_else(|| PathBuf::from("."));
    pictures.join("Screenshots")
}

/// Stores `[Option<PathBuf>; 10]` as a TOML table: `[favorites]` with keys "0".."9", empty slots left out.
mod favorites_table {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(slots: &[Option<PathBuf>; 10], ser: S) -> Result<S::Ok, S::Error> {
        let map: BTreeMap<String, &PathBuf> = slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| slot.as_ref().map(|path| (index.to_string(), path)))
            .collect();
        map.serialize(ser)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<[Option<PathBuf>; 10], D::Error> {
        let map = BTreeMap::<String, PathBuf>::deserialize(de)?;
        let mut slots: [Option<PathBuf>; 10] = Default::default();
        for (key, path) in map {
            // Keys outside 0..9 are ignored, like unknown keys elsewhere.
            if let Ok(index) = key.parse::<usize>() {
                if let Some(slot) = slots.get_mut(index) {
                    *slot = Some(path);
                }
            }
        }
        Ok(slots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    #[test]
    fn defaults_when_file_missing() {
        let dir = temp_dir("missing");
        let settings = load_from(&dir.join("settings.toml"));
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.language, None);
        assert_eq!(settings.sort, SortOrder::Name);
        assert!(!settings.wrap_around);
        assert_eq!(settings.jpeg_quality, 90);
        assert_eq!(settings.png_compression, PngLevel::Default);
        assert_eq!(settings.webp_quality, 90.0);
        assert!(settings.favorites.iter().all(Option::is_none));
        assert_eq!(settings.external_editor, None);
        assert_eq!(settings.prefetch_mb, 1024);
        assert!(settings.escape_quits);
        assert!(settings.show_menubar && !settings.show_sidebar);
        assert_eq!(settings.window_mode, WindowMode::FitImage);
        assert!(settings.screenshot.open_in_viewer);
        assert!(!settings.screenshot.to_clipboard);
        assert!(!settings.screenshot.save_to_file);
        assert!(settings.screenshot.folder.ends_with("Screenshots"));
        assert_eq!(settings.screenshot.name_pattern, "Screenshot_%Y-%m-%d_%H-%M-%S");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recipes_of_two_windows() {
        let dir = temp_dir("recipes");
        let path = dir.join("settings.toml");
        let start = Settings::default();
        save_to(&start, &path).unwrap();
        let base = to_table(&start);
        let with = |name: &str| {
            let mut settings = start.clone();
            settings.batch_recipes.insert(name.into(), Default::default());
            settings
        };
        save_changes(&with("Webre 1920"), base.as_ref(), &path).unwrap();
        save_changes(&with("Mamának. \"jó\""), base.as_ref(), &path).unwrap();
        let both = load_from(&path);
        assert_eq!(both.batch_recipes.keys().collect::<Vec<_>>(), ["Mamának. \"jó\"", "Webre 1920"]);
        // Deleted in one window: gone, the other one stays.
        let mut less = both.clone();
        less.batch_recipes.remove("Webre 1920");
        save_changes(&less, to_table(&both).as_ref(), &path).unwrap();
        assert_eq!(load_from(&path), less);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keys_of_the_standby() {
        let read = |text: &str| toml::from_str::<Settings>(text).unwrap().standby;
        assert_eq!(read(""), StandbySettings::default());
        // Version 0.6: one shortcut.
        let old = read("[standby]\nshortcut = \"F9\"\nwhat = 2\nasked_keys = \"F9\"\nasked_round = 3\n");
        assert_eq!(old.keys, BTreeMap::from([("window".to_string(), "F9".to_string())]));
        assert_eq!((old.asked["all"].round, old.next_round("window")), (3, 0));
        let mut same = read("[standby]\nshortcut = \"F9\"\nasked_keys = \"F9\"\nasked_round = 3\n");
        assert_eq!(same.next_round("all"), 3);
        same.keys.insert("all".into(), "F8".into());
        assert_eq!(same.next_round("all"), 4);
        // No keys at all is also a choice.
        assert!(read("[standby.keys]\n").keys.is_empty());
    }

    #[test]
    fn roundtrip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("sub").join("settings.toml");
        let mut settings = Settings {
            language: Some("de".into()),
            sort: SortOrder::Modified,
            wrap_around: true,
            jpeg_quality: 75,
            png_compression: PngLevel::Best,
            webp_quality: 80.5,
            programs: vec![Program { name: "GIMP".into(), command: "gimp".into(), types: "jpg png".into() }],
            plugins: vec!["example-program".into()],
            plugins_off: vec!["video-player".into()],
            models_folder: "/data/models".into(),
            common_models: "/data/ai".into(),
            models_on_processor: true,
            prefetch_mb: 256,
            escape_quits: false,
            selection_shape: crate::view::ShapeKind::Ellipse,
            show_menubar: false,
            show_toolbar: false,
            toolbar: vec!["open".into(), "-".into(), "print".into()],
            show_statusbar: false,
            show_image_border: true,
            image_browser: Some("photo-browser".into()),
            show_sidebar: true,
            show_strip: true,
            strip_side: 140,
            show_tree: true,
            tree_width: 300,
            video_tour: false,
            video_volume: 35,
            video_muted: true,
            hidden_bars: vec!["toolbar".into()],
            window_mode: WindowMode::Fixed,
            transparency: Transparency::Black,
            theme: ThemeChoice::Dark,
            skin: "midnight".to_string(),
            icons: "breeze".to_string(),
            own_colors: BTreeMap::from([(
                "midnight".to_string(),
                crate::skin::OwnColors {
                    dark: crate::skin::Colors {
                        accent: Some(crate::skin::Rgb([9, 8, 7])),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )]),
            see_through_menus: false,
            wheel_zooms: true,
            single_instance: true,
            ask_save_options: false,
            fill_color: [10, 20, 30],
            rotate_transparent: true,
            print_fit: crate::print::PrintFit::OriginalSize,
            print_paper: "A5".into(),
            window_cache: Some(WindowCache {
                work_x: 0,
                work_y: 0,
                work_w: 1920,
                work_h: 1032,
                chrome_w: 0,
                chrome_h: 110,
                scale: 1.25,
            }),
            ..Settings::default()
        };
        settings.favorites[0] = Some(PathBuf::from("/home/user/Bilder"));
        settings.favorites[3] = Some(PathBuf::from("/home/user/ékezet és szóköz"));
        settings.screenshot.save_to_file = true;
        settings.screenshot.format = ShotFormat::Webp;
        settings.screenshot.name_pattern = "shot_%H%M".into();
        settings.series.interval_s = 60;
        settings.series.minimize = false;
        settings.print.margins_mm = [0.0, 12.7, 5.0, 100.0];
        settings.print.inches = Some(true);
        settings.screenshot.pointer = true;
        settings.screenshot.rect = [10, 20, 300, 200];
        settings.standby.into_series = true;
        settings.standby.keys.insert("series".into(), "F9".into());
        settings.standby.asked.insert("all".into(), AskedKeys { keys: "Ctrl+Print".into(), round: 3 });
        let style = crate::edit::ToolStyle {
            color: [1, 2, 3],
            size: 7.0,
            shadow: false,
            opacity: 60,
            head: 150,
            fill: true,
        };
        settings.drawing.tool = crate::edit::Tool::Number;
        settings.drawing.styles.insert(crate::edit::Tool::Redact, style);
        settings.enhance.look = crate::edit::Look::Wow;
        settings.batch.names.pattern = "$Y-###_$F".into();
        settings.batch.names.collision = crate::batch::CollisionMode::Number;
        settings.batch.sort = SortOrder::Modified;
        settings.batch.ops.folder = Some("/home/user/kész képek".into());
        settings.batch.ops.convert = Some(crate::batch::OutFormat::Webp);
        settings.batch.ops.resize.percent = Some(50.0);
        settings.watermark = Some(crate::edit::Watermark {
            placement: crate::edit::Placement::BottomRight,
            margin_px: 12,
            width_percent: 25.0,
            opacity: 0.6,
            source: crate::edit::WatermarkSource::Text {
                text: "© Joe".into(),
                style: crate::edit::TextStyle {
                    font_family: "Noto Sans".into(),
                    size_px: 48.0,
                    color: [255, 255, 255, 255],
                    bold: true,
                    italic: false,
                    background: crate::edit::TextBackground::HalfTransparent([0, 0, 0]),
                },
            },
        });

        save_to(&settings, &path).unwrap();
        assert_eq!(load_from(&path), settings);
        // The temporary file was renamed, not left behind.
        assert!(!path.with_extension("toml.tmp").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_file_kept_as_backup() {
        let dir = temp_dir("corrupt");
        let path = dir.join("settings.toml");
        let garbage = "jpeg_quality = = this is not toml [[[";
        fs::write(&path, garbage).unwrap();

        assert_eq!(load_from(&path), Settings::default());
        assert!(!path.exists(), "the damaged file must be renamed");
        let backups: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.to_string_lossy().contains("settings.toml.broken-"))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), garbage);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_settings_file_gets_new_defaults() {
        // A settings file from before task 13: the new switches get their defaults.
        let dir = temp_dir("old-ui");
        let path = dir.join("settings.toml");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "show_menubar = false\nshow_sidebar = true\n").unwrap();
        let settings = load_from(&path);
        assert!(!settings.show_menubar && settings.show_sidebar);
        assert!(settings.show_toolbar && settings.show_statusbar && !settings.show_image_border);
        assert_eq!(settings.image_browser, None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unknown_keys_ignored() {
        let dir = temp_dir("unknown");
        let path = dir.join("settings.toml");
        let text = concat!(
            "jpeg_quality = 75\n",
            "some_future_option = true\n",
            "[favorites]\n",
            "1 = \"/tmp\"\n",
            "42 = \"/x\"\n",
            "[future_table]\n",
            "x = 2\n",
        );
        fs::write(&path, text).unwrap();

        let settings = load_from(&path);
        assert_eq!(settings.jpeg_quality, 75);
        assert_eq!(settings.favorites[1], Some(PathBuf::from("/tmp")));
        assert_eq!(settings.prefetch_mb, 1024);
        assert!(path.exists(), "a valid file must not be treated as damaged");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_windows_keep_each_others_changes() {
        let dir = temp_dir("settings-two-windows");
        let path = dir.join("settings.toml");
        let start = Settings { image_browser: Some("gimp".into()), ..Settings::default() };
        save_to(&start, &path).unwrap();
        let base = to_table(&start);
        // Window A sets favourites and removes the editor, window B only its own things.
        let mut a = start.clone();
        a.favorites[2] = Some("/home/user/a".into());
        a.image_browser = None;
        a.jpeg_quality = 70;
        let mut b = start.clone();
        b.favorites[5] = Some("/home/user/b".into());
        b.show_sidebar = true;
        save_changes(&a, base.as_ref(), &path).unwrap();
        save_changes(&b, base.as_ref(), &path).unwrap();
        let mut both = a.clone();
        both.favorites[5] = Some("/home/user/b".into());
        both.show_sidebar = true;
        assert_eq!(load_from(&path), both);
        // Nothing changed: the file keeps what the others wrote.
        save_changes(&start, base.as_ref(), &path).unwrap();
        assert_eq!(load_from(&path), both);
        // No file (deleted): all settings are written.
        fs::remove_file(&path).unwrap();
        save_changes(&b, base.as_ref(), &path).unwrap();
        assert_eq!(load_from(&path), b);
    }

    #[test]
    fn programs_by_type() {
        let program =
            |types: &str| Program { types: types.into(), command: "x".into(), ..Program::default() };
        let opens = |types: &str, file: &str| program(types).opens(Path::new(file));
        assert!(opens("jpg png", "/a/b.JPEG") && opens(".tif;webp", "a.tiff") && opens("", "a.gif"));
        assert!(!opens("jpg png", "a.gif") && !opens("jpg", "jpg"));
        let named = |command: &str| Program { command: command.into(), ..Program::default() }.title();
        assert_eq!(named("flatpak run org.gimp.GIMP"), "flatpak");
        assert_eq!(named(r#""C:\Program Files\GIMP\gimp-3.exe" -n"#), "gimp-3");
        assert_eq!(named("/usr/bin/gimp"), "gimp");
    }

    #[test]
    fn old_editor_becomes_the_first_program() {
        let dir = temp_dir("settings-old-editor");
        let path = dir.join("settings.toml");
        fs::write(&path, "external_editor = \"gimp -n\"\n").unwrap();
        let settings = load_from(&path);
        assert_eq!(settings.external_editor, None);
        assert_eq!(settings.programs, [Program { command: "gimp -n".into(), ..Program::default() }]);
        // And only once.
        save_to(&settings, &path).unwrap();
        assert_eq!(load_from(&path), settings);
    }

    #[test]
    fn beside_the_program_if_possible() {
        let dir = temp_dir("beside");
        let (program, home) = (dir.join("program"), dir.join("home.toml"));
        fs::create_dir_all(&program).unwrap();
        // Nothing there yet: only the place.
        let path = beside(&program, &home).unwrap();
        assert_eq!(path.parent(), Some(program.as_path()));
        assert_eq!(fs::read_dir(&program).unwrap().count(), 0);
        // The old settings are taken over once and stay where they were.
        fs::write(&home, "wrap_around = false\n").unwrap();
        assert_eq!(beside(&program, &home).as_ref(), Some(&path));
        assert_eq!(fs::read_to_string(&path).unwrap(), "wrap_around = false\n");
        fs::write(&home, "other").unwrap();
        beside(&program, &home).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "wrap_around = false\n");
        assert!(home.is_file());
        assert_eq!(fs::read_dir(&program).unwrap().count(), 1);
        assert_eq!(beside(&dir.join("missing"), &home), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
