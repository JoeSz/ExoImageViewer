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

/// One shortcut the system is asked for.
pub struct Wish {
    /// Its name for the desktop: "" is "screenshot", "area" is "screenshot-area". A desktop's own settings contain it
    /// (Hyprland).
    #[cfg_attr(windows, allow(dead_code))]
    pub name: &'static str,
    pub shortcut: Shortcut,
    /// What the shortcut does, for the desktop's list of shortcuts.
    #[cfg_attr(windows, allow(dead_code))]
    pub what: String,
    /// KDE asks only once for each name of a shortcut. After "Cancel" it keeps the name without any keys, says from
    /// then on that all is well, and never asks again; other keys than the first ones are ignored, too. So the name
    /// has a number, and a higher one makes KDE ask again. (It forgets the names it is not asked for any more.) None
    /// on every other desktop: there the name stays the same.
    pub kde_round: Option<u32>,
}

/// What became of one wish.
#[derive(Debug, PartialEq, Eq)]
pub struct Given {
    /// It works: the keys as the desktop calls them, if it tells them (they may be others than the ones asked for). Or
    /// why it does not work.
    pub keys: Result<Option<String>, String>,
    /// For the next `Wish`.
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
    /// Good when at least one of them works.
    pub result: Result<(), Refused>,
    /// In the order of the wishes.
    pub given: Vec<Given>,
}

/// Starts listening on a thread of its own. `ready` tells (on that thread) what works; on Linux only after the user has
/// answered the desktop's question. `pressed` is called for every press, with the place of the wish.
pub fn listen(
    wishes: Vec<Wish>,
    ready: impl FnOnce(Answer) + Send + 'static,
    pressed: impl FnMut(usize) + Send + 'static,
) -> Result<Listening, String> {
    #[cfg(any(windows, target_os = "linux"))]
    return imp::listen(wishes, ready, pressed).map(|stop| Listening { _stop: stop });
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (wishes, ready, pressed);
        Err("not on this system".into())
    }
}

#[cfg(windows)]
mod imp {
    use super::{Answer, Given, Key, Refused, Shortcut, Wish};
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
        wishes: Vec<Wish>,
        ready: impl FnOnce(Answer) + Send + 'static,
        mut pressed: impl FnMut(usize) + Send + 'static,
    ) -> Result<Stop, String> {
        let (number, thread) = std::sync::mpsc::channel();
        let run = move || {
            // SAFETY: plain calls; the message structure lives as long as the loop.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                // This makes the message queue, so that the end can be told from now on.
                PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let _ = number.send(GetCurrentThreadId());
                let mut given = Vec::new();
                for (id, wish) in (1..).zip(&wishes) {
                    let (modifiers, key) = codes(wish.shortcut);
                    let works = RegisterHotKey(std::ptr::null_mut(), id, modifiers, key) != 0;
                    let reason = || std::io::Error::last_os_error().to_string();
                    let keys = if works { Ok(None) } else { Err(reason()) };
                    given.push(Given { keys, kde_round: wish.kde_round });
                }
                let first = given.iter().find_map(|given| given.keys.clone().err());
                if let (true, reason) = (given.iter().all(|given| given.keys.is_err()), first) {
                    let reason = reason.unwrap_or_else(|| "no keys".into());
                    return ready(Answer { result: Err(Refused::Failed(reason)), given });
                }
                ready(Answer { result: Ok(()), given });
                while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                    if message.message == WM_HOTKEY && (1..=wishes.len()).contains(&message.wParam) {
                        pressed(message.wParam - 1);
                    }
                }
                for id in 1..=wishes.len() as i32 {
                    UnregisterHotKey(std::ptr::null_mut(), id);
                }
            }
        };
        std::thread::Builder::new().name("shortcut".into()).spawn(run).map_err(|err| err.to_string())?;
        thread.recv().map(Stop).map_err(|err| err.to_string())
    }

    /// As RegisterHotKey wants it.
    fn codes(shortcut: Shortcut) -> (u32, u32) {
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
        (modifiers, key)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Answer, Given, Refused, Wish};
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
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

    /// An answer that took longer was given by a person.
    const BY_ITSELF: Duration = Duration::from_millis(700);

    pub fn listen(
        wishes: Vec<Wish>,
        ready: impl FnOnce(Answer) + Send + 'static,
        mut pressed: impl FnMut(usize) + Send + 'static,
    ) -> Result<Stop, String> {
        let conn = Connection::session().map_err(|err| err.to_string())?;
        let stop = Stop(conn.clone());
        let run = move || {
            let mut rounds: Vec<Option<u32>> = wishes.iter().map(|wish| wish.kde_round).collect();
            let refused = |err: Refused, rounds: Vec<Option<u32>>| {
                let none = |kde_round| Given { keys: Err(String::new()), kde_round };
                Answer { result: Err(err), given: rounds.into_iter().map(none).collect() }
            };
            let failed = |err: zbus::Error| Refused::Failed(err.to_string());
            let portal = match Proxy::new(&conn, PORTAL, PATH, SHORTCUTS).map_err(failed) {
                Ok(portal) => portal,
                Err(err) => return ready(refused(err, rounds)),
            };
            // Listening starts before binding, so no press is missed.
            let presses = portal.receive_signal("Activated").map_err(failed);
            match presses.and_then(|presses| Ok((bind(&conn, &wishes, &mut rounds)?, presses))) {
                Ok(((names, keys), presses)) => {
                    let given = |(keys, kde_round)| Given { keys, kde_round };
                    ready(Answer {
                        result: Ok(()),
                        given: keys.into_iter().zip(rounds).map(given).collect(),
                    });
                    // (Ends when the connection is closed.)
                    for press in presses {
                        let body = press.body();
                        type Press = (OwnedObjectPath, String, u64, HashMap<String, OwnedValue>);
                        let Ok((_, name, ..)) = body.deserialize::<Press>() else { continue };
                        if let Some(place) = names.iter().position(|known| *known == name) {
                            pressed(place);
                        }
                    }
                }
                Err(err) => ready(refused(err, rounds)),
            }
        };
        std::thread::Builder::new().name("shortcut".into()).spawn(run).map_err(|err| err.to_string())?;
        Ok(stop)
    }

    type Keys = Result<Option<String>, String>;

    /// The names, and the keys the desktop has given them (if it tells them): at least one works.
    fn bind(
        conn: &Connection,
        wishes: &[Wish],
        rounds: &mut [Option<u32>],
    ) -> Result<(Vec<String>, Vec<Keys>), Refused> {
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
        let kde = rounds.iter().any(Option::is_some);
        for turn in 0..ROUNDS {
            let name = |(wish, round): (&Wish, &Option<u32>)| {
                let name = if wish.name.is_empty() { String::new() } else { format!("-{}", wish.name) };
                let round = round.filter(|round| *round > 0).map(|round| format!("-{round}"));
                format!("screenshot{name}{}", round.unwrap_or_default())
            };
            let names: Vec<String> = wishes.iter().zip(rounds.iter()).map(name).collect();
            let session = open_session(conn, turn)?;
            let asked = Instant::now();
            let answer = bind_in(conn, &session, wishes, &names);
            if !kde {
                return answer.map(|keys| (names, keys.into_iter().map(Ok).collect()));
            }
            // Kept by KDE without keys, now or at an earlier time: these names are of no use any more. (It says
            // "Cancel" only when all of them are new.)
            let useless = |place: usize| match &answer {
                Ok(keys) => keys[place].is_none(),
                Err(err) => *err == Refused::Declined,
            };
            for (place, round) in rounds.iter_mut().enumerate() {
                if useless(place) {
                    *round = round.map(|round| round.saturating_add(1));
                }
            }
            let keys = answer?;
            if keys.iter().any(Option::is_some) {
                let keys = keys.into_iter().map(|keys| keys.map(Some).ok_or_else(String::new)).collect();
                return Ok((names, keys));
            }
            if asked.elapsed() > BY_ITSELF {
                return Err(Refused::Declined);
            }
            let portal_session = Some("org.freedesktop.portal.Session");
            let _ = conn.call_method(Some(PORTAL), &session, portal_session, "Close", &());
        }
        Err(Refused::Failed("no keys".into()))
    }

    /// (A portal takes shortcuts only once for each session.)
    fn open_session(conn: &Connection, turn: u32) -> Result<OwnedObjectPath, Refused> {
        let token = format!("exo_screenshot_{turn}");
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

    /// The keys of each one, as far as the desktop tells them.
    fn bind_in(
        conn: &Connection,
        session: &OwnedObjectPath,
        wishes: &[Wish],
        names: &[String],
    ) -> Result<Vec<Option<String>>, Refused> {
        let wanted: Vec<String> = wishes.iter().map(|wish| wish.shortcut.for_portal()).collect();
        let mut answer = ask(conn, "BindShortcuts", |options| {
            let shortcut = |((name, wish), wanted): ((&String, &Wish), &String)| {
                let about = HashMap::from([
                    ("description", Value::from(wish.what.clone())),
                    ("preferred_trigger", Value::from(wanted.clone())),
                ]);
                (name.clone(), about)
            };
            let shortcuts: Vec<_> = names.iter().zip(wishes).zip(&wanted).map(shortcut).collect();
            conn.call_method(
                Some(PORTAL),
                PATH,
                Some(SHORTCUTS),
                "BindShortcuts",
                &(session, shortcuts, "", options),
            )
        })?;
        let mut bound: HashMap<String, HashMap<String, OwnedValue>> = answer
            .remove("shortcuts")
            .and_then(|value| <Vec<(String, HashMap<String, OwnedValue>)>>::try_from(value).ok())
            .into_iter()
            .flatten()
            .collect();
        let keys = |name: &String| {
            let keys = String::try_from(bound.remove(name)?.remove("trigger_description")?).ok()?;
            (!keys.trim().is_empty()).then_some(keys)
        };
        Ok(names.iter().map(keys).collect())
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
    /// name without keys after a Cancel and says from then on that all is well. It forgets the names it is not asked
    /// for, and says "Cancel" only when it knew none of them. Every accepted shortcut is pressed twice.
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
            self.known.retain(|name, _| shortcuts.iter().any(|(asked, _)| asked == name));
            let returning = !self.known.is_empty();
            for (name, about) in &shortcuts {
                if !self.known.contains_key(name) {
                    let trigger = String::try_from(about["preferred_trigger"].try_clone().unwrap()).unwrap();
                    self.asked.send(format!("{name} {trigger}")).unwrap();
                    self.known.insert(name.clone(), self.answers.remove(0).to_string());
                }
            }
            if !returning && self.known.values().all(String::is_empty) {
                return answer(conn, &header, &options, 1, Details::new()).await;
            }
            let mut results = Details::new();
            if self.tells_keys {
                let about = |keys: &str| Details::from([("trigger_description".to_string(), owned(keys))]);
                let all: Vec<_> = self.known.iter().map(|(name, keys)| (name.clone(), about(keys))).collect();
                results.insert("shortcuts".into(), owned(all));
            }
            answer(conn, &header, &options, 0, results).await;
            let pressed = shortcuts.iter().filter(|(name, _)| !self.known[name].is_empty());
            for (name, _) in pressed.flat_map(|shortcut| [shortcut, shortcut]) {
                let press = (&session, name, 1u64, Details::new());
                let shortcuts = "org.freedesktop.portal.GlobalShortcuts";
                let path = "/org/freedesktop/portal/desktop";
                let to = header.sender().cloned();
                conn.emit_signal(to, path, shortcuts, "Activated", &press).await.unwrap();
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
        let start = |wanted: &[(&'static str, &str, Option<u32>)]| {
            let (press, presses) = channel();
            let (ready, answer) = channel();
            let wish = |&(name, keys, kde_round): &(&'static str, &str, Option<u32>)| {
                let shortcut = Shortcut::parse(keys).unwrap();
                Wish { name, shortcut, what: "Save a screenshot".into(), kde_round }
            };
            let listening = listen(
                wanted.iter().map(wish).collect(),
                move |result| ready.send(result).unwrap(),
                move |place| press.send(place).unwrap(),
            )
            .unwrap();
            (listening, answer.recv_timeout(wait).unwrap(), presses)
        };
        let one = |kde_round| start(&[("", "Ctrl+Print", kde_round)]);
        let works = |keys: Option<&str>, kde_round| Given { keys: Ok(keys.map(String::from)), kde_round };
        let not = |round| Given { keys: Err(String::new()), kde_round: Some(round) };
        let good = |given| Answer { result: Ok(()), given };

        let (conn, questions) = desktop(&["", "", "Strg+Druck", "", "F9"], true);
        let question = || questions.recv_timeout(wait).unwrap();
        // Cancel twice: asked again every time.
        let declined = |round| Answer { result: Err(Refused::Declined), given: vec![not(round)] };
        assert_eq!(one(Some(0)).1, declined(1));
        assert_eq!(question(), "screenshot CTRL+Print");
        assert_eq!(one(Some(1)).1, declined(2));
        assert_eq!(question(), "screenshot-1 CTRL+Print");
        // The settings were lost: the name without keys is passed over.
        let (listening, answer, presses) = one(Some(1));
        assert_eq!(answer, good(vec![works(Some("Strg+Druck"), Some(2))]));
        assert_eq!(question(), "screenshot-2 CTRL+Print");
        assert_eq!([presses.recv_timeout(wait), presses.recv_timeout(wait)], [Ok(0), Ok(0)]);
        // The thread ends with it (and drops its end of the channel).
        drop(listening);
        assert_eq!(presses.recv_timeout(wait), Err(RecvTimeoutError::Disconnected));
        // Known with keys: no question.
        assert_eq!(one(Some(2)).1, good(vec![works(Some("Strg+Druck"), Some(2))]));
        assert!(questions.try_recv().is_err());

        // A second one: Cancel leaves the first one as it was, and the next time it is asked for again.
        let two = |round| start(&[("", "Ctrl+Print", Some(2)), ("area", "F9", Some(round))]);
        assert_eq!(two(0).1, good(vec![works(Some("Strg+Druck"), Some(2)), not(1)]));
        assert_eq!(question(), "screenshot-area F9");
        let (_listening, answer, presses) = two(1);
        assert_eq!(answer, good(vec![works(Some("Strg+Druck"), Some(2)), works(Some("F9"), Some(1))]));
        assert_eq!(question(), "screenshot-area-1 F9");
        // Every key does its own thing.
        let order: Vec<_> = (0..4).map(|_| presses.recv_timeout(wait).unwrap()).collect();
        assert_eq!(order, [0, 0, 1, 1]);
        conn.close().unwrap();

        // A desktop that says nothing about the keys.
        let (_conn, questions) = desktop(&["Ctrl+Print"], false);
        let (_listening, answer, presses) = one(None);
        assert_eq!(answer, good(vec![works(None, None)]));
        assert_eq!(questions.recv_timeout(wait).unwrap(), "screenshot CTRL+Print");
        presses.recv_timeout(wait).unwrap();
    }
}
