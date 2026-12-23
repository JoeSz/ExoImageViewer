// A keyboard shortcut that works while another program is in front ("stand by" of the screenshots). Windows:
// RegisterHotKey. Linux: the GlobalShortcuts portal of the desktop (KDE Plasma, Hyprland, newer GNOME), where the
// desktop may ask the user first and has the last word about the keys. macOS: not offered.

// Every system uses only a part of it.
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

/// "Ctrl+Shift+F9"
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    ctrl: bool,
    alt: bool,
    shift: bool,
    /// The Windows key.
    logo: bool,
    key: Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// A to Z, 0 to 9.
    Char(char),
    /// F1 to F24.
    F(u8),
    Print,
    Pause,
    Insert,
}

impl Shortcut {
    /// None when it is no key combination. A letter or number needs Ctrl, Alt or the Windows key: every other program
    /// would lose it otherwise.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut shortcut = Shortcut { ctrl: false, alt: false, shift: false, logo: false, key: Key::Print };
        let mut parts: Vec<String> = text.split('+').map(|part| part.trim().to_lowercase()).collect();
        let key = parts.pop()?;
        for part in parts {
            match part.as_str() {
                "ctrl" | "control" | "strg" => shortcut.ctrl = true,
                "alt" => shortcut.alt = true,
                "shift" | "umschalt" => shortcut.shift = true,
                "win" | "windows" | "meta" | "super" => shortcut.logo = true,
                _ => return None,
            }
        }
        let mut chars = key.chars();
        shortcut.key = match (key.as_str(), chars.next()?, chars.as_str()) {
            ("print" | "printscreen" | "prtsc" | "prtscn" | "druck", ..) => Key::Print,
            ("pause", ..) => Key::Pause,
            ("insert" | "ins" | "einfg", ..) => Key::Insert,
            (_, c, "") if c.is_ascii_alphanumeric() => Key::Char(c.to_ascii_uppercase()),
            (_, 'f', number) => Key::F(number.parse().ok().filter(|n| (1..=24).contains(n))?),
            _ => return None,
        };
        let alone = !(shortcut.ctrl || shortcut.alt || shortcut.logo);
        (!(alone && matches!(shortcut.key, Key::Char(_)))).then_some(shortcut)
    }

    /// What was pressed in a window of this program; None while it is no complete combination. (The key PrintScreen
    /// does not arrive there: the system keeps it.)
    pub fn pressed(text: &str, [ctrl, alt, shift, logo]: [bool; 4]) -> Option<Shortcut> {
        let mut chars = text.chars();
        let key = match (chars.next()?, chars.next()) {
            // F1 to F24, Insert, Pause, PrintScreen as Slint numbers them.
            (c @ '\u{F704}'..='\u{F71B}', None) => format!("F{}", c as u32 - 0xF703),
            ('\u{F727}', None) => "Insert".into(),
            ('\u{F730}', None) => "Pause".into(),
            ('\u{F72E}' | '\u{F731}' | '\u{F738}', None) => "Print".into(),
            // Ctrl + letter arrives as a control character on some systems.
            (c @ '\u{1}'..='\u{1A}', None) if ctrl => ((c as u8 + b'a' - 1) as char).to_string(),
            (c, None) => c.to_string(),
            _ => return None,
        };
        let parts = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (logo, "Win")];
        let mut parts: Vec<&str> = parts.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
        parts.push(&key);
        Shortcut::parse(&parts.join("+"))
    }

    /// As the portal wants it: "CTRL+SHIFT+F9", names of keys as in xkbcommon.
    #[cfg(any(target_os = "linux", test))]
    fn for_portal(self) -> String {
        let key = match self.key {
            Key::Char(c) => c.to_ascii_lowercase().to_string(),
            other => other.to_string(),
        };
        self.joined(["CTRL", "ALT", "SHIFT", "LOGO"], key)
    }

    fn joined(self, names: [&str; 4], key: String) -> String {
        let pressed = [self.ctrl, self.alt, self.shift, self.logo];
        let mut parts: Vec<String> =
            names.iter().zip(pressed).filter(|(_, on)| *on).map(|(name, _)| name.to_string()).collect();
        parts.push(key);
        parts.join("+")
    }
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Key::Char(c) => write!(f, "{c}"),
            Key::F(number) => write!(f, "F{number}"),
            Key::Print => f.write_str("Print"),
            Key::Pause => f.write_str("Pause"),
            Key::Insert => f.write_str("Insert"),
        }
    }
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.joined(["Ctrl", "Alt", "Shift", "Win"], self.key.to_string()))
    }
}

/// Listens until it is dropped.
pub struct Listening {
    #[cfg(any(windows, target_os = "linux"))]
    _stop: imp::Stop,
}

/// Starts listening on a thread of its own. `ready` tells (on that thread) whether it works; on Linux only after the
/// user has answered the desktop's question. `pressed` is called for every press.
/// `what`: what the shortcut does, for the desktop's list of shortcuts.
pub fn listen(
    shortcut: Shortcut,
    what: String,
    ready: impl FnOnce(Result<(), String>) + Send + 'static,
    pressed: impl FnMut() + Send + 'static,
) -> Result<Listening, String> {
    #[cfg(any(windows, target_os = "linux"))]
    return imp::listen(shortcut, what, ready, pressed).map(|stop| Listening { _stop: stop });
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (shortcut, what, ready, pressed);
        Err("not on this system".into())
    }
}

#[cfg(windows)]
mod imp {
    use super::{Key, Shortcut};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_F1,
        VK_INSERT, VK_PAUSE, VK_SNAPSHOT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_QUIT,
    };

    /// The thread that gets the presses.
    pub struct Stop(u32);

    impl Drop for Stop {
        fn drop(&mut self) {
            // SAFETY: a message to a thread of this program; an error means it has ended already.
            unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) };
        }
    }

    pub fn listen(
        shortcut: Shortcut,
        _what: String,
        ready: impl FnOnce(Result<(), String>) + Send + 'static,
        mut pressed: impl FnMut() + Send + 'static,
    ) -> Result<Stop, String> {
        let (number, thread) = std::sync::mpsc::channel();
        let run = move || {
            let mut modifiers = MOD_NOREPEAT;
            for (on, flag) in [
                (shortcut.ctrl, MOD_CONTROL),
                (shortcut.alt, MOD_ALT),
                (shortcut.shift, MOD_SHIFT),
                (shortcut.logo, MOD_WIN),
            ] {
                if on {
                    modifiers |= flag;
                }
            }
            let key = match shortcut.key {
                Key::Char(c) => c as u32,
                Key::F(number) => u32::from(VK_F1) + u32::from(number) - 1,
                Key::Print => u32::from(VK_SNAPSHOT),
                Key::Pause => u32::from(VK_PAUSE),
                Key::Insert => u32::from(VK_INSERT),
            };
            // SAFETY: plain calls; the message structure lives as long as the loop.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                // This makes the message queue, so that the end can be told from now on.
                PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let _ = number.send(GetCurrentThreadId());
                if RegisterHotKey(std::ptr::null_mut(), 1, modifiers, key) == 0 {
                    ready(Err(std::io::Error::last_os_error().to_string()));
                    return;
                }
                ready(Ok(()));
                while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                    if message.message == WM_HOTKEY {
                        pressed();
                    }
                }
                UnregisterHotKey(std::ptr::null_mut(), 1);
            }
        };
        std::thread::Builder::new().name("shortcut".into()).spawn(run).map_err(|err| err.to_string())?;
        thread.recv().map(Stop).map_err(|err| err.to_string())
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::Shortcut;
    use std::collections::HashMap;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{ObjectPath, OwnedValue, Value};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";

    /// The connection of the listening thread: the desktop forgets the shortcut when it is closed.
    pub struct Stop(Connection);

    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = self.0.clone().close();
        }
    }

    pub fn listen(
        shortcut: Shortcut,
        what: String,
        ready: impl FnOnce(Result<(), String>) + Send + 'static,
        mut pressed: impl FnMut() + Send + 'static,
    ) -> Result<Stop, String> {
        let conn = Connection::session().map_err(|err| err.to_string())?;
        let stop = Stop(conn.clone());
        let run = move || {
            let portal = match Proxy::new(&conn, PORTAL, PATH, SHORTCUTS) {
                Ok(portal) => portal,
                Err(err) => return ready(Err(err.to_string())),
            };
            // Listening starts before binding, so no press is missed.
            let presses = portal.receive_signal("Activated").map_err(|err| err.to_string());
            match presses.and_then(|presses| bind(&conn, shortcut, &what).map(|()| presses)) {
                Ok(presses) => {
                    ready(Ok(()));
                    // (Ends when the connection is closed.)
                    presses.for_each(|_| pressed());
                }
                Err(err) => ready(Err(err)),
            }
        };
        std::thread::Builder::new().name("shortcut".into()).spawn(run).map_err(|err| err.to_string())?;
        Ok(stop)
    }

    fn bind(conn: &Connection, shortcut: Shortcut, what: &str) -> Result<(), String> {
        // Tells the portal which program this is (it needs the .desktop file of the integration). Older portals do
        // not know it: they go by how the program was started.
        let nothing: HashMap<&str, Value> = HashMap::new();
        let _ = conn.call_method(
            Some(PORTAL),
            PATH,
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &("exoimageviewer", nothing),
        );
        let answer = ask(conn, "CreateSession", |options| {
            options.insert("session_handle_token", Value::from("exoimageviewer"));
            conn.call_method(Some(PORTAL), PATH, Some(SHORTCUTS), "CreateSession", &(options,))
        })?;
        let session = answer
            .get("session_handle")
            .and_then(|value| String::try_from(value.try_clone().ok()?).ok())
            .ok_or("the desktop gave no session")?;
        let session = ObjectPath::try_from(session.as_str()).map_err(|err| err.to_string())?;
        let wanted = shortcut.for_portal();
        ask(conn, "BindShortcuts", |options| {
            let about = HashMap::from([
                ("description", Value::from(what)),
                ("preferred_trigger", Value::from(wanted.as_str())),
            ]);
            let shortcuts = vec![("screenshot", about)];
            conn.call_method(
                Some(PORTAL),
                PATH,
                Some(SHORTCUTS),
                "BindShortcuts",
                &(&session, shortcuts, "", options),
            )
        })
        .map(|_| ())
    }

    /// Calls the portal and waits for its answer.
    fn ask(
        conn: &Connection,
        method: &str,
        call: impl FnOnce(&mut HashMap<&str, Value>) -> zbus::Result<zbus::Message>,
    ) -> Result<HashMap<String, OwnedValue>, String> {
        let sender = conn.unique_name().ok_or("no bus name")?.trim_start_matches(':').replace('.', "_");
        let token = format!("exokeys_{method}");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request = Proxy::new(conn, PORTAL, path, "org.freedesktop.portal.Request")
            .map_err(|err| err.to_string())?;
        let mut answers = request.receive_signal("Response").map_err(|err| err.to_string())?;
        call(&mut HashMap::from([("handle_token", Value::from(token.as_str()))]))
            .map_err(|err| format!("{method}: {err}"))?;
        let answer = answers.next().ok_or("no answer from the desktop")?;
        let (code, results): (u32, HashMap<String, OwnedValue>) =
            answer.body().deserialize().map_err(|err| err.to_string())?;
        if code == 0 {
            Ok(results)
        } else {
            Err(format!("{method}: declined ({code})"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_combinations() {
        let text = |text: &str| Shortcut::parse(text).map(|shortcut| shortcut.to_string());
        assert_eq!(text("ctrl + shift+ f9").as_deref(), Some("Ctrl+Shift+F9"));
        assert_eq!(text("Strg+Druck").as_deref(), Some("Ctrl+Print"));
        assert_eq!(text("win+alt+p").as_deref(), Some("Alt+Win+P"));
        assert_eq!(text("Pause").as_deref(), Some("Pause"));
        for wrong in ["", "Ctrl", "Ctrl+", "p", "Shift+P", "F25", "F0", "Foo+F1", "Ctrl+Print+P", "Ctrl+é"] {
            assert_eq!(text(wrong), None, "{wrong}");
        }
        assert_eq!(Shortcut::parse("Win+Ctrl+P").unwrap().for_portal(), "CTRL+LOGO+p");
        assert_eq!(Shortcut::parse("Ctrl+Print").unwrap().for_portal(), "CTRL+Print");
    }

    /// The desktop's side of the portal: accepts the shortcut, then it is pressed twice.
    #[cfg(target_os = "linux")]
    struct Desktop(std::sync::mpsc::Sender<String>);

    #[cfg(target_os = "linux")]
    type Details = std::collections::HashMap<String, zbus::zvariant::OwnedValue>;

    #[cfg(target_os = "linux")]
    async fn answer(
        conn: &zbus::Connection,
        to: &zbus::message::Header<'_>,
        options: &Details,
        results: Details,
    ) {
        let token = String::try_from(options["handle_token"].try_clone().unwrap()).unwrap();
        let sender = to.sender().unwrap().trim_start_matches(':').replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request = "org.freedesktop.portal.Request";
        conn.emit_signal(to.sender().cloned(), path, request, "Response", &(0u32, results)).await.unwrap();
    }

    #[cfg(target_os = "linux")]
    #[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts")]
    impl Desktop {
        async fn create_session(
            &self,
            options: Details,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] conn: &zbus::Connection,
        ) {
            let handle = zbus::zvariant::Value::from("/session/1").try_to_owned().unwrap();
            answer(conn, &header, &options, Details::from([("session_handle".to_string(), handle)])).await;
        }

        async fn bind_shortcuts(
            &self,
            session: zbus::zvariant::OwnedObjectPath,
            shortcuts: Vec<(String, Details)>,
            _window: String,
            options: Details,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] conn: &zbus::Connection,
        ) {
            let trigger = String::try_from(shortcuts[0].1["preferred_trigger"].try_clone().unwrap()).unwrap();
            self.0.send(format!("{session} {} {trigger}", shortcuts[0].0)).unwrap();
            answer(conn, &header, &options, Details::new()).await;
            for time in [1u64, 2] {
                let press = (&session, "screenshot", time, Details::new());
                let shortcuts = "org.freedesktop.portal.GlobalShortcuts";
                let path = "/org/freedesktop/portal/desktop";
                conn.emit_signal(header.sender().cloned(), path, shortcuts, "Activated", &press)
                    .await
                    .unwrap();
            }
        }
    }

    /// cargo test with_a_desktop -- --ignored, inside dbus-run-session (it plays the desktop on that bus).
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn with_a_desktop() {
        let wait = std::time::Duration::from_secs(5);
        let (bound, binding) = std::sync::mpsc::channel();
        let _desktop = zbus::blocking::connection::Builder::session()
            .unwrap()
            .name("org.freedesktop.portal.Desktop")
            .unwrap()
            .serve_at("/org/freedesktop/portal/desktop", Desktop(bound))
            .unwrap()
            .build()
            .unwrap();
        let (press, presses) = std::sync::mpsc::channel();
        let (ready, answer) = std::sync::mpsc::channel();
        let shortcut = Shortcut::parse("Ctrl+Print").unwrap();
        let listening = listen(
            shortcut,
            "Save a screenshot".into(),
            move |result| ready.send(result).unwrap(),
            move || press.send(()).unwrap(),
        )
        .unwrap();
        assert_eq!(answer.recv_timeout(wait).unwrap(), Ok(()));
        assert_eq!(binding.recv_timeout(wait).unwrap(), "/session/1 screenshot CTRL+Print");
        presses.recv_timeout(wait).unwrap();
        presses.recv_timeout(wait).unwrap();
        // The thread ends with it (and drops its end of the channel).
        drop(listening);
        assert_eq!(presses.recv_timeout(wait), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }
}
