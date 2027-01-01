// ExoImageViewer: a fast image viewer with zoom, selection, crop and multi-monitor screenshots.
// Copyright (C) 2026 Joe Szalai. Licensed under the GNU GPL, version 3 or later (see LICENSE).

// The whole program is this library; src/main.rs is the file that is clicked. On Linux that one loads this library only
// when it runs, so it can still say something when Qt is missing (src/starter.rs).
// The macro around the C++ in theme.rs works through it token by token.
#![recursion_limit = "512"]

use std::io::Read;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};

// Pulls in the Rust code that build.rs generated from ui/main.slint (MainWindow, Tr, ...).
slint::include_modules!();
// The settings window that all Exo programs have (../exocommon): ties its lines to `SettingsWindow`.
exocommon::settings_window!(SettingsWindow);
// Its letters, menus and colours for the other windows, too, and the icon beside the clock.
exocommon::common_look!(
    MainWindow,
    AnimationWindow,
    BatchWindow,
    ColorWindow,
    DocumentWindow,
    HexWindow,
    PrintWindow,
    SecretWindow,
    SettingsWindow,
    TextWindow,
);
exocommon::tray_icon!();

// Shared with ExoImageBrowser (crates/exoimage-core); known here under their old names.
use exocommon::skin;
use exoimage_core::plugins::{messages, shared_memory};
#[cfg(test)]
use exoimage_core::test_fixtures;
use exoimage_core::{colour, filetypes, fonts, raw};

mod animation;
mod app;
mod assistant;
mod batch;
mod clipboard;
mod fileops;
mod guide;
mod hex;
mod hex_edit;
mod hotkey;
mod platform;
mod portal;
mod screenshot;
// Some functions (is_jpeg_lossless_op, mark_saved, ...) are used by saving, task 8.
#[allow(unused)]
mod edit;
// Some functions are only used by later tasks (prefetch, file operations); until then they count as unused.
#[allow(unused)]
mod comfy_setup;
mod described;
mod documents;
mod downloads;
mod folder;
mod image_browser;
mod image_editor;
#[allow(unused)]
mod image_io;
mod info;
mod integrate;
mod layers;
mod map;
mod memory;
mod model_program;
mod models;
mod outline;
mod own_buttons;
#[cfg(target_os = "linux")]
mod packages;
mod pdf;
mod plugins;
mod prefetch;
mod print;
mod screen;
mod sealed;
mod settings;
mod shared_models;
mod single_instance;
mod storage;
mod theme;
mod thumbs;
mod toolbar;
mod tree;
mod update;
mod video;
#[allow(unused)]
mod view;
mod wallpaper;

/// Command line: `exoimageviewer [FILE] [--screenshot MODE] [--delay SECONDS]`.
#[derive(Parser)]
#[command(name = "exoimageviewer", version, about = "Fast image viewer")]
struct Cli {
    /// Image to open, or a folder (its first image is shown).
    file: Option<PathBuf>,
    /// Take a screenshot (then: shown in the window, saved, copied, as set in the settings).
    #[arg(long, value_enum)]
    screenshot: Option<ScreenshotMode>,
    /// Wait this many seconds before the screenshot.
    #[arg(long, default_value_t = 0)]
    delay: u32,
    /// With --screenshot rect: the rectangle on the picture of all monitors (default: the one in the settings).
    #[arg(long, value_name = "X,Y,WIDTH,HEIGHT", requires = "screenshot", value_parser = rectangle)]
    rect: Option<[u32; 4]>,
    /// The mouse pointer is on the screenshot, whatever the settings say.
    #[arg(long, requires = "screenshot")]
    pointer: bool,
    /// Linux: put the program into the start menu and "Open with" (a .desktop file and the icon in
    /// ~/.local/share), also needed for the multi-monitor screenshot on KDE. Then end.
    #[arg(long, conflicts_with = "remove_integration")]
    integrate: bool,
    /// Linux: remove what --integrate created. Then end.
    #[arg(long)]
    remove_integration: bool,
    /// Start next to the clock, ready for screenshots by keyboard shortcut (keys, folder and name in the settings).
    #[arg(long, conflicts_with_all = ["screenshot", "no_gui"])]
    standby: bool,
    /// Without any window: do the task given on the command line (--screenshot or --batch), print the result, end.
    #[arg(long = "no-gui", alias = "nogui")]
    no_gui: bool,
    /// Where --screenshot --no-gui saves the picture: .png, .jpg or .webp (default: folder, name and type from the settings).
    #[arg(long, short = 'o')]
    output: Option<PathBuf>,
    /// Save the screenshot into today's series (numbered files; folder and name in the settings), without a
    /// window. Meant for a keyboard shortcut of the desktop: one picture per press.
    #[arg(long, requires = "screenshot", conflicts_with = "output")]
    series: bool,
    /// With --series: a picture every so many seconds, until --count is reached or Ctrl+C.
    #[arg(long, value_name = "SECONDS", requires = "series", value_parser = clap::value_parser!(u32).range(1..))]
    interval: Option<u32>,
    /// With --interval: how many pictures.
    #[arg(long, value_name = "N", requires = "interval", value_parser = clap::value_parser!(u32).range(1..))]
    count: Option<u32>,
    /// Write the user guide as web pages (docs/guide) into this folder, then end.
    #[arg(long, hide = true, value_name = "FOLDER")]
    write_guide: Option<PathBuf>,
    /// A picture of this size as RGBA pixels on the standard input: opened as a new, unsaved one (from another window
    /// of the program).
    #[arg(long, hide = true, value_name = "WIDTHxHEIGHT", conflicts_with = "file")]
    picture_from_stdin: Option<String>,
    /// Diagnostics: print what the system says about the free screen area (KWin / Windows), then end.
    #[arg(long, hide = true)]
    probe_screen: bool,
    #[command(flatten)]
    batch: batch::cli::BatchArgs,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ScreenshotMode {
    All,
    Monitor,
    Window,
    /// The active window without its title bar and frame.
    Content,
    Region,
    /// A fixed rectangle, see --rect.
    Rect,
}

fn rectangle(text: &str) -> Result<[u32; 4], String> {
    let numbers: Result<Vec<u32>, _> = text.split(',').map(|part| part.trim().parse()).collect();
    match numbers.ok().and_then(|numbers| <[u32; 4]>::try_from(numbers).ok()) {
        Some(rect) if rect[2] > 0 && rect[3] > 0 => Ok(rect),
        _ => Err("four numbers, for example 0,0,800,600".into()),
    }
}

/// Linux: called by the starter. The result is the exit code of the program.
#[cfg(target_os = "linux")]
#[no_mangle]
pub extern "C" fn exoimageviewer_main() -> i32 {
    match main() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("Error: {err:?}");
            1
        }
    }
}

pub fn main() -> anyhow::Result<()> {
    exocommon::own_menus();
    memory::give_back_large_blocks();
    storage::wait_for_the_one_before();
    let passwords = sealed::from_input();
    let started = std::time::Instant::now();
    if app::timing() {
        app::log_timing("main() reached");
    }
    let cli = Cli::parse();
    let no_gui_task = cli.no_gui || cli.batch.wanted();
    if no_gui_task || cli.series || cli.probe_screen || cli.integrate || cli.remove_integration {
        attach_console();
    }
    if cli.pointer {
        screenshot::always_with_pointer();
    }
    if let (true, Some(mode)) = (cli.series, cli.screenshot) {
        let result = series(&cli, mode);
        if let Err(err) = &result {
            // Started by a shortcut: nobody would see the error.
            if !std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                portal::notify(&err.to_string());
            }
        }
        return result;
    }
    if no_gui_task {
        return no_gui(&cli);
    }
    if cli.probe_screen {
        // SAFETY: single-threaded at this point; only turns on the diagnostic output of screen.rs.
        unsafe { std::env::set_var("EXOIMAGEVIEWER_TIMING", "1") };
        println!("{:?}", screen::query());
        return Ok(());
    }
    if let Some(folder) = &cli.write_guide {
        guide::write(folder)?;
        return Ok(());
    }
    if cli.integrate || cli.remove_integration {
        return integration(cli.integrate);
    }
    let settings = settings::Settings::load();
    // A screenshot is taken by this start itself: the running program would only get a file name.
    let picture = cli.picture_from_stdin.as_deref().map(picture_from_stdin).transpose()?;
    let one_window = settings.single_instance || settings.tray;
    let listener = if one_window && cli.screenshot.is_none() && picture.is_none() {
        let start = single_instance::Start {
            file: cli.file.clone(),
            passwords: passwords.clone(),
            token: std::env::var("XDG_ACTIVATION_TOKEN").ok(),
        };
        match single_instance::claim(&start) {
            single_instance::Claim::Handed => return Ok(()),
            single_instance::Claim::Primary(listener) => Some(listener),
            single_instance::Claim::Alone => None,
        }
    } else {
        None
    };
    // (Only now: a start that only hands over its file moves nothing.)
    storage::begin();
    let settings = settings::Settings::load();
    if let Some(passwords) = passwords {
        sealed::hand_over(&passwords);
    }
    let screenshot = cli.screenshot.map(|mode| (shot_mode(mode, &cli, &settings), cli.delay));
    let task = match picture {
        Some(picture) => app::StartTask::Picture(picture),
        None if cli.standby => app::StartTask::StandBy,
        None => app::StartTask::Screenshot(screenshot),
    };
    app::run(settings, cli.file, listener, task, started)?;
    storage::end();
    if let Some(file) = app::starts_again() {
        storage::start_again(file.as_deref())?;
    }
    Ok(())
}

fn picture_from_stdin(size: &str) -> anyhow::Result<image::RgbaImage> {
    let size = size.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
    let bytes = |(w, h): (u32, u32)| (w as usize).checked_mul(h as usize)?.checked_mul(4);
    let Some(((width, height), bytes)) = size.and_then(|size| Some((size, bytes(size)?))) else {
        anyhow::bail!("a size like 800x600 is needed");
    };
    let mut pixels = Vec::new();
    // (As much as comes: a wrong number does not take the memory.)
    std::io::Read::take(std::io::stdin().lock(), bytes as u64).read_to_end(&mut pixels)?;
    image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| anyhow::anyhow!("the picture is not complete"))
}

/// --no-gui: the command-line task without a window.
fn no_gui(cli: &Cli) -> anyhow::Result<()> {
    if cli.batch.wanted() {
        return batch::cli::run(&cli.batch);
    }
    let Some(mode) = cli.screenshot else {
        anyhow::bail!(
            "--no-gui needs a task, for example: --screenshot all --output shot.png, or: --batch *.jpg \
             --batch-resize 1920 --output-dir small (see --help)"
        );
    };
    let settings = settings::Settings::load();
    let mode = shot_mode(mode, cli, &settings);
    screenshot::use_settings(&settings.screenshot);
    std::thread::sleep(std::time::Duration::from_secs(u64::from(cli.delay)));
    let shot = screenshot::capture(mode, is_kde()).map_err(|e| anyhow::anyhow!(e))?;
    let path = match &cli.output {
        Some(path) => path.clone(),
        None => screenshot::file_for(&settings.screenshot, chrono::Local::now()),
    };
    screenshot::save(&shot.image, &path, &screenshot::save_options(&settings))
        .map_err(|e| anyhow::anyhow!(e))?;
    println!("{}", path.display());
    Ok(())
}

fn is_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|d| d.split(':').any(|part| part.eq_ignore_ascii_case("KDE")))
}

/// --series: one picture, or one every --interval seconds.
fn series(cli: &Cli, mode: ScreenshotMode) -> anyhow::Result<()> {
    use screenshot::series::{Series, SeriesEvent, TimedSeries};
    let kde = is_kde();
    let settings = settings::Settings::load();
    let mode = shot_mode(mode, cli, &settings);
    let capture = move || {
        screenshot::capture(mode, kde).map(|shot| shot.image).map_err(|err| {
            if screenshot::is_spectacle_missing(&err) {
                "Spectacle is not installed (package \"spectacle\")".into()
            } else {
                err
            }
        })
    };
    screenshot::use_settings(&settings.screenshot);
    let mut series = Series::open(&settings, chrono::Local::now())?;
    let delay = std::time::Duration::from_secs(u64::from(cli.delay));
    let Some(interval) = cli.interval else {
        // The name first: quick presses keep their order, even if one picture takes longer.
        let name = series.reserve()?;
        std::thread::sleep(delay);
        let image = capture().map_err(|e| anyhow::anyhow!("screenshot not possible: {e}"))?;
        let path = name.fill(&image).map_err(|e| anyhow::anyhow!(e))?;
        println!("{}", path.display());
        return Ok(());
    };
    std::thread::sleep(delay);
    println!("{}", series.folder().display());
    let (send, events) = std::sync::mpsc::channel();
    let interval = std::time::Duration::from_secs(u64::from(interval));
    let report = move |event| drop(send.send(event));
    let running = TimedSeries::start(series, interval, cli.count.map(u64::from), capture, report)?;
    for event in events {
        match event {
            SeriesEvent::Saved(n) => println!("{n}"),
            SeriesEvent::Ended { error: Some(err), .. } => anyhow::bail!("screenshot not possible: {err}"),
            SeriesEvent::Ended { .. } => {}
        }
    }
    running.wait();
    Ok(())
}

fn shot_mode(mode: ScreenshotMode, cli: &Cli, settings: &settings::Settings) -> platform::ShotMode {
    match mode {
        ScreenshotMode::All => platform::ShotMode::AllScreens,
        ScreenshotMode::Monitor => platform::ShotMode::CurrentScreen,
        ScreenshotMode::Window => platform::ShotMode::ActiveWindow,
        ScreenshotMode::Content => platform::ShotMode::WindowContent,
        ScreenshotMode::Region => platform::ShotMode::Region,
        ScreenshotMode::Rect => platform::ShotMode::Fixed(cli.rect.unwrap_or(settings.screenshot.rect)),
    }
}

/// Windows: the release exe is a GUI program without a console; for command-line use it writes into the console
/// it was started from.
fn attach_console() {
    #[cfg(windows)]
    // SAFETY: plain call; fails harmlessly when there is no parent console.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

/// --integrate / --remove-integration
fn integration(install: bool) -> anyhow::Result<()> {
    anyhow::ensure!(integrate::available(), "system integration is not available on this system");
    if install {
        integrate::install(&integrate::program_file())?;
        println!("exoimageviewer: integrated into the system");
    } else {
        integrate::remove()?;
        println!("exoimageviewer: integration removed");
    }
    Ok(())
}
