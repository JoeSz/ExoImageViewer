// Where the image is on the screen: zoom factor and which part of the image is visible.
//
// Two coordinate systems:
// - screen: physical pixels of the canvas, (0, 0) = its top-left corner;
// - image: pixels of the (EXIF-rotated) image, (0, 0) = its top-left corner.
// `offset_x / offset_y` is the image point at the screen's top-left corner. When the image is smaller than the
// canvas, the offset is negative, which centres it.

/// Zoom steps for Ctrl + wheel and +/-.
#[rustfmt::skip] // one line reads better than eighteen
pub const ZOOM_LADDER: [f64; 18] =
    [0.05, 0.1, 0.125, 0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0];
pub const MIN_ZOOM: f64 = 0.01;
pub const MAX_ZOOM: f64 = 32.0;

#[derive(Debug, Clone, PartialEq)]
pub struct ViewState {
    pub zoom: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    /// Canvas size in physical pixels.
    pub view_w: f64,
    pub view_h: f64,
    pub img_w: u32,
    pub img_h: u32,
}

impl ViewState {
    /// A new view with the image fitted to the canvas (never enlarged).
    pub fn new(img_w: u32, img_h: u32, view_w: f64, view_h: f64) -> ViewState {
        let mut view = ViewState { zoom: 1.0, offset_x: 0.0, offset_y: 0.0, view_w, view_h, img_w, img_h };
        view.fit_window();
        view
    }

    pub fn screen_to_image(&self, sx: f64, sy: f64) -> (f64, f64) {
        (self.offset_x + sx / self.zoom, self.offset_y + sy / self.zoom)
    }

    pub fn image_to_screen(&self, ix: f64, iy: f64) -> (f64, f64) {
        ((ix - self.offset_x) * self.zoom, (iy - self.offset_y) * self.zoom)
    }

    /// Zooms so that the image point under (sx, sy) stays under it.
    pub fn zoom_at(&mut self, sx: f64, sy: f64, new_zoom: f64) {
        let (ix, iy) = self.screen_to_image(sx, sy);
        self.zoom = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset_x = ix - sx / self.zoom;
        self.offset_y = iy - sy / self.zoom;
        self.clamp();
    }

    /// `steps` notches along ZOOM_LADDER (positive = closer), around the screen point (sx, sy).
    pub fn zoom_step(&mut self, sx: f64, sy: f64, steps: i32) {
        let mut zoom = self.zoom;
        for _ in 0..steps.unsigned_abs() {
            zoom = if steps > 0 {
                ZOOM_LADDER.iter().copied().find(|&z| z > zoom + 1e-9).unwrap_or(MAX_ZOOM)
            } else {
                ZOOM_LADDER.iter().rev().copied().find(|&z| z < zoom - 1e-9).unwrap_or(ZOOM_LADDER[0])
            };
        }
        self.zoom_at(sx, sy, zoom);
    }

    /// Fine zoom for Ctrl + wheel, like the old JSImageViewer: 2% steps up to 150%, 5% steps up to 1000%, then 10%.
    pub fn zoom_fine(&mut self, sx: f64, sy: f64, steps: i32) {
        let mut zoom = self.zoom;
        for _ in 0..steps.unsigned_abs() {
            zoom = fine_zoom_step(zoom, steps > 0);
        }
        self.zoom_at(sx, sy, zoom);
    }

    /// Moves the image together with the mouse by (dx, dy) screen pixels.
    pub fn pan_by(&mut self, dx_screen: f64, dy_screen: f64) {
        self.offset_x -= dx_screen / self.zoom;
        self.offset_y -= dy_screen / self.zoom;
        self.clamp();
    }

    /// The whole image in the canvas; small images stay at 100%.
    pub fn fit_window(&mut self) {
        let fit = (self.view_w / self.img_w as f64).min(self.view_h / self.img_h as f64);
        self.zoom = fit.min(1.0).clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset_y = 0.0;
        self.clamp();
    }

    /// The image width fills the canvas (also enlarges a narrow image); the top of the image is shown.
    pub fn fit_width(&mut self) {
        self.zoom = (self.view_w / self.img_w as f64).clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset_x = 0.0;
        self.offset_y = 0.0;
        self.clamp();
    }

    /// 100%, around the centre of the canvas, on whole pixels (so every image pixel is exactly one screen pixel).
    pub fn actual_size(&mut self) {
        self.zoom_at(self.view_w / 2.0, self.view_h / 2.0, 1.0);
        self.offset_x = self.offset_x.round();
        self.offset_y = self.offset_y.round();
        self.clamp();
    }

    /// Zooms so that the image rectangle (x, y, w, h) fills the canvas and is centred (left click on a selection).
    pub fn show_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let zoom = (self.view_w / w.max(1.0)).min(self.view_h / h.max(1.0));
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset_x = x + w / 2.0 - self.view_w / 2.0 / self.zoom;
        self.offset_y = y + h / 2.0 - self.view_h / 2.0 / self.zoom;
        self.clamp();
    }

    /// The canvas got a new size: the image point in the middle stays in the middle.
    pub fn resize_view(&mut self, view_w: f64, view_h: f64) {
        let (cx, cy) = self.screen_to_image(self.view_w / 2.0, self.view_h / 2.0);
        self.view_w = view_w.max(1.0);
        self.view_h = view_h.max(1.0);
        self.offset_x = cx - self.view_w / 2.0 / self.zoom;
        self.offset_y = cy - self.view_h / 2.0 / self.zoom;
        self.clamp();
    }

    /// Keeps the image in view: smaller than the canvas = centred, larger = no empty band at the edges.
    pub fn clamp(&mut self) {
        self.offset_x = clamp_axis(self.offset_x, self.img_w as f64, self.view_w / self.zoom);
        self.offset_y = clamp_axis(self.offset_y, self.img_h as f64, self.view_h / self.zoom);
    }
}

/// The next fine zoom value: from 37% up → 38%, down → 36%; from 151% up → 155%. Always on the grid, so an
/// odd value (e.g. 33.3% after "fit") snaps to the next grid value in the chosen direction.
fn fine_zoom_step(zoom: f64, up: bool) -> f64 {
    let percent = zoom * 100.0;
    let grid = |p: f64| match p {
        p if p < 150.0 => 2.0,
        p if p < 1000.0 => 5.0,
        _ => 10.0,
    };
    let next = if up {
        let g = grid(percent + 1e-9);
        ((percent + 1e-9) / g).floor() * g + g
    } else {
        let g = grid(percent - 1e-9);
        ((percent - 1e-9) / g).ceil() * g - g
    };
    (next / 100.0).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// One axis of `clamp`: `image` = image size, `visible` = how many image pixels the canvas shows.
fn clamp_axis(offset: f64, image: f64, visible: f64) -> f64 {
    if image <= visible {
        // Centred: negative offset = empty space before the image.
        -(visible - image) / 2.0
    } else {
        offset.clamp(0.0, image - visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn screen_image_roundtrip() {
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
        view.zoom_at(123.0, 456.0, 3.7);
        view.pan_by(-50.5, 20.25);
        for (sx, sy) in [(0.0, 0.0), (17.3, 599.0), (800.0, 1.5)] {
            let (ix, iy) = view.screen_to_image(sx, sy);
            let (bx, by) = view.image_to_screen(ix, iy);
            assert!(close(bx, sx) && close(by, sy), "{sx},{sy} -> {bx},{by}");
        }
    }

    #[test]
    fn zoom_at_keeps_point_under_cursor() {
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
        let before = view.screen_to_image(300.0, 200.0);
        view.zoom_at(300.0, 200.0, 4.0);
        let after = view.screen_to_image(300.0, 200.0);
        assert!(close(before.0, after.0) && close(before.1, after.1), "{before:?} {after:?}");
        assert_eq!(view.zoom, 4.0);
    }

    #[test]
    fn fit_window_never_enlarges() {
        assert_eq!(ViewState::new(100, 100, 800.0, 600.0).zoom, 1.0);
        assert!(close(ViewState::new(4000, 3000, 800.0, 600.0).zoom, 0.2));
        // The tighter side decides: tall image.
        assert!(close(ViewState::new(1000, 4000, 800.0, 600.0).zoom, 0.15));
    }

    #[test]
    fn fit_width() {
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
        view.fit_width();
        assert!(close(view.zoom, 0.2));
        let mut tall = ViewState::new(1000, 4000, 800.0, 600.0);
        tall.fit_width();
        assert!(close(tall.zoom, 0.8));
        assert_eq!((tall.offset_x, tall.offset_y), (0.0, 0.0));
    }

    #[test]
    fn small_image_is_centered() {
        let view = ViewState::new(100, 50, 800.0, 600.0);
        assert!(view.offset_x < 0.0 && view.offset_y < 0.0);
        let (x, y) = view.image_to_screen(0.0, 0.0);
        assert!(close(x, 350.0) && close(y, 275.0), "{x},{y}");
    }

    #[test]
    fn clamp_keeps_image_in_view() {
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
        view.zoom_at(400.0, 300.0, 2.0);
        view.pan_by(-1e6, -1e6);
        let (x, y) = view.image_to_screen(4000.0, 3000.0);
        assert!(close(x, 800.0) && close(y, 600.0), "{x},{y}");
        view.pan_by(1e6, 1e6);
        let (x, y) = view.image_to_screen(0.0, 0.0);
        assert!(close(x, 0.0) && close(y, 0.0), "{x},{y}");
    }

    #[test]
    fn zoom_step_follows_ladder() {
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
        view.zoom_at(0.0, 0.0, 1.0);
        view.zoom_step(10.0, 10.0, 1);
        assert_eq!(view.zoom, 1.5);
        view.zoom_at(0.0, 0.0, 1.0);
        view.zoom_step(10.0, 10.0, -1);
        assert!(close(view.zoom, 2.0 / 3.0));
        view.zoom_at(0.0, 0.0, 32.0);
        view.zoom_step(10.0, 10.0, 1);
        assert_eq!(view.zoom, 32.0);
        // From an off-ladder zoom (fit = 0.2) the next step is the next ladder value.
        view.zoom_at(0.0, 0.0, 0.2);
        view.zoom_step(10.0, 10.0, 2);
        assert_eq!(view.zoom, 1.0 / 3.0);
    }

    #[test]
    fn zoom_fine_steps() {
        let pct = |z: f64| (z * 100.0).round();
        assert_eq!(pct(fine_zoom_step(0.37, true)), 38.0);
        assert_eq!(pct(fine_zoom_step(0.37, false)), 36.0);
        assert_eq!(pct(fine_zoom_step(1.0, true)), 102.0);
        assert_eq!(pct(fine_zoom_step(1.0, false)), 98.0);
        assert_eq!(pct(fine_zoom_step(0.333, true)), 34.0);
        assert_eq!(pct(fine_zoom_step(1.5, true)), 155.0);
        assert_eq!(pct(fine_zoom_step(1.55, false)), 150.0);
        assert_eq!(pct(fine_zoom_step(1.5, false)), 148.0);
        assert_eq!(pct(fine_zoom_step(10.0, true)), 1010.0);
        assert_eq!(fine_zoom_step(MAX_ZOOM, true), MAX_ZOOM);
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0); // fit: 20%
        view.zoom_fine(400.0, 300.0, 3);
        assert_eq!(pct(view.zoom), 26.0);
    }

    #[test]
    fn actual_size_is_on_whole_pixels() {
        let mut view = ViewState::new(4000, 3000, 801.0, 601.0);
        view.actual_size();
        assert_eq!(view.zoom, 1.0);
        assert_eq!(view.offset_x.fract(), 0.0);
        assert_eq!(view.offset_y.fract(), 0.0);
    }

    #[test]
    fn show_rect_fills_and_centres() {
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
        view.show_rect(1000.0, 1000.0, 400.0, 100.0);
        assert!(close(view.zoom, 2.0)); // the width decides: 800 / 400
        let (cx, cy) = view.screen_to_image(400.0, 300.0);
        assert!(close(cx, 1200.0) && close(cy, 1050.0), "{cx},{cy}");
    }

    #[test]
    fn resize_keeps_center() {
        let mut view = ViewState::new(4000, 3000, 800.0, 600.0);
        view.zoom_at(400.0, 300.0, 2.0);
        let before = view.screen_to_image(400.0, 300.0);
        view.resize_view(1000.0, 500.0);
        let after = view.screen_to_image(500.0, 250.0);
        assert!(close(before.0, after.0) && close(before.1, after.1), "{before:?} {after:?}");
    }
}
