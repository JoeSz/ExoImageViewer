// What ExoImageViewer and ExoImageBrowser share: reading and writing image files, their title, description and tags, the
// file types, small pictures, plugins. It is built into both programs; there is nothing to install for it.
// Copyright (C) 2026 Joe Szalai. Licensed under the GNU GPL, version 3 or later (see LICENSE).

pub mod colour;
pub mod filetypes;
pub mod fonts;
pub mod image_io;
#[cfg(feature = "plugins")]
pub mod memory;
pub mod pixels;
#[cfg(feature = "plugins")]
pub mod plugins;
pub mod raw;
#[cfg(feature = "setup")]
pub mod setup;
pub mod small;
#[cfg(any(test, feature = "fixtures"))]
pub mod test_fixtures;
