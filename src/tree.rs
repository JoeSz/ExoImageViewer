// The folder tree in the left sidebar: where it begins, which folders are open, and its rows. Reading the disk is left to the
// caller (`read_folder`, `roots`: not on the UI thread, a network folder may take its time). The window's part is app/tree.rs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// So many entries of a folder are looked at to find out whether it has folders in it; if it has more, it is assumed.
const LOOKED_AT: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Favorite,
    Home,
    Pictures,
    Drive,
}

/// Where the tree begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
}

/// A folder in another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    pub path: PathBuf,
    /// There are folders in it.
    pub more: bool,
}

/// A row of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub root: usize,
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub level: usize,
    /// None: there is nothing to open.
    pub open: Option<bool>,
    pub chosen: bool,
}

/// How paths are compared: Windows does not tell large and small letters apart.
fn key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// `path` lies in `folder` or is the same one: the parts of it below that.
fn below<'a>(path: &'a Path, folder: &Path) -> Option<Vec<std::path::Component<'a>>> {
    let mut parts = path.components();
    for part in folder.components() {
        let other = parts.next()?;
        if key(Path::new(&part)) != key(Path::new(&other)) {
            return None;
        }
    }
    Some(parts.collect())
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

#[derive(Debug, Default)]
pub struct Tree {
    roots: Vec<Root>,
    /// The folders that were read.
    read: HashMap<String, Vec<Child>>,
    open: HashSet<(usize, String)>,
    chosen: Option<(usize, PathBuf)>,
    /// Being read just now.
    asked: HashSet<String>,
}

impl Tree {
    pub fn new(roots: Vec<Root>) -> Tree {
        Tree { roots, ..Tree::default() }
    }

    /// Opens or closes a folder.
    pub fn toggle(&mut self, root: usize, path: &Path) {
        let place = (root, key(path));
        if !self.open.remove(&place) {
            self.open.insert(place);
        }
    }

    pub fn choose(&mut self, root: usize, path: &Path) {
        self.chosen = Some((root, path.to_path_buf()));
    }

    /// The folder whose pictures are shown: opens the way to it. True: something is other than before.
    pub fn follow(&mut self, folder: &Path) -> bool {
        if self.chosen.as_ref().is_some_and(|(_, chosen)| key(chosen) == key(folder)) {
            return false;
        }
        if self.roots.is_empty() {
            return false;
        }
        // Where the user is already, else the nearest beginning (a favourite folder keeps the way short).
        let inside = |root: &Root| below(folder, &root.path).is_some();
        let now = self.chosen.as_ref().map(|(root, _)| *root).filter(|root| inside(&self.roots[*root]));
        let near = self.roots.iter().enumerate().filter(|(_, root)| inside(root));
        let nearest =
            near.rev().max_by_key(|(_, root)| root.path.components().count()).map(|(place, _)| place);
        let root = now.or(nearest).unwrap_or_else(|| {
            // A network folder of Windows, for example.
            let path = folder.ancestors().last().unwrap_or(folder).to_path_buf();
            self.roots.push(Root { name: path.display().to_string(), path, kind: Kind::Drive });
            self.roots.len() - 1
        });
        let mut path = self.roots[root].path.clone();
        for part in below(folder, &path).unwrap_or_default() {
            self.open.insert((root, key(&path)));
            path.push(part);
        }
        self.chosen = Some((root, path));
        true
    }

    /// Open folders that have to be read; each is named only once.
    pub fn wanted(&mut self) -> Vec<PathBuf> {
        let mut wanted = Vec::new();
        for place in 0..self.roots.len() {
            let path = self.roots[place].path.clone();
            self.look_for_wanted(place, &path, &mut wanted);
        }
        wanted
    }

    fn look_for_wanted(&mut self, root: usize, folder: &Path, wanted: &mut Vec<PathBuf>) {
        let name = key(folder);
        if !self.open.contains(&(root, name.clone())) {
            return;
        }
        if !self.read.contains_key(&name) && self.asked.insert(name) {
            wanted.push(folder.to_path_buf());
        }
        for child in self.children(root, folder) {
            self.look_for_wanted(root, &child.path, wanted);
        }
    }

    pub fn filled(&mut self, folder: &Path, children: Vec<Child>) {
        self.asked.remove(&key(folder));
        self.read.insert(key(folder), children);
    }

    /// Everything is read again; what is open stays open.
    pub fn forget(&mut self) {
        self.asked.clear();
        self.read.clear();
    }

    /// What was read, and the way to the chosen folder even if it is a hidden one.
    fn children(&self, root: usize, folder: &Path) -> Vec<Child> {
        let mut children = self.read.get(&key(folder)).cloned().unwrap_or_default();
        if let Some((_, chosen)) = self.chosen.as_ref().filter(|(place, _)| *place == root) {
            if let Some(next) = below(chosen, folder).and_then(|parts| parts.first().copied()) {
                let path = folder.join(next);
                if !children.iter().any(|child| key(&child.path) == key(&path)) {
                    let more = key(&path) != key(chosen);
                    children.push(Child { path, more });
                    sort(&mut children);
                }
            }
        }
        children
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (place, root) in self.roots.iter().enumerate() {
            self.add(&mut rows, place, 0, &root.path, (&root.name, root.kind), true);
        }
        rows
    }

    fn add(
        &self,
        rows: &mut Vec<Row>,
        root: usize,
        level: usize,
        path: &Path,
        look: (&str, Kind),
        more: bool,
    ) {
        let open = self.open.contains(&(root, key(path)));
        let children = if open { self.children(root, path) } else { Vec::new() };
        // Known by now to have nothing in it.
        let empty = self.read.contains_key(&key(path)) && self.children(root, path).is_empty();
        rows.push(Row {
            root,
            path: path.to_path_buf(),
            name: look.0.to_string(),
            kind: look.1,
            level,
            open: (more && !empty).then_some(open),
            chosen: self.chosen.as_ref().is_some_and(|(at, chosen)| *at == root && key(chosen) == key(path)),
        });
        for child in children {
            self.add(rows, root, level + 1, &child.path, (&name_of(&child.path), Kind::Folder), child.more);
        }
    }
}

fn sort(children: &mut [Child]) {
    children.sort_by(|a, b| natord::compare_ignore_case(&name_of(&a.path), &name_of(&b.path)));
}

#[cfg(windows)]
fn is_hidden(entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Hidden or of the system.
    entry.metadata().is_ok_and(|meta| meta.file_attributes() & 0x6 != 0)
}

#[cfg(not(windows))]
fn is_hidden(entry: &std::fs::DirEntry) -> bool {
    entry.file_name().to_string_lossy().starts_with('.')
}

/// (A link to a folder counts, too.)
fn is_folder(entry: &std::fs::DirEntry) -> bool {
    match entry.file_type() {
        Ok(kind) if kind.is_symlink() => entry.path().is_dir(),
        Ok(kind) => kind.is_dir(),
        Err(_) => false,
    }
}

/// The folders in this one; none if it cannot be read. Takes time.
pub fn read_folder(folder: &Path) -> Vec<Child> {
    let folders = |folder: &Path| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.filter(|entry| is_folder(entry) && !is_hidden(entry)).map(|entry| entry.path())
    };
    let has_more = |folder: &Path| {
        let mut seen = 0;
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.take(LOOKED_AT).any(|entry| {
            seen += 1;
            seen == LOOKED_AT || (is_folder(&entry) && !is_hidden(&entry))
        })
    };
    let mut children: Vec<Child> =
        folders(folder).map(|path| Child { more: has_more(&path), path }).collect();
    sort(&mut children);
    children
}

/// Where the tree begins on this computer: the favourite folders, the user's own ones, the drives. Takes time.
pub fn roots(favorites: &[PathBuf]) -> Vec<Root> {
    let mut roots: Vec<Root> = Vec::new();
    let mut add = |path: &Path, name: Option<String>, kind| {
        let known = roots.iter().any(|root: &Root| root.kind == kind && key(&root.path) == key(path));
        if !known && path.is_dir() {
            roots.push(Root { path: path.to_path_buf(), name: name.unwrap_or_else(|| name_of(path)), kind });
        }
    };
    for favorite in favorites {
        add(favorite, None, Kind::Favorite);
    }
    if let Some(user) = directories::UserDirs::new() {
        if let Some(pictures) = user.picture_dir() {
            add(pictures, None, Kind::Pictures);
        }
        add(user.home_dir(), None, Kind::Home);
    }
    for (path, name) in drives() {
        add(&path, Some(name), Kind::Drive);
    }
    roots
}

#[cfg(windows)]
fn drives() -> Vec<(PathBuf, String)> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    use windows_sys::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};
    /// `GetDriveTypeW`: a drive of the network.
    const REMOTE: u32 = 4;
    // SAFETY: only calls that ask the system, with buffers of the lengths that are given.
    let letters = unsafe {
        // (No window "There is no disk in the drive".)
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut());
        GetLogicalDrives()
    };
    let mut drives = Vec::new();
    for letter in
        ('A'..='Z').enumerate().filter(|(place, _)| letters & (1 << place) != 0).map(|(_, letter)| letter)
    {
        let path = format!("{letter}:\\");
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut label = [0u16; 261];
        // SAFETY: as above; `wide` ends with a zero.
        let (remote, there) = unsafe {
            let remote = GetDriveTypeW(wide.as_ptr()) == REMOTE;
            // (Asking a network drive that is gone takes half a minute: it is offered by its letter.)
            let (none, no_text) = (std::ptr::null_mut(), std::ptr::null_mut());
            let there = !remote
                && GetVolumeInformationW(
                    wide.as_ptr(),
                    label.as_mut_ptr(),
                    261,
                    none,
                    none,
                    none,
                    no_text,
                    0,
                ) != 0;
            (remote, there)
        };
        // An empty card reader has a letter, too.
        if !remote && !there {
            continue;
        }
        let end = label.iter().position(|unit| *unit == 0).unwrap_or(0);
        let label = String::from_utf16_lossy(&label[..end]);
        let name = if label.is_empty() { format!("{letter}:") } else { format!("{label} ({letter}:)") };
        drives.push((PathBuf::from(path), name));
    }
    drives
}

/// What is plugged in, then the whole disk.
#[cfg(not(windows))]
fn drives() -> Vec<(PathBuf, String)> {
    let user = std::env::var("USER").unwrap_or_default();
    let mounted = if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Volumes")]
    } else {
        ["/run/media", "/media"].iter().map(|place| Path::new(place).join(&user)).collect()
    };
    let inside = mounted.iter().flat_map(|place| std::fs::read_dir(place).into_iter().flatten().flatten());
    let mut drives: Vec<(PathBuf, String)> = inside
        .map(|entry| (entry.path(), name_of(&entry.path())))
        .filter(|(path, _)| path.is_dir())
        .collect();
    drives.sort_by(|a, b| natord::compare_ignore_case(&a.1, &b.1));
    drives.push((PathBuf::from("/"), "/".into()));
    drives
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    fn root(path: &Path, kind: Kind) -> Root {
        Root { path: path.to_path_buf(), name: name_of(path), kind }
    }

    /// Reads until nothing is missing.
    fn fill(tree: &mut Tree) {
        loop {
            let wanted = tree.wanted();
            if wanted.is_empty() {
                return;
            }
            for folder in wanted {
                let children = read_folder(&folder);
                tree.filled(&folder, children);
            }
        }
    }

    /// "photos+", "  2025": the names with their levels; "+" can be opened, "-" is open, "*" is the chosen one.
    fn seen(tree: &Tree) -> Vec<String> {
        let row = |row: Row| {
            let sign = match row.open {
                None => "",
                Some(false) => "+",
                Some(true) => "-",
            };
            format!("{}{}{sign}{}", "  ".repeat(row.level), row.name, if row.chosen { "*" } else { "" })
        };
        tree.rows().into_iter().map(row).collect()
    }

    #[test]
    fn folders_open_and_close() {
        let dir = temp_dir("tree");
        for folder in ["photos/img10", "photos/Img2/deep", "photos/.hidden/x", "other"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        std::fs::write(dir.join("photos/a.jpg"), "x").unwrap();
        let photos = dir.join("photos");
        let mut tree = Tree::new(vec![root(&photos, Kind::Favorite), root(&dir, Kind::Drive)]);
        let top = name_of(&dir);
        assert_eq!(seen(&tree), ["photos+".to_string(), format!("{top}+")]);
        tree.toggle(0, &photos);
        assert_eq!(tree.wanted(), [photos.as_path()]);
        assert!(tree.wanted().is_empty(), "asked for only once");
        let children = read_folder(&photos);
        assert_eq!(children.iter().map(|child| child.more).collect::<Vec<_>>(), [true, false]);
        tree.filled(&photos, children);
        // The one folder is open only where it was opened.
        assert_eq!(seen(&tree)[..4], ["photos-", "  Img2+", "  img10", &format!("{top}+")]);
        tree.toggle(0, &photos);
        assert_eq!(seen(&tree).len(), 2);
    }

    #[test]
    fn the_tree_goes_with_the_pictures() {
        let dir = temp_dir("tree-follow");
        for folder in ["home/photos/2025", "home/photos/2026/lake", "home/.cache/x"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let (home, photos) = (dir.join("home"), dir.join("home/photos"));
        let roots = vec![root(&photos, Kind::Favorite), root(&home, Kind::Home), root(&dir, Kind::Drive)];
        let mut tree = Tree::new(roots);
        // The nearest beginning.
        assert!(tree.follow(&photos.join("2026")) && !tree.follow(&photos.join("2026")));
        fill(&mut tree);
        assert_eq!(seen(&tree)[..4], ["photos-", "  2025", "  2026+*", "home+"]);
        // Gone in through another one: it stays there.
        tree.choose(1, &photos);
        assert!(tree.follow(&photos.join("2025")));
        tree.toggle(1, &home);
        tree.toggle(1, &home);
        fill(&mut tree);
        assert_eq!(seen(&tree)[3..7], ["home-", "  photos-", "    2025*", "    2026+"]);
        // A hidden folder is there as long as its pictures are shown.
        assert!(tree.follow(&home.join(".cache/x")));
        fill(&mut tree);
        assert_eq!(seen(&tree)[3..6], ["home-", "  .cache-", "    x*"]);
        tree.follow(&photos);
        assert!(!seen(&tree).iter().any(|row| row.contains(".cache")));
        // Outside of everything: one beginning more.
        let mut other = Tree::new(vec![root(&home, Kind::Home)]);
        assert!(other.follow(&dir));
        assert_eq!(other.roots.len(), 2);
        assert!(!Tree::default().follow(&dir), "the beginnings are not known yet");
    }

    #[test]
    fn a_new_folder_appears_after_reading_again() {
        let dir = temp_dir("tree-again");
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let mut tree = Tree::new(vec![root(&dir, Kind::Drive)]);
        tree.toggle(0, &dir);
        fill(&mut tree);
        std::fs::create_dir_all(dir.join("b")).unwrap();
        fill(&mut tree);
        assert_eq!(seen(&tree).len(), 2);
        tree.forget();
        fill(&mut tree);
        assert_eq!(seen(&tree).len(), 3);
        // Empty by now: nothing to open any more.
        std::fs::remove_dir(dir.join("a")).unwrap();
        std::fs::remove_dir(dir.join("b")).unwrap();
        tree.forget();
        fill(&mut tree);
        assert_eq!(seen(&tree), [name_of(&dir)]);
    }

    #[test]
    fn beginnings_of_this_computer() {
        let dir = temp_dir("tree-roots");
        let roots = roots(&[dir.clone(), dir.clone(), dir.join("missing")]);
        assert_eq!(roots.iter().filter(|root| root.kind == Kind::Favorite).count(), 1);
        assert!(roots.iter().any(|root| root.kind == Kind::Drive));
        assert!(read_folder(&dir.join("missing")).is_empty());
    }
}
