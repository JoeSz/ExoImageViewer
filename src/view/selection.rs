// The rectangular selection (for cropping, copying, ...) and the colour picker.
//
// The selection is stored in image pixels, so it stays exactly on the same pixels while zooming and panning.
// Mouse (like the old JSImageViewer): drag with the right button = new selection; the handles at the corners and
// edges (and the inside, to move it) are dragged with the left button.

use super::state::ViewState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub x: u32,
    pub y: u32,
    /// Always at least 1.
    pub w: u32,
    pub h: u32,
}

/// The part of a selection under the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
    Inside,
}

impl Selection {
    /// Selection from a mouse drag between two screen points (any direction), cut to the image.
    /// None if nothing of the image is covered.
    pub fn from_drag(view: &ViewState, start: (f64, f64), end: (f64, f64)) -> Option<Selection> {
        let (ax, ay) = view.screen_to_image(start.0, start.1);
        let (bx, by) = view.screen_to_image(end.0, end.1);
        let (w, h) = (view.img_w as f64, view.img_h as f64);
        let x0 = ax.min(bx).clamp(0.0, w).round();
        let x1 = ax.max(bx).clamp(0.0, w).round();
        let y0 = ay.min(by).clamp(0.0, h).round();
        let y1 = ay.max(by).clamp(0.0, h).round();
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            return None;
        }
        Some(Selection { x: x0 as u32, y: y0 as u32, w: (x1 - x0) as u32, h: (y1 - y0) as u32 })
    }

    /// The selection on the screen: (left, top, right, bottom) in physical pixels.
    pub fn screen_rect(&self, view: &ViewState) -> (f64, f64, f64, f64) {
        let (l, t) = view.image_to_screen(self.x as f64, self.y as f64);
        let (r, b) = view.image_to_screen((self.x + self.w) as f64, (self.y + self.h) as f64);
        (l, t, r, b)
    }

    /// Which handle is at the screen point; `handle_px` = how close counts as "on" a corner or edge.
    pub fn hit_test(&self, view: &ViewState, sx: f64, sy: f64, handle_px: f64) -> Option<Handle> {
        let (l, t, r, b) = self.screen_rect(view);
        let near = |a: f64, b: f64| (a - b).abs() <= handle_px;
        let in_x = sx >= l - handle_px && sx <= r + handle_px;
        let in_y = sy >= t - handle_px && sy <= b + handle_px;
        if !(in_x && in_y) {
            return None;
        }
        let handle = match (near(sx, l), near(sx, r), near(sy, t), near(sy, b)) {
            (true, _, true, _) => Handle::NW,
            (_, true, true, _) => Handle::NE,
            (true, _, _, true) => Handle::SW,
            (_, true, _, true) => Handle::SE,
            (true, _, _, _) => Handle::W,
            (_, true, _, _) => Handle::E,
            (_, _, true, _) => Handle::N,
            (_, _, _, true) => Handle::S,
            _ if sx > l && sx < r && sy > t && sy < b => Handle::Inside,
            _ => return None,
        };
        Some(handle)
    }

    /// The selection after dragging `handle` by (dx, dy) image pixels. Edges never cross each other (at least 1
    /// pixel stays) and everything stays inside the image; `Inside` moves the whole selection.
    pub fn drag_handle(&self, handle: Handle, dx: f64, dy: f64, img_w: u32, img_h: u32) -> Selection {
        let (img_w, img_h) = (img_w as f64, img_h as f64);
        let mut l = self.x as f64;
        let mut t = self.y as f64;
        let mut r = (self.x + self.w) as f64;
        let mut b = (self.y + self.h) as f64;

        if handle == Handle::Inside {
            let dx = dx.clamp(-l, img_w - r);
            let dy = dy.clamp(-t, img_h - b);
            return Selection {
                x: (l + dx).round() as u32,
                y: (t + dy).round() as u32,
                w: self.w,
                h: self.h,
            };
        }
        if matches!(handle, Handle::W | Handle::NW | Handle::SW) {
            l = (l + dx).clamp(0.0, r - 1.0);
        }
        if matches!(handle, Handle::E | Handle::NE | Handle::SE) {
            r = (r + dx).clamp(l + 1.0, img_w);
        }
        if matches!(handle, Handle::N | Handle::NW | Handle::NE) {
            t = (t + dy).clamp(0.0, b - 1.0);
        }
        if matches!(handle, Handle::S | Handle::SW | Handle::SE) {
            b = (b + dy).clamp(t + 1.0, img_h);
        }
        let (l, t, r, b) = (l.round(), t.round(), r.round(), b.round());
        Selection { x: l as u32, y: t as u32, w: (r - l).max(1.0) as u32, h: (b - t).max(1.0) as u32 }
    }
}

/// Colour of one image pixel as RGBA (also for grey or 16-bit images).
pub fn pixel_at(img: &image::DynamicImage, x: u32, y: u32) -> [u8; 4] {
    use image::GenericImageView;
    img.get_pixel(x.min(img.width().saturating_sub(1)), y.min(img.height().saturating_sub(1))).0
}

/// ("#FF8000", "rgb(255, 128, 0)")
pub fn format_color(rgba: [u8; 4]) -> (String, String) {
    let [r, g, b, _] = rgba;
    (format!("#{r:02X}{g:02X}{b:02X}"), format!("rgb({r}, {g}, {b})"))
}

/// "#FF8000", "ff8000", "#F80" -> RGBA (alpha 255). None if it is not a colour.
pub fn parse_hex_color(text: &str) -> Option<[u8; 4]> {
    let hex = text.trim().trim_start_matches('#');
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = |s: &str| u8::from_str_radix(s, 16).ok();
    match hex.len() {
        6 => Some([value(&hex[0..2])?, value(&hex[2..4])?, value(&hex[4..6])?, 255]),
        3 => {
            let short = |i: usize| value(&hex[i..i + 1]).map(|v| v * 17);
            Some([short(0)?, short(1)?, short(2)?, 255])
        }
        _ => None,
    }
}

/// "255, 128, 0", "rgb(255,128,0)", "255 128 0", with an optional fourth value (alpha). None if not valid.
pub fn parse_rgb_color(text: &str) -> Option<[u8; 4]> {
    let inner = text.trim().trim_start_matches("rgba").trim_start_matches("rgb");
    let inner = inner.trim().trim_start_matches('(').trim_end_matches(')');
    let parts: Vec<u8> = inner
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<u8>().ok())
        .collect::<Option<_>>()?;
    match parts.as_slice() {
        [r, g, b] => Some([*r, *g, *b, 255]),
        [r, g, b, a] => Some([*r, *g, *b, *a]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 400x300 image, zoom 2, offset (10, 20).
    fn zoomed_view() -> ViewState {
        let mut view = ViewState::new(400, 300, 400.0, 300.0);
        view.zoom = 2.0;
        view.offset_x = 10.0;
        view.offset_y = 20.0;
        view
    }

    #[test]
    fn drag_at_zoom_2_maps_to_image() {
        let sel = Selection::from_drag(&zoomed_view(), (0.0, 0.0), (100.0, 50.0)).unwrap();
        assert_eq!(sel, Selection { x: 10, y: 20, w: 50, h: 25 });
    }

    #[test]
    fn drag_outside_is_clamped() {
        let view = ViewState::new(100, 50, 800.0, 600.0); // centred: image at screen (350, 275)
        let sel = Selection::from_drag(&view, (0.0, 0.0), (800.0, 600.0)).unwrap();
        assert_eq!(sel, Selection { x: 0, y: 0, w: 100, h: 50 });
        assert_eq!(Selection::from_drag(&view, (0.0, 0.0), (10.0, 10.0)), None);
    }

    #[test]
    fn drag_reverse_direction() {
        let view = zoomed_view();
        let forward = Selection::from_drag(&view, (20.0, 40.0), (120.0, 90.0));
        let backward = Selection::from_drag(&view, (120.0, 90.0), (20.0, 40.0));
        assert_eq!(forward, backward);
        assert!(forward.is_some());
    }

    #[test]
    fn hit_test_corner_and_inside() {
        let view = zoomed_view();
        let sel = Selection { x: 20, y: 30, w: 50, h: 40 }; // on screen: (20, 20) .. (120, 100)
        assert_eq!(sel.hit_test(&view, 21.0, 19.0, 5.0), Some(Handle::NW));
        assert_eq!(sel.hit_test(&view, 119.0, 101.0, 5.0), Some(Handle::SE));
        assert_eq!(sel.hit_test(&view, 70.0, 20.0, 5.0), Some(Handle::N));
        assert_eq!(sel.hit_test(&view, 70.0, 60.0, 5.0), Some(Handle::Inside));
        assert_eq!(sel.hit_test(&view, 200.0, 60.0, 5.0), None);
    }

    #[test]
    fn drag_se_handle_resizes() {
        let s = |x, y, w, h| Selection { x, y, w, h };
        let sel = s(10, 10, 20, 20);
        assert_eq!(sel.drag_handle(Handle::SE, 5.0, -3.0, 100, 100), s(10, 10, 25, 17));
        // Dragged past the opposite edge: one pixel stays.
        assert_eq!(sel.drag_handle(Handle::E, -50.0, 0.0, 100, 100).w, 1);
        // Past the image edge: stops there.
        assert_eq!(sel.drag_handle(Handle::SE, 500.0, 500.0, 100, 100), s(10, 10, 90, 90));
    }

    #[test]
    fn drag_inside_moves_but_stays_in_image() {
        let s = |x, y, w, h| Selection { x, y, w, h };
        let sel = s(10, 10, 20, 20);
        assert_eq!(sel.drag_handle(Handle::Inside, 5.0, 5.0, 100, 100), s(15, 15, 20, 20));
        assert_eq!(sel.drag_handle(Handle::Inside, 500.0, -500.0, 100, 100), s(80, 0, 20, 20));
    }

    #[test]
    fn format_color_hex_and_rgb() {
        assert_eq!(format_color([255, 128, 0, 255]), ("#FF8000".to_string(), "rgb(255, 128, 0)".to_string()));
    }

    #[test]
    fn parse_colors() {
        assert_eq!(parse_hex_color("#FF8000"), Some([255, 128, 0, 255]));
        assert_eq!(parse_hex_color(" ff8000 "), Some([255, 128, 0, 255]));
        assert_eq!(parse_hex_color("#F80"), Some([255, 136, 0, 255]));
        assert_eq!(parse_hex_color("#GG0000"), None);
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_rgb_color("255, 128, 0"), Some([255, 128, 0, 255]));
        assert_eq!(parse_rgb_color("rgb(255,128,0)"), Some([255, 128, 0, 255]));
        assert_eq!(parse_rgb_color("1 2 3 4"), Some([1, 2, 3, 4]));
        assert_eq!(parse_rgb_color("256, 0, 0"), None);
        assert_eq!(parse_rgb_color("1, 2"), None);
    }

    #[test]
    fn pixel_at_reads_image() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(4, 4, image::Rgb([1, 2, 3])));
        assert_eq!(pixel_at(&img, 2, 2), [1, 2, 3, 255]);
        assert_eq!(pixel_at(&img, 99, 99), [1, 2, 3, 255]); // outside: the nearest edge pixel
    }
}
