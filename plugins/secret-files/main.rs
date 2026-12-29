// Files with a password: a plugin of the kind "program" (docs/plugins.md). It encrypts files and folders in the format of age,
// and hides files in pictures in the format of crypt-tool-stego (keys.rs, slots.rs).
//
// The password comes with the order through the input of the program. It is never written anywhere: not into a file, not into a
// command line, not into a message.
//
// The settings of an order:
//   password, key-file     one of them or both
//   files                  a list: [{"path":"…"}, …]
//   carriers               the pictures (and folders with pictures) to hide in
//   folder                 where to; without it beside the files
//   planes, spread, convert, container, each      see `plan::Wish` and `encrypt`
// "open" is for one encrypted picture that the viewer shows: `memory` and `length` are memory of the viewer, there goes the decrypted
// file, and nowhere else; `passwords` is a list: [{"password":"…","key-file":{"path":"…"}}, …]. "seal" is the way back: the first
// `plain` bytes of the memory are encrypted with the first password, and lie there afterwards; the viewer writes the file.

// Windows: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod age;
mod container;
mod examine;
mod files;
mod formats;
mod hide;
mod jpeg;
mod keys;
#[path = "../../crates/exoimage-core/src/plugins/messages.rs"]
#[allow(dead_code)]
mod messages;
mod payload;
mod pixels;
mod plan;
#[path = "../../crates/exoimage-core/src/plugins/shared_memory.rs"]
#[allow(dead_code)]
mod shared_memory;
mod slots;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use messages::{say, unpack, ActionNews, ActionOrder, FileName};

const STOPPED: &str = "stopped";
/// Bigger than this is no key file.
const LONGEST_KEY_FILE: u64 = 16 << 20;

/// The order that runs.
#[derive(Default)]
pub struct Work {
    stopped: Arc<AtomicBool>,
    /// Neither files nor folders.
    left_out: Mutex<Vec<String>>,
    quiet: bool,
}

impl Work {
    pub fn check(&self) -> Result<(), String> {
        if self.stopped.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        Ok(())
    }

    pub fn left_out(&self, path: &Path) {
        self.left_out.lock().expect("no panic").push(path.display().to_string());
    }

    pub fn progress(&self, value: f32) {
        if !self.quiet {
            say(&ActionNews::Progress { value });
        }
    }
}

fn main() {
    let stopped = Arc::new(AtomicBool::new(false));
    let (sender, orders) = channel();
    let stop = Arc::clone(&stopped);
    // Read on a thread of its own, so "cancel" is seen during the work.
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            match unpack(&line) {
                Some(ActionOrder::Cancel) => stop.store(true, Ordering::Relaxed),
                Some(order) => {
                    stop.store(false, Ordering::Relaxed);
                    let _ = sender.send(order);
                }
                None => {}
            }
        }
        // The viewer is gone: the work stops where nothing half done stays. If there is none, that is the end.
        stop.store(true, Ordering::Relaxed);
    });
    while let Ok(order) = orders.recv() {
        let ActionOrder::Run { action, settings, .. } = order else { continue };
        let work = Work { stopped: Arc::clone(&stopped), ..Work::default() };
        match run(&action, &settings, &work) {
            Ok(mut data) => {
                data["left-out"] = json!(*work.left_out.lock().expect("no panic"));
                say(&ActionNews::Data { data });
                say(&ActionNews::Done);
            }
            Err(_) if work.check().is_err() => say(&ActionNews::Cancelled),
            Err(reason) => say(&ActionNews::Failed { reason, gigabytes: None }),
        }
    }
}

fn run(action: &str, settings: &BTreeMap<String, String>, work: &Work) -> Result<Value, String> {
    let get = |name: &str| settings.get(name).map(String::as_str).unwrap_or_default();
    let list = |name: &str| -> Vec<PathBuf> {
        let names: Vec<FileName> = serde_json::from_str(get(name)).unwrap_or_default();
        names.into_iter().map(PathBuf::from).collect()
    };
    let one = |name: &str| serde_json::from_str::<FileName>(get(name)).ok().map(PathBuf::from);
    if action == "seal" {
        return seal(get("passwords"), get("memory"), get("length"), get("plain"));
    }
    let files = list("files");
    if files.is_empty() {
        return Err("no files".into());
    }
    if action == "open" {
        return open(&files[0], get("passwords"), get("memory"), get("length"), work);
    }
    let secret = || secret(get("password"), one("key-file").as_deref());
    let folder = one("folder").filter(|folder| !folder.as_os_str().is_empty());
    let names = |paths: &[PathBuf]| -> Vec<FileName> { paths.iter().map(|path| (&**path).into()).collect() };
    match action {
        "encrypt" | "decrypt" => {
            let jobs = jobs(&files, folder.as_deref(), action == "encrypt", get("each") == "1", work);
            if jobs.is_empty() {
                return Err("no files".into());
            }
            Ok(crypt(&jobs, action == "encrypt", &secret()?, work))
        }
        "plan" | "hide" => {
            let packed = payload::pack(&files, work)?;
            let carriers = plan::collect(&list("carriers"), &files);
            let mut candidates = Vec::new();
            for carrier in &carriers {
                work.check()?;
                candidates.extend(plan::look(carrier));
            }
            let wish = plan::Wish {
                most_planes: get("planes").parse().unwrap_or(3).clamp(1, 4),
                spread: get("spread") == "1",
                convert: get("convert") == "1",
                container: get("container") == "1",
            };
            let about = json!({
                "raw": packed.raw, "packed": packed.data.len(), "carriers": candidates.len(),
            });
            let shares = match plan::make(&candidates, packed.data.len() as u64, &wish) {
                Ok(shares) => shares,
                Err(room) if action == "plan" => return Ok(json!({ "about": about, "no-room": room })),
                Err(_) => return Err("no room".into()),
            };
            if action == "plan" {
                return Ok(json!({ "about": about, "shares": plan::shown(&shares) }));
            }
            let folder = folder.ok_or("no folder")?;
            let written = hide::hide(&packed, &shares, &keys::password_key(&secret()?)?, &folder, work)?;
            Ok(json!({ "written": names(&written) }))
        }
        "find" => {
            let password = keys::password_key(&secret()?)?;
            let files = plan::collect(&files, &[]);
            let folder = folder.ok_or("no folder")?;
            let sets = hide::find(&files, &password, work)?;
            let mut found = Vec::new();
            for set in sets {
                let (missing, from) = (set.missing(), names(&set.files));
                let mut one = json!({ "from": from, "pieces": set.count(), "missing": missing });
                if missing.is_empty() {
                    match set.unpacked(&password, &folder, work) {
                        Ok(written) => one["written"] = json!(names(&written)),
                        Err(why) => one["problem"] = why.into(),
                    }
                }
                found.push(one);
            }
            work.check()?;
            Ok(json!({ "sets": found }))
        }
        "examine" => {
            let files = plan::collect(&files, &[]);
            let mut rows = Vec::new();
            for (done, file) in files.iter().enumerate() {
                work.check()?;
                rows.push(json!({ "file": FileName::from(&**file), "found": examine::examine(file) }));
                work.progress((done + 1) as f32 / files.len() as f32);
            }
            Ok(json!({ "examined": rows, "noticeable": examine::NOTICEABLE }))
        }
        _ => Err("unknown action".into()),
    }
}

#[derive(serde::Deserialize)]
struct Password {
    password: String,
    #[serde(default, rename = "key-file")]
    key_file: FileName,
}

fn secrets(passwords: &str) -> Result<Vec<Vec<u8>>, String> {
    let passwords: Vec<Password> = serde_json::from_str(passwords).map_err(|_| "no password")?;
    passwords.into_iter().map(|one| secret(&one.password, Some(&PathBuf::from(one.key_file)))).collect()
}

fn seal(passwords: &str, memory: &str, length: &str, plain: &str) -> Result<Value, String> {
    let secrets = secrets(passwords)?;
    let number = |text: &str| text.parse::<usize>().map_err(|_| "no memory".to_string());
    let (length, plain) = (number(length)?, number(plain)?);
    let memory = shared_memory::SharedMemory::open(memory, length).map_err(|err| err.to_string())?;
    if plain > length {
        return Err("no memory".into());
    }
    // SAFETY: the viewer has written it before the order, and reads it again only after "done".
    let sealed = age::seal(unsafe { memory.bytes(0, plain) }, secrets.first().ok_or("no password")?)?;
    if sealed.len() > length {
        return Err("no memory".into());
    }
    // SAFETY: as above.
    unsafe { memory.bytes_mut(0, sealed.len()) }.copy_from_slice(&sealed);
    Ok(json!({ "length": sealed.len() }))
}

fn open(file: &Path, passwords: &str, memory: &str, length: &str, work: &Work) -> Result<Value, String> {
    let secrets = secrets(passwords)?;
    let length: usize = length.parse().map_err(|_| "no memory")?;
    let memory = shared_memory::SharedMemory::open(memory, length).map_err(|err| err.to_string())?;
    // SAFETY: the viewer reads it only after "done".
    let (length, which) = age::open(file, &secrets, unsafe { memory.bytes_mut(0, length) }, work)?;
    Ok(json!({ "length": length, "password": which }))
}

/// What the keys are made of: the sum of the key file as text, then the password (the same as in crypt-tool.sh).
fn secret(password: &str, key_file: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut secret = Vec::new();
    if let Some(path) = key_file.filter(|path| !path.as_os_str().is_empty()) {
        let mut data = Vec::new();
        let file = std::fs::File::open(path).map_err(|e| format!("key file: {e}"))?;
        file.take(LONGEST_KEY_FILE + 1).read_to_end(&mut data).map_err(|e| format!("key file: {e}"))?;
        if data.is_empty() || data.len() as u64 > LONGEST_KEY_FILE {
            return Err("key file: empty or longer than 16 MB".into());
        }
        let sum = ring::digest::digest(&ring::digest::SHA256, &data);
        secret.extend(sum.as_ref().iter().flat_map(|byte| format!("{byte:02x}").into_bytes()));
    }
    secret.extend_from_slice(password.as_bytes());
    if secret.is_empty() {
        return Err("no password".into());
    }
    Ok(secret)
}

/// From where, and to where: the name of the new file, or the folder for what comes out.
type Job = (PathBuf, PathBuf);

fn jobs(files: &[PathBuf], folder: Option<&Path>, encrypt: bool, each: bool, work: &Work) -> Vec<Job> {
    let mut jobs = Vec::new();
    for path in files {
        let above = folder.or(path.parent()).unwrap_or(Path::new(".")).to_path_buf();
        if !path.is_dir() {
            let to = if encrypt { above.join(age::name_for(path)) } else { above };
            jobs.push((path.clone(), to));
        } else if encrypt && !each {
            jobs.push((path.clone(), above.join(age::name_for(path))));
        } else {
            // Every file on its own, in a folder that is built the same: "photos" and "photos.age".
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let name = match name.strip_suffix(".age") {
                _ if encrypt => format!("{name}.age"),
                Some(name) if !name.is_empty() => name.to_string(),
                _ => format!("{name}.decrypted"),
            };
            inside(path, &files::free(&above.join(name)), encrypt, &mut jobs, work);
        }
    }
    jobs
}

fn inside(from: &Path, to: &Path, encrypt: bool, jobs: &mut Vec<Job>, work: &Work) {
    let Ok(entries) = std::fs::read_dir(from) else { return work.left_out(from) };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap_or_default();
        // (No links to folders: they could lead round in a circle.)
        let link = path.is_symlink();
        if path.is_dir() && !link {
            inside(&path, &to.join(name), encrypt, jobs, work);
        } else if path.is_file() && (encrypt || age::is_age(&path)) {
            jobs.push((path.clone(), if encrypt { to.join(age::name_for(&path)) } else { to.into() }));
        } else if encrypt || link {
            work.left_out(&path);
        }
    }
}

/// Several at once: for every file the password is made slow again, and that takes a second each.
fn crypt(jobs: &[Job], encrypt: bool, secret: &[u8], work: &Work) -> Value {
    let threads = std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 2).clamp(1, 4));
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let results = Mutex::new(vec![None; jobs.len()]);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(jobs.len()) {
            scope.spawn(|| {
                while let Some((index, (from, to))) = Some(next.fetch_add(1, Ordering::Relaxed))
                    .and_then(|index| Some((index, jobs.get(index)?)))
                {
                    if work.check().is_err() {
                        return;
                    }
                    let result = if encrypt {
                        age::encrypt(from, to, secret, work).map(|path| vec![path])
                    } else {
                        age::decrypt(from, to, secret, work)
                    };
                    results.lock().expect("no panic")[index] = Some(result);
                    work.progress((done.fetch_add(1, Ordering::Relaxed) + 1) as f32 / jobs.len() as f32);
                }
            });
        }
    });
    let mut written: Vec<FileName> = Vec::new();
    let mut failed = Vec::new();
    for ((from, _), result) in jobs.iter().zip(results.into_inner().expect("no panic")) {
        match result {
            Some(Ok(paths)) => written.extend(paths.iter().map(|path| FileName::from(&**path))),
            Some(Err(why)) if why != STOPPED => {
                failed.push(json!({ "file": FileName::from(&**from), "why": why }));
            }
            _ => {}
        }
    }
    json!({ "written": written, "failed": failed, "stopped": work.check().is_err() })
}
