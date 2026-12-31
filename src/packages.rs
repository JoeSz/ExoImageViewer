// Linux: how a missing library is installed with the package manager of the system. Used by the starter (src/starter.rs,
// before the program itself runs) and by the page "Status" of the settings (mpv).

use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Mutex, PoisonError};

/// The command without "sudo". Empty when it is not known how to get them.
pub fn install_command(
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
        ("libmpv", "mpv"),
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
    [
        ("libfontconfig", "libfontconfig1"),
        ("libstdc++", "libstdc++6"),
        ("libgcc_s", "libgcc-s1"),
        ("libmpv", "libmpv2"),
    ]
    .iter()
    .find(|(start, _)| library.starts_with(start))
    .map(|(_, package)| (*package).to_string())
}

pub fn in_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|folder| folder.join(name).is_file()))
}

/// What `missing_formats` found; asking the system takes a moment.
static FORMATS: Mutex<Option<Vec<Vec<String>>>> = Mutex::new(None);

/// Fedora leaves out some video formats, HEVC among them, which many phones record: the commands that add them, without
/// "sudo". They replace nothing. Empty: nothing is missing, or it is another system.
pub fn missing_formats() -> Vec<Vec<String>> {
    let mut known = FORMATS.lock().unwrap_or_else(PoisonError::into_inner);
    known
        .get_or_insert_with(|| {
            if !in_path("dnf") {
                return Vec::new();
            }
            let system = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
            format_commands(&system, &|package| {
                let mut ask = Command::new("rpm");
                ask.args(["-q", package]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                ask.status().is_ok_and(|status| status.success())
            })
        })
        .clone()
}

/// Something may have been installed since.
pub fn ask_again() {
    *FORMATS.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

fn format_commands(os_release: &str, installed: &dyn Fn(&str) -> bool) -> Vec<Vec<String>> {
    let value = |key: &str| {
        let line = os_release.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
        line.map(|value| value.trim_matches('"')).unwrap_or_default()
    };
    let version = value("VERSION_ID");
    let is_number = !version.is_empty() && version.chars().all(|c| c.is_ascii_digit());
    if value("ID") != "fedora"
        || !is_number
        || !installed("libavcodec-free")
        || installed("libavcodec-freeworld")
    {
        return Vec::new();
    }
    let source = "rpmfusion-free-release";
    let address = format!("https://mirrors.rpmfusion.org/free/fedora/{source}-{version}.noarch.rpm");
    let install = |what: &str| ["dnf", "install", what].map(String::from).to_vec();
    let mut commands = vec![install("libavcodec-freeworld")];
    if !installed(source) {
        commands.insert(0, install(&address));
    }
    commands
}

/// Ready to be pasted into a terminal.
pub fn command_line(command: &[String]) -> String {
    if command.is_empty() {
        return String::new();
    }
    format!("sudo {}", quoted(command))
}

/// Several commands, one after the other.
pub fn command_lines(commands: &[Vec<String>]) -> String {
    commands.iter().map(|command| command_line(command)).collect::<Vec<_>>().join(" && ")
}

fn quoted(command: &[String]) -> String {
    let words = command.iter().map(|word| {
        let plain = word.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+/:".contains(c));
        if plain {
            word.clone()
        } else {
            format!("'{word}'")
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// The same command without questions. The switch stands before the names: zypper takes a "-y" behind
/// them for one more package.
fn unattended(command: &[String]) -> Vec<String> {
    let mut command = command.to_vec();
    let (at, switch) = match command.first().map(String::as_str) {
        Some("zypper") => (1, "--non-interactive"),
        Some("pacman") => (2, "--noconfirm"),
        _ => (2, "-y"),
    };
    command.insert(at.min(command.len()), switch.to_string());
    command
}

/// Runs the command as the administrator. In a terminal the package manager asks its own questions.
pub fn install(command: &[String], in_terminal: bool) -> std::io::Result<ExitStatus> {
    if in_terminal {
        return Command::new("sudo").args(command).status();
    }
    // Nobody can answer there.
    Command::new("pkexec").args(unattended(command)).stdin(Stdio::null()).status()
}

/// The same for several commands: the password is asked for once. It ends with the first one that fails.
pub fn install_all(commands: &[Vec<String>]) -> std::io::Result<ExitStatus> {
    if let [command] = commands {
        return install(command, false);
    }
    let lines: Vec<String> = commands.iter().map(|command| quoted(&unattended(command))).collect();
    Command::new("pkexec").args(["sh", "-c", &lines.join(" && ")]).stdin(Stdio::null()).status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpv_on_every_system() {
        let line = |manager: &'static str| {
            let names = ["libmpv.so.2".to_string()];
            command_line(&install_command(&names, &move |name| name == manager, &|_| true))
        };
        assert_eq!(line("pacman"), "sudo pacman -S --needed mpv");
        assert_eq!(line("apt"), "sudo apt install libmpv2");
        assert_eq!(line("dnf"), "sudo dnf install 'libmpv.so.2()(64bit)'");
        assert_eq!(line("zypper"), "sudo zypper install 'libmpv.so.2()(64bit)'");
        assert_eq!(line("emerge"), "");
    }

    #[test]
    fn formats_that_fedora_leaves_out() {
        let fedora = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=44\nVERSION_CODENAME=\"\"\n";
        let lines = |system: &str, there: &[&str]| {
            command_lines(&format_commands(system, &|package| there.contains(&package)))
        };
        assert_eq!(
            lines(fedora, &["libavcodec-free"]),
            "sudo dnf install https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-44.noarch.rpm \
             && sudo dnf install libavcodec-freeworld"
        );
        assert_eq!(
            lines(fedora, &["libavcodec-free", "rpmfusion-free-release"]),
            "sudo dnf install libavcodec-freeworld"
        );
        // Complete already: with the additional package, or with the ffmpeg of RPM Fusion.
        assert_eq!(lines(fedora, &["libavcodec-free", "libavcodec-freeworld"]), "");
        assert_eq!(lines(fedora, &[]), "");
        assert_eq!(lines("ID=nobara\nVERSION_ID=43\n", &["libavcodec-free"]), "");
        assert_eq!(lines("ID=fedora\nVERSION_ID=\"4;x\"\n", &["libavcodec-free"]), "");
    }

    #[test]
    fn no_questions_without_a_terminal() {
        let line = |command: &str| {
            let command: Vec<String> = command.split(' ').map(String::from).collect();
            unattended(&command).join(" ")
        };
        assert_eq!(line("pacman -S --needed mpv"), "pacman -S --noconfirm --needed mpv");
        assert_eq!(line("apt install libmpv2"), "apt install -y libmpv2");
        assert_eq!(line("dnf install mpv-libs"), "dnf install -y mpv-libs");
        assert_eq!(line("zypper install libmpv2"), "zypper --non-interactive install libmpv2");
    }
}
