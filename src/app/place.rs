// Size and place of a window in logical pixels, the same on every system.
//
// Slint's Qt part (Linux) gives the size of a window in logical pixels although it calls them physical, and takes a
// place as it is for Qt, which counts in logical pixels too. That only shows on a scaled screen.

use super::*;

/// Pixels of the screen per logical pixel. Slint's Qt part always says 1, so Qt itself is asked.
pub fn scale(window: &slint::Window) -> f64 {
    #[cfg(target_os = "linux")]
    if let Some(ratio) = crate::theme::pixel_ratio() {
        return ratio;
    }
    f64::from(window.scale_factor())
}

/// The pictures that this program draws have the pixels of the screen: tells the main window how large that is.
/// True when it has changed (the window is on another monitor).
pub fn tell_scale(ui: &MainWindow) -> bool {
    let part = (f64::from(ui.window().scale_factor()) / scale(ui.window())) as f32;
    let pixels = ui.global::<crate::Pixels>();
    if (pixels.get_part() - part).abs() < 0.001 {
        return false;
    }
    pixels.set_part(part);
    true
}

/// Width and height without the frame.
pub fn size(window: &slint::Window) -> (f64, f64) {
    let size = window.size();
    let scale = if cfg!(target_os = "linux") { 1.0 } else { f64::from(window.scale_factor()) };
    (f64::from(size.width) / scale, f64::from(size.height) / scale)
}

/// Top left corner.
pub fn corner(window: &slint::Window) -> (f64, f64) {
    let at = window.position();
    let scale = f64::from(window.scale_factor());
    (f64::from(at.x) / scale, f64::from(at.y) / scale)
}

/// Moves a window. `scale`: that of the screen the place is on (a window that was never shown does not know it).
pub fn move_to(window: &slint::Window, to: (f64, f64), scale: f64) {
    let scale = if cfg!(target_os = "linux") { 1.0 } else { scale };
    window.set_position(slint::PhysicalPosition::new(
        (to.0 * scale).round() as i32,
        (to.1 * scale).round() as i32,
    ));
}
