// Where the window may go: the free part of the screen (without taskbar / panels) and the size of the window
// frame, asked from the system instead of measured by maximising the window.
// - KDE Plasma (KWin, Wayland and X11): a small KWin script, loaded over D-Bus, reports the area of the screen the
//   new window will open on. A second script sizes and centres the window, because on Wayland a program cannot
//   place its own window (only the compositor can).
// - Windows: the work area of the monitor of the window (at the start: under the mouse), from the Windows API; the program places the window.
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
    /// Top left corner of the whole screen, with panels.
    pub corner: (f64, f64),
}

impl Screen {
    /// X11: KWin counts in pixels of the screen there, the toolkit in its own, larger ones. The corner of a screen is
    /// the same for both.
    pub fn in_logical(self, scale: f64) -> Screen {
        let (left, top) = self.corner;
        Screen {
            x: left + (self.x - left) / scale,
            y: top + (self.y - top) / scale,
            w: self.w / scale,
            h: self.h / scale,
            frame_w: self.frame_w / scale,
            frame_h: self.frame_h / scale,
            scale,
            corner: self.corner,
        }
    }
}

/// The screen the main window is on; before there is one, the screen a new window opens on (KDE: the active screen; Windows: the one the main window is on, before there is
/// one that under the mouse).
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

/// The colour profile of the monitor with the main window; None: it has none, or the system turns the colours itself (Wayland).
/// Reads a small file: not more often than needed.
pub fn profile() -> Option<crate::colour::Profile> {
    let icc = imp::profile()?;
    // (One that means sRGB is as good as none.)
    crate::colour::own(icc, true)
}

/// What the size of the main window follows from (logical pixels): the image, the parts of the window around it, and
/// the least size of the area for the image.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
pub struct Fit {
    pub img: (f64, f64),
    pub chrome: (f64, f64),
    pub min: (f64, f64),
}

/// KDE: KWin gives the main window the size for the image (the frame is added and the result kept inside the free
/// area of the monitor the window is on) and centres it there, in one step. A window that has this size already stays
/// where it is, except with `force`. Runs in the background; `done` (on a worker thread) gets that monitor, or None if
/// KWin did not confirm. False where KWin is not available: the caller sets the size itself.
pub fn place(fit: &Fit, force: bool, done: Box<dyn FnOnce(Option<Screen>) + Send>) -> bool {
    imp::place(fit, force, done)
}

/// KDE: KWin moves the window of this program that opens now (or the file dialog of the desktop) over the middle of the
/// main window; in the background. False where KWin is not available.
pub fn centre_newest() -> bool {
    imp::centre_newest()
}

#[cfg(windows)]
pub fn main_window_number() -> Option<std::num::NonZeroIsize> {
    imp::main_window().and_then(|window| std::num::NonZeroIsize::new(window as isize))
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
        corner: (number("left").unwrap_or(0.0), number("top").unwrap_or(0.0)),
    };
    (screen.w > 0.0 && screen.h > 0.0).then_some(screen)
}

/// The main window in front of all others, where the system has to be asked for it (KDE, Windows).
pub fn to_the_front() {
    imp::to_the_front();
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{parse_report, Screen};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    /// X11: programs for colour management leave the profile of the first monitor at the root window. With Wayland every
    /// window counts as sRGB, and the compositor does the rest.
    pub fn profile() -> Option<Vec<u8>> {
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
        if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_none() {
            return None;
        }
        thread_local! {
            static SERVER: Option<(x11rb::rust_connection::RustConnection, usize)> = x11rb::connect(None).ok();
        }
        SERVER.with(|server| {
            let (server, screen) = server.as_ref()?;
            let root = x11rb::connection::Connection::setup(server).roots.get(*screen)?.root;
            let name = server.intern_atom(true, b"_ICC_PROFILE").ok()?.reply().ok()?.atom;
            let wanted = server.get_property(false, root, name, AtomEnum::ANY, 0, 4 << 20).ok()?;
            Some(wanted.reply().ok()?.value).filter(|icc| !icc.is_empty())
        })
    }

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

    /// Under Wayland a program cannot put itself in front; KWin does it.
    pub fn to_the_front() {
        let script = format!(
            r#"for (const w of {WINDOWS}) {{
    if (w.pid === {} && w.normalWindow && w.caption.indexOf("ExoImageViewer") >= 0) {{
        w.minimized = false;
        if (workspace.windowList) workspace.activeWindow = w; else workspace.activeClient = w;
        break;
    }}
}}
"#,
            std::process::id()
        );
        std::thread::spawn(move || link().and_then(|link| run_script(link, &script)));
    }

    pub fn query() -> Option<Screen> {
        let link = link()?;
        // Old reports (a timed-out earlier query) must not be taken for this one.
        let replies = link.replies.lock().ok()?;
        while replies.try_recv().is_ok() {}
        let script = format!(
            r#"(function () {{ try {{
    let own = null;
    for (const w of {WINDOWS}) {{
        if (w.pid === {pid} && w.normalWindow && w.caption.indexOf("ExoImageViewer") >= 0) own = w;
    }}
    const out = own && own.output ? own.output : workspace.activeScreen;
    const area = own ? workspace.clientArea(KWin.PlacementArea, own)
        : workspace.clientArea(KWin.PlacementArea, out, workspace.currentDesktop);
    const whole = (out && out.geometry) || {{ x: 0, y: 0 }};
    let fw = 0, fh = 0;
    for (const w of {WINDOWS}) {{
        if (!w.normalWindow || w.noBorder || w.fullScreen || !w.clientGeometry) continue;
        const dw = w.frameGeometry.width - w.clientGeometry.width;
        const dh = w.frameGeometry.height - w.clientGeometry.height;
        if (isFinite(dw) && isFinite(dh)) {{ fw = Math.max(fw, dw); fh = Math.max(fh, dh); }}
    }}
    const scale = (out && (out.devicePixelRatio || out.scale)) || 0;
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report",
        JSON.stringify({{ x: area.x, y: area.y, w: area.width, h: area.height, fw: fw, fh: fh, scale: scale,
            left: whole.x, top: whole.y }}));
}} catch (e) {{
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", JSON.stringify({{ error: String(e) }}));
}} }})();
"#,
            pid = std::process::id(),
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

    /// KWin works the size out itself, for the monitor the window is on now.
    pub fn place(fit: &super::Fit, force: bool, done: Box<dyn FnOnce(Option<Screen>) + Send>) -> bool {
        let Some(link) = link() else { return false };
        let script = format!(
            r#"(function () {{ try {{
    for (const w of {WINDOWS}) {{
        // The main window: this program's, normal, with "ExoImageViewer" in its title (not the settings / colour
        // windows). Not the full title: Wayland may not have passed a new title on yet.
        if (w.pid !== {pid} || !w.normalWindow || w.fullScreen || w.caption.indexOf("ExoImageViewer") < 0) continue;
        const area = workspace.clientArea(KWin.PlacementArea, w);
        const now = w.frameGeometry;
        const fw = now.width - w.clientGeometry.width;
        const fh = now.height - w.clientGeometry.height;
        const part = Math.min(1, Math.max(1, area.width - fw - {chrome_w}) / {img_w},
            Math.max(1, area.height - fh - {chrome_h}) / {img_h});
        const width = Math.round(Math.min(Math.max({img_w} * part, {min_w}) + {chrome_w} + fw, area.width));
        const height = Math.round(Math.min(Math.max({img_h} * part, {min_h}) + {chrome_h} + fh, area.height));
        // A maximised window stays as it is; one that has its size already stays where the user put it.
        const same = Math.abs(now.width - width) <= 1 && Math.abs(now.height - height) <= 1;
        if (w.maximizeMode !== 3 && ({force} || !same)) {{
            w.frameGeometry = {{
                x: Math.round(area.x + (area.width - width) / 2),
                y: Math.round(area.y + (area.height - height) / 2),
                width: width,
                height: height
            }};
        }}
        callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "placed" + JSON.stringify(
            {{ x: area.x, y: area.y, w: area.width, h: area.height, fw: fw, fh: fh }}));
        return;
    }}
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "no window");
}} catch (e) {{
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "error: " + String(e));
}} }})();
"#,
            img_w = fit.img.0,
            img_h = fit.img.1,
            chrome_w = fit.chrome.0,
            chrome_h = fit.chrome.1,
            min_w = fit.min.0,
            min_h = fit.min.1,
            pid = std::process::id(),
            unique = link.unique,
        );
        debug(&format!("place {:?}", fit));
        run_and_expect(
            link,
            script,
            "placed",
            Box::new(|answer| done(answer.and_then(|a| parse_report(&a)))),
        );
        true
    }

    /// The window opened last (a dialog of this program, or the desktop's file dialog) over the middle of the main one.
    /// Each is moved once: after that the user may put it anywhere.
    pub fn centre_newest() -> bool {
        static MOVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let Some(link) = link() else { return false };
        std::thread::spawn(move || {
            // The window may not have reached KWin yet.
            for wait in [60, 150, 300, 600] {
                std::thread::sleep(Duration::from_millis(wait));
                let known = MOVED.lock().map(|ids| ids.clone()).unwrap_or_default();
                let script = format!(
                    r#"(function () {{ try {{
    const known = {known};
    let main = null, newest = null;
    for (const w of {WINDOWS}) {{
        if (w.fullScreen || w.popupWindow || w.tooltip) continue;
        const own = w.pid === {pid};
        if (own && w.caption.indexOf("ExoImageViewer") >= 0) main = w;
        else if ((own || (w.active && String(w.resourceClass).indexOf("portal") >= 0))
            && known.indexOf(String(w.internalId)) < 0) newest = w;
    }}
    if (!main || !newest) {{
        callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "nothing new");
        return;
    }}
    const m = main.frameGeometry, n = newest.frameGeometry;
    const area = workspace.clientArea(KWin.PlacementArea, main);
    const at = (from, room, start, side, size) =>
        Math.round(Math.max(start, Math.min(from + (room - size) / 2, start + side - size)));
    newest.frameGeometry = {{ x: at(m.x, m.width, area.x, area.width, n.width),
        y: at(m.y, m.height, area.y, area.height, n.height), width: n.width, height: n.height }};
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "centred" + newest.internalId);
}} catch (e) {{
    callDBus("{unique}", "{REPLY_PATH}", "{REPLY_INTERFACE}", "Report", "error: " + String(e));
}} }})();
"#,
                    known = serde_json::to_string(&known).unwrap_or_else(|_| "[]".into()),
                    pid = std::process::id(),
                    unique = link.unique,
                );
                if let Some(id) = answer_of(link, script, "centred") {
                    if let Ok(mut ids) = MOVED.lock() {
                        ids.push(id);
                    }
                    return;
                }
            }
        });
        true
    }

    /// Runs the script and waits for its answer in the background. `done` gets what follows the expected word, or None.
    fn run_and_expect(
        link: &'static Link,
        script: String,
        expected: &'static str,
        done: Box<dyn FnOnce(Option<String>) + Send>,
    ) {
        std::thread::spawn(move || done(answer_of(link, script, expected)));
    }

    fn answer_of(link: &'static Link, script: String, expected: &str) -> Option<String> {
        let replies = link.replies.lock().ok()?;
        while replies.try_recv().is_ok() {}
        std::thread::spawn(move || run_script(link, &script));
        let answer = replies.recv_timeout(Duration::from_millis(600));
        debug(&format!("{expected}: {answer:?}"));
        answer.ok()?.strip_prefix(expected).map(str::to_string)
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
        let done = |answer: Option<String>| {
            if answer.is_none() {
                on_fail();
            }
        };
        run_and_expect(link, script, "restored", Box::new(done));
        true
    }
}

#[cfg(windows)]
mod imp {
    use super::Screen;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetClientRect, GetCursorPos, GetWindowRect, GetWindowTextW, IsWindowVisible,
        WS_OVERLAPPEDWINDOW,
    };

    /// The one that is chosen for this monitor in the colour management of Windows.
    pub fn profile() -> Option<Vec<u8>> {
        use windows_sys::Win32::Graphics::Gdi::{CreateDCW, DeleteDC, MONITORINFOEXW};
        use windows_sys::Win32::UI::ColorSystem::GetICMProfileW;
        // SAFETY: plain Win32 calls with stack-allocated, correctly sized out-structures.
        let name = unsafe {
            let monitor = MonitorFromWindow(main_window()?, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFOEXW = std::mem::zeroed();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, (&raw mut info).cast()) == 0 {
                return None;
            }
            let device = info.szDevice.as_ptr();
            let dc = CreateDCW(device, device, std::ptr::null(), std::ptr::null());
            if dc.is_null() {
                return None;
            }
            let mut name = [0u16; 1024];
            let mut length = name.len() as u32;
            let found = GetICMProfileW(dc, &mut length, name.as_mut_ptr()) != 0;
            DeleteDC(dc);
            if !found {
                return None;
            }
            let end = name.iter().position(|c| *c == 0)?;
            String::from_utf16(&name[..end]).ok()?
        };
        std::fs::read(name).ok()
    }

    pub fn query() -> Option<Screen> {
        // SAFETY: plain Win32 calls with stack-allocated, correctly sized out-structures.
        unsafe {
            // The monitor the window is on; before there is one, that of the mouse.
            let monitor = match main_window() {
                Some(window) => MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                None => {
                    let mut cursor = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut cursor);
                    MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY)
                }
            };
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
                corner: (f64::from(info.rcMonitor.left) / scale, f64::from(info.rcMonitor.top) / scale),
            })
        }
    }

    /// Looks at the windows of the calling thread until it finds the main window.
    unsafe extern "system" fn find_main(window: HWND, found: LPARAM) -> BOOL {
        let mut title = [0u16; 512];
        // SAFETY: `found` points to the variable in main_window(), which waits for this call; the buffer has the size given.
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

    pub fn to_the_front() {
        if let Some(window) = main_window() {
            // SAFETY: a plain call with a window of this program.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(window) };
        }
    }

    pub fn main_window() -> Option<HWND> {
        let mut window: HWND = std::ptr::null_mut();
        // SAFETY: `window` lives until the call has come back.
        unsafe {
            EnumThreadWindows(GetCurrentThreadId(), Some(find_main), &mut window as *mut HWND as LPARAM);
        }
        (!window.is_null()).then_some(window)
    }

    pub fn real_frame() -> Option<(f64, f64)> {
        let window = main_window()?;
        // SAFETY: plain Win32 calls with stack-allocated out-structures.
        unsafe {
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

    pub fn place(_fit: &super::Fit, _force: bool, _done: Box<dyn FnOnce(Option<Screen>) + Send>) -> bool {
        false // Windows lets the program place its window itself.
    }

    pub fn centre_newest() -> bool {
        false
    }

    pub fn restore(_on_fail: Box<dyn FnOnce() + Send>) -> bool {
        false // and bring it back itself.
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::Screen;
    pub fn to_the_front() {}

    pub fn profile() -> Option<Vec<u8>> {
        None
    }
    pub fn query() -> Option<Screen> {
        None
    }
    pub fn place(_fit: &super::Fit, _force: bool, _done: Box<dyn FnOnce(Option<Screen>) + Send>) -> bool {
        false
    }
    pub fn centre_newest() -> bool {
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

    #[test]
    fn x11_screen_in_logical_pixels() {
        // The right one of two monitors, 1280x900 at 1600, with a panel of 30 pixels at the top.
        let s = parse_report(
            r#"{"x":1600,"y":30,"w":1280,"h":870,"fw":3,"fh":30,"scale":1,"left":1600,"top":0}"#,
        )
        .unwrap()
        .in_logical(1.5);
        assert_eq!((s.x, s.y, s.h, s.frame_h, s.scale), (1600.0, 20.0, 580.0, 20.0, 1.5));
    }
}
