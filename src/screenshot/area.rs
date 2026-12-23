// Choosing an area of the screen (Windows): the part that does not depend on the system. The picture of all monitors
// stands still and is darkened, the chosen area stays bright; it can be moved and resized until Enter or a double click.
// The window around it: area_window.rs.

use crate::view::{Handle, Selection, ViewState};

/// A rectangle in pixels of the picture: left, top, right, bottom (the last two just outside).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Area {
    pub fn of(s: Selection) -> Area {
        Area { l: s.x as i32, t: s.y as i32, r: (s.x + s.w) as i32, b: (s.y + s.h) as i32 }
    }

    pub fn grown(self, by: i32) -> Area {
        Area { l: self.l - by, t: self.t - by, r: self.r + by, b: self.b + by }
    }

    pub fn with(self, other: Area) -> Area {
        Area {
            l: self.l.min(other.l),
            t: self.t.min(other.t),
            r: self.r.max(other.r),
            b: self.b.max(other.b),
        }
    }

    /// The common part; it may be empty (r <= l or b <= t).
    pub fn cut(self, other: Area) -> Area {
        Area {
            l: self.l.max(other.l),
            t: self.t.max(other.t),
            r: self.r.min(other.r),
            b: self.b.min(other.b),
        }
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

/// What the user has decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Take(Selection),
    Cancel,
}

#[derive(Clone, Copy)]
enum Drag {
    New { start: (i32, i32) },
    Handle { handle: Handle, start: (i32, i32), original: Selection },
}

/// The selection while it is being made.
pub struct Picker {
    view: ViewState,
    /// How close to an edge counts as "on" it.
    reach: f64,
    pub selection: Option<Selection>,
    drag: Option<Drag>,
}

impl Picker {
    pub fn new(w: u32, h: u32, reach: f64) -> Picker {
        // The picture 1:1 in a window of its own size.
        let view = ViewState::new(w, h, f64::from(w), f64::from(h));
        Picker { view, reach, selection: None, drag: None }
    }

    pub fn handle_at(&self, x: i32, y: i32) -> Option<Handle> {
        self.selection?.hit_test(&self.view, f64::from(x), f64::from(y), self.reach)
    }

    /// Left button down: on the selection = change it, elsewhere = a new one.
    pub fn press(&mut self, x: i32, y: i32) {
        self.drag = Some(match (self.selection, self.handle_at(x, y)) {
            (Some(original), Some(handle)) => Drag::Handle { handle, start: (x, y), original },
            _ => {
                self.selection = None;
                Drag::New { start: (x, y) }
            }
        });
    }

    pub fn move_to(&mut self, x: i32, y: i32) {
        match self.drag {
            Some(Drag::New { start }) => {
                // A shaky click is no selection.
                if self.selection.is_none() && (x - start.0).abs().max((y - start.1).abs()) < 4 {
                    return;
                }
                // Both pixels under the mouse belong to it, also the last ones of the screen.
                let low = (f64::from(start.0.min(x)), f64::from(start.1.min(y)));
                let high = (f64::from(start.0.max(x) + 1), f64::from(start.1.max(y) + 1));
                self.selection = Selection::from_drag(&self.view, low, high);
            }
            Some(Drag::Handle { handle, start, original }) => {
                let (dx, dy) = (f64::from(x - start.0), f64::from(y - start.1));
                self.selection = Some(original.drag_handle(handle, dx, dy, self.view.img_w, self.view.img_h));
            }
            None => {}
        }
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Arrow keys: move the selection, or its lower right corner.
    pub fn nudge(&mut self, dx: i32, dy: i32, resize: bool) {
        let handle = if resize { Handle::SE } else { Handle::Inside };
        if let Some(s) = self.selection.filter(|_| self.drag.is_none()) {
            let (w, h) = (self.view.img_w, self.view.img_h);
            self.selection = Some(s.drag_handle(handle, f64::from(dx), f64::from(dy), w, h));
        }
    }

    pub fn accept(&self) -> Option<Choice> {
        self.selection.map(Choice::Take)
    }

    /// Right button: first the selection goes, then the whole thing.
    pub fn step_back(&mut self) -> Option<Choice> {
        self.drag = None;
        match self.selection.take() {
            Some(_) => None,
            None => Some(Choice::Cancel),
        }
    }
}

/// The frame and the handles (0x00RRGGBB, as Windows wants it).
const LINE: u32 = 0x003D_AEE9;
const HANDLE: u32 = 0x00FF_FFFF;

/// The still picture, bright and darkened.
pub struct Still {
    pub w: i32,
    pub h: i32,
    bright: Vec<u32>,
    dark: Vec<u32>,
}

impl Still {
    pub fn new(image: &image::RgbaImage) -> Still {
        let pixels = image.as_raw().as_chunks::<4>().0;
        let join = |r: u8, g: u8, b: u8| u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
        let half = |v: u8| (u16::from(v) * 9 / 20) as u8;
        Still {
            w: image.width() as i32,
            h: image.height() as i32,
            bright: pixels.iter().map(|p| join(p[0], p[1], p[2])).collect(),
            dark: pixels.iter().map(|p| join(half(p[0]), half(p[1]), half(p[2]))).collect(),
        }
    }

    pub fn whole(&self) -> Area {
        Area { l: 0, t: 0, r: self.w, b: self.h }
    }

    /// Draws `part` of the screen into `out` (as large as the picture). `line` = thickness of the frame.
    pub fn draw(&self, out: &mut [u32], part: Area, selection: Option<Selection>, line: i32) {
        let part = part.cut(self.whole());
        self.copy(&self.dark, out, part);
        let Some(selection) = selection else { return };
        let inner = Area::of(selection);
        let outer = inner.grown(line);
        // The frame lies outside: every pixel of the area can be seen.
        self.fill(out, outer.cut(part), LINE);
        self.copy(&self.bright, out, inner.cut(part));
        let (mid_x, mid_y) = ((inner.l + inner.r) / 2, (inner.t + inner.b) / 2);
        let size = line * 3;
        for (x, y) in [
            (inner.l, inner.t),
            (mid_x, inner.t),
            (inner.r, inner.t),
            (inner.l, mid_y),
            (inner.r, mid_y),
            (inner.l, inner.b),
            (mid_x, inner.b),
            (inner.r, inner.b),
        ] {
            let handle = Area { l: x - size, t: y - size, r: x + size, b: y + size };
            self.fill(out, handle.cut(part), LINE);
            self.fill(out, handle.grown(-line).cut(part), HANDLE);
        }
    }

    /// Everything that `draw` paints for this selection.
    pub fn painted(selection: Selection, line: i32) -> Area {
        Area::of(selection).grown(line * 3 + 1)
    }

    fn rows(&self, part: Area) -> impl Iterator<Item = std::ops::Range<usize>> + use<> {
        let (w, left, right) = (self.w as usize, part.l, part.r);
        let rows = if right > left { part.t..part.b } else { 0..0 };
        rows.map(move |y| y as usize * w + left as usize..y as usize * w + right as usize)
    }

    fn copy(&self, from: &[u32], out: &mut [u32], part: Area) {
        for row in self.rows(part) {
            out[row.clone()].copy_from_slice(&from[row]);
        }
    }

    fn fill(&self, out: &mut [u32], part: Area, color: u32) {
        for row in self.rows(part) {
            out[row].fill(color);
        }
    }
}

/// The place for the text with the size: above the selection, else below it, else inside; always on one monitor.
pub fn label_place(selection: Selection, size: (i32, i32), gap: i32, monitors: &[Area]) -> (i32, i32) {
    let s = Area::of(selection);
    let Some(screen) = monitors.iter().find(|m| m.contains(s.l, s.t)).or(monitors.first()) else {
        return (s.l, s.t);
    };
    let x = s.l.min(screen.r - size.0).max(screen.l);
    let y = if s.t - gap - size.1 >= screen.t {
        s.t - gap - size.1
    } else if s.b + gap + size.1 <= screen.b {
        s.b + gap
    } else {
        s.t + gap
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sel(x: u32, y: u32, w: u32, h: u32) -> Selection {
        Selection { x, y, w, h }
    }

    #[test]
    fn drag_resize_move_and_take() {
        let mut p = Picker::new(200, 100, 5.0);
        assert_eq!(p.accept(), None);
        // A click is no selection.
        p.press(50, 50);
        p.move_to(51, 51);
        p.release();
        assert_eq!(p.selection, None);
        // Backwards, up to the last pixel of the screen.
        p.press(199, 99);
        p.move_to(150, 60);
        p.release();
        assert_eq!(p.selection, Some(sel(150, 60, 50, 40)));
        // The left edge, then the whole.
        p.press(150, 80);
        p.move_to(140, 80);
        p.release();
        assert_eq!(p.selection, Some(sel(140, 60, 60, 40)));
        p.press(170, 80);
        p.move_to(0, 0);
        assert!(p.dragging());
        p.release();
        assert!(!p.dragging());
        assert_eq!(p.selection, Some(sel(0, 0, 60, 40)));
        p.nudge(1, 2, false);
        p.nudge(-3, 0, true);
        assert_eq!(p.accept(), Some(Choice::Take(sel(1, 2, 57, 40))));
        // Outside: a new one.
        p.press(100, 80);
        assert_eq!(p.selection, None);
        p.move_to(109, 89);
        p.release();
        assert_eq!(p.selection, Some(sel(100, 80, 10, 10)));
        // The right button: the selection, then all of it.
        assert_eq!(p.step_back(), None);
        assert_eq!(p.step_back(), Some(Choice::Cancel));
    }

    #[test]
    fn only_the_area_is_bright() {
        let still = Still::new(&image::RgbaImage::from_pixel(60, 40, image::Rgba([200, 100, 40, 255])));
        let mut out = vec![0u32; 60 * 40];
        still.draw(&mut out, still.whole(), Some(sel(20, 15, 21, 11)), 1);
        let at = |x: usize, y: usize| out[y * 60 + x];
        assert_eq!(at(2, 2), 90 << 16 | 45 << 8 | 18);
        assert_eq!(at(25, 20), 200 << 16 | 100 << 8 | 40);
        assert_eq!(at(25, 14), LINE);
        assert_eq!(at(20, 15), HANDLE);
        // Only the asked part is painted; a selection at the edge does not leave the picture.
        let mut out = vec![7u32; 60 * 40];
        still.draw(&mut out, Area { l: -5, t: -5, r: 10, b: 10 }, Some(sel(0, 0, 60, 40)), 2);
        assert_eq!((out[10], out[60 * 10]), (7, 7));
        assert_ne!(out[0], 7);
    }

    #[test]
    fn label_stays_on_its_monitor() {
        let monitors = [Area { l: 0, t: 0, r: 100, b: 100 }, Area { l: 100, t: 0, r: 200, b: 100 }];
        let place = |s| label_place(s, (40, 10), 4, &monitors);
        assert_eq!(place(sel(10, 50, 20, 20)), (10, 36));
        assert_eq!(place(sel(90, 50, 20, 20)), (60, 36));
        assert_eq!(place(sel(110, 5, 20, 20)), (110, 29));
        assert_eq!(place(sel(0, 0, 200, 100)), (0, 4));
        // What has to be drawn again when the selection and its label change.
        let label = Area { l: 5, t: 0, r: 45, b: 10 };
        assert_eq!(Still::painted(sel(10, 20, 5, 5), 2).with(label), Area { l: 3, t: 0, r: 45, b: 32 });
    }
}
