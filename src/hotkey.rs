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

/// What the system is asked for.
pub struct Wish {
    pub shortcut: Shortcut,
    /// What the shortcut does, for the desktop's list of shortcuts.
    #[cfg_attr(windows, allow(dead_code))]
    pub what: String,
    /// KDE asks only once for each name of a shortcut. After "Cancel" it keeps the name without any keys, says from
    /// then on that all is well, and never asks again; other keys than the first ones are ignored, too. So the name
    /// has a number, and a higher one makes KDE ask again. None on every other desktop: there the name stays the
    /// same (Hyprland's own settings contain it).
    pub kde_round: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The user pressed "Cancel" in the desktop's question.
    #[cfg_attr(windows, allow(dead_code))]
    Declined,
    Failed(String),
}

impl From<String> for Refused {
    fn from(reason: String) -> Self {
        Refused::Failed(reason)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    /// The keys as the desktop calls them, if it tells them (they may be others than the ones asked for).
    pub result: Result<Option<String>, Refused>,
    /// For the next `Wish`.
    pub kde_round: Option<u32>,
}

/// Starts listening on a thread of its own. `ready` tells (on that thread) whether it works; on Linux only after the
/// user has answered the desktop's question. `pressed` is called for every press.
pub fn listen(
    wish: Wish,
    ready: impl FnOnce(Answer) + Send + 'static,
    pressed: impl FnMut() + Send + 'static,
) -> Result<Listening, String> {
    #[cfg(any(windows, target_os = "linux"))]
    return imp::listen(wish, ready, pressed).map(|stop| Listening { _stop: stop });
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (wish, ready, pressed);
        Err("not on this system".into())
    }
}

#[cfg(windows)]
mod imp {
    use super::{Answer, Key, Refused, Wish};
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
        Wish { shortcut, kde_round, .. }: Wish,
        ready: impl FnOnce(Answer) + Send + 'static,
        mut pressed: impl FnMut() + Send + 'static,
    ) -> Result<Stop, String> {
        let ready = move |result| ready(Answer { result, kde_round });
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
                    ready(Err(Refused::Failed(std::io::Error::last_os_error().to_string())));
                    return;
                }
                ready(Ok(None));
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
    use super::{Answer, Refused, Wish};
    use std::collections::HashMap;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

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

    /// So many names without keys are passed over in one go (more than one only when the settings were lost).
    const ROUNDS: u32 = 20;

    pub fn listen(
        wish: Wish,
        ready: impl FnOnce(Answer) + Send + 'static,
        mut pressed: impl FnMut() + Send + 'static,
    ) -> Result<Stop, String> {
        let conn = Connection::session().map_err(|err| err.to_string())?;
        let stop = Stop(conn.clone());
        let run = move || {
            let mut kde_round = wish.kde_round;
            let failed = |err: zbus::Error| Refused::Failed(err.to_string());
            let portal = match Proxy::new(&conn, PORTAL, PATH, SHORTCUTS).map_err(failed) {
                Ok(portal) => portal,
                Err(err) => return ready(Answer { result: Err(err), kde_round }),
            };
            // Listening starts before binding, so no press is missed.
            let presses = portal.receive_signal("Activated").map_err(failed);
            match presses.and_then(|presses| Ok((bind(&conn, &wish, &mut kde_round)?, presses))) {
                Ok((keys, presses)) => {
                    ready(Answer { result: Ok(keys), kde_round });
                    // (Ends when the connection is closed.)
                    presses.for_each(|_| pressed());
                }
                Err(err) => ready(Answer { result: Err(err), kde_round }),
            }
        };
        std::thread::Builder::new().name("shortcut".into()).spawn(run).map_err(|err| err.to_string())?;
        Ok(stop)
    }

    /// The keys the desktop has given the shortcut, if it tells them.
    fn bind(conn: &Connection, wish: &Wish, kde_round: &mut Option<u32>) -> Result<Option<String>, Refused> {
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
        for _ in 0..ROUNDS {
            let name = match *kde_round {
                None | Some(0) => "screenshot".to_string(),
                Some(round) => format!("screenshot-{round}"),
            };
            let session = open_session(conn, &name)?;
            let answer = bind_in(conn, &session, wish, &name);
            let Some(round) = kde_round.as_mut() else { return answer };
            match answer {
                // Kept by KDE without keys, now or at an earlier time: this name is of no use any more.
                Ok(None) => {
                    *round = round.saturating_add(1);
                    let portal_session = Some("org.freedesktop.portal.Session");
                    let _ = conn.call_method(Some(PORTAL), &session, portal_session, "Close", &());
                }
                Err(Refused::Declined) => {
                    *round = round.saturating_add(1);
                    return Err(Refused::Declined);
                }
                other => return other,
            }
        }
        Err(Refused::Failed("no keys".into()))
    }

    /// (A portal takes shortcuts only once for each session.)
    fn open_session(conn: &Connection, name: &str) -> Result<OwnedObjectPath, Refused> {
        let token = format!("exo_{}", name.replace('-', "_"));
        let answer = ask(conn, "CreateSession", |options| {
            options.insert("session_handle_token", Value::from(token.clone()));
            conn.call_method(Some(PORTAL), PATH, Some(SHORTCUTS), "CreateSession", &(options,))
        })?;
        answer
            .get("session_handle")
            .and_then(|value| String::try_from(value.try_clone().ok()?).ok())
            .and_then(|path| OwnedObjectPath::try_from(path).ok())
            .ok_or_else(|| Refused::Failed("the desktop gave no session".into()))
    }

    fn bind_in(
        conn: &Connection,
        session: &OwnedObjectPath,
        wish: &Wish,
        name: &str,
    ) -> Result<Option<String>, Refused> {
        let wanted = wish.shortcut.for_portal();
        let mut answer = ask(conn, "BindShortcuts", |options| {
            let about = HashMap::from([
                ("description", Value::from(wish.what.as_str())),
                ("preferred_trigger", Value::from(wanted.as_str())),
            ]);
            let shortcuts = vec![(name, about)];
            conn.call_method(
                Some(PORTAL),
                PATH,
                Some(SHORTCUTS),
                "BindShortcuts",
                &(session, shortcuts, "", options),
            )
        })?;
        let bound = answer
            .remove("shortcuts")
            .and_then(|value| <Vec<(String, HashMap<String, OwnedValue>)>>::try_from(value).ok());
        let keys = bound
            .into_iter()
            .flatten()
            .find(|(id, _)| id == name)
            .and_then(|(_, mut about)| String::try_from(about.remove("trigger_description")?).ok());
        Ok(keys.filter(|keys| !keys.trim().is_empty()))
    }

    /// Calls the portal and waits for its answer.
    fn ask(
        conn: &Connection,
        method: &str,
        call: impl FnOnce(&mut HashMap<&str, Value>) -> zbus::Result<zbus::Message>,
    ) -> Result<HashMap<String, OwnedValue>, Refused> {
        let sender = conn
            .unique_name()
            .ok_or_else(|| "no bus name".to_string())?
            .trim_start_matches(':')
            .replace('.', "_");
        let token = format!("exokeys_{method}");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request = Proxy::new(conn, PORTAL, path, "org.freedesktop.portal.Request")
            .map_err(|err| err.to_string())?;
        let mut answers = request.receive_signal("Response").map_err(|err| err.to_string())?;
        call(&mut HashMap::from([("handle_token", Value::from(token.as_str()))]))
            .map_err(|err| format!("{method}: {err}"))?;
        let answer = answers.next().ok_or_else(|| "no answer from the desktop".to_string())?;
        let (code, results): (u32, HashMap<String, OwnedValue>) =
            answer.body().deserialize().map_err(|err| err.to_string())?;
        match code {
            0 => Ok(results),
            1 => Err(Refused::Declined),
            _ => Err(Refused::Failed(format!("{method}: {code}"))),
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

    /// The desktop's side of the portal, like KDE's: it asks once for each name (`answers`: "" is Cancel), keeps the
    /// name without keys after a Cancel and says from then on that all is well. An accepted shortcut is pressed twice.
    #[cfg(target_os = "linux")]
    struct Desktop {
        asked: std::sync::mpsc::Sender<String>,
        answers: Vec<&'static str>,
        known: std::collections::HashMap<String, String>,
        sessions: usize,
        /// Other desktops tell nothing about the keys.
        tells_keys: bool,
    }

    #[cfg(target_os = "linux")]
    type Details = std::collections::HashMap<String, zbus::zvariant::OwnedValue>;

    #[cfg(target_os = "linux")]
    fn owned<'a>(value: impl Into<zbus::zvariant::Value<'a>>) -> zbus::zvariant::OwnedValue {
        value.into().try_to_owned().unwrap()
    }

    #[cfg(target_os = "linux")]
    async fn answer(
        conn: &zbus::Connection,
        to: &zbus::message::Header<'_>,
        options: &Details,
        code: u32,
        results: Details,
    ) {
        let token = String::try_from(options["handle_token"].try_clone().unwrap()).unwrap();
        let sender = to.sender().unwrap().trim_start_matches(':').replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request = "org.freedesktop.portal.Request";
        conn.emit_signal(to.sender().cloned(), path, request, "Response", &(code, results)).await.unwrap();
    }

    #[cfg(target_os = "linux")]
    #[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts")]
    impl Desktop {
        async fn create_session(
            &mut self,
            options: Details,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] conn: &zbus::Connection,
        ) {
            self.sessions += 1;
            let handle = owned(format!("/session/{}", self.sessions));
            let results = Details::from([("session_handle".to_string(), handle)]);
            answer(conn, &header, &options, 0, results).await;
        }

        async fn bind_shortcuts(
            &mut self,
            session: zbus::zvariant::OwnedObjectPath,
            shortcuts: Vec<(String, Details)>,
            _window: String,
            options: Details,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] conn: &zbus::Connection,
        ) {
            let name = shortcuts[0].0.clone();
            let trigger = String::try_from(shortcuts[0].1["preferred_trigger"].try_clone().unwrap()).unwrap();
            let returning = self.known.contains_key(&name);
            if !returning {
                self.asked.send(format!("{name} {trigger}")).unwrap();
                self.known.insert(name.clone(), self.answers.remove(0).to_string());
            }
            let keys = self.known[&name].clone();
            if !returning && keys.is_empty() {
                return answer(conn, &header, &options, 1, Details::new()).await;
            }
            let mut results = Details::new();
            if self.tells_keys {
                let about = Details::from([("trigger_description".to_string(), owned(keys.as_str()))]);
                results.insert("shortcuts".into(), owned(vec![(name.clone(), about)]));
            }
            answer(conn, &header, &options, 0, results).await;
            for time in [1u64, 2] {
                let press = (&session, &name, time, Details::new());
                let shortcuts = "org.freedesktop.portal.GlobalShortcuts";
                let path = "/org/freedesktop/portal/desktop";
                if !keys.is_empty() {
                    let to = header.sender().cloned();
                    conn.emit_signal(to, path, shortcuts, "Activated", &press).await.unwrap();
                }
            }
        }
    }

    /// cargo test with_a_desktop -- --ignored, inside dbus-run-session (it plays the desktop on that bus).
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn with_a_desktop() {
        use std::sync::mpsc::{channel, RecvTimeoutError};
        let wait = std::time::Duration::from_secs(5);
        let desktop = |answers: &[&'static str], tells_keys| {
            let (asked, questions) = channel();
            let desktop = Desktop {
                asked,
                answers: answers.to_vec(),
                known: Default::default(),
                sessions: 0,
                tells_keys,
            };
            let conn = zbus::blocking::connection::Builder::session()
                .unwrap()
                .name("org.freedesktop.portal.Desktop")
                .unwrap()
                .serve_at("/org/freedesktop/portal/desktop", desktop)
                .unwrap()
                .build()
                .unwrap();
            (conn, questions)
        };
        let start = |kde_round| {
            let (press, presses) = channel();
            let (ready, answer) = channel();
            let shortcut = Shortcut::parse("Ctrl+Print").unwrap();
            let listening = listen(
                Wish { shortcut, what: "Save a screenshot".into(), kde_round },
                move |result| ready.send(result).unwrap(),
                move || press.send(()).unwrap(),
            )
            .unwrap();
            (listening, answer.recv_timeout(wait).unwrap(), presses)
        };
        let works = |keys: Option<&str>, kde_round| Answer { result: Ok(keys.map(String::from)), kde_round };

        let (conn, questions) = desktop(&["", "", "Strg+Druck"], true);
        // Cancel twice: asked again every time.
        let declined = |round| Answer { result: Err(Refused::Declined), kde_round: Some(round) };
        assert_eq!(start(Some(0)).1, declined(1));
        assert_eq!(questions.recv_timeout(wait).unwrap(), "screenshot CTRL+Print");
        // As version 0.5.0 left it: the number is not known, the name without keys is passed over.
        assert_eq!(start(Some(0)).1, declined(2));
        assert_eq!(questions.recv_timeout(wait).unwrap(), "screenshot-1 CTRL+Print");
        let (listening, answer, presses) = start(Some(2));
        assert_eq!(answer, works(Some("Strg+Druck"), Some(2)));
        assert_eq!(questions.recv_timeout(wait).unwrap(), "screenshot-2 CTRL+Print");
        presses.recv_timeout(wait).unwrap();
        presses.recv_timeout(wait).unwrap();
        // The thread ends with it (and drops its end of the channel).
        drop(listening);
        assert_eq!(presses.recv_timeout(wait), Err(RecvTimeoutError::Disconnected));
        // Known with keys: no question.
        assert_eq!(start(Some(2)).1, works(Some("Strg+Druck"), Some(2)));
        assert!(questions.try_recv().is_err());
        conn.close().unwrap();

        // A desktop that says nothing about the keys.
        let (_conn, questions) = desktop(&["Ctrl+Print"], false);
        let (_listening, answer, presses) = start(None);
        assert_eq!(answer, works(None, None));
        assert_eq!(questions.recv_timeout(wait).unwrap(), "screenshot CTRL+Print");
        presses.recv_timeout(wait).unwrap();
    }
}
