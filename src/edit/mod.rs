// Editing: operations, undo history, and the guard that asks before unsaved changes are left behind.

mod adjust;
mod board;
mod bubble;
pub mod document;
mod drawing;
mod effect;
mod enhance;
mod fill;
mod filters;
mod history;
pub mod marks;
mod ops;
mod overlay;
mod picture;
mod redeye;
pub mod tone;

pub use adjust::Adjustments;
pub use board::{Board, Change, Under};
pub use drawing::{draw_items, draw_selection, DrawSettings, Item, Tool, ToolStyle};
pub use effect::{effect_in, focus_on, Effect, EffectKind, EffectSettings};
pub use enhance::{auto_enhance, denoise, Enhance, Look};
pub use exoimage_core::pixels::flatten_alpha;
pub(crate) use exoimage_core::pixels::par_rows;
pub use fill::fill_area;
pub use filters::{rotated_size, Filter};
pub use history::History;
pub use ops::{apply, height_for_width, is_jpeg_lossless_op, EditOp};
pub use overlay::{
    draw_text, draw_watermark, placement_origin, text_box_size, text_picture, OverlayError, Placement,
    TextBackground, TextOverlay, TextStyle, Watermark, WatermarkSource,
};
pub use picture::Picture;
pub use redeye::{find_pupil, EyeAt};
pub use tone::Tone;

use std::path::PathBuf;

/// What the user wanted to do when the unsaved-changes question came up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterAsk {
    Next,
    Prev,
    First,
    Last,
    Open(PathBuf),
    /// Another file of the same folder.
    Pick(PathBuf),
    /// A folder of the tree, and the beginning of the tree that it was reached through.
    Folder(usize, PathBuf),
    /// The window goes; with the icon beside the clock the program may stay.
    Close,
    /// The program ends, whatever the settings say.
    Quit,
    /// It ends and starts again with the same picture.
    Restart,
    /// Show the clipboard image (Ctrl+V).
    Paste,
    /// Show the screenshot just taken.
    ShowShot,
    /// The rename dialog (the file is read again under its new name).
    Rename,
    /// Move the file to this favourite folder (the next image is shown).
    MoveTo(usize),
    /// Read the folder again in another order.
    Reorder,
    /// Read the folder and the image again from the disk.
    Refresh,
    /// Open the file in this program (place in the settings).
    EditWith(usize),
    /// Give the file to a button that the user has added (its number).
    OwnButton(u32),
    /// Two images side by side (they are shown as they are in their files).
    Compare,
    /// Another frame of the animation (so many on or back); 0: play or stop.
    Frame(i32),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// No unsaved changes: go ahead.
    Proceed(AfterAsk),
    /// Unsaved changes: show the question (the action waits in the guard).
    Ask,
    /// A question is already open: ignore this request (e.g. the wheel spun on).
    Ignore,
}

/// Asks only once: while the question is open, further requests (fast wheel, held key) are ignored, so the
/// image does not change under the open question.
#[derive(Default)]
pub struct UnsavedGuard {
    pending: Option<AfterAsk>,
}

impl UnsavedGuard {
    pub fn request(&mut self, dirty: bool, action: AfterAsk) -> Decision {
        if self.pending.is_some() {
            return Decision::Ignore;
        }
        if !dirty {
            return Decision::Proceed(action);
        }
        self.pending = Some(action);
        Decision::Ask
    }

    /// The question was answered: the waiting action (to run after "discard" / "save", to drop after "cancel").
    pub fn answer(&mut self) -> Option<AfterAsk> {
        self.pending.take()
    }

    pub fn is_asking(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_prompt_blocks_navigation() {
        let mut guard = UnsavedGuard::default();
        assert_eq!(guard.request(false, AfterAsk::Next), Decision::Proceed(AfterAsk::Next));
        assert_eq!(guard.request(true, AfterAsk::Next), Decision::Ask);
        for _ in 0..4 {
            assert_eq!(guard.request(true, AfterAsk::Next), Decision::Ignore);
        }
        assert!(guard.is_asking());
        assert_eq!(guard.answer(), Some(AfterAsk::Next));
        assert!(!guard.is_asking());
        assert_eq!(guard.request(true, AfterAsk::Close), Decision::Ask);
    }
}
