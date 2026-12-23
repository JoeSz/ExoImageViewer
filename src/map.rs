// The small map of the properties panel: OpenStreetMap tiles around the photo's GPS position, loaded only when
// the user clicks "Load map" (only then the position leaves the computer, as tile numbers). Tiles are kept for
// the run of the program, as the OSM tile policy asks; the panel shows the required attribution.

use std::collections::HashMap;
use std::sync::Mutex;

use image::{Rgba, RgbaImage};

const TILE: u32 = 256;
pub const ZOOM: u32 = 15;
const USER_AGENT: &str = concat!("ExoImageViewer/", env!("CARGO_PKG_VERSION"), " (desktop image viewer)");

/// The position as fractional tile numbers at `zoom` (Web Mercator, as all web maps use).
pub fn tile_xy(lat: f64, lon: f64, zoom: u32) -> (f64, f64) {
    let n = f64::from(1u32 << zoom);
    let lat = lat.clamp(-85.0511, 85.0511).to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

/// A `w` x `h` map with the position in the centre and a pin on it. `tile(z, x, y)` delivers the tiles; a missing
/// tile stays grey.
pub fn render(
    lat: f64,
    lon: f64,
    zoom: u32,
    w: u32,
    h: u32,
    tile: impl Fn(u32, u32, u32) -> Option<RgbaImage>,
) -> RgbaImage {
    let (cx, cy) = tile_xy(lat, lon, zoom);
    // Top-left corner of the map in "world pixels".
    let left = cx * f64::from(TILE) - f64::from(w) / 2.0;
    let top = cy * f64::from(TILE) - f64::from(h) / 2.0;
    let mut out = RgbaImage::from_pixel(w, h, Rgba([220, 220, 220, 255]));
    let max = 1i64 << zoom;
    let first = ((left / f64::from(TILE)).floor() as i64, (top / f64::from(TILE)).floor() as i64);
    let last = (
        ((left + f64::from(w)) / f64::from(TILE)).floor() as i64,
        ((top + f64::from(h)) / f64::from(TILE)).floor() as i64,
    );
    for ty in first.1..=last.1 {
        if ty < 0 || ty >= max {
            continue;
        }
        for tx in first.0..=last.0 {
            // Round the world east-west.
            let wrapped = tx.rem_euclid(max);
            let Some(img) = tile(zoom, wrapped as u32, ty as u32) else { continue };
            let ox = (tx * i64::from(TILE)) as f64 - left;
            let oy = (ty * i64::from(TILE)) as f64 - top;
            image::imageops::overlay(&mut out, &img, ox.round() as i64, oy.round() as i64);
        }
    }
    draw_pin(&mut out, w / 2, h / 2);
    out
}

/// A red dot with a white ring.
fn draw_pin(img: &mut RgbaImage, cx: u32, cy: u32) {
    let (cx, cy) = (cx as i64, cy as i64);
    for dy in -8i64..=8 {
        for dx in -8i64..=8 {
            let d2 = dx * dx + dy * dy;
            let (x, y) = (cx + dx, cy + dy);
            if d2 > 64 || x < 0 || y < 0 || x >= i64::from(img.width()) || y >= i64::from(img.height()) {
                continue;
            }
            let color = if d2 <= 30 { Rgba([220, 30, 30, 255]) } else { Rgba([255, 255, 255, 255]) };
            img.put_pixel(x as u32, y as u32, color);
        }
    }
}

/// Tiles fetched in this run, by (zoom, x, y).
type TileCache = HashMap<(u32, u32, u32), RgbaImage>;

/// One OpenStreetMap tile, from the cache of this run or from the tile server.
pub fn osm_tile(z: u32, x: u32, y: u32) -> Option<RgbaImage> {
    static CACHE: Mutex<Option<TileCache>> = Mutex::new(None);
    if let Some(img) = CACHE.lock().ok()?.get_or_insert_with(HashMap::new).get(&(z, x, y)) {
        return Some(img.clone());
    }
    let url = format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png");
    let mut response = ureq::get(&url).header("User-Agent", USER_AGENT).call().ok()?;
    let bytes = response.body_mut().read_to_vec().ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    CACHE.lock().ok()?.get_or_insert_with(HashMap::new).insert((z, x, y), img.clone());
    Some(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_numbers() {
        let (x, y) = tile_xy(0.0, 0.0, 1);
        assert!((x - 1.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9);
        // The corners of the Web Mercator world: top-left is tile 0/0, the equator the middle row.
        let (x, y) = tile_xy(85.0511, -180.0, 15);
        assert!(x.abs() < 1e-9 && y.abs() < 0.1, "{x} {y}");
        let (x, y) = tile_xy(0.0, 90.0, 2);
        assert!((x - 3.0).abs() < 1e-9 && (y - 2.0).abs() < 1e-9);
    }

    #[test]
    fn render_puts_tiles_and_pin() {
        let calls = std::cell::Cell::new(0);
        let map = render(47.4979, 19.0402, 15, 280, 160, |_, _, _| {
            calls.set(calls.get() + 1);
            Some(RgbaImage::from_pixel(256, 256, Rgba([0, 0, 255, 255])))
        });
        assert_eq!(map.dimensions(), (280, 160));
        assert!(calls.get() >= 2 && calls.get() <= 6);
        assert_eq!(map.get_pixel(140, 80), &Rgba([220, 30, 30, 255]));
        assert_eq!(map.get_pixel(5, 5), &Rgba([0, 0, 255, 255]));
    }
}
