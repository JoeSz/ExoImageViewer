// The other windows of the program and the file dialogs of the system open over the middle of the main window.

use super::*;

/// Shows a window over the middle of the main window; one that is open already stays where it is.
/// `guess`: its size (logical pixels) as long as it was never shown.
pub fn show_centred<W: ComponentHandle + 'static>(ui: &MainWindow, window: &W, guess: (f32, f32)) {
    if window.window().is_visible() {
        let _ = window.show();
        return;
    }
    let scale = ui.window().scale_factor();
    let known = window.window().size();
    let size = if known.width > 0 && known.height > 0 {
        (f64::from(known.width), f64::from(known.height))
    } else {
        (f64::from(guess.0 * scale), f64::from(guess.1 * scale))
    };
    if !wayland_session() {
        window.window().set_position(over_main(ui, size));
    }
    if let Err(err) = window.show() {
        eprintln!("exoimageviewer: cannot show a window: {err}");
        return;
    }
    if crate::screen::centre_newest() || wayland_session() {
        return;
    }
    // Now the real size is known.
    let (main, weak) = (ui.as_weak(), window.as_weak());
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        if let (Some(ui), Some(window)) = (main.upgrade(), weak.upgrade()) {
            let size = window.window().size();
            if size.width > 0 && size.height > 0 {
                let size = (f64::from(size.width), f64::from(size.height));
                window.window().set_position(over_main(&ui, size));
            }
        }
    });
}

/// Where a window of this size (physical pixels, without its frame) is over the middle of the main window.
fn over_main(ui: &MainWindow, size: (f64, f64)) -> slint::PhysicalPosition {
    let (at, inner) = (ui.window().position(), ui.window().size());
    let frame = crate::screen::real_frame().unwrap_or_default();
    let main = (
        f64::from(at.x),
        f64::from(at.y),
        f64::from(inner.width) + frame.0,
        f64::from(inner.height) + frame.1,
    );
    // Only Windows answers this at once; elsewhere the window manager keeps windows on the screen.
    let screen = if cfg!(windows) { crate::screen::query() } else { None };
    let area = screen.map(|s| (s.x * s.scale, s.y * s.scale, s.w * s.scale, s.h * s.scale));
    // Its title bar and borders are like those of the main window, without the menu bar.
    let (x, y) = centred_over(main, (size.0 + frame.0, size.1 + frame.1.min(40.0)), area);
    slint::PhysicalPosition::new(x, y)
}

/// Top left corner; `area`: the free part of the screen, which the window does not leave.
fn centred_over(
    main: (f64, f64, f64, f64),
    size: (f64, f64),
    area: Option<(f64, f64, f64, f64)>,
) -> (i32, i32) {
    let side = |start: f64, room: f64, size: f64, area: Option<(f64, f64)>| {
        let at = start + (room - size) / 2.0;
        area.map_or(at, |(first, length)| at.min(first + length - size).max(first)).round() as i32
    };
    (
        side(main.0, main.2, size.0, area.map(|a| (a.0, a.2))),
        side(main.1, main.3, size.1, area.map(|a| (a.1, a.3))),
    )
}

/// The system's dialog for files and folders, as a dialog of the main window.
pub fn file_dialog() -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new();
    #[cfg(windows)]
    if let Some(owner) = owner::Owner::find() {
        return dialog.set_parent(&owner);
    }
    // KDE: the dialog comes from another program (the portal), only the window manager can place it.
    #[cfg(target_os = "linux")]
    crate::screen::centre_newest();
    dialog
}

#[cfg(windows)]
mod owner {
    use raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle,
        WindowHandle,
    };

    /// The main window, as the file dialogs want it.
    pub struct Owner(std::num::NonZeroIsize);

    impl Owner {
        pub fn find() -> Option<Owner> {
            crate::screen::main_window_number().map(Owner)
        }
    }

    impl HasWindowHandle for Owner {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: the main window lives as long as the program; the dialog blocks its thread meanwhile.
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(self.0))) })
        }
    }

    impl HasDisplayHandle for Owner {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::windows())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::centred_over;

    #[test]
    fn over_the_middle_and_on_the_screen() {
        let main = (100.0, 50.0, 1000.0, 800.0);
        assert_eq!(centred_over(main, (600.0, 400.0), None), (300, 250));
        // Larger than the main window: around it.
        assert_eq!(centred_over(main, (1200.0, 400.0), None), (0, 250));
        // The second monitor, the main window near its edge.
        let area = Some((3440.0, 0.0, 1920.0, 1160.0));
        assert_eq!(centred_over((5000.0, 900.0, 300.0, 200.0), (600.0, 400.0), area), (4760, 760));
        assert_eq!(centred_over((3440.0, 0.0, 300.0, 200.0), (600.0, 400.0), area), (3440, 0));
        // Higher than the screen: the title bar stays in sight.
        assert_eq!(centred_over((3440.0, 0.0, 300.0, 200.0), (600.0, 1400.0), area).1, 0);
    }
}
