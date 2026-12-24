// ExoImageViewer: the file that is started. The program itself is in lib.rs.
// Copyright (C) 2026 Joe Szalai. Licensed under the GNU GPL, version 3 or later (see LICENSE).

// Windows release build: a GUI program, no console window next to it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod starter;
mod video_helper;

#[cfg(target_os = "linux")]
fn main() {
    if let Some(code) = video_helper::run_if_wanted() {
        std::process::exit(code);
    }
    starter::main();
}

#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    if let Some(code) = video_helper::run_if_wanted() {
        std::process::exit(code);
    }
    exoimageviewer_app::main()
}
