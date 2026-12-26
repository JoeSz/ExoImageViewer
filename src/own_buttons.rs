// The buttons that the user adds to the toolbar: any program, with the shown file or without it. Here: what is started, and
// the icon and the name that a program brings along. The window's part is app/toolbar.rs.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use image::{DynamicImage, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::platform::split_command;

/// Side of the kept icons (sharp up to a scale of 200 %).
const SIDE: u32 = 64;
/// The resources of a program are read at most so far.
const MOST_RESOURCES: u64 = 256 << 20;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnButton {
    /// Never used twice, so a place in the toolbar never belongs to another button.
    pub id: u32,
    pub name: String,
    pub program: String,
    /// `{file}`: the shown file, `{folder}`: its folder.
    pub arguments: String,
    /// A picture for the button; "" = the icon of the program.
    pub icon: String,
}

impl OwnButton {
    /// Its name in the list of the toolbar's buttons.
    pub fn key(&self) -> String {
        format!("own-{}", self.id)
    }

    pub fn title(&self) -> String {
        if self.name.trim().is_empty() {
            name_of(Path::new(self.program.trim()))
        } else {
            self.name.trim().to_string()
        }
    }

    /// It works with the shown file.
    pub fn needs_file(&self) -> bool {
        self.arguments.contains("{file}") || self.arguments.contains("{folder}")
    }

    /// The program and its arguments. (A path with spaces stays one argument, with or without quotes.)
    pub fn command(&self, file: Option<&Path>) -> Option<(String, Vec<String>)> {
        // ("program" may have arguments of its own, as in the list of the programs.)
        let mut parts = split_command(&self.program).into_iter();
        let program = parts.next()?;
        let path = |path: Option<&Path>| path.map(|p| p.display().to_string()).unwrap_or_default();
        let (file, folder) = (path(file), path(file.and_then(Path::parent)));
        // Not one after the other: a file may be called "{folder}".
        let fill = |part: String| {
            let with_file = |text: &str| text.replace("{file}", &file);
            part.split("{folder}").map(with_file).collect::<Vec<_>>().join(&folder)
        };
        let arguments = split_command(&self.arguments).into_iter().map(fill);
        Some((program, parts.chain(arguments).collect()))
    }

    /// Its picture as it is kept: the chosen one, or that of the program.
    pub fn find_icon(&self) -> Option<RgbaImage> {
        if !self.icon.trim().is_empty() {
            return from_picture(&crate::settings::expand_home(self.icon.trim()));
        }
        let program = split_command(&self.program).into_iter().next()?;
        look_at(Path::new(&program)).icon
    }
}

/// What a program says about itself.
#[derive(Default)]
pub struct Found {
    pub name: String,
    pub program: String,
    pub arguments: String,
    pub icon: Option<RgbaImage>,
}

/// "gimp-3.exe": "Gimp-3"
fn name_of(program: &Path) -> String {
    let stem = program.file_stem().unwrap_or_default().to_string_lossy();
    let mut letters = stem.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// A program that was chosen in the file dialog (Linux: also an entry of the start menu, *.desktop).
pub fn look_at(path: &Path) -> Found {
    #[cfg(target_os = "linux")]
    if let Some(found) = desktop::look_at(path, &desktop::data_folders()) {
        return found;
    }
    let icon = std::fs::File::open(path).ok().and_then(icon_in_program).map(|icon| fitted(&icon));
    Found { name: name_of(path), program: path.display().to_string(), arguments: "{file}".into(), icon }
}

pub fn from_picture(path: &Path) -> Option<RgbaImage> {
    crate::image_io::load_image(path).ok().map(|image| fitted(&image.into_image()))
}

/// In a square, whole and in the middle.
fn fitted(image: &DynamicImage) -> RgbaImage {
    let small = if image.width().max(image.height()) == SIDE {
        image.to_rgba8()
    } else {
        image.resize(SIDE, SIDE, image::imageops::FilterType::Lanczos3).to_rgba8()
    };
    let mut square = RgbaImage::new(SIDE, SIDE);
    let place = |side: u32| i64::from((SIDE - side) / 2);
    image::imageops::replace(&mut square, &small, place(small.width()), place(small.height()));
    square
}

// ---------------------------------------------------------------------------------------------------------------
// Windows programs: the first group of icons in the resources, as Explorer shows it. (Read by hand: this way it is the same
// code on every system, and tested.)

fn number(data: &[u8], at: usize, bytes: usize) -> Option<usize> {
    let part = data.get(at..at.checked_add(bytes)?)?;
    Some(part.iter().rev().fold(0, |value, byte| value << 8 | usize::from(*byte)))
}

fn read_at(file: &mut (impl Read + Seek), at: u64, count: u64) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut data = Vec::new();
    file.take(count).read_to_end(&mut data).ok()?;
    Some(data)
}

/// The resources of a program, and the address at which they lie in the memory.
struct Resources {
    data: Vec<u8>,
    address: usize,
}

impl Resources {
    fn read(file: &mut (impl Read + Seek)) -> Option<Resources> {
        let start = read_at(file, 0, 64)?;
        if !start.starts_with(b"MZ") {
            return None;
        }
        let head = read_at(file, number(&start, 0x3c, 4)? as u64, 4096)?;
        if !head.starts_with(b"PE\0\0") {
            return None;
        }
        let (sections, optional) = (number(&head, 6, 2)?, number(&head, 20, 2)?);
        // (32 or 64 bits; the third entry of the table is that of the resources.)
        let table = 24 + if number(&head, 24, 2)? == 0x20b { 112 } else { 96 };
        let address = number(&head, table + 16, 4)?;
        (0..sections).map(|index| 24 + optional + index * 40).find_map(|at| {
            let (size, place) = (number(&head, at + 8, 4)?, number(&head, at + 12, 4)?);
            let (kept, offset) = (number(&head, at + 16, 4)?, number(&head, at + 20, 4)?);
            if address == 0 || !(place..place + size.max(kept)).contains(&address) {
                return None;
            }
            let skip = address - place;
            let count = (kept.checked_sub(skip)? as u64).min(MOST_RESOURCES);
            Some(Resources { data: read_at(file, (offset + skip) as u64, count)?, address })
        })
    }

    /// The entries of a folder: number, and where it goes on.
    fn entries(&self, folder: usize) -> Vec<(usize, usize)> {
        let count = |at| number(&self.data, folder + at, 2).unwrap_or(0);
        (0..count(12) + count(14))
            .map_while(|index| {
                let at = folder + 16 + index * 8;
                Some((number(&self.data, at, 4)?, number(&self.data, at + 4, 4)?))
            })
            .collect()
    }

    /// The first (or this) one of a kind, in its first language.
    fn find(&self, kind: usize, id: Option<usize>) -> Option<&[u8]> {
        const FOLDER: usize = 1 << 31;
        let inside = |(_, at): (usize, usize)| (at & FOLDER != 0).then_some(at & !FOLDER);
        let ids = inside(self.entries(0).into_iter().find(|(found, _)| *found == kind)?)?;
        let languages =
            inside(self.entries(ids).into_iter().find(|(found, _)| id.is_none_or(|id| id == *found))?)?;
        let (_, entry) = *self.entries(languages).first()?;
        let place = number(&self.data, entry, 4)?.checked_sub(self.address)?;
        self.data.get(place..place.checked_add(number(&self.data, entry + 4, 4)?)?)
    }
}

fn icon_in_program(mut file: impl Read + Seek) -> Option<DynamicImage> {
    const ICON: usize = 3;
    const GROUP: usize = 14;
    let resources = Resources::read(&mut file)?;
    let group = resources.find(GROUP, None)?;
    // Sizes from 1 to 255, 0 = 256; the largest, and of those the one with the most colours.
    let sizes = (0..number(group, 4, 2)?).filter_map(|index| {
        let at = 6 + index * 14;
        let side = match number(group, at, 1)? {
            0 => 256,
            side => side,
        };
        Some((side, number(group, at + 6, 2)?, number(group, at + 12, 2)?, group.get(at..at + 8)?))
    });
    let (.., id, look) = sizes.max_by_key(|(side, bits, ..)| (*side, *bits))?;
    let icon = resources.find(ICON, Some(id))?;
    // One picture as an .ico file: head, the same line as in the group (only the place is another one), content.
    let mut file = vec![0, 0, 1, 0, 1, 0];
    file.extend(look);
    file.extend((icon.len() as u32).to_le_bytes());
    file.extend(22u32.to_le_bytes());
    file.extend(icon);
    image::load_from_memory_with_format(&file, ImageFormat::Ico).ok()
}

// ---------------------------------------------------------------------------------------------------------------
// Linux: the entries of the start menu know the name and the icon of a program

#[cfg(target_os = "linux")]
mod desktop {
    use super::*;
    use std::path::PathBuf;

    #[derive(Default)]
    struct Entry {
        name: String,
        command: String,
        icon: String,
        hidden: bool,
    }

    /// Where the system keeps entries and icons.
    pub fn data_folders() -> Vec<PathBuf> {
        let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"));
        let own = set("XDG_DATA_HOME").map(PathBuf::from).or(home);
        let all = set("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let mut folders: Vec<PathBuf> = own.into_iter().chain(std::env::split_paths(&all)).collect();
        for more in ["/usr/share", "/var/lib/flatpak/exports/share"].map(PathBuf::from) {
            if !folders.contains(&more) {
                folders.push(more);
            }
        }
        folders
    }

    fn read(path: &Path) -> Option<Entry> {
        let text = std::fs::read_to_string(path).ok()?;
        let lines = text.lines().skip_while(|line| line.trim() != "[Desktop Entry]").skip(1);
        let mut entry = Entry::default();
        for (key, value) in
            lines.take_while(|line| !line.starts_with('[')).filter_map(|line| line.split_once('='))
        {
            let value = value.trim();
            match key.trim() {
                "Name" => entry.name = value.into(),
                "Exec" => entry.command = value.into(),
                "Icon" => entry.icon = value.into(),
                "NoDisplay" | "Hidden" => entry.hidden |= value == "true",
                _ => {}
            }
        }
        (!entry.command.is_empty()).then_some(entry)
    }

    /// The entry itself was chosen, or one of them starts this program.
    pub fn look_at(path: &Path, folders: &[PathBuf]) -> Option<Found> {
        if path.extension().is_some_and(|ext| ext == "desktop") {
            let entry = read(path)?;
            let mut parts = split_command(&entry.command).into_iter();
            let program = parts.next()?;
            // "%U" and the like stand for the files; "@@" is only for Flatpak.
            let arguments = parts.filter_map(|part| match part.as_str() {
                "%f" | "%F" | "%u" | "%U" => Some("{file}".to_string()),
                part if part.starts_with('%') || part.starts_with("@@") => None,
                part if part.contains(' ') => Some(format!("\"{part}\"")),
                _ => Some(part),
            });
            let arguments = arguments.collect::<Vec<_>>().join(" ");
            return Some(Found { icon: icon(&entry.icon, folders), name: entry.name, program, arguments });
        }
        let name = path.file_name()?;
        let starts_it = |entry: &Entry| {
            split_command(&entry.command)
                .first()
                .is_some_and(|first| Path::new(first).file_name() == Some(name))
        };
        let entries = folders.iter().flat_map(|folder| {
            let files = std::fs::read_dir(folder.join("applications")).into_iter().flatten().flatten();
            files.map(|file| file.path()).filter(|file| file.extension().is_some_and(|ext| ext == "desktop"))
        });
        // The one that is seen in the menu, with the shortest command ("gimp %U", not "gimp --new-window").
        let entry = entries
            .filter_map(|file| read(&file))
            .filter(starts_it)
            .min_by_key(|entry| (entry.hidden, split_command(&entry.command).len(), entry.command.len()))?;
        let arguments = "{file}".to_string();
        Some(Found {
            icon: icon(&entry.icon, folders),
            name: entry.name,
            program: path.display().to_string(),
            arguments,
        })
    }

    /// An icon by its name in the themes of the system, or by its path.
    fn icon(name: &str, folders: &[PathBuf]) -> Option<RgbaImage> {
        if name.starts_with('/') {
            return from_picture(Path::new(name));
        }
        if name.is_empty() || name.contains('/') {
            return None;
        }
        const PLACES: [&str; 9] = [
            "scalable/apps",
            "256x256/apps",
            "128x128/apps",
            "64x64/apps",
            "apps/64",
            "48x48/apps",
            "apps/48",
            "32x32/apps",
            "apps/32",
        ];
        const THEMES: [&str; 5] = ["hicolor", "breeze", "Papirus", "Adwaita", "gnome"];
        let named = |folder: PathBuf| {
            ["svg", "png"].map(|ending| folder.join(format!("{name}.{ending}"))).into_iter()
        };
        let in_themes = THEMES.iter().flat_map(|theme| {
            let at = move |folder: &PathBuf| folder.join("icons").join(theme);
            folders.iter().map(at).flat_map(|theme| PLACES.map(|place| theme.join(place)))
        });
        let loose = folders.iter().map(|folder| folder.join("pixmaps"));
        in_themes
            .chain(loose)
            .flat_map(named)
            .filter(|file| file.is_file())
            .find_map(|file| from_picture(&file))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn name_and_icon_come_from_the_start_menu() {
            let dir = crate::test_fixtures::temp_dir("own-buttons-desktop");
            let (menu, icons) = (dir.join("applications"), dir.join("icons/hicolor/64x64/apps"));
            std::fs::create_dir_all(&menu).unwrap();
            std::fs::create_dir_all(&icons).unwrap();
            RgbaImage::from_pixel(64, 64, image::Rgba([1, 2, 3, 255]))
                .save(icons.join("painter.png"))
                .unwrap();
            let write = |name: &str, more: &str| {
                let text = format!("[Desktop Entry]\nName=Painter {name}\nIcon=painter\n{more}\n[Desktop Action x]\nExec=no\n");
                std::fs::write(menu.join(format!("{name}.desktop")), text).unwrap();
            };
            write("a", "Exec=painter --new %U");
            write("b", "Exec=/usr/bin/painter %U");
            write("c", "Exec=painter\nNoDisplay=true");
            write("d", "Exec=/usr/bin/run --command=\"the painter\" org.Painter @@u %U @@");
            let folders = [dir.clone()];
            let found = look_at(Path::new("/opt/bin/painter"), &folders).unwrap();
            assert_eq!((found.name.as_str(), found.program.as_str()), ("Painter b", "/opt/bin/painter"));
            assert_eq!(found.icon.unwrap().get_pixel(5, 5).0, [1, 2, 3, 255]);
            let found = look_at(&menu.join("d.desktop"), &folders).unwrap();
            assert_eq!(
                (found.program.as_str(), found.arguments.as_str()),
                ("/usr/bin/run", "\"--command=the painter\" org.Painter {file}")
            );
            assert!(look_at(Path::new("/opt/bin/other"), &folders).is_none());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(program: &str, arguments: &str) -> OwnButton {
        let (program, arguments) = (program.to_string(), arguments.to_string());
        OwnButton { id: 3, program, arguments, ..OwnButton::default() }
    }

    #[test]
    fn the_file_takes_its_place() {
        let file = Path::new("/my photos/{folder} a.jpg");
        let run = |arguments: &str| button("paint --quiet", arguments).command(Some(file)).unwrap();
        let (program, arguments) = run("--in={folder} \"{file}\" {file} \"two words\"");
        assert_eq!(program, "paint");
        assert_eq!(
            arguments,
            [
                "--quiet",
                "--in=/my photos",
                "/my photos/{folder} a.jpg",
                "/my photos/{folder} a.jpg",
                "two words"
            ]
        );
        assert_eq!(run("").1, ["--quiet"]);
        assert!(button("", "{file}").command(Some(file)).is_none());
        assert!(button("a", "{file}").needs_file() && !button("a", "--new").needs_file());
        assert_eq!(
            (button("/usr/bin/gimp", "").title(), button("a", "").key()),
            ("Gimp".into(), "own-3".into())
        );
    }

    /// The smallest file with the parts that are read: one section with a group of two icons.
    fn program_with_icons(wide: bool) -> Vec<u8> {
        const ADDRESS: u32 = 0x3000;
        let icon = |side: u32, color: [u8; 4]| {
            let mut png = std::io::Cursor::new(Vec::new());
            RgbaImage::from_pixel(side, side, image::Rgba(color))
                .write_to(&mut png, ImageFormat::Png)
                .unwrap();
            png.into_inner()
        };
        let icons = [icon(16, [200, 0, 0, 255]), icon(48, [0, 90, 0, 255])];
        let mut group = vec![0u8, 0, 1, 0, 2, 0];
        for (index, side) in [16u8, 48].into_iter().enumerate() {
            group.extend([side, side, 0, 0, 1, 0, 32, 0]);
            group.extend((icons[index].len() as u32).to_le_bytes());
            group.extend((index as u16 + 1).to_le_bytes());
        }
        // Folders: kinds (3, 14), numbers, languages; then the places, then the contents.
        let folder = |entries: &[(u32, u32)]| {
            let mut data = vec![0u8; 14];
            data.extend((entries.len() as u16).to_le_bytes());
            entries.iter().for_each(|(id, at)| {
                data.extend(id.to_le_bytes());
                data.extend(at.to_le_bytes());
            });
            data
        };
        const IN: u32 = 1 << 31;
        let (kinds, icon_ids, group_ids) = (32, 32, 24);
        let languages = kinds + icon_ids + group_ids;
        let places = languages + 3 * 24;
        let mut data = folder(&[(3, IN | kinds), (14, IN | (kinds + icon_ids))]);
        data.extend(folder(&[(1, IN | languages), (2, IN | (languages + 24))]));
        data.extend(folder(&[(1, IN | (languages + 48))]));
        (0..3).for_each(|n| data.extend(folder(&[(1033, places + n * 16)])));
        let mut at = places + 48;
        for content in [&icons[0], &icons[1], &group] {
            data.extend((ADDRESS + at).to_le_bytes());
            data.extend((content.len() as u32).to_le_bytes());
            data.extend([0; 8]);
            at += content.len() as u32;
        }
        [&icons[0], &icons[1], &group].into_iter().for_each(|content| data.extend(content));

        let table = if wide { 112 } else { 96 };
        let optional = table + 16 * 8;
        let mut file = b"MZ".to_vec();
        file.resize(0x3c, 0);
        file.extend(64u32.to_le_bytes());
        file.extend(b"PE\0\0\0\0\x01\0");
        file.resize(64 + 20, 0);
        file.extend((optional as u16).to_le_bytes());
        file.extend([0, 0]);
        let start = file.len();
        file.extend(if wide { 0x20bu16 } else { 0x10b }.to_le_bytes());
        file.resize(start + table + 16, 0);
        file.extend(ADDRESS.to_le_bytes());
        file.resize(start + optional, 0);
        let offset = file.len() as u32 + 40;
        file.extend(b".rsrc\0\0\0");
        for value in [data.len() as u32, ADDRESS, data.len() as u32, offset, 0, 0, 0, 0] {
            file.extend(value.to_le_bytes());
        }
        file.extend(data);
        file
    }

    #[test]
    fn the_largest_icon_of_a_windows_program_is_taken() {
        for wide in [false, true] {
            let file = program_with_icons(wide);
            let icon = icon_in_program(std::io::Cursor::new(&file)).unwrap();
            assert_eq!((icon.width(), icon.to_rgba8().get_pixel(3, 3).0), (48, [0, 90, 0, 255]));
            // Cut off anywhere: no icon, but no crash either.
            for length in (0..file.len()).step_by(7) {
                let _ = icon_in_program(std::io::Cursor::new(&file[..length]));
            }
        }
        assert!(icon_in_program(std::io::Cursor::new(b"#!/bin/sh")).is_none());
    }

    #[test]
    fn pictures_become_a_square() {
        let wide = DynamicImage::ImageRgba8(RgbaImage::from_pixel(200, 100, image::Rgba([9, 8, 7, 255])));
        let icon = fitted(&wide);
        assert_eq!((icon.dimensions(), icon.get_pixel(32, 32).0), ((64, 64), [9, 8, 7, 255]));
        assert_eq!(icon.get_pixel(32, 5).0[3], 0);
    }
}
