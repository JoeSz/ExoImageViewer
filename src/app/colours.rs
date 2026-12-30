// The colours on the screen: from the colour profile of the picture to that of the monitor (exoimage_core::colour). Only what is drawn is
// changed, never the picture itself.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::AppState;
use crate::colour::{to_srgb, Change, Profile};

/// The window may have come to another monitor, or this one has got another profile.
const LOOK_AGAIN: Duration = Duration::from_secs(3);
/// Both sides of a comparison, and those before them.
const KEPT: usize = 6;

#[derive(Default)]
struct Known {
    screen: Option<Profile>,
    looked: Option<Instant>,
    /// Made once for each profile.
    changes: Vec<(Option<Profile>, Option<Arc<Change>>)>,
}

thread_local! {
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// Before something is drawn.
pub fn look_at_screen() {
    KNOWN.with_borrow_mut(|known| {
        if known.looked.is_some_and(|time| time.elapsed() < LOOK_AGAIN) {
            return;
        }
        known.looked = Some(Instant::now());
        let screen = crate::screen::profile();
        if screen != known.screen {
            known.changes.clear();
            known.screen = screen;
        }
    });
}

/// What has to be done with pixels of this profile for the screen; None: nothing.
pub fn change(st: &AppState, colours: Option<&Profile>) -> Option<Arc<Change>> {
    if !st.settings.colour_profiles {
        return None;
    }
    KNOWN.with_borrow_mut(|known| {
        if colours.is_none() && known.screen.is_none() {
            return None;
        }
        // (The same picture comes with the same profile; comparing the bytes costs little, too.)
        if let Some((_, change)) = known.changes.iter().find(|(of, _)| of.as_ref() == colours) {
            return change.clone();
        }
        let change = Change::between(colours, known.screen.as_ref()).map(Arc::new);
        if known.changes.len() >= KEPT {
            known.changes.remove(0);
        }
        known.changes.push((colours.cloned(), change.clone()));
        change
    })
}

/// The profile of the picture that is open (also after changes).
pub fn of_shown(st: &AppState) -> Option<&Profile> {
    st.shown.as_ref()?.loaded.colours.as_ref()
}

/// For everything outside of the window (clipboard, paper, wallpaper): the picture in sRGB.
pub fn usual(image: image::DynamicImage, colours: Option<&Profile>) -> image::DynamicImage {
    to_srgb(&image, colours).unwrap_or(image)
}
