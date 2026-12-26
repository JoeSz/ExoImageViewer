// The program that shows the pictures of a folder in a grid: ExoImageBrowser gets the picture and jumps to it, every other one
// gets the folder.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::platform::split_command;

const OWN: &str = "exoimagebrowser";

/// Also with a version in its name, and as an AppImage.
fn is_own(program: &OsStr) -> bool {
    let name = Path::new(program).file_name().unwrap_or_default();
    name.to_string_lossy().to_lowercase().starts_with(OWN)
}

/// The program and its arguments. `chosen`: the command from the settings, perhaps with arguments.
pub fn command(chosen: &str, picture: Option<&Path>, folder: &Path) -> Vec<OsString> {
    with_place(split_command(chosen).into_iter().map(OsString::from).collect(), picture, folder)
}

/// The same for a program that was found.
pub fn found(program: &Path, picture: Option<&Path>, folder: &Path) -> Vec<OsString> {
    with_place(vec![program.as_os_str().to_os_string()], picture, folder)
}

fn with_place(mut command: Vec<OsString>, picture: Option<&Path>, folder: &Path) -> Vec<OsString> {
    let own = command.first().is_some_and(|program| is_own(program));
    match picture.filter(|_| own) {
        Some(picture) => command.extend(["--select".into(), picture.as_os_str().to_os_string()]),
        None => command.push(folder.as_os_str().to_os_string()),
    }
    command
}

/// ExoImageBrowser, if none is set: beside the viewer, in its own folder next to that of the viewer (exoimageviewer/linux and
/// exoimagebrowser/linux), or where the system looks for programs.
pub fn look_for(viewer: &Path, search: Option<&OsStr>) -> Option<PathBuf> {
    let name = format!("{OWN}{}", std::env::consts::EXE_SUFFIX);
    let folder = viewer.parent()?;
    let mut places = vec![folder.join(&name)];
    if let (Some(system), Some(all)) = (folder.file_name(), folder.parent().and_then(Path::parent)) {
        places.push(all.join(OWN).join(system).join(&name));
    }
    // (Only whole paths: what lies in the current folder must not be started by its name.)
    let in_path =
        search.map(std::env::split_paths).into_iter().flatten().filter(|folder| folder.is_absolute());
    places.extend(in_path.map(|folder| folder.join(&name)));
    places.into_iter().find(|place| place.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, touch};

    fn words(command: &[OsString]) -> Vec<String> {
        command.iter().map(|word| word.to_string_lossy().into_owned()).collect()
    }

    const PICTURE: &str = "/a b/c.jpg";

    fn started(chosen: &str, picture: Option<&str>) -> Vec<String> {
        words(&command(chosen, picture.map(Path::new), Path::new("/a b")))
    }

    #[test]
    fn another_browser_still_gets_the_folder() {
        assert_eq!(started("photo-browser --grid", Some(PICTURE)), ["photo-browser", "--grid", "/a b"]);
        assert_eq!(
            started("/opt/exoimagebrowser/other", Some(PICTURE)),
            ["/opt/exoimagebrowser/other", "/a b"]
        );
    }

    #[test]
    fn the_own_browser_jumps_to_the_picture() {
        for program in
            ["exoimagebrowser", "/opt/ExoImageBrowser.exe", "/x/exoimagebrowser-0.2.0-linux-x86_64.AppImage"]
        {
            assert_eq!(started(program, Some(PICTURE)), [program, "--select", PICTURE]);
            assert_eq!(started(program, None), [program, "/a b"]);
        }
        let place = Path::new("/my programs/exoimagebrowser");
        assert_eq!(
            words(&found(place, Some(Path::new(PICTURE)), Path::new("/a b"))),
            ["/my programs/exoimagebrowser", "--select", PICTURE]
        );
    }

    #[test]
    fn looked_for_beside_the_viewer_first() {
        let dir = temp_dir("own-browser");
        let name = format!("{OWN}{}", std::env::consts::EXE_SUFFIX);
        let viewer = dir.join("exoimageviewer/linux/exoimageviewer");
        let (in_path, own, beside) = (
            dir.join("bin").join(&name),
            dir.join("exoimagebrowser/linux").join(&name),
            viewer.with_file_name(&name),
        );
        let search = std::env::join_paths([PathBuf::from("relative"), dir.join("bin")]).unwrap();
        assert_eq!(look_for(&viewer, Some(&search)), None);
        for place in [in_path, own, beside] {
            std::fs::create_dir_all(place.parent().unwrap()).unwrap();
            touch(&place);
            assert_eq!(look_for(&viewer, Some(&search)), Some(place));
        }
    }
}
