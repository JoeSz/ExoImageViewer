// Where the window may go: the free part of the screen (without taskbar / panels) and the size of the window
// frame, asked from the system instead of measured by maximising the window.
// - KDE Plasma (KWin, Wayland and X11): a small KWin script, loaded over D-Bus, reports the area of the screen the
//   new window will open on. A second script sizes and centres the window, because on Wayland a program cannot
//   place its own window (only the compositor can).
// - Windows: the work area of the monitor under the mouse, from the Windows API; the program places the window.
// - Elsewhere: unknown (None); the window then keeps its size until the user maximises it once.

/// The free area of a screen and the frame the window manager draws around a window. Logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Title bar and borders together: frame size minus client size.
    pub frame_w: f64,
    pub frame_h: f64,
    /// Physical pixels per logical pixel on that screen; 0 = not known.
    pub scale: f64,
}

/// The screen a new window opens on (KDE: the active screen; Windows: the one under the mouse).
pub fn query() -> Option<Screen> {
    imp::query()
}

/// Windows: what the frame of the main window really takes (title bar, borders and the menu bar, which may need two rows),
/// width and height in physical pixels. None elsewhere, and before the window is shown. Call it on the UI thread.
pub fn real_frame() -> Option<(f64, f64)> {
    #[cfg(windows)]
    return imp::real_frame();
    #[cfg(not(windows))]
    None
}

/// KDE: KWin gives the main window `client_w` x `client_h` (logical pixels; the frame is added and the result kept
/// inside the free area) and centres it there, in one step. Runs in the background; if KWin does not confirm it,
/// `on_fail` runs (on a worker thread). False where KWin is not available: the caller sets the size itself.
pub fn place(client_w: f64, client_h: f64, on_fail: Box<dyn FnOnce() + Send>) -> bool {
    imp::place(client_w, client_h, on_fail)
}

/// KDE: KWin brings the minimised main window back. On Wayland a program can only ask to be minimised, not for the way
/// back; the window manager itself can do it. If it does not, `on_fail` runs (on a worker thread). False where KWin is
/// not available.
pub fn restore(on_fail: Box<dyn FnOnce() + Send>) -> bool {
    imp::restore(on_fail)
}

/// Parses the report of the KWin script (JSON with x, y, w, h, fw, fh, scale).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_report(text: &str) -> Option<Screen> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let number = |key: &str| value.get(key).and_then(serde_json::Value::as_f64).filter(|v| v.is_finite());
    let screen = Screen {
        x: number("x")?,
        y: number("y")?,
        w: number("w")?,
        h: number("h")?,
        frame_w: number("fw").unwrap_or(0.0).max(0.0),
        frame_h: number("fh").unwrap_or(0.0).max(0.0),
        scale: number("scale").unwrap_or(0.0).max(0.0),
    };
    (screen.w > 0.0 && screen.h > 0.0).then_some(screen)
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{parse_report, Screen};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    const REPLY_PATH: &str = "/org/exoimageviewer/Reply";
    const REPLY_INTERFACE: &str = "org.exoimageviewer.Reply";

    /// The scripts report here (KWin's callDBus), one text per call.
    struct Reply {
        tx: Mutex<Sender<String>>,
    }

    #[zbus::interface(name = "org.exoimageviewer.Reply")]
    impl Reply {
        fn report(&self, text: String) {
            if let Ok(tx) = self.tx.lock() {
                let _ = tx.send(text);
            }
        }
    }

    /// One session bus connection for the whole run (None: no session bus or no KWin).
    struct Link {
        conn: zbus::blocking::Connection,
        replies: Mutex<Receiver<String>>,
        unique: String,
    }

    fn link() -> Option<&'static Link> {
        static LINK: OnceLock<Option<Link>> = OnceLock::new();
        LINK.get_or_init(|| {
            let conn = zbus::blocking::Connection::session().ok()?;
            // Is KWin there at all (GNOME, Sway ...: no)?
            let has_kwin: bool = conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "NameHasOwner",
                    &("org.kde.KWin",),
                )
                .ok()?
                .body()
                .deserialize()
                .ok()?;
            if !has_kwin {
                return None;
            }
            let (tx, rx) = channel();
            conn.object_server().at(REPLY_PATH, Reply { tx: Mutex::new(tx) }).ok()?;
            let unique = conn.unique_name()?.to_string();
            Some(Link { conn, replies: Mutex::new(rx), unique })
        })
        .as_ref()
    }

    /// A method call to KWin, the answer deserialised (None on any error).
    fn kwin_call<B, R>(link: &Link, path: &str, interface: &str, method: &str, body: &B) -> Option<R>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        let reply = link.conn.call_method(Some("org.kde.KWin"), path, Some(interface), method, body).ok()?;
        reply.body().deserialize().ok()
    }

    /// Loads `script` into KWin, runs it and unloads it again. KWin reads scripts from files only.
    fn run_script(link: &Link, script: &str) -> Option<()> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let plugin = format!("exoimageviewer-{}-{n}", std::process::id());
        // In the runtime folder (a RAM file system, /run/user/<uid>): nothing is written to the disk.
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let file = dir.join(format!("{plugin}.js"));
        std::fs::write(&file, script).ok()?;
        let id: Option<i32> = kwin_call(
            link,
            "/Scripting",
            "org.kde.kwin.Scripting",
            "loadScript",
            &(file.display().to_string(), plugin.as_str()),
        );
        // KWin reads the file only when the script runs: it is removed after unloading (below).
        let Some(id) = id.filter(|id| *id >= 0) else {
            debug("KWin did not load the script");
            let _ = std::fs::remove_file(&file);
            return None;
        };
        // Plasma 6: /Scripting/Script<id>, Plasma 5: /<id>; as a last resort start() runs every loaded script.
        let run = |path: String| {
            link.conn
                .call_method(Some("org.kde.KWin"), path.as_str(), Some("org.kde.kwin.Script"), "run", &())
                .is_ok()
        };
        if !run(format!("/Scripting/Script{id}")) && !run(format!("/{id}")) {
            let started = link
                .conn
                .call_method(Some("org.kde.KWin"), "/Scripting", Some("org.kde.kwin.Scripting"), "start", &())
                .is_ok();
            if !started {
                debug("KWin did not run the script");
            }
        }
        // KWin runs the script in its own event loop: unloading at once could stop it before it ran.
        std::thread::sleep(Duration::from_millis(200));
        let _: Option<bool> =
            kwin_call(link, "/Scripting", "org.kde.kwin.Scripting", "unloadScript", &(plugin.as_str(),));
        let _ = std::fs::remove_file(&file);
        Some(())
    }

    /// With EXOIMAGEVIEWER_TIMING set: what happened with KWin, on stderr.
    fn debug(text: &str) {
        if std::env::var_os("EXOIMAGEVIEWER_TIMING").is_some() {
            eprintln!("exoimageviewer: kwin: {text}");
        }
    }

    /// The window list in Plasma 6 (windowList) and Plasma 5 (clientList).
    const WINDOWS: &str = "(workspace.windowList ? workspace.windowList() : workspace.clientList())";

    pub fn query() -> Option<Screen> {
        let link = link()?;
        // Old reports (a timed-out earlier query) must not be taken for this one.
        let replies = link.replies.lock().ok()?;
        while replies.try_recv().is_ok() {}
        let script = format!(
            r#"(function () {{ try {{
    const out = workspace.activeScreen;
    const area = workspace.clientArea(KWin.PlacementArea, out, workspace.currentDesktop);
    let fw = 0, fh = 0;
    for (const w of {WINDOWS}) {{
        if (!w.normalWindow || w.noBorder || w.fullScreen || !w.clientGeometry) continue;
        const dw = w.frameGeometry.width - w.clientGeometry.width;
        const dh = w.frameGeometry.height - w.clientGeometry.height;
        if (isFinite(dw) && isFinite(dh)) {{ fw = Math.max(fw, dw); fh = Math.max(fh, dh); }}
    }}
    const scale = (out && (out.devicePixelRatio || out.scale)) || 0;
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report",
        JSON.stringify({{ x: area.x, y: area.y, w: area.width, h: area.height, fw: fw, fh: fh, scale: scale }}));
}} catch (e) {{
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", JSON.stringify({{ error: String(e) }}));
}} }})();
"#,
            unique = link.unique,
        );
        // The script answers asynchronously: start it on another thread (which also unloads it later), wait
        // here only for the report.
        std::thread::spawn(move || run_script(link, &script));
        let Ok(text) = replies.recv_timeout(Duration::from_millis(800)) else {
            debug("no answer from the script within 800 ms");
            return None;
        };
        debug(&format!("screen: {text}"));
        parse_report(&text)
    }

    pub fn place(client_w: f64, client_h: f64, on_fail: Box<dyn FnOnce() + Send>) -> bool {
        let Some(link) = link() else { return false };
        let script = format!(
            r#"(function () {{ try {{
    for (const w of {WINDOWS}) {{
        // The main window: this program's, normal, with "ExoImageViewer" in its title (not the settings / colour
        // windows). Not the full title: Wayland may not have passed a new title on yet.
        if (w.pid !== {pid} || !w.normalWindow || w.fullScreen || w.caption.indexOf("ExoImageViewer") < 0) continue;
        const area = workspace.clientArea(KWin.PlacementArea, w);
        const fw = w.frameGeometry.width - w.clientGeometry.width;
        const fh = w.frameGeometry.height - w.clientGeometry.height;
        const width = Math.min({client_w} + fw, area.width);
        const height = Math.min({client_h} + fh, area.height);
        w.frameGeometry = {{
            x: Math.round(area.x + (area.width - width) / 2),
            y: Math.round(area.y + (area.height - height) / 2),
            width: Math.round(width),
            height: Math.round(height)
        }};
        callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "placed");
        return;
    }}
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "no window");
}} catch (e) {{
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "error: " + String(e));
}} }})();
"#,
            pid = std::process::id(),
            unique = link.unique,
        );
        debug(&format!("place {client_w:.0} x {client_h:.0}"));
        run_and_expect(link, script, "placed", on_fail);
        true
    }

    /// Runs the script and waits for its answer in the background; without the expected one `on_fail` runs.
    fn run_and_expect(
        link: &'static Link,
        script: String,
        expected: &'static str,
        on_fail: Box<dyn FnOnce() + Send>,
    ) {
        std::thread::spawn(move || {
            let done = {
                let Ok(replies) = link.replies.lock() else { return on_fail() };
                while replies.try_recv().is_ok() {}
                std::thread::spawn(move || run_script(link, &script));
                let answer = replies.recv_timeout(Duration::from_millis(600));
                debug(&format!("{expected}: {answer:?}"));
                answer.as_deref() == Ok(expected)
            };
            if !done {
                on_fail();
            }
        });
    }

    pub fn restore(on_fail: Box<dyn FnOnce() + Send>) -> bool {
        let Some(link) = link() else { return false };
        let script = format!(
            r#"(function () {{ try {{
    for (const w of {WINDOWS}) {{
        if (w.pid !== {pid} || !w.normalWindow || w.caption.indexOf("ExoImageViewer") < 0) continue;
        w.minimized = false;
        callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "restored");
        return;
    }}
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "no window");
}} catch (e) {{
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "error: " + String(e));
}} }})();
"#,
            pid = std::process::id(),
            unique = link.unique,
        );
        run_and_expect(link, script, "restored", on_fail);
        true
    }
}

#[cfg(windows)]
mod imp {
    use super::Screen;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetClientRect, GetCursorPos, GetWindowRect, GetWindowTextW, IsWindowVisible,
        WS_OVERLAPPEDWINDOW,
    };

    pub fn query() -> Option<Screen> {
        // SAFETY: plain Win32 calls with stack-allocated, correctly sized out-structures.
        unsafe {
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
            let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) != 0 {
                dpi_x = 96;
            }
            let scale = f64::from(dpi_x) / 96.0;
            let mut frame = RECT { left: 0, top: 0, right: 100, bottom: 100 };
            // With a menu bar: on Windows it is part of the frame. Without one the window is a little smaller at first
            // and gets its right size as soon as the real frame can be measured (real_frame).
            AdjustWindowRectExForDpi(&mut frame, WS_OVERLAPPEDWINDOW, 1, 0, dpi_x);
            let work = info.rcWork;
            Some(Screen {
                x: f64::from(work.left) / scale,
                y: f64::from(work.top) / scale,
                w: f64::from(work.right - work.left) / scale,
                h: f64::from(work.bottom - work.top) / scale,
                frame_w: f64::from(frame.right - frame.left - 100) / scale,
                frame_h: f64::from(frame.bottom - frame.top - 100) / scale,
                scale,
            })
        }
    }

    /// Looks at the windows of the calling thread until it finds the main window.
    unsafe extern "system" fn find_main(window: HWND, found: LPARAM) -> BOOL {
        let mut title = [0u16; 512];
        // SAFETY: `found` points to the variable in real_frame(), which waits for this call; the buffer has the size given.
        unsafe {
            let len = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
            if IsWindowVisible(window) != 0
                && String::from_utf16_lossy(&title[..len]).contains("ExoImageViewer")
            {
                *(found as *mut HWND) = window;
                return 0;
            }
        }
        1
    }

    pub fn real_frame() -> Option<(f64, f64)> {
        let mut window: HWND = std::ptr::null_mut();
        // SAFETY: plain Win32 calls with stack-allocated out-structures.
        unsafe {
            EnumThreadWindows(GetCurrentThreadId(), Some(find_main), &mut window as *mut HWND as LPARAM);
            if window.is_null() {
                return None;
            }
            let (mut outer, mut client): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
            if GetWindowRect(window, &mut outer) == 0 || GetClientRect(window, &mut client) == 0 {
                return None;
            }
            let frame = (
                f64::from((outer.right - outer.left) - client.right),
                f64::from((outer.bottom - outer.top) - client.bottom),
            );
            // A minimised window has no client area.
            (client.bottom > 0 && frame.0 >= 0.0 && frame.1 >= 0.0).then_some(frame)
        }
    }

    pub fn place(_client_w: f64, _client_h: f64, _on_fail: Box<dyn FnOnce() + Send>) -> bool {
        false // Windows lets the program place its window itself.
    }

    pub fn restore(_on_fail: Box<dyn FnOnce() + Send>) -> bool {
        false // and bring it back itself.
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::Screen;
    pub fn query() -> Option<Screen> {
        None
    }
    pub fn place(_client_w: f64, _client_h: f64, _on_fail: Box<dyn FnOnce() + Send>) -> bool {
        false
    }
    pub fn restore(_on_fail: Box<dyn FnOnce() + Send>) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_parsing() {
        let s = parse_report(r#"{"x":0,"y":0,"w":1920,"h":1036,"fw":2,"fh":31,"scale":1.25}"#).unwrap();
        assert_eq!((s.w, s.h, s.frame_h, s.scale), (1920.0, 1036.0, 31.0, 1.25));
        // Plasma 5 has no scale; a missing frame is 0.
        let s = parse_report(r#"{"x":10,"y":0,"w":800,"h":600,"fw":null,"fh":null,"scale":0}"#).unwrap();
        assert_eq!((s.x, s.frame_w, s.scale), (10.0, 0.0, 0.0));
        assert!(parse_report(r#"{"x":0,"y":0,"w":0,"h":600}"#).is_none());
        assert!(parse_report("garbage").is_none());
    }
}
