// ExoImageViewer: the file that is started. The program itself is in lib.rs.
// Copyright (C) 2026 Joe Szalai. Licensed under the GNU GPL, version 3 or later (see LICENSE).

// Windows release build: a GUI program, no console window next to it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
#[allow(dead_code)] // (The program uses more of it than the starter.)
mod packages;
#[cfg(target_os = "linux")]
mod starter;

#[cfg(target_os = "linux")]
fn main() {
    starter::main();
}

#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    exoimageviewer_app::main()
}
