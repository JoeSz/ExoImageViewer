// Where the viewer keeps what is its own: one place for the settings and one for the data, as all Exo programs (exocommon, storage.rs
// there). The user can change both on the page "Storage" of the settings. Every path of the program comes from here.
// What lay beside the program or in the folders of the user up to version 0.49 comes along at the first start.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub use exocommon::storage::Kind;
use exocommon::storage::{told as in_words, Base, Old, Program, Storage, Told, KINDS};

/// The name has the system in it: one folder may be used by two of them.
const SETTINGS: &str = if cfg!(windows) {
    "settings-windows.toml"
} else if cfg!(target_os = "macos") {
    "settings-macos.toml"
} else {
    "settings-linux.toml"
};
/// The only models that are named. ComfyUI in the same folder is not: Python has whole paths in its files and does not run any more
/// after a move. What is not named stays where it is, and is found there (src/models.rs).
pub const MODELS: &str = "models/image-ai";
const OLLAMA: &str = "ollama";
const MPV: &str = "mpv";
/// The folder of the user had this name up to version 0.49.
const BEFORE: &str = "exoimageviewer";

static KEEPS: Program = Program {
    name: "viewer",
    settings: &[
        "settings-linux.toml",
        "settings-windows.toml",
        "settings-macos.toml",
        "toolbar-icons",
        "plugins",
        "skins",
    ],
    // ("plugins": what was loaded for a plugin, see src/downloads.rs.)
    data: &[MODELS, OLLAMA, MPV, "plugins"],
    secret: &[],
    large: &[MODELS, OLLAMA, MPV],
    models: &[MODELS, OLLAMA],
    old: &[
        // ("plugins" and "skins" beside the program are those of the package: they stay there, and are found there.)
        Old {
            base: Base::Program,
            folder: "",
            what: &[
                (Kind::Settings, "exoimageviewer-settings-linux.toml", "settings-linux.toml"),
                (Kind::Settings, "exoimageviewer-settings-windows.toml", "settings-windows.toml"),
                (Kind::Settings, "exoimageviewer-settings-macos.toml", "settings-macos.toml"),
                (Kind::Settings, "toolbar-icons", "toolbar-icons"),
                (Kind::Data, MODELS, MODELS),
                (Kind::Data, OLLAMA, OLLAMA),
                (Kind::Data, MPV, MPV),
            ],
        },
        Old {
            base: Base::Config,
            folder: BEFORE,
            what: &[
                (Kind::Settings, "settings.toml", SETTINGS),
                (Kind::Settings, "toolbar-icons", "toolbar-icons"),
                (Kind::Settings, "plugins", "plugins"),
                (Kind::Settings, "skins", "skins"),
                (Kind::Data, MODELS, MODELS),
                (Kind::Data, OLLAMA, OLLAMA),
                (Kind::Data, MPV, MPV),
            ],
        },
        // (The picture of the desktop in there stays: the desktop itself shows that file.)
        Old { base: Base::Data, folder: BEFORE, what: &[(Kind::Data, MODELS, MODELS)] },
    ],
};

static STORAGE: Mutex<Option<Storage>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<Storage>> {
    STORAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For trials: not the settings of the user.
fn of_trial() -> Option<PathBuf> {
    std::env::var_os("EXOIMAGEVIEWER_SETTINGS").filter(|path| !path.is_empty()).map(PathBuf::from)
}

/// For the tests of the program: a folder that has nothing to do with the user.
fn of_tests() -> PathBuf {
    std::env::temp_dir().join(format!("exoimageviewer-storage-{}", std::process::id()))
}

/// Without moving anything.
fn only_look() -> Storage {
    if cfg!(test) {
        return Storage::in_one(&KEEPS, &of_tests());
    }
    match of_trial() {
        Some(file) => Storage::in_one(&KEEPS, file.parent().unwrap_or(Path::new(""))),
        None => Storage::open_only(&KEEPS),
    }
}

/// (Not to be called from inside itself.)
pub fn with<R>(use_it: impl FnOnce(&mut Storage) -> R) -> R {
    use_it(lock().get_or_insert_with(only_look))
}

/// The start of a window, when it is clear that this program goes on (and has not handed its file to another one): what lies at an old
/// place comes along, and a change that the user wanted is made. The settings have to be read again afterwards.
pub fn begin() {
    if cfg!(test) || of_trial().is_some() {
        return;
    }
    let old = with(|storage| {
        let file = storage.file(Kind::Settings, SETTINGS);
        let beside = crate::integrate::program_file().parent() == file.parent();
        // (Beside a program that can only be read nothing is moved, ever.)
        file.file_name() != Some(SETTINGS.as_ref()) && (storage.can_beside() || !beside)
    });
    let wanted = with(|storage| KINDS.into_iter().any(|kind| storage.waiting(kind).is_some()));
    // (Another window goes on writing at the old place. One of version 0.49 knows nothing of the lock that the common part has, and
    // that part would also wait some seconds for the others: every picture that is opened meanwhile would come later.)
    if (old || wanted) && !others().is_empty() {
        if old {
            with(|storage| storage.told.push(Told::Busy(Kind::Settings)));
        }
        return;
    }
    let mut kept = lock();
    // (Its lock has to be gone before the next one asks for it.)
    *kept = None;
    let mut storage = Storage::open(&KEEPS);
    // Our data are only moved, so mostly nothing is left at the old place: then there is nothing to delete and nothing to say.
    // (With the common folder of all AI programs the models stay there: that is not something old.)
    let moved: &[&str] = if storage.leaves_models() { &[MPV] } else { &[MODELS, OLLAMA, MPV] };
    let nothing_left = |told: &Told| matches!(told, Told::Brought(Kind::Data, from) if !moved.iter().any(|name| from.join(name).exists()));
    if storage.told.iter().any(nothing_left) && storage.forget_old(Kind::Data).is_ok() {
        storage.told.retain(|told| !nothing_left(told));
    }
    *kept = Some(storage);
}

/// At the end: another start may move something now.
pub fn end() {
    *lock() = None;
}

/// What has happened at this start, for the user. Once.
pub fn told(language: usize) -> Option<String> {
    let told = with(|storage| std::mem::take(&mut storage.told));
    let lines: Vec<String> = told.iter().map(|one| in_words(one, language)).collect();
    // (That a folder is away the page says as long as it is so.)
    with(|storage| storage.told.extend(told.into_iter().filter(|one| matches!(one, Told::Away(..)))));
    (!lines.is_empty()).then(|| lines.join("\n"))
}

pub fn settings_file() -> PathBuf {
    of_trial()
        .filter(|_| !cfg!(test))
        .unwrap_or_else(|| with(|storage| storage.file(Kind::Settings, SETTINGS)))
}

/// A folder with the settings: "plugins", "skins", "toolbar-icons".
pub fn settings(name: &str) -> PathBuf {
    with(|storage| storage.file(Kind::Settings, name))
}

/// A folder with the data: `MODELS`, "ollama", "mpv", "plugins".
pub fn data(name: &str) -> PathBuf {
    with(|storage| storage.file(Kind::Data, name))
}

/// The place of the data itself: what is relative in the settings belongs to it.
pub fn data_home() -> PathBuf {
    with(|storage| storage.data().to_path_buf())
}

/// Where that was up to version 0.49. What was not named above is still there.
pub fn old_homes() -> Vec<PathBuf> {
    if cfg!(test) || of_trial().is_some() {
        return Vec::new();
    }
    let beside = crate::integrate::program_file().parent().map(Path::to_path_buf);
    let data = directories::BaseDirs::new().map(|dirs| dirs.data_local_dir().join(BEFORE));
    [beside, Some(exocommon::place::user_folder(BEFORE)), data].into_iter().flatten().collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Other windows, and starting again

/// Said to the new program by the one that ends: its number.
const AGAIN: &str = "EXOIMAGEVIEWER_AGAIN";
const PATIENCE: Duration = Duration::from_secs(5);

/// Starts the program again. The very last thing of this one.
pub fn start_again(file: Option<&Path>) -> std::io::Result<()> {
    let mut program = std::process::Command::new(crate::integrate::program_file());
    program.args(file).env(AGAIN, std::process::id().to_string());
    program.spawn().map(|_| ())
}

/// The first thing of a program that was started like this: the one before has to be gone. Otherwise it would still take the file, or
/// count as another window.
pub fn wait_for_the_one_before() {
    let Some(before) = std::env::var(AGAIN).ok().and_then(|number| number.parse::<u32>().ok()) else {
        return;
    };
    // SAFETY: at the start of the program, there is no other thread yet.
    unsafe { std::env::remove_var(AGAIN) };
    let began = Instant::now();
    while others().contains(&before) && began.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The program itself, not a plugin and not the file of an AppImage (which has a process of its own beside the program).
fn is_viewer(name: &str) -> bool {
    let name = name.strip_suffix(" (deleted)").unwrap_or(name).to_lowercase();
    if cfg!(windows) {
        // (Also "exoimageviewer-0.49.0.exe".)
        return name.starts_with("exoimageviewer") && name.ends_with(".exe");
    }
    name == "exoimageviewer" || name == "exoimageviewer.app"
}

/// The numbers of the other running viewers, of every version.
#[cfg(target_os = "linux")]
fn others() -> Vec<u32> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|entry| {
        let number = entry.file_name().to_str()?.parse::<u32>().ok()?;
        let program = std::fs::read_link(entry.path().join("exe")).ok()?;
        (number != std::process::id() && is_viewer(program.file_name()?.to_str()?)).then_some(number)
    })
    .collect()
}

#[cfg(windows)]
fn others() -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut found = Vec::new();
    // SAFETY: the structure has its size in it as Windows wants it, and the handle is closed again.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let end = entry.szExeFile.iter().position(|letter| *letter == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if entry.th32ProcessID != std::process::id() && is_viewer(&name) {
                found.push(entry.th32ProcessID);
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    found
}

#[cfg(not(any(target_os = "linux", windows)))]
fn others() -> Vec<u32> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_its_kind() {
        for old in KEEPS.old {
            for (kind, _, now) in old.what {
                let names = if *kind == Kind::Settings { KEEPS.settings } else { KEEPS.data };
                assert!(names.contains(now), "{now}");
            }
        }
        // Only moved, never copied: they are large.
        assert!(KEEPS.models.iter().all(|name| KEEPS.large.contains(name) && KEEPS.data.contains(name)));
        assert!(KEEPS.settings.contains(&SETTINGS));
        // ComfyUI would not run any more.
        assert!(!KEEPS.data.contains(&"models"));
    }

    #[test]
    fn tests_have_a_place_of_their_own() {
        assert_eq!(settings_file(), of_tests().join(SETTINGS));
        assert_eq!(data(MODELS), of_tests().join("models").join("image-ai"));
        assert!(old_homes().is_empty());
    }

    #[test]
    fn only_the_viewer_itself_is_another_window() {
        assert!(is_viewer(if cfg!(windows) { "ExoImageViewer-0.49.0.exe" } else { "exoimageviewer.app" }));
        assert!(is_viewer(if cfg!(windows) { "exoimageviewer.exe" } else { "exoimageviewer (deleted)" }));
        for other in ["exoimageviewer-0.49.0-linux-x86_64.AppImage", "ai-assistant", "exoimagebrowser.exe"] {
            assert!(!is_viewer(other), "{other}");
        }
        assert!(!others().contains(&std::process::id()));
    }
}
