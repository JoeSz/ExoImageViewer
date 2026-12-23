// Screenshots (task 10): all monitors at native resolution, the current monitor, the active window or an area.
// KDE: KWin's screenshot interface monitor by monitor, put together without scaling (sharp with mixed scaling);
// where KWin refuses (no system integration) or for an area: Spectacle. Other Linux desktops: the desktop portal.
// Windows: GDI (native pixels), an area is chosen on the darkened monitors (area.rs). macOS: Apple's screencapture tool.

#[cfg(any(windows, test))]
mod area;
#[cfg(windows)]
mod area_window;
#[cfg(target_os = "linux")]
mod kscreen;
#[cfg(target_os = "linux")]
mod kwin;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod other;
pub mod series;
#[cfg(target_os = "linux")]
mod spectacle;
#[cfg(windows)]
mod windows;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use image::RgbaImage;

use crate::image_io::SaveOptions;
use crate::platform::ShotMode;
use crate::settings::{PngLevel, ScreenshotSettings, Settings, ShotMethod};

/// A screenshot and, if it was taken a less exact way, a note for the user.
pub struct Shot {
    pub image: RgbaImage,
    pub note: Option<ShotNote>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotNote {
    /// KWin refused (the program is not integrated): Spectacle took it; with mixed scaling it may be blurred.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    SpectacleFallback,
    /// Windows: the window for choosing an area could not be shown. The whole screen is there, the user crops.
    #[cfg_attr(not(windows), allow(dead_code))]
    CropYourself,
}

/// The error of a capture that the user broke off: nothing to report.
pub const CANCELLED: &str = "cancelled";

/// The texts of the area selection on Windows: at the start, and next to the size of the selected area.
static AREA_TEXTS: Mutex<Option<(String, String)>> = Mutex::new(None);

/// In the language of the program; without it they are English.
pub fn set_area_texts(start: String, end: String) {
    *AREA_TEXTS.lock().unwrap_or_else(PoisonError::into_inner) = Some((start, end));
}

/// Who takes the screenshots (Linux), and the command for "another program".
static METHOD: Mutex<(ShotMethod, String)> = Mutex::new((ShotMethod::Auto, String::new()));

/// The mouse pointer on the picture: by the settings, by the command line.
static POINTER: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

pub fn always_with_pointer() {
    POINTER[1].store(true, Ordering::Relaxed);
}

fn with_pointer() -> bool {
    POINTER.iter().any(|on| on.load(Ordering::Relaxed))
}

pub fn use_settings(settings: &ScreenshotSettings) {
    POINTER[0].store(settings.pointer, Ordering::Relaxed);
    *METHOD.lock().unwrap_or_else(PoisonError::into_inner) = (settings.method, settings.command.clone());
}

#[cfg(target_os = "linux")]
fn method() -> (ShotMethod, String) {
    METHOD.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Whether "Area…" can work: on KDE it needs Spectacle (other systems choose the area themselves).
#[cfg(target_os = "linux")]
pub fn area_available(kde: bool) -> bool {
    match method().0 {
        ShotMethod::Portal | ShotMethod::Command => true,
        ShotMethod::Spectacle => spectacle::installed(),
        ShotMethod::Auto | ShotMethod::Kwin => !kde || spectacle::installed(),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn area_available(_kde: bool) -> bool {
    true
}

/// Whether a single monitor or window can be taken without asking the user each time.
#[cfg(target_os = "linux")]
pub fn screen_choice(kde: bool) -> bool {
    match method().0 {
        ShotMethod::Auto => kde,
        // It always shows its own dialog for that.
        ShotMethod::Portal => false,
        _ => true,
    }
}

#[cfg(not(target_os = "linux"))]
pub fn screen_choice(_kde: bool) -> bool {
    true
}

/// True for the error of a capture that needed Spectacle while it is not installed.
pub fn is_spectacle_missing(err: &str) -> bool {
    #[cfg(target_os = "linux")]
    return err == spectacle::MISSING;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = err;
        false
    }
}

/// Takes the screenshot (blocking; call it on a worker thread). `kde`: the session is KDE Plasma.
pub fn capture(mode: ShotMode, kde: bool) -> Result<Shot, String> {
    let ShotMode::Fixed(rect) = mode else { return take(mode, kde) };
    let shot = take(ShotMode::AllScreens, kde)?;
    Ok(Shot { image: cut(&shot.image, rect)?, ..shot })
}

/// The part of the rectangle that is on the picture.
fn cut(image: &RgbaImage, [x, y, w, h]: [u32; 4]) -> Result<RgbaImage, String> {
    let w = w.min(image.width().saturating_sub(x));
    let h = h.min(image.height().saturating_sub(y));
    if w == 0 || h == 0 {
        return Err("the fixed rectangle is empty or outside of the monitors".into());
    }
    Ok(image::imageops::crop_imm(image, x, y, w, h).to_image())
}

#[cfg(target_os = "linux")]
fn take(mode: ShotMode, kde: bool) -> Result<Shot, String> {
    let plain = |image| Shot { image, note: None };
    // The portal takes everything by itself; a monitor, window or area is chosen in the desktop's own dialog.
    let by_portal = || crate::portal::screenshot(mode != ShotMode::AllScreens);
    let (method, command) = method();
    match method {
        ShotMethod::Auto if kde => {}
        ShotMethod::Auto => {
            return by_portal()
                .or_else(|err| {
                    // No portal for it (Xfce, for example): a program that is there. Not after "cancelled".
                    let known =
                        err.starts_with(crate::portal::NO_SCREENSHOTS).then(|| other::installed(mode));
                    known.flatten().map_or(Err(err), |words| other::capture(&words, mode))
                })
                .map(plain);
        }
        // An area is chosen in Spectacle either way.
        ShotMethod::Kwin if mode != ShotMode::Region => return by_kwin(mode).map(plain),
        ShotMethod::Kwin | ShotMethod::Spectacle => return spectacle::capture(mode).map(plain),
        ShotMethod::Portal => return by_portal().map(plain),
        ShotMethod::Command => {
            return other::capture(&crate::platform::split_command(&command), mode).map(plain);
        }
    }
    match by_kwin(mode) {
        Ok(image) => Ok(Shot { image, note: None }),
        Err(err) => {
            if std::env::var_os("EXOIMAGEVIEWER_TIMING").is_some() {
                eprintln!("exoimageviewer: KWin screenshot not possible ({err}), using Spectacle");
            }
            let note = (mode != ShotMode::Region).then_some(ShotNote::SpectacleFallback);
            spectacle::capture(mode).map(|image| Shot { image, note })
        }
    }
}

#[cfg(target_os = "linux")]
fn by_kwin(mode: ShotMode) -> Result<RgbaImage, String> {
    match mode {
        ShotMode::AllScreens | ShotMode::Fixed(_) => kscreen::read_outputs().and_then(|outputs| {
            let parts = outputs
                .into_iter()
                .map(|o| kwin::capture_screen(&o.name).map(|img| (o, img)))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(kscreen::compose(&parts))
        }),
        ShotMode::CurrentScreen => kwin::capture_active_screen(),
        ShotMode::ActiveWindow => kwin::capture_active_window(true),
        ShotMode::WindowContent => kwin::capture_active_window(false),
        ShotMode::Region => Err("an area is chosen in Spectacle".into()),
    }
}

/// Windows: GDI, native pixels.
#[cfg(windows)]
fn take(mode: ShotMode, _kde: bool) -> Result<Shot, String> {
    match mode {
        ShotMode::AllScreens | ShotMode::Fixed(_) => {
            windows::all_monitors().map(|image| Shot { image, note: None })
        }
        ShotMode::CurrentScreen => windows::current_monitor().map(|image| Shot { image, note: None }),
        ShotMode::ActiveWindow => windows::active_window(true).map(|image| Shot { image, note: None }),
        ShotMode::WindowContent => windows::active_window(false).map(|image| Shot { image, note: None }),
        ShotMode::Region => {
            let texts = AREA_TEXTS.lock().unwrap_or_else(PoisonError::into_inner).clone();
            windows::area(texts.unwrap_or_else(|| {
                ("Drag to select an area   (Esc: cancel)".into(), "Enter: OK   Esc: cancel".into())
            }))
        }
    }
}

/// macOS: Apple's screencapture tool.
#[cfg(target_os = "macos")]
fn take(mode: ShotMode, _kde: bool) -> Result<Shot, String> {
    macos::capture(mode).map(|image| Shot { image, note: None })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn take(_mode: ShotMode, _kde: bool) -> Result<Shot, String> {
    Err("not available on this system yet".into())
}

/// The date and time put into a pattern (chrono strftime). A pattern with a wrong % sign is used as it is: chrono
/// would end the program over it.
fn format_pattern(pattern: &str, now: chrono::DateTime<chrono::Local>) -> String {
    use chrono::format::{Item, StrftimeItems};
    if StrftimeItems::new(pattern).any(|item| matches!(item, Item::Error)) {
        return pattern.to_string();
    }
    now.format(pattern).to_string()
}

/// The file name for a screenshot to be saved: the pattern (chrono strftime) in the folder, with the ending of
/// the chosen file type; a number is added when the name is taken.
pub fn file_for(settings: &ScreenshotSettings, now: chrono::DateTime<chrono::Local>) -> PathBuf {
    let name = format_pattern(&settings.name_pattern, now);
    let name = if name.trim().is_empty() { "Screenshot".to_string() } else { name };
    crate::fileops::unique_name(&settings.folder.join(format!("{name}.{}", settings.format.extension())))
}

/// How screenshots are saved: with the qualities of the settings, PNG with the fast compression.
pub fn save_options(settings: &Settings) -> SaveOptions {
    SaveOptions {
        format: image::ImageFormat::Png,
        jpeg_quality: settings.jpeg_quality,
        png_compression: PngLevel::Fast,
        webp_lossless: settings.webp_lossless,
        webp_quality: settings.webp_quality,
        background: [255, 255, 255],
    }
}

/// Saves the screenshot; the ending of the name says as what (PNG when it says nothing).
pub fn save(image: &RgbaImage, path: &Path, options: &SaveOptions) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let format = crate::image_io::format_for_path(path).unwrap_or(image::ImageFormat::Png);
    let options = SaveOptions { format, ..*options };
    crate::image_io::save_image(
        &image::DynamicImage::ImageRgba8(image.clone()),
        &crate::image_io::Metadata::default(),
        path,
        &options,
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_rectangle_is_cut() {
        let image = RgbaImage::from_fn(10, 8, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
        let part = cut(&image, [2, 3, 4, 5]).unwrap();
        assert_eq!((part.dimensions(), part.get_pixel(0, 0).0), ((4, 5), [2, 3, 0, 255]));
        // Over the edge: what is there.
        assert_eq!(cut(&image, [8, 6, 100, 100]).unwrap().dimensions(), (2, 2));
        for wrong in [[0, 0, 0, 0], [10, 0, 5, 5], [0, 99, 5, 5]] {
            assert!(cut(&image, wrong).is_err());
        }
    }

    #[test]
    fn file_name_from_pattern() {
        let dir = crate::test_fixtures::temp_dir("shotname");
        let settings = ScreenshotSettings {
            folder: dir.clone(),
            name_pattern: "Shot_%Y-%m-%d_%H%M".into(),
            ..ScreenshotSettings::default()
        };
        use chrono::TimeZone;
        let now = chrono::Local.with_ymd_and_hms(2026, 12, 22, 9, 5, 0).unwrap();
        let first = file_for(&settings, now);
        assert_eq!(first, dir.join("Shot_2026-12-22_0905.png"));
        let options = save_options(&Settings::default());
        save(&RgbaImage::new(2, 2), &first, &options).unwrap();
        assert_eq!(file_for(&settings, now), dir.join("Shot_2026-12-22_0905 (2).png"));
        for (format, expected) in crate::settings::ShotFormat::ALL.into_iter().zip([
            image::ImageFormat::Png,
            image::ImageFormat::Jpeg,
            image::ImageFormat::WebP,
        ]) {
            let path = file_for(&ScreenshotSettings { format, ..settings.clone() }, now);
            save(&RgbaImage::new(20, 20), &path, &options).unwrap();
            let written = image::ImageReader::open(&path).unwrap().with_guessed_format().unwrap();
            assert_eq!(written.format(), Some(expected), "{}", path.display());
        }
        // A typing mistake in the settings is no reason to crash.
        assert_eq!(format_pattern("100% %Q", now), "100% %Q");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
