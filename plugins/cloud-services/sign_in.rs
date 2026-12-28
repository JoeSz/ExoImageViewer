// "Continue with ChatGPT": the user signs in in the own browser, at OpenAI, and allows this program to use the ChatGPT plan. This is
// the way that OpenAI offers to open source programs (https://developers.openai.com/siwc/token-sharing-open-source): OAuth with
// PKCE, without a secret in the program. The password is never seen here. What comes back (the "session") lies only in the store
// of the system; it never stands in a file, a log or an error text.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::keys::Keeps;
use crate::net::{agent, Place};

/// The address in the list of servers; it tells the plan from the one with a key.
pub const PLAN_ADDRESS: &str = "https://api.openai.com/v1/responses";
/// The answer when the user has stopped it.
pub const STOPPED: &str = "stopped";

/// Only for the very first time; the answer brings the number that is meant for this user.
const FIRST_TIME: &str = "dynamic_agent_client";
const PROGRAM: &str = "ExoImageViewer";
const RESOURCE: &str = "https://api.openai.com/v1";
/// Without this one the plan cannot be used.
const PLAN_ALLOWED: &str = "chatgpt.tokens.use.direct";
/// (No name and no e-mail address: they are not needed.)
const ALLOW: &str = "openid offline_access resource.invoke chatgpt.tokens.use.direct";
const CALLBACK: &str = "/auth/callback";

/// How long the page in the browser may stay open.
const PATIENCE: Duration = Duration::from_secs(600);
const CONNECT: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(30);
/// It is made new so long before its end, in seconds.
const EARLY: u64 = 180;

/// The addresses of OpenAI. (The tests have others.)
pub struct Places {
    allow: String,
    tokens: String,
    /// It says where a sign-in is taken back.
    about: String,
}

impl Places {
    pub fn usual() -> Places {
        Places {
            allow: "https://auth.openai.com/api/accounts/authorize".into(),
            tokens: "https://auth.openai.com/api/accounts/oauth/token".into(),
            about: "https://auth.openai.com/.well-known/openid-configuration".into(),
        }
    }
}

/// What the page in the browser says at the end, in the language of the user.
pub struct Words<'a> {
    pub done: &'a str,
    pub failed: &'a str,
}

/// What is kept. (No `Debug`: it must never be printed.)
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Session {
    /// This computer: a number that was drawn once.
    host: String,
    /// The number of this program for this user.
    client: String,
    access: String,
    /// The last second in which `access` is good.
    until: u64,
    /// With this one a new `access` comes. Each is good only once.
    refresh: String,
    /// The plan may be used.
    plan: bool,
}

fn kept(store: &dyn Keeps) -> Result<Session, String> {
    let text = store.get()?.unwrap_or_default();
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

fn keep(store: &dyn Keeps, session: &Session) -> Result<(), String> {
    store.set(&serde_json::to_string(session).map_err(|_| "no store: json")?)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "no random numbers")?;
    Ok(bytes)
}

fn secret() -> Result<String, String> {
    Ok(BASE64_URL_SAFE_NO_PAD.encode(random::<32>()?))
}

/// "urn:uuid:…", drawn by chance.
fn new_host() -> Result<String, String> {
    let mut bytes = random::<16>()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let parts = [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]];
    Ok(format!("urn:uuid:{}", parts.join("-")))
}

/// For an address or a form.
fn encoded(text: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
    text.bytes()
        .map(|byte| if plain(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") })
        .collect()
}

fn decoded(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, more @ ..] = rest {
        rest = more;
        let hex = more.get(..2).and_then(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok());
        match (first, hex) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                rest = &more[2..];
            }
            (b'+', _) => bytes.push(b' '),
            (other, _) => bytes.push(*other),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn form(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(name, value)| format!("{name}={}", encoded(value))).collect::<Vec<_>>().join("&")
}

/// The value of one field of "a=1&b=2".
fn field(query: &str, name: &str) -> Option<String> {
    let found = query.split('&').filter_map(|part| part.split_once('=')).find(|(of, _)| *of == name);
    found.map(|(_, value)| decoded(value)).filter(|value| !value.is_empty())
}

/// Opens the page of OpenAI with `open` and waits until the user has signed in there. True: the plan may be used.
pub fn sign_in(
    places: &Places,
    store: &dyn Keeps,
    words: &Words,
    open: &dyn Fn(&str),
    stopped: &dyn Fn() -> bool,
) -> Result<bool, String> {
    let mut session = kept(store)?;
    if session.host.is_empty() {
        session.host = new_host()?;
    }
    // Before anything else: without a store the user would sign in for nothing.
    keep(store, &session)?;
    let first_time = session.client.is_empty();

    // (The page of OpenAI sends the browser back to this address; only this computer reaches it.)
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    listener.set_nonblocking(true).map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    let back = format!("http://127.0.0.1:{port}{CALLBACK}");
    let (state, nonce, verifier) = (secret()?, secret()?, secret()?);
    let sum = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(sum);
    let mut asked = vec![
        ("response_type", "code"),
        ("client_id", if first_time { FIRST_TIME } else { &session.client }),
        ("ext_agent_host_id", &session.host),
        ("redirect_uri", &back),
        ("scope", ALLOW),
        ("resource", RESOURCE),
        ("state", &state),
        ("nonce", &nonce),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ];
    if first_time {
        asked.push(("agent_name_hint", PROGRAM));
    }
    open(&format!("{}?{}", places.allow, form(&asked)));

    let begun = Instant::now();
    loop {
        if stopped() {
            return Err(STOPPED.into());
        }
        if begun.elapsed() > PATIENCE {
            return Err("chatgpt: too-late".into());
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(query) = asked_for(&mut stream) else {
            answer(&mut stream, "404 Not Found", "");
            continue;
        };
        // (Somebody else than the page of OpenAI: it is still waited for that one.)
        if field(&query, "state").as_deref() != Some(&state) {
            answer(&mut stream, "400 Bad Request", "");
            continue;
        }
        let result = come_back(places, session.clone(), &query, &back, &verifier, &nonce);
        let result = result.and_then(|new| keep(store, &new).map(|()| new.plan));
        if result.is_err() && !first_time {
            // Perhaps another user signs in now: the next time begins anew.
            session.client.clear();
            let _ = keep(store, &session);
        }
        answer(&mut stream, "200 OK", if result.is_ok() { words.done } else { words.failed });
        return result;
    }
}

/// The page of OpenAI has sent the browser back.
fn come_back(
    places: &Places,
    mut session: Session,
    query: &str,
    back: &str,
    verifier: &str,
    nonce: &str,
) -> Result<Session, String> {
    if let Some(error) = field(query, "error") {
        let known = if error == "access_denied" { "refused" } else { "failed" };
        return Err(format!("chatgpt: {known}"));
    }
    if let Some(client) = field(query, "client_id").filter(|client| client != FIRST_TIME) {
        session.client = client;
    }
    let code = field(query, "code").ok_or("chatgpt: failed")?;
    if session.client.is_empty() {
        return Err("chatgpt: failed".into());
    }
    let tokens = tokens(
        places,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", verifier),
            ("redirect_uri", back),
            ("resource", RESOURCE),
            ("client_id", &session.client),
        ],
    )?;
    // (It came directly from OpenAI, encrypted. This only sees whether it belongs to this attempt.)
    if tokens["id_token"].as_str().is_some_and(|token| nonce_in(token).is_some_and(|of| of != nonce)) {
        return Err("chatgpt: failed".into());
    }
    take(&mut session, &tokens)?;
    Ok(session)
}

fn nonce_in(token: &str) -> Option<String> {
    let said = BASE64_URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?;
    let said: Value = serde_json::from_slice(&said).ok()?;
    said["nonce"].as_str().map(str::to_string)
}

fn take(session: &mut Session, tokens: &Value) -> Result<(), String> {
    session.access = tokens["access_token"].as_str().ok_or("chatgpt: failed")?.to_string();
    session.until = now() + tokens["expires_in"].as_u64().unwrap_or(3600);
    if let Some(refresh) = tokens["refresh_token"].as_str() {
        session.refresh = refresh.to_string();
    }
    if let Some(allowed) = tokens["scope"].as_str() {
        session.plan = allowed.split_whitespace().any(|one| one == PLAN_ALLOWED);
    }
    Ok(())
}

/// Asks for new tokens. The reasons name only what is wrong, never what was sent.
fn tokens(places: &Places, fields: &[(&str, &str)]) -> Result<Value, String> {
    let request = agent(Place::Internet, CONNECT, ANSWER).post(&places.tokens);
    let request = request.header("Content-Type", "application/x-www-form-urlencoded");
    let answer = request.send(form(fields)).map_err(|err| format!("no answer: {err}"))?;
    let status = answer.status();
    let text = answer.into_body().read_to_string().map_err(|err| format!("no answer: {err}"))?;
    let said: Value = serde_json::from_str(&text).unwrap_or_default();
    if status.is_success() {
        return Ok(said);
    }
    let code = said["error"].as_str().or(said["error"]["code"].as_str()).unwrap_or_default();
    let over = ["invalid_grant", "invalid_refresh_token", "token_expired", "invalid_client"];
    if over.contains(&code) || code.starts_with("refresh_token_") {
        return Err(SIGNED_OUT.into());
    }
    Err(format!("no answer: HTTP {}", status.as_u16()))
}

const SIGNED_OUT: &str = "chatgpt: signed-out";

/// What a request needs; None: nobody is signed in.
pub fn token(places: &Places, store: &dyn Keeps) -> Result<Option<String>, String> {
    let mut session = kept(store)?;
    if session.refresh.is_empty() && session.access.is_empty() {
        return Ok(None);
    }
    if !session.plan {
        return Err("chatgpt: no-plan".into());
    }
    if session.until > now() + EARLY {
        return Ok(Some(session.access));
    }
    // Only one at a time, also of two windows: with a token that was used twice the user would be signed out.
    let _alone = alone();
    session = kept(store)?;
    if session.until > now() + EARLY {
        return Ok(Some(session.access));
    }
    let new = tokens(
        places,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &session.client),
            ("refresh_token", &session.refresh),
            ("resource", RESOURCE),
        ],
    );
    match new {
        Ok(new) => {
            take(&mut session, &new)?;
            keep(store, &session)?;
            Ok(Some(session.access))
        }
        Err(why) => {
            if why == SIGNED_OUT {
                (session.access, session.refresh, session.until) = Default::default();
                keep(store, &session)?;
            }
            Err(why)
        }
    }
}

/// Held by one program at a time, until it is dropped. (An empty file of this user; without it, it goes on alone.)
fn alone() -> Option<std::fs::File> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
    let file = std::fs::File::create(folder.join("exoimageviewer-chatgpt.lock")).ok()?;
    file.lock().ok()?;
    Some(file)
}

/// Takes the sign-in back, at OpenAI and here. False: OpenAI has not confirmed it; here it is gone in any case.
pub fn sign_out(places: &Places, store: &dyn Keeps) -> Result<bool, String> {
    let session = kept(store)?;
    let confirmed = session.refresh.is_empty() || take_back(places, &session);
    // The number of this computer stays.
    keep(store, &Session { host: session.host, ..Session::default() })?;
    Ok(confirmed)
}

fn take_back(places: &Places, session: &Session) -> bool {
    let ask = || -> Option<String> {
        let about = agent(Place::Internet, CONNECT, ANSWER).get(&places.about).call().ok()?;
        let about: Value = serde_json::from_str(&about.into_body().read_to_string().ok()?).ok()?;
        about["revocation_endpoint"].as_str().map(str::to_string)
    };
    // (Never to another place than the one that has given it.)
    let home = |address: &str| address.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    let Some(address) = ask().filter(|address| home(address) == home(&places.about)) else { return false };
    let fields = [
        ("token", session.refresh.as_str()),
        ("token_type_hint", "refresh_token"),
        ("client_id", session.client.as_str()),
    ];
    (0..2).any(|_| {
        let request = agent(Place::Internet, CONNECT, ANSWER).post(&address);
        let request = request.header("Content-Type", "application/x-www-form-urlencoded");
        request.send(form(&fields)).is_ok_and(|answer| answer.status().is_success())
    })
}

/// What stands after the "?" if the browser asks for the page of the callback.
fn asked_for(stream: &mut TcpStream) -> Option<String> {
    // (A browser may open a line without saying anything.)
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
    let (mut head, mut block) = (Vec::new(), [0; 4096]);
    while !head.windows(4).any(|four| four == b"\r\n\r\n") {
        let count = stream.read(&mut block).ok().filter(|count| *count > 0)?;
        head.extend_from_slice(&block[..count]);
        if head.len() > 64 << 10 {
            return None;
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut words = head.lines().next()?.split(' ');
    let (method, address) = (words.next()?, words.next()?);
    let (path, query) = address.split_once('?')?;
    (method == "GET" && path == CALLBACK).then(|| query.to_string())
}

fn answer(stream: &mut TcpStream, status: &str, text: &str) {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let page = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{PROGRAM}</title></head>\
         <body style=\"font: 18px sans-serif; margin: 15vh auto; max-width: 32em; padding: 0 1em\"><h1>{PROGRAM}</h1><p>{text}</p></body></html>"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        page.len()
    );
    let _ = stream.write_all((head + &page).as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Memory(RefCell<String>);

    impl Keeps for Memory {
        fn get(&self) -> Result<Option<String>, String> {
            Ok(Some(self.0.borrow().clone()).filter(|text| !text.is_empty()))
        }

        fn set(&self, text: &str) -> Result<(), String> {
            *self.0.borrow_mut() = text.to_string();
            Ok(())
        }
    }

    /// A stand-in for OpenAI: gives these answers to the requests for tokens, one after the other, and remembers what was sent.
    fn openai(answers: Vec<(&'static str, String)>) -> (Places, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (asked, home) = (Arc::clone(&seen), root.clone());
        std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            for mut stream in listener.incoming().flatten() {
                let (mut all, mut block) = (Vec::new(), [0; 4096]);
                loop {
                    let count = stream.read(&mut block).unwrap_or(0);
                    all.extend_from_slice(&block[..count]);
                    let text = String::from_utf8_lossy(&all).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                    let length = head
                        .to_lowercase()
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:")?.trim().parse::<usize>().ok());
                    if count == 0 || body.len() >= length.unwrap_or(0) {
                        let path = head.split(' ').nth(1).unwrap().to_string();
                        asked.lock().unwrap().push(format!("{path} {body}"));
                        let (status, text) = match path.as_str() {
                            "/about" => ("200 OK", format!("{{\"revocation_endpoint\":\"{home}/revoke\"}}")),
                            "/revoke" => ("200 OK", String::new()),
                            _ => answers.next().unwrap(),
                        };
                        let head = format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            text.len()
                        );
                        let _ = stream.write_all((head + &text).as_bytes());
                        break;
                    }
                }
            }
        });
        let at = |path: &str| format!("{root}/{path}");
        (Places { allow: at("allow"), tokens: at("tokens"), about: at("about") }, seen)
    }

    fn given(access: &str, refresh: &str, scope: &str, seconds: u64) -> (&'static str, String) {
        let said = serde_json::json!({ "access_token": access, "refresh_token": refresh, "scope": scope, "expires_in": seconds });
        ("200 OK", said.to_string())
    }

    /// What a browser does: comes back with this query. (`{state}` is the one of the attempt.) What the page says.
    fn visit(address: &str, query: &str) -> String {
        let (_, asked) = address.split_once('?').unwrap();
        let back = field(asked, "redirect_uri").unwrap();
        let place = back.trim_start_matches("http://").split('/').next().unwrap().to_string();
        let query = query.replace("{state}", &encoded(&field(asked, "state").unwrap()));
        let mut stream = TcpStream::connect(place).unwrap();
        write!(stream, "GET {CALLBACK}?{query} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut page = String::new();
        stream.read_to_string(&mut page).unwrap();
        page
    }

    const WORDS: Words = Words { done: "Kész <ez>", failed: "Nem sikerült" };

    /// The whole of it, with a browser that makes these visits.
    fn attempt(
        places: &Places,
        store: &Memory,
        visits: &[&'static str],
    ) -> (Result<bool, String>, String, Vec<String>) {
        let opened = RefCell::new(String::new());
        let browser = RefCell::new(None);
        let visits = visits.to_vec();
        let open = |address: &str| {
            *opened.borrow_mut() = address.to_string();
            let (address, visits) = (address.to_string(), visits.clone());
            let all = move || visits.iter().map(|query| visit(&address, query)).collect::<Vec<_>>();
            *browser.borrow_mut() = Some(std::thread::spawn(all));
        };
        let result = sign_in(places, store, &WORDS, &open, &|| false);
        let pages = browser.take().map(|thread| thread.join().unwrap()).unwrap_or_default();
        (result, opened.take(), pages)
    }

    #[test]
    fn signing_in_using_it_and_signing_out() {
        let all = "openid offline_access resource.invoke chatgpt.tokens.use.direct";
        let (places, seen) =
            openai(vec![given("access-1", "refresh-1", all, 60), given("access-2", "refresh-2", all, 3600)]);
        let store = Memory::default();
        assert!(token(&places, &store) == Ok(None), "nobody is signed in");
        // The first visit is from somebody else, who does not know the state.
        let (result, address, pages) =
            attempt(&places, &store, &["code=evil&state=x", "code=c%2F1&state={state}&client_id=client+7"]);
        assert_eq!(result, Ok(true));
        assert!(pages[0].starts_with("HTTP/1.1 400") && pages[1].contains("Kész &lt;ez>"));
        let asked = address.split_once('?').unwrap().1;
        let get = |name: &str| field(asked, name).unwrap_or_default();
        assert_eq!((get("client_id").as_str(), get("agent_name_hint").as_str()), (FIRST_TIME, PROGRAM));
        assert!(get("ext_agent_host_id").starts_with("urn:uuid:") && get("ext_agent_host_id").len() == 45);
        assert_eq!((get("scope").as_str(), get("code_challenge_method").as_str()), (all, "S256"));
        assert!(get("redirect_uri").starts_with("http://127.0.0.1:"));
        // What was sent for the tokens belongs to it.
        let sent = seen.lock().unwrap()[0].clone();
        let sent = sent.strip_prefix("/tokens ").unwrap();
        assert_eq!(field(sent, "code").as_deref(), Some("c/1"));
        assert_eq!(field(sent, "client_id").as_deref(), Some("client 7"));
        assert_eq!(field(sent, "redirect_uri"), Some(get("redirect_uri")));
        let sum =
            ring::digest::digest(&ring::digest::SHA256, field(sent, "code_verifier").unwrap().as_bytes());
        assert_eq!(BASE64_URL_SAFE_NO_PAD.encode(sum), get("code_challenge"));

        // It ends soon: a new one comes, and is used until its end.
        assert!(token(&places, &store) == Ok(Some("access-2".into())));
        assert!(token(&places, &store) == Ok(Some("access-2".into())));
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert!(seen.lock().unwrap()[1]
            .contains("grant_type=refresh_token&client_id=client%207&refresh_token=refresh-1"));

        assert_eq!(sign_out(&places, &store), Ok(true));
        assert!(seen.lock().unwrap().last().unwrap().starts_with("/revoke token=refresh-2&"));
        assert!(token(&places, &store) == Ok(None));
        let left = store.0.borrow().clone();
        assert!(
            !left.contains("access-")
                && !left.contains("refresh-")
                && left.contains(&get("ext_agent_host_id"))
        );
    }

    #[test]
    fn what_can_go_wrong() {
        // Signed in, but the plan was not allowed.
        let (places, _) = openai(vec![given("a", "r", "openid offline_access", 3600)]);
        let store = Memory::default();
        let (result, ..) = attempt(&places, &store, &["code=c&state={state}&client_id=me"]);
        assert_eq!(result, Ok(false));
        assert!(token(&places, &store) == Err("chatgpt: no-plan".into()));

        // The user says no.
        let (places, seen) = openai(Vec::new());
        let store = Memory::default();
        let (result, _, pages) = attempt(&places, &store, &["error=access_denied&state={state}"]);
        assert_eq!(result, Err("chatgpt: refused".into()));
        assert!(pages[0].contains("Nem sikerült") && seen.lock().unwrap().is_empty());

        // Disconnected at OpenAI: here, too, and the next time the number of the user is known.
        let (places, _) = openai(vec![("400 Bad", "{\"error\":\"invalid_grant\"}".into())]);
        let session = Session {
            client: "me".into(),
            access: "a".into(),
            refresh: "r".into(),
            plan: true,
            ..Session::default()
        };
        keep(&store, &session).unwrap();
        assert!(token(&places, &store) == Err(SIGNED_OUT.into()));
        assert!(token(&places, &store) == Ok(None));
        let address = RefCell::new(String::new());
        let open = |to: &str| *address.borrow_mut() = to.to_string();
        assert_eq!(sign_in(&places, &store, &WORDS, &open, &|| true), Err(STOPPED.into()));
        assert!(address.borrow().contains("client_id=me&") && !address.borrow().contains("agent_name_hint"));

        // No connection: he stays signed in.
        let nowhere = Places { tokens: "http://127.0.0.1:1/".into(), ..places };
        keep(&store, &session).unwrap();
        assert!(token(&nowhere, &store).is_err_and(|why| why.starts_with("no answer: ")));
        assert!(kept(&store).is_ok_and(|kept| kept == session));
        // The service cannot be asked: gone here, and it is said.
        assert_eq!(sign_out(&Places { about: "http://127.0.0.1:1/".into(), ..nowhere }, &store), Ok(false));
        assert!(kept(&store).is_ok_and(|kept| kept.refresh.is_empty()));
    }

    #[test]
    fn signs_in_addresses() {
        let text = "a b&c=ő/+%";
        assert_eq!(encoded(text), "a%20b%26c%3D%C5%91%2F%2B%25");
        assert_eq!(decoded(&encoded(text)), text);
        assert_eq!(decoded("a+b%2"), "a b%2");
        assert_eq!(field("x=1&ab=&b=2%3D", "b").as_deref(), Some("2="));
        assert_eq!(field("ab=", "ab"), None);
    }
}
