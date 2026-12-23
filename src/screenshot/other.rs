// Screenshots by another program of the system: the one the user wrote into the settings, or, on a desktop whose portal
// takes no screenshots, one of the known ones.

use image::RgbaImage;

use super::spectacle::in_path;
use crate::platform::ShotMode;

/// Program, then its arguments for all monitors, the active window and an area. (None of them takes one monitor: all.)
type Known = (&'static str, [&'static [&'static str]; 3]);

const KNOWN: [Known; 5] = [
    // Hyprland, Sway and others
    ("grim", [&["grim", "{file}"], &[], &["sh", "-c", "exec grim -g \"$(slurp)\" \"$0\"", "{file}"]]),
    (
        "gnome-screenshot",
        [
            &["gnome-screenshot", "-f", "{file}"],
            &["gnome-screenshot", "-w", "-f", "{file}"],
            &["gnome-screenshot", "-a", "-f", "{file}"],
        ],
    ),
    (
        "xfce4-screenshooter",
        [
            &["xfce4-screenshooter", "-f", "-s", "{file}"],
            &["xfce4-screenshooter", "-w", "-s", "{file}"],
            &["xfce4-screenshooter", "-r", "-s", "{file}"],
        ],
    ),
    (
        "spectacle",
        [
            &["spectacle", "-b", "-n", "-f", "-o", "{file}"],
            &["spectacle", "-b", "-n", "-a", "-o", "{file}"],
            &["spectacle", "-b", "-n", "-r", "-o", "{file}"],
        ],
    ),
    (
        "scrot",
        [&["scrot", "-o", "{file}"], &["scrot", "-u", "-o", "{file}"], &["scrot", "-s", "-o", "{file}"]],
    ),
];

/// The command of the first known program that is installed and can take this.
pub fn installed(mode: ShotMode) -> Option<Vec<String>> {
    known(mode, &|name| in_path(name, std::env::var_os("PATH")))
}

fn known(mode: ShotMode, there: &dyn Fn(&str) -> bool) -> Option<Vec<String>> {
    let kind = match mode {
        ShotMode::AllScreens | ShotMode::CurrentScreen => 0,
        ShotMode::ActiveWindow => 1,
        ShotMode::Region => 2,
    };
    let able = |(name, commands): &&Known| !commands[kind].is_empty() && there(name);
    KNOWN.iter().find(able).map(|(_, commands)| commands[kind].iter().map(|word| word.to_string()).collect())
}

/// Runs the command and reads the picture it saved. Without {file} the name comes last.
pub fn capture(words: &[String], mode: ShotMode) -> Result<RgbaImage, String> {
    // In the runtime folder (RAM): the picture never touches the disk.
    let folder =
        std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let file = folder.join(format!("exoimageviewer-other-{}.png", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let what = match mode {
        ShotMode::AllScreens => "all",
        ShotMode::CurrentScreen => "monitor",
        ShotMode::ActiveWindow => "window",
        ShotMode::Region => "area",
    };
    let name = file.to_string_lossy();
    let mut words: Vec<String> =
        words.iter().map(|word| word.replace("{file}", &name).replace("{what}", what)).collect();
    if words.is_empty() {
        return Err("no program for screenshots in the settings".into());
    }
    if !words.iter().any(|word| word.contains(name.as_ref())) {
        words.push(name.to_string());
    }
    let status = std::process::Command::new(&words[0])
        .args(&words[1..])
        .stdin(std::process::Stdio::null())
        .status()
        .map_err(|err| format!("{}: {err}", words[0]))?;
    let result = if file.exists() {
        // By its content: some programs write JPEG or WebP whatever the name says.
        image::ImageReader::open(&file)
            .and_then(image::ImageReader::with_guessed_format)
            .map_err(|err| err.to_string())
            .and_then(|reader| reader.decode().map_err(|err| err.to_string()))
            .map(|image| image.to_rgba8())
    } else if status.success() {
        Err(format!("{}: no picture was saved", words[0]))
    } else {
        // Also an area that was cancelled.
        Err(format!("{}: {status}", words[0]))
    };
    let _ = std::fs::remove_file(&file);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_command_and_known_programs() {
        let folder = crate::test_fixtures::temp_dir("othershot");
        let picture = folder.join("a b.png");
        RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255])).save(&picture).unwrap();
        let run = |command: &str, mode| capture(&crate::platform::split_command(command), mode);
        let copy = format!("cp \"{}\"", picture.display());
        assert_eq!(run(&copy, ShotMode::AllScreens).unwrap().dimensions(), (3, 2));
        assert_eq!(run(&format!("{copy} {{file}}"), ShotMode::Region).unwrap().dimensions(), (3, 2));
        // {what} tells which part is wanted.
        let named = format!("cp \"{}\" {{file}}", folder.join("{what}.png").display());
        assert!(run(&named, ShotMode::ActiveWindow).is_err());
        std::fs::copy(&picture, folder.join("window.png")).unwrap();
        assert!(run(&named, ShotMode::ActiveWindow).is_ok());
        assert!(run("true", ShotMode::AllScreens).unwrap_err().contains("no picture"));
        assert!(run("exo-no-such-program", ShotMode::AllScreens).is_err());
        assert!(run("", ShotMode::AllScreens).is_err());

        let first =
            |mode, names: &[&str]| known(mode, &|name| names.contains(&name)).map(|words| words[0].clone());
        assert_eq!(first(ShotMode::CurrentScreen, &["scrot", "grim"]).as_deref(), Some("grim"));
        // grim knows no windows.
        assert_eq!(first(ShotMode::ActiveWindow, &["scrot", "grim"]).as_deref(), Some("scrot"));
        assert_eq!(first(ShotMode::Region, &["grim"]).as_deref(), Some("sh"));
        assert_eq!(first(ShotMode::AllScreens, &[]), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
