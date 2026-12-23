// Screenshots on macOS through Apple's own command-line tool `screencapture` (it handles the "Screen Recording"
// permission and Retina resolution itself). Not tested on a Mac yet: built and unit-tested on a macOS CI runner.
// - all monitors: one file per display, put side by side (main display first; the real arrangement of the
//   displays is not read yet);
// - this monitor: the main display; active window: the window clicked next (macOS has no non-interactive
//   "front window" option in screencapture); area: the interactive selection.

use std::path::PathBuf;

use image::RgbaImage;

use crate::platform::ShotMode;

fn temp_file(n: usize) -> PathBuf {
    std::env::temp_dir().join(format!("exoimageviewer-shot-{}-{n}.png", std::process::id()))
}

pub fn capture(mode: ShotMode) -> Result<RgbaImage, String> {
    // Up to 8 displays: screencapture writes one file per display and ignores the extra names.
    let files: Vec<PathBuf> = match mode {
        ShotMode::AllScreens | ShotMode::Fixed(_) => (0..8).map(temp_file).collect(),
        _ => vec![temp_file(0)],
    };
    let mut command = std::process::Command::new("screencapture");
    command.arg("-x"); // no sound
    if super::with_pointer() {
        command.arg("-C");
    }
    match mode {
        ShotMode::AllScreens | ShotMode::Fixed(_) => {}
        ShotMode::CurrentScreen => {
            command.arg("-m");
        }
        // (It knows no window without its frame.)
        ShotMode::ActiveWindow | ShotMode::WindowContent => {
            command.args(["-w", "-o"]); // click a window; without its shadow
        }
        ShotMode::Region => {
            command.args(["-i", "-s"]);
        }
    }
    let status = command.args(&files).status().map_err(|e| format!("screencapture: {e}"))?;
    let parts: Vec<RgbaImage> = files
        .iter()
        .filter(|f| f.exists())
        .filter_map(|f| image::open(f).ok().map(|img| img.to_rgba8()))
        .collect();
    for f in &files {
        let _ = std::fs::remove_file(f);
    }
    if !status.success() || parts.is_empty() {
        return Err("no screenshot taken".into());
    }
    Ok(side_by_side(&parts))
}

/// The displays next to each other, top-aligned; uncovered parts transparent.
fn side_by_side(parts: &[RgbaImage]) -> RgbaImage {
    let width = parts.iter().map(RgbaImage::width).sum::<u32>().max(1);
    let height = parts.iter().map(RgbaImage::height).max().unwrap_or(1).max(1);
    let mut out = RgbaImage::new(width, height);
    let mut x = 0i64;
    for part in parts {
        image::imageops::replace(&mut out, part, x, 0);
        x += i64::from(part.width());
    }
    out
}
