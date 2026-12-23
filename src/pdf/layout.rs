// Where the pages of a PDF are: one below the other, scrolled as one long strip. Everything in screen pixels.

use super::Tile;

/// Side of the pieces a page is drawn in on the screen.
const TILE: u32 = 2048;
/// Smallest and largest enlargement, against the size on paper.
const MIN_ZOOM: f64 = 0.05;
const MAX_ZOOM: f64 = 16.0;
/// At the start the page is as wide as the window, but not larger than this (a big monitor).
const START_ZOOM: f64 = 1.5;

/// What the zoom follows when the window changes its size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Fit {
    /// The width of the window, with an upper limit.
    #[default]
    Start,
    Width,
    /// The whole page.
    Page,
    /// Nothing: a zoom chosen by the user (1.0 = size on paper).
    Free(f64),
}

pub struct Layout {
    /// Points.
    pages: Vec<(f64, f64)>,
    /// Pixels per point at 100%.
    full_size: f64,
    gap: f64,
    fit: Fit,
    zoom: f64,
    view: (f64, f64),
    /// Top of each page; one more: where a further page would begin.
    tops: Vec<f64>,
    widest: f64,
    /// The part of the strip at the top left corner of the window.
    x: f64,
    y: f64,
}

impl Layout {
    /// `density`: screen pixels per logical pixel.
    pub fn new(pages: Vec<(f64, f64)>, view: (f64, f64), density: f64, fit: Fit) -> Layout {
        let mut layout = Layout {
            pages,
            full_size: 96.0 / 72.0 * density,
            gap: (10.0 * density).round(),
            fit,
            zoom: 1.0,
            view,
            tops: Vec::new(),
            widest: 0.0,
            x: 0.0,
            y: 0.0,
        };
        layout.apply_fit();
        layout.x = (layout.widest + 2.0 * layout.gap - view.0) / 2.0;
        layout.clamp();
        layout
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    /// Size of a page on the screen, whole pixels.
    pub fn page_size(&self, page: usize) -> (u32, u32) {
        let scale = self.zoom * self.full_size;
        let pixels = |points: f64| (points * scale).round().clamp(1.0, 4e9) as u32;
        let (w, h) = self.pages[page];
        (pixels(w), pixels(h))
    }

    /// Left and top of a page in the window. Narrow pages are centred.
    pub fn page_place(&self, page: usize) -> (i64, i64) {
        let strip = (self.widest + 2.0 * self.gap).max(self.view.0);
        let left = ((strip - f64::from(self.page_size(page).0)) / 2.0).round();
        ((left - self.x.round()) as i64, (self.tops[page] - self.y.round()) as i64)
    }

    fn arrange(&mut self) {
        self.tops.clear();
        self.widest = 0.0;
        let mut top = self.gap;
        for page in 0..self.pages.len() {
            let (w, h) = self.page_size(page);
            self.tops.push(top);
            self.widest = self.widest.max(f64::from(w));
            top += f64::from(h) + self.gap;
        }
        self.tops.push(top);
    }

    fn apply_fit(&mut self) {
        let widest = self.pages.iter().map(|page| page.0).fold(1.0, f64::max);
        let highest = self.pages.iter().map(|page| page.1).fold(1.0, f64::max);
        let width = (self.view.0 - 2.0 * self.gap).max(1.0) / (widest * self.full_size);
        let height = (self.view.1 - 2.0 * self.gap).max(1.0) / (highest * self.full_size);
        let zoom = match self.fit {
            Fit::Start => width.min(START_ZOOM),
            Fit::Width => width,
            Fit::Page => width.min(height),
            Fit::Free(zoom) => zoom,
        };
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.arrange();
    }

    fn clamp(&mut self) {
        let limit = |position: f64, length: f64, view: f64| {
            if length <= view {
                0.0
            } else {
                position.clamp(0.0, length - view)
            }
        };
        self.x = limit(self.x, self.widest + 2.0 * self.gap, self.view.0);
        self.y = limit(self.y, self.height(), self.view.1);
    }

    /// Of the whole strip.
    pub fn height(&self) -> f64 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    pub fn y(&self) -> f64 {
        self.y
    }

    /// Changes the zoom so that the place of the strip under `point` stays there.
    fn zoom_around(&mut self, point: (f64, f64), change: impl FnOnce(&mut Layout)) {
        let page = self.page_at(self.y + point.1);
        let (left, top) = self.page_place(page);
        let (w, h) = self.page_size(page);
        let part = ((point.0 - left as f64) / f64::from(w), (point.1 - top as f64) / f64::from(h));
        change(self);
        let (left, top) = self.page_place(page);
        let (w, h) = self.page_size(page);
        self.x += left as f64 + part.0 * f64::from(w) - point.0;
        self.y += top as f64 + part.1 * f64::from(h) - point.1;
        self.clamp();
    }

    pub fn zoom_to(&mut self, zoom: f64, point: (f64, f64)) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom_around(point, |layout| {
            layout.fit = Fit::Free(zoom);
            layout.apply_fit();
        });
    }

    pub fn set_fit(&mut self, fit: Fit) {
        // The line at the top of the window stays; a whole page is put in its place exactly.
        let page = self.current_page();
        self.zoom_around((self.view.0 / 2.0, 0.0), |layout| {
            layout.fit = fit;
            layout.apply_fit();
        });
        if fit == Fit::Page {
            self.go_to(page);
        }
    }

    /// The window has another size.
    pub fn resize(&mut self, view: (f64, f64)) {
        if view != self.view {
            self.zoom_around((self.view.0 / 2.0, 0.0), |layout| {
                layout.view = view;
                layout.apply_fit();
            });
        }
    }

    /// Moves on; false if there is nowhere to go in that direction.
    pub fn scroll(&mut self, dx: f64, dy: f64) -> bool {
        let before = (self.x, self.y);
        self.x += dx;
        self.y += dy;
        self.clamp();
        before != (self.x, self.y)
    }

    pub fn scroll_to(&mut self, y: f64) {
        self.y = y;
        self.clamp();
    }

    pub fn go_to(&mut self, page: usize) {
        self.scroll_to(self.tops[page.min(self.pages.len() - 1)] - self.gap);
    }

    /// The page at a height of the strip.
    fn page_at(&self, y: f64) -> usize {
        self.tops[..self.pages.len()].partition_point(|top| *top <= y).saturating_sub(1)
    }

    /// The page that counts as the one being read: at a third of the window; at the end the last one.
    pub fn current_page(&self) -> usize {
        if self.y > 0.0 && self.y + self.view.1 >= self.height() {
            return self.pages.len() - 1;
        }
        self.page_at(self.y + self.view.1 / 3.0)
    }

    /// First and last page to be seen.
    pub fn visible(&self) -> std::ops::RangeInclusive<usize> {
        self.page_at(self.y)..=self.page_at(self.y + self.view.1 - 1.0)
    }

    /// The pieces to be seen, then those next to them (the same distance above and below), for drawing ahead.
    pub fn tiles(&self) -> (Vec<Tile>, Vec<Tile>) {
        let (mut seen, mut near) = (Vec::new(), Vec::new());
        let first = self.page_at(self.y - self.view.1);
        let last = self.page_at(self.y + 2.0 * self.view.1);
        for page in first..=last {
            let (left, top) = self.page_place(page);
            let (w, h) = self.page_size(page);
            // Only the pieces around the window: a page may be huge.
            let range = |start: i64, length: u32, from: f64, to: f64| {
                let tile = |at: f64| ((at - start as f64).clamp(0.0, f64::from(length - 1)) as u32) / TILE;
                tile(from)..=tile(to)
            };
            for row in range(top, h, -self.view.1, 2.0 * self.view.1) {
                for column in range(left, w, 0.0, self.view.0 - 1.0) {
                    let (x, y) = (column * TILE, row * TILE);
                    let tile =
                        Tile { page, page_w: w, page_h: h, x, y, w: TILE.min(w - x), h: TILE.min(h - y) };
                    let above = top as f64 + f64::from(y);
                    let inside = above < self.view.1 && above + f64::from(tile.h) > 0.0;
                    if inside { &mut seen } else { &mut near }.push(tile);
                }
            }
        }
        // What comes next is more likely than what was before.
        near.sort_by_key(|tile| self.page_place(tile.page).1 + i64::from(tile.y) < 0);
        (seen, near)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a4(count: usize, fit: Fit) -> Layout {
        Layout::new(vec![(600.0, 800.0); count], (1000.0, 700.0), 1.0, fit)
    }

    #[test]
    fn starts_as_wide_as_the_window_but_not_huge() {
        let layout = a4(3, Fit::Start);
        assert!((layout.zoom() - 980.0 / 800.0).abs() < 1e-9);
        assert_eq!(layout.page_size(0).0, 980);
        assert_eq!(layout.page_place(0), (10, 10));
        let wide = Layout::new(vec![(600.0, 800.0)], (4000.0, 2000.0), 1.0, Fit::Start);
        assert_eq!(wide.zoom(), 1.5);
        assert_eq!(wide.page_place(0).0, 1400, "centred");
    }

    #[test]
    fn scrolls_through_all_pages_and_stops_at_the_ends() {
        let mut layout = a4(3, Fit::Free(1.0));
        assert!(!layout.scroll(0.0, -50.0));
        assert_eq!(layout.current_page(), 0);
        let mut steps = 0;
        let mut pages = vec![0];
        while layout.scroll(0.0, 100.0) {
            steps += 1;
            if pages.last() != Some(&layout.current_page()) {
                pages.push(layout.current_page());
            }
        }
        assert_eq!(pages, [0, 1, 2]);
        assert_eq!(layout.y(), layout.height() - 700.0);
        assert_eq!(steps, ((layout.height() - 700.0) / 100.0).ceil() as i32);
        layout.go_to(1);
        assert_eq!(layout.page_place(1).1, 10);
        assert_eq!(layout.current_page(), 1);
        layout.go_to(99);
        assert_eq!(layout.current_page(), 2);
    }

    #[test]
    fn the_point_under_the_mouse_stays() {
        let mut layout = a4(5, Fit::Free(1.0));
        layout.go_to(2);
        layout.scroll(0.0, 300.0);
        let point = (450.0, 350.0);
        let part = |layout: &Layout| {
            let (left, top) = layout.page_place(2);
            let (w, h) = layout.page_size(2);
            ((point.0 - left as f64) / f64::from(w), (point.1 - top as f64) / f64::from(h))
        };
        let before = part(&layout);
        for zoom in [2.0, 7.5, 3.0, 1.6] {
            layout.zoom_to(zoom, point);
            let after = part(&layout);
            assert!((after.0 - before.0).abs() < 0.003 && (after.1 - before.1).abs() < 0.003, "{zoom}");
        }
        layout.zoom_to(1000.0, point);
        assert_eq!(layout.zoom(), MAX_ZOOM);
    }

    #[test]
    fn follows_the_window_and_keeps_the_place() {
        let mut layout = a4(4, Fit::Width);
        layout.go_to(3);
        layout.go_to(2);
        layout.resize((500.0, 400.0));
        assert_eq!(layout.page_size(0).0, 480);
        assert_eq!(layout.current_page(), 2);
        layout.set_fit(Fit::Page);
        let (w, h) = layout.page_size(2);
        assert!(w <= 480 && h <= 380);
        assert_eq!(layout.page_place(2).1, 10);
    }

    #[test]
    fn asks_only_for_pieces_around_the_window() {
        let mut layout = a4(50, Fit::Free(1.0));
        layout.go_to(20);
        let (seen, near) = layout.tiles();
        assert_eq!(seen.iter().map(|tile| tile.page).collect::<Vec<_>>(), [20]);
        assert_eq!(near.first().map(|tile| tile.page), Some(21));
        assert!(near.iter().all(|tile| (19..=21).contains(&tile.page)));
        // Very close: a page of 12800 × 17067 pixels, of which only the pieces in the window are drawn.
        layout.zoom_to(16.0, (500.0, 350.0));
        let (seen, near) = layout.tiles();
        assert!((1..=4).contains(&seen.len()), "{seen:?}");
        assert!(near.len() <= 6);
        assert!(seen.iter().chain(&near).all(|tile| tile.w <= TILE && tile.h <= TILE));
    }
}
