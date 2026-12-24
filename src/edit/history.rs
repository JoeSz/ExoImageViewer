// Undo / redo for the edits of one image. Only the list of operations is kept (not a copy per step): the current
// image is the original with the active operations replayed; the newest result is cached, so the usual case
// (one more step, or redo) costs one operation, and undo replays from the original.

use std::sync::Arc;

use image::DynamicImage;

use super::ops::{apply, EditOp};

pub struct History {
    original: Arc<DynamicImage>,
    ops: Vec<EditOp>,
    /// ops[..applied] are in effect; the rest can be redone.
    applied: usize,
    /// Number of applied operations at the last save (None: the saved state cannot be reached any more).
    saved_at: Option<usize>,
    /// The image after ops[..applied].
    current: Arc<DynamicImage>,
}

impl History {
    pub fn new(original: Arc<DynamicImage>) -> History {
        History { current: Arc::clone(&original), original, ops: Vec::new(), applied: 0, saved_at: Some(0) }
    }

    /// A new operation; anything that could have been redone is dropped.
    pub fn push(&mut self, op: EditOp) {
        self.ops.truncate(self.applied);
        if self.saved_at.is_some_and(|saved| saved > self.applied) {
            self.saved_at = None;
        }
        self.current = step(&self.current, &op);
        self.ops.push(op);
        self.applied += 1;
    }

    pub fn undo(&mut self) -> bool {
        if self.applied == 0 {
            return false;
        }
        self.applied -= 1;
        self.current = self.replay();
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.applied == self.ops.len() {
            return false;
        }
        self.current = step(&self.current, &self.ops[self.applied]);
        self.applied += 1;
        true
    }

    pub fn current(&self) -> &DynamicImage {
        &self.current
    }

    pub fn current_arc(&self) -> Arc<DynamicImage> {
        Arc::clone(&self.current)
    }

    /// The operations in effect (for saving: lossless JPEG or re-encode, task 8).
    pub fn ops(&self) -> &[EditOp] {
        &self.ops[..self.applied]
    }

    pub fn can_undo(&self) -> bool {
        self.applied > 0
    }

    pub fn can_redo(&self) -> bool {
        self.applied < self.ops.len()
    }

    /// Changed since the last save (or since loading).
    pub fn is_dirty(&self) -> bool {
        self.saved_at != Some(self.applied)
    }

    pub fn mark_saved(&mut self) {
        self.saved_at = Some(self.applied);
    }

    /// For an image that has never been saved (pasted from the clipboard): unsaved from the start.
    pub fn mark_unsaved(&mut self) {
        self.saved_at = None;
    }

    fn replay(&self) -> Arc<DynamicImage> {
        self.ops[..self.applied].iter().fold(Arc::clone(&self.original), |img, op| step(&img, op))
    }
}

/// (A picture that takes the place of the other one is not copied: it may be very large.)
fn step(img: &DynamicImage, op: &EditOp) -> Arc<DynamicImage> {
    match op {
        EditOp::Replace(picture) => Arc::clone(picture),
        op => Arc::new(apply(img, op)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::red_corner_image;
    use crate::view::Selection;

    fn original() -> Arc<DynamicImage> {
        Arc::new(DynamicImage::ImageRgb8(red_corner_image(64, 48)))
    }

    #[test]
    fn undo_redo_roundtrip() {
        let mut history = History::new(original());
        history.push(EditOp::Rotate90);
        history.push(EditOp::Crop(Selection { x: 0, y: 0, w: 20, h: 30 }));
        assert_eq!((history.current().width(), history.current().height()), (20, 30));
        assert!(history.undo());
        assert!(history.undo());
        assert!(!history.undo());
        assert_eq!((history.current().width(), history.current().height()), (64, 48));
        assert!(history.redo());
        assert_eq!((history.current().width(), history.current().height()), (48, 64));
        // A new operation drops what could have been redone.
        history.push(EditOp::FlipH);
        assert!(!history.can_redo());
        assert_eq!(history.ops(), &[EditOp::Rotate90, EditOp::FlipH]);
    }

    #[test]
    fn dirty_flag() {
        let mut history = History::new(original());
        assert!(!history.is_dirty());
        history.push(EditOp::Rotate90);
        assert!(history.is_dirty());
        history.mark_saved();
        assert!(!history.is_dirty());
        history.push(EditOp::FlipV);
        assert!(history.is_dirty());
        history.undo();
        assert!(!history.is_dirty(), "back at the saved state");
        history.undo();
        assert!(history.is_dirty());
    }
}
