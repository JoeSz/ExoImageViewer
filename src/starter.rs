// Linux: the small program that is clicked. The real one is the file exoimageviewer.app beside it (a library), and is
// loaded from here; the system reads only the parts of it that are used. If that fails because Qt or another library is
// missing, there is still somebody to say so: a window drawn without any library of the desktop (window.rs), or the
// terminal; and it can install what is missing.
//
// All that the two files know of each other is the function `exoimageviewer_main`: a starter of one version also starts
// the program of another one. The update (src/update.rs) counts on that.

mod window;

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{IsTerminal, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The program beside the starter (tools/pack-linux.sh), and the name that cargo gives it.
const PROGRAM: &str = "exoimageviewer.app";
const LIBRARY: &str = "libexoimageviewer_app.so";
const APPIMAGE_PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");

pub fn main() {
    let own = std::env::current_exe().unwrap_or_default();
    let folder = own.parent().unwrap_or(Path::new("/")).to_path_buf();
    // Beside it, also right after building; or in the folder of libraries (AppImage, a package).
    let places =
        [folder.join(PROGRAM), folder.join(LIBRARY), folder.join("../lib/exoimageviewer").join(LIBRARY)];
    let library = places.into_iter().find(|place| is_complete(place)).ok_or(Problem::Incomplete);
    let problem = match library {
        Ok(library) => match load(&library) {
            Ok(program) => {
                remove_old_copies();
                std::process::exit(program())
            }
            Err(err) => Problem::from(&missing_libraries(&library), err),
        },
        Err(problem) => problem,
    };
    let code = problem.code();
    let help = Help::new(&problem, Language::of_user(), &|name| in_path(name), &known_to_pacman);
    if tell(&help) {
        // Everything is there now: once more from the start.
        let err = Command::new(&own).args(std::env::args_os().skip(1)).exec();
        eprintln!("ExoImageViewer: {err}");
    }
    std::process::exit(code);
}

/// Whether the file is there up to its end (the loader of the system would crash on half a file). The head of a library
/// says where its last table lies, which is the end of the file.
fn is_complete(library: &Path) -> bool {
    let mut head = [0; 64];
    let Ok(mut file) = File::open(library) else { return false };
    if file.read_exact(&mut head).is_err() || !head.starts_with(b"\x7fELF") {
        return false;
    }
    let number =
        |from: usize, to: usize| head[from..to].iter().rev().fold(0, |sum, byte| sum << 8 | u64::from(*byte));
    let end = number(40, 48).saturating_add(number(58, 60) * number(60, 62));
    file.metadata().is_ok_and(|info| info.is_file() && info.len() >= end)
}

/// Version 0.3.0 unpacked itself into the cache folder: that is not needed any more.
fn remove_old_copies() {
    let absolute = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let cache = absolute("XDG_CACHE_HOME").or_else(|| Some(absolute("HOME")?.join(".cache")));
    if let Some(cache) = cache {
        let _ = std::fs::remove_dir_all(cache.join("exoimageviewer/program"));
    }
}

/// The start function of the program in the library.
fn load(library: &Path) -> Result<extern "C" fn() -> i32, String> {
    let path = CString::new(library.as_os_str().as_bytes()).map_err(|err| err.to_string())?;
    // SAFETY: our own library, which stays loaded until the end; the function has exactly this type (src/lib.rs).
    unsafe {
        let handle = libc::dlopen(path.as_ptr(), libc::RTLD_NOW);
        if handle.is_null() {
            return Err(last_error());
        }
        let start = libc::dlsym(handle, c"exoimageviewer_main".as_ptr());
        if start.is_null() {
            return Err(last_error());
        }
        Ok(std::mem::transmute::<*mut libc::c_void, extern "C" fn() -> i32>(start))
    }
}

fn last_error() -> String {
    // SAFETY: dlerror gives a text or null; it is copied at once.
    unsafe {
        let text = libc::dlerror();
        if text.is_null() {
            return "unknown error".into();
        }
        CStr::from_ptr(text).to_string_lossy().into_owned()
    }
}

/// The names of all libraries that are not there (the loader itself only tells the first one).
fn missing_libraries(library: &Path) -> Vec<String> {
    let output = Command::new("ldd").arg(library).env("LC_ALL", "C").stderr(Stdio::null()).output();
    output.map(|output| not_found(&String::from_utf8_lossy(&output.stdout))).unwrap_or_default()
}

fn not_found(ldd: &str) -> Vec<String> {
    let mut names: Vec<String> = ldd
        .lines()
        .filter(|line| line.trim_end().ends_with("=> not found"))
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect();
    names.sort();
    names.dedup();
    names
}

#[derive(Debug, PartialEq)]
enum Problem {
    /// There is only the starter, or half a program.
    Incomplete,
    Missing(Vec<String>),
    /// The libraries of the system are older than the program needs.
    TooOld(String),
    Other(String),
}

impl Problem {
    fn from(missing: &[String], err: String) -> Self {
        // "libQt6Core.so.6: cannot open shared object file: No such file or directory"
        let first =
            err.split(": cannot open shared object file").next().filter(|name| name.len() < err.len());
        if !missing.is_empty() {
            Self::Missing(missing.to_vec())
        } else if let Some(name) = first {
            Self::Missing(vec![name.to_string()])
        } else if err.contains("version `") || err.contains("undefined symbol") {
            Self::TooOld(err)
        } else {
            Self::Other(err)
        }
    }

    /// The exit code: as a shell has it for "not found" and "cannot be run".
    fn code(&self) -> i32 {
        match self {
            Self::Incomplete | Self::Missing(_) => 127,
            Self::TooOld(_) | Self::Other(_) => 126,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Language {
    Hungarian,
    German,
    English,
}

impl Language {
    fn of_user() -> Self {
        let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .unwrap_or_default();
        Self::of(&value)
    }

    fn of(locale: &str) -> Self {
        match locale.get(..2) {
            Some("hu") => Self::Hungarian,
            Some("de") => Self::German,
            _ => Self::English,
        }
    }

    /// The translations of the program are in the library that could not be loaded.
    fn pick(self, hungarian: &'static str, german: &'static str, english: &'static str) -> &'static str {
        match self {
            Self::Hungarian => hungarian,
            Self::German => german,
            Self::English => english,
        }
    }
}

/// What the user is told, and what can be done.
struct Help {
    language: Language,
    title: &'static str,
    /// Paragraphs.
    text: Vec<String>,
    /// The command that installs what is missing (without sudo / pkexec).
    command: Vec<String>,
}

impl Help {
    fn new(
        problem: &Problem,
        language: Language,
        has: &dyn Fn(&str) -> bool,
        known: &dyn Fn(&str) -> bool,
    ) -> Self {
        let mut text = Vec::new();
        let mut command = Vec::new();
        match problem {
            Problem::Incomplete => text.push(
                language
                    .pick(
                        "Az exoimageviewer.app fájl hiányzik mellőle, vagy nem teljes. A kettőnek egy mappában kell lennie; ha nincs meg, töltsd le újra a programot.",
                        "Die Datei exoimageviewer.app fehlt daneben oder ist unvollständig. Beide müssen im selben Ordner liegen; ist sie nicht mehr da, laden Sie das Programm bitte erneut herunter.",
                        "The file exoimageviewer.app is missing beside it, or it is not complete. Both have to be in the same folder; if it is gone, please download the program again.",
                    )
                    .into(),
            ),
            Problem::Missing(names) => {
                text.push(
                    language
                        .pick(
                            "A programhoz szükséges könyvtárak közül ezek hiányoznak erről a gépről:",
                            "Diese Bibliotheken, die das Programm braucht, fehlen auf diesem Computer:",
                            "These libraries that the program needs are missing on this computer:",
                        )
                        .into(),
                );
                text.push(names.join("  "));
                command = install_command(names, has, known);
                if command.is_empty() {
                    text.push(
                        language
                            .pick(
                                "Telepítsd a rendszer csomagkezelőjével azokat a csomagokat, amelyekben ezek vannak (Qt 6, libjpeg-turbo, fontconfig).",
                                "Installieren Sie mit der Paketverwaltung des Systems die Pakete, die sie enthalten (Qt 6, libjpeg-turbo, fontconfig).",
                                "Install the packages with these in them with the package manager of the system (Qt 6, libjpeg-turbo, fontconfig).",
                            )
                            .into(),
                    );
                }
            }
            Problem::TooOld(detail) => {
                text.push(
                    language
                        .pick(
                            "Ez a fájl újabb könyvtárakkal készült (például újabb Qt-vel), mint amik ezen a rendszeren vannak. A letöltési oldal csomagjához Qt 6.8 vagy újabb kell, ez van például az Ubuntu 26.04, a Debian 13 és a Fedora 44 rendszeren. Ha a tiéd régebbi, frissítsd.",
                            "Diese Datei wurde mit neueren Bibliotheken gebaut (zum Beispiel mit einem neueren Qt), als es auf diesem System gibt. Das Paket von der Seite zum Herunterladen braucht Qt 6.8 oder neuer; das haben zum Beispiel Ubuntu 26.04, Debian 13 und Fedora 44. Ist Ihr System älter, aktualisieren Sie es bitte.",
                            "This file was built with newer libraries (a newer Qt, for example) than this system has. The package from the download page needs Qt 6.8 or newer, which Ubuntu 26.04, Debian 13 and Fedora 44 have, for example. If your system is older, please update it.",
                        )
                        .into(),
                );
                text.push(
                    language
                        .pick(
                            "Ha a rendszered elég új, ez a fájl máshol készült: töltsd le a program csomagját a letöltési oldalról.",
                            "Ist Ihr System neu genug, wurde diese Datei anderswo gebaut: Laden Sie das Paket des Programms von der Seite zum Herunterladen.",
                            "If your system is new enough, this file was built elsewhere: load the package of the program from the download page.",
                        )
                        .into(),
                );
                text.push(detail.clone());
            }
            Problem::Other(detail) => text.push(detail.clone()),
        }
        text.push(format!(
            "{} {APPIMAGE_PAGE}",
            language.pick(
                "Vagy használd az AppImage-et, abban minden benne van:",
                "Oder verwenden Sie das AppImage, darin ist alles enthalten:",
                "Or use the AppImage, it has everything in it:",
            )
        ));
        let title = language.pick(
            "Az ExoImageViewer nem tud elindulni",
            "ExoImageViewer kann nicht starten",
            "ExoImageViewer cannot start",
        );
        Self { language, title, text, command }
    }

    /// Ready to be pasted into a terminal.
    fn command_line(&self) -> String {
        if self.command.is_empty() {
            return String::new();
        }
        let words = self.command.iter().map(|word| {
            let plain = word.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+/:".contains(c));
            if plain {
                word.clone()
            } else {
                format!("'{word}'")
            }
        });
        format!("sudo {}", words.collect::<Vec<_>>().join(" "))
    }

    /// Runs the command as the administrator. In a terminal the package manager asks its own questions.
    fn install(&self, in_terminal: bool) -> bool {
        let mut command = Command::new(if in_terminal { "sudo" } else { "pkexec" });
        command.args(&self.command);
        if !in_terminal {
            // Nobody can answer there.
            command.arg(if self.command[0] == "pacman" { "--noconfirm" } else { "-y" }).stdin(Stdio::null());
        }
        command.status().is_ok_and(|status| status.success())
    }
}

/// Empty when it is not known how to get them.
fn install_command(
    names: &[String],
    has: &dyn Fn(&str) -> bool,
    known: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let words = |list: &[&str]| list.iter().map(|word| (*word).to_string()).collect::<Vec<_>>();
    if has("pacman") {
        let mut packages: Vec<&str> = names.iter().filter_map(|name| arch_package(name)).collect();
        packages.sort_unstable();
        packages.dedup();
        packages.retain(|package| known(package));
        return if packages.is_empty() {
            Vec::new()
        } else {
            [words(&["pacman", "-S", "--needed"]), words(&packages)].concat()
        };
    }
    // Debian, Ubuntu, Mint. (Where a package got another name, as libqt6core6t64, apt still knows the old one.)
    if has("apt") {
        let mut packages: Vec<String> = names.iter().filter_map(|name| debian_package(name)).collect();
        packages.sort_unstable();
        packages.dedup();
        return if packages.is_empty() { packages } else { [words(&["apt", "install"]), packages].concat() };
    }
    // These two find a package by the library in it.
    for manager in ["dnf", "zypper"] {
        if has(manager) {
            let wanted = names.iter().map(|name| format!("{name}()(64bit)"));
            return words(&[manager, "install"]).into_iter().chain(wanted).collect();
        }
    }
    Vec::new()
}

fn arch_package(library: &str) -> Option<&'static str> {
    [
        ("libQt6Svg", "qt6-svg"),
        ("libQt6", "qt6-base"),
        ("libturbojpeg", "libjpeg-turbo"),
        ("libjpeg", "libjpeg-turbo"),
        ("libfontconfig", "fontconfig"),
        ("libstdc++", "libstdc++"),
        ("libgcc_s", "libgcc"),
    ]
    .iter()
    .find(|(start, _)| library.starts_with(start))
    .map(|(_, package)| *package)
}

/// "libQt6Widgets.so.6" is in "libqt6widgets6".
fn debian_package(library: &str) -> Option<String> {
    if let Some(part) = library.strip_prefix("libQt6").and_then(|rest| rest.strip_suffix(".so.6")) {
        return Some(format!("libqt6{}6", part.to_lowercase()));
    }
    [("libfontconfig", "libfontconfig1"), ("libstdc++", "libstdc++6"), ("libgcc_s", "libgcc-s1")]
        .iter()
        .find(|(start, _)| library.starts_with(start))
        .map(|(_, package)| (*package).to_string())
}

/// Whether pacman still knows a package under this name.
fn known_to_pacman(package: &str) -> bool {
    let answer =
        Command::new("pacman").args(["-Si", package]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    answer.is_ok_and(|status| status.success())
}

fn in_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|folder| folder.join(name).is_file()))
}

/// Tells it where the user is: in the terminal or in a window. True: installed, try again.
fn tell(help: &Help) -> bool {
    let command = help.command_line();
    eprintln!("{}\n\n{}", help.title, help.text.join("\n"));
    if !command.is_empty() {
        eprintln!("\n  {command}");
    }
    if std::io::stderr().is_terminal() {
        return !command.is_empty()
            && std::io::stdin().is_terminal()
            && ask(help.language)
            && help.install(true);
    }
    match window::show(help) {
        Ok(installed) => installed,
        // No X11 (also not through Wayland): a message of the desktop.
        Err(err) => {
            eprintln!("{err}");
            let text = [help.text.join("\n"), command].join("\n");
            let _ = Command::new("notify-send").args(["--expire-time=0", help.title, &text]).status();
            false
        }
    }
}

fn ask(language: Language) -> bool {
    eprint!(
        "\n{} ",
        language.pick("Telepítsem most? [i/N]", "Jetzt installieren? [j/N]", "Install them now? [y/N]")
    );
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok()
        && matches!(answer.trim().chars().next(), Some('i' | 'I' | 'j' | 'J' | 'y' | 'Y'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LDD: &str = "\tlinux-vdso.so.1 (0x00007ffd)\n\tlibQt6Widgets.so.6 => not found\n\tlibQt6Core.so.6 => not found\n\tlibturbojpeg.so.0 => not found\n\tlibQt6Core.so.6 => not found\n\tlibc.so.6 => /usr/lib/libc.so.6 (0x00007f)\n";

    #[test]
    fn what_is_wrong() {
        let missing = not_found(LDD);
        assert_eq!(missing, ["libQt6Core.so.6", "libQt6Widgets.so.6", "libturbojpeg.so.0"]);
        let first = "libQt6Core.so.6: cannot open shared object file: No such file or directory";
        assert_eq!(Problem::from(&missing, first.into()), Problem::Missing(missing));
        // Without ldd at least the one that the loader names.
        assert_eq!(Problem::from(&[], first.into()), Problem::Missing(vec!["libQt6Core.so.6".into()]));
        let old = "/lib/libc.so.6: version `GLIBC_2.43' not found (required by x.so)";
        assert_eq!(Problem::from(&[], old.into()), Problem::TooOld(old.into()));
        assert_eq!(Problem::from(&[], old.into()).code(), 126);
        assert_eq!(Problem::from(&[], "file too short".into()), Problem::Other("file too short".into()));
    }

    #[test]
    fn half_a_program() {
        // This test program itself is such a file.
        let whole = std::env::current_exe().unwrap();
        assert!(is_complete(&whole));
        let half = std::env::temp_dir().join(format!("exoimageviewer-half-{}", std::process::id()));
        let content = std::fs::read(whole).unwrap();
        for part in [
            &content[..content.len() / 2],
            &content[..30],
            b"a text that is longer than the head of a library, so it is read".as_slice(),
        ] {
            std::fs::write(&half, part).unwrap();
            assert!(!is_complete(&half));
        }
        std::fs::remove_file(&half).unwrap();
        assert!(!is_complete(&half) && !is_complete(&std::env::temp_dir()));
    }

    #[test]
    fn how_to_install() {
        let problem = Problem::Missing(not_found(LDD));
        let help = |manager: &'static str, known: bool| {
            Help::new(&problem, Language::of("hu_HU.UTF-8"), &move |name| name == manager, &move |_| known)
        };
        assert_eq!(help("pacman", true).command_line(), "sudo pacman -S --needed libjpeg-turbo qt6-base");
        assert_eq!(
            help("dnf", true).command_line(),
            "sudo dnf install 'libQt6Core.so.6()(64bit)' 'libQt6Widgets.so.6()(64bit)' 'libturbojpeg.so.0()(64bit)'"
        );
        assert_eq!(help("apt", true).command_line(), "sudo apt install libqt6core6 libqt6widgets6");
        // Nothing to offer: an explanation instead.
        for unknown in [help("pacman", false), help("emerge", true)] {
            assert_eq!(unknown.command_line(), "");
            assert!(unknown.text.iter().any(|line| line.contains("csomagkezelő")));
        }
        assert_eq!(Language::of("de_AT"), Language::German);
        assert_eq!(Language::of("C"), Language::English);
        assert_eq!(Language::of(""), Language::English);
    }
}
