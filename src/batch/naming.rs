// Renaming with a name pattern (round 2, task 19, E1), with the signs of the old JSImageViewer:
//   $F old name without extension   $E extension        $Y year (4 digits)  $y year (2 digits)
//   $M month   $D day   $H hour   $m minute   $S second   $w width   $h height
//   #  counter (as many digits as # signs: ### -> 001)   $$ a single $ sign
// The extension is always added (unless the name already ends with it, e.g. "$F.$E"), so a pattern cannot lose it.

use chrono::{Datelike, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::list::FileFacts;
use super::place::{place, same_place, Place, TargetKeys};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamePattern(pub String);

/// Everything one file's new name can be made of.
#[derive(Debug, Clone, PartialEq)]
pub struct NameContext {
    pub stem: String,
    pub ext: String,
    pub when: NaiveDateTime,
    pub width: u32,
    pub height: u32,
    pub counter: u64,
}

/// Which date the $Y $M $D $H $m $S signs use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DateSource {
    /// The EXIF date the photo was taken; the file's modification time when there is none.
    #[default]
    ExifOrModified,
    Modified,
}

/// What happens when a new name is already taken (by another file of the list or a file in the target folder).
/// Chosen once for the whole run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CollisionMode {
    /// Asked before the run starts; the preview marks the names.
    #[default]
    Ask,
    /// "name (2).jpg", "name (3).jpg" ...
    Number,
    /// The first file gets the name, the others are left out.
    Skip,
    /// Files that were in the target folder before are replaced. Never a file of the list or one written in the
    /// same run: those names get a number.
    Overwrite,
}

/// Where the new files go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetDir<'a> {
    /// An "exo-batch" folder next to each source.
    ExoBatch,
    Folder(&'a Path),
    /// The folder of the source: the originals are replaced (only on the user's word).
    InPlace,
}

/// The name of the default output folder.
pub const EXO_BATCH: &str = "exo-batch";

/// The rename part of the batch settings (kept in the settings file for the next run).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NameSettings {
    /// Off: the files keep their names (only the folder or the extension changes).
    pub rename: bool,
    pub pattern: String,
    pub counter_start: u64,
    pub counter_step: u64,
    pub date_source: DateSource,
    /// Text replacement on the finished name ("" = none).
    pub replace_from: String,
    pub replace_to: String,
    pub collision: CollisionMode,
}

impl Default for NameSettings {
    fn default() -> Self {
        NameSettings {
            rename: true,
            pattern: "$F".into(),
            counter_start: 1,
            counter_step: 1,
            date_source: DateSource::ExifOrModified,
            replace_from: String::new(),
            replace_to: String::new(),
            collision: CollisionMode::Ask,
        }
    }
}

/// A new name that cannot be used as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    /// Another file of the list gets the same name.
    Collision,
    /// The pattern gives an empty name.
    Empty,
    /// A file with this name is already in the target folder (with `CollisionMode::Overwrite`: it is replaced).
    ExistsOnDisk,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedName {
    pub source: PathBuf,
    pub target: PathBuf,
    pub problem: Option<NameProblem>,
}

/// The new file name (with extension) for one file. `counter_digits_min`: the counter has at least this many digits
/// even with fewer # signs.
pub fn render_name(p: &NamePattern, c: &NameContext, counter_digits_min: usize) -> String {
    let mut out = String::new();
    let mut chars = p.0.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '$' => {
                let Some(&code) = chars.peek() else {
                    out.push('$');
                    break;
                };
                let text = match code {
                    'F' => c.stem.clone(),
                    'E' => c.ext.clone(),
                    'Y' => format!("{:04}", c.when.year()),
                    'y' => format!("{:02}", c.when.year().rem_euclid(100)),
                    'M' => format!("{:02}", c.when.month()),
                    'D' => format!("{:02}", c.when.day()),
                    'H' => format!("{:02}", c.when.hour()),
                    'm' => format!("{:02}", c.when.minute()),
                    'S' => format!("{:02}", c.when.second()),
                    'w' => c.width.to_string(),
                    'h' => c.height.to_string(),
                    '$' => "$".into(),
                    // Not a sign: kept as it is.
                    _ => {
                        out.push('$');
                        continue;
                    }
                };
                chars.next();
                out.push_str(&text);
            }
            '#' => {
                let mut digits = 1;
                while chars.peek() == Some(&'#') {
                    chars.next();
                    digits += 1;
                }
                out.push_str(&format!("{:0width$}", c.counter, width = digits.max(counter_digits_min)));
            }
            _ => out.push(ch),
        }
    }
    finish_name(&out, &c.ext)
}

/// The extension added (unless already there) and characters a file name cannot hold replaced by "_".
fn finish_name(name: &str, ext: &str) -> String {
    let name = safe_chars(name);
    if ext.is_empty() || name.to_lowercase().ends_with(&format!(".{}", ext.to_lowercase())) {
        name
    } else {
        format!("{name}.{ext}")
    }
}

/// "/" and control characters can never be in a file name; on Windows not \ : * ? " < > | either.
fn safe_chars(name: &str) -> String {
    name.chars()
        .map(|ch| {
            let windows_only = cfg!(windows) && matches!(ch, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
            if ch == '/' || ch.is_control() || windows_only {
                '_'
            } else {
                ch
            }
        })
        .collect()
}

/// Plain text replacement in a name ("" = nothing to replace).
pub fn replace_text(name: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        name.to_string()
    } else {
        name.replace(from, to)
    }
}

/// The new name of every file of the list, in list order. `facts`: what is known of each file (date, size);
/// a file without facts yet is planned with its modification time unknown (1970) and size 0.
/// `new_ext`: the extension after a conversion. `size`: the size after the operations, for $w and $h.
pub fn plan_names(
    files: &[PathBuf],
    facts: &HashMap<PathBuf, FileFacts>,
    settings: &NameSettings,
    dir: TargetDir,
    new_ext: Option<&str>,
    size: &dyn Fn(u32, u32) -> (u32, u32),
) -> Vec<PlannedName> {
    let pattern = NamePattern(settings.pattern.clone());
    let unknown = FileFacts::default();
    let mut planned: Vec<PlannedName> = files
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let fact = facts.get(source).unwrap_or(&unknown);
            let stem = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let old_ext = source.extension().unwrap_or_default().to_string_lossy().into_owned();
            let ext = match new_ext {
                // "photo.jpeg" converted to JPEG stays "photo.jpeg".
                Some(new) if !same_format(new, &old_ext) => new.to_string(),
                _ => old_ext,
            };
            let (width, height) = size(fact.width, fact.height);
            let name = if settings.rename {
                let context = NameContext {
                    stem,
                    ext: ext.clone(),
                    when: fact.date(settings.date_source),
                    width,
                    height,
                    counter: settings
                        .counter_start
                        .saturating_add(settings.counter_step.saturating_mul(index as u64)),
                };
                let rendered = render_name(&pattern, &context, 0);
                // The replacement works on the name without its extension.
                let (base, dot_ext) = split_ext(&rendered, &ext);
                finish_name(
                    &format!("{}{dot_ext}", replace_text(base, &settings.replace_from, &settings.replace_to)),
                    &ext,
                )
            } else {
                finish_name(&stem, &ext)
            };
            let own_dir = source.parent().unwrap_or(Path::new("."));
            let dir = match dir {
                TargetDir::Folder(dir) => dir.to_path_buf(),
                TargetDir::ExoBatch => own_dir.join(EXO_BATCH),
                TargetDir::InPlace => own_dir.to_path_buf(),
            };
            let empty = split_ext(&name, &ext).0.trim().is_empty();
            PlannedName {
                source: source.clone(),
                target: dir.join(&name),
                problem: empty.then_some(NameProblem::Empty),
            }
        })
        .collect();
    mark_collisions(&mut planned, settings.collision, dir == TargetDir::InPlace);
    planned
}

/// "jpg" and "JPEG" are the same format.
fn same_format(a: &str, b: &str) -> bool {
    let format = |ext: &str| crate::image_io::format_for_path(Path::new(&format!("x.{ext}")));
    format(a).is_some() && format(a) == format(b)
}

/// "name.jpg" with ext "jpg" -> ("name", ".jpg"); without that extension -> (whole name, "").
fn split_ext<'a>(name: &'a str, ext: &str) -> (&'a str, &'a str) {
    let suffix_len = ext.len() + 1;
    if !ext.is_empty()
        && name.len() >= suffix_len
        && name.is_char_boundary(name.len() - suffix_len)
        && name[name.len() - suffix_len..].eq_ignore_ascii_case(&format!(".{ext}"))
    {
        name.split_at(name.len() - suffix_len)
    } else {
        (name, "")
    }
}

/// Collisions inside the list and with files on disk, handled as `CollisionMode` says. `in_place`: a file may keep
/// its own name (the original is replaced); otherwise an original in the target folder counts as taken, so it can
/// never be overwritten by accident.
fn mark_collisions(planned: &mut [PlannedName], mode: CollisionMode, in_place: bool) {
    let mut keys = TargetKeys::default();
    let exists = |source: &Path, target: &Path| target.exists() && !(in_place && same_place(target, source));
    // A file that keeps its place and name collides with nothing, but nobody else may take its name.
    let stays = |p: &PlannedName| in_place && p.target == p.source;
    let mut taken: HashSet<(String, String)> = HashSet::new();
    for p in planned.iter().filter(|p| stays(p)) {
        taken.insert(keys.key(&p.target));
    }
    if mode == CollisionMode::Ask {
        let mut count: HashMap<(String, String), usize> = HashMap::new();
        for p in planned.iter().filter(|p| p.problem.is_none() && !stays(p)) {
            *count.entry(keys.key(&p.target)).or_default() += 1;
        }
        for p in planned.iter_mut().filter(|p| p.problem.is_none() && !stays(p)) {
            let key = keys.key(&p.target);
            if taken.contains(&key) || count.get(&key).copied().unwrap_or(0) > 1 {
                p.problem = Some(NameProblem::Collision);
            } else if exists(&p.source, &p.target) {
                p.problem = Some(NameProblem::ExistsOnDisk);
            }
        }
        return;
    }
    // The listed files themselves (only needed for overwriting).
    let sources: HashSet<Place> = if mode == CollisionMode::Overwrite {
        planned.iter().filter_map(|p| place(&p.source)).collect()
    } else {
        HashSet::new()
    };
    let is_source = |path: &Path| place(path).is_some_and(|p| sources.contains(&p));
    for p in planned.iter_mut().filter(|p| p.problem.is_none() && !stays(p)) {
        let clash = taken.contains(&keys.key(&p.target));
        let on_disk = exists(&p.source, &p.target);
        if clash || on_disk {
            if mode == CollisionMode::Skip {
                p.problem = Some(if clash { NameProblem::Collision } else { NameProblem::ExistsOnDisk });
                continue;
            }
            if mode == CollisionMode::Overwrite && !clash && !is_source(&p.target) {
                p.problem = Some(NameProblem::ExistsOnDisk);
            } else {
                let mut n = 2;
                let mut candidate = numbered(&p.target, n);
                while taken.contains(&keys.key(&candidate)) || exists(&p.source, &candidate) {
                    n += 1;
                    candidate = numbered(&p.target, n);
                }
                p.target = candidate;
            }
        }
        taken.insert(keys.key(&p.target));
    }
}

/// "dir/name.jpg" -> "dir/name (n).jpg".
fn numbered(path: &Path, n: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = match path.extension() {
        Some(ext) => format!("{stem} ({n}).{}", ext.to_string_lossy()),
        None => format!("{stem} ({n})"),
    };
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{temp_dir, touch};
    use chrono::NaiveDate;

    fn context(counter: u64) -> NameContext {
        NameContext {
            stem: "régi".into(),
            ext: "jpg".into(),
            when: NaiveDate::from_ymd_opt(2001, 1, 1).unwrap().and_hms_opt(23, 59, 59).unwrap(),
            width: 800,
            height: 600,
            counter,
        }
    }

    fn render(pattern: &str, counter: u64) -> String {
        render_name(&NamePattern(pattern.into()), &context(counter), 0)
    }

    #[test]
    fn pattern_example() {
        assert_eq!(render("$F_###_$Y$M$D_$H$m$S_$wx$h", 1), "régi_001_20010101_235959_800x600.jpg");
        assert_eq!(render("$y-$F", 1), "01-régi.jpg");
    }

    #[test]
    fn dollar_escape() {
        assert_eq!(render("$$F", 1), "$F.jpg");
        // Not a sign, and a $ at the end: kept.
        assert_eq!(render("a$Qb$", 1), "a$Qb$.jpg");
    }

    #[test]
    fn counter_digits() {
        assert_eq!(render("#", 1), "1.jpg");
        assert_eq!(render("#", 10), "10.jpg");
        assert_eq!(render("####", 12), "0012.jpg");
        assert_eq!(render_name(&NamePattern("#".into()), &context(7), 3), "007.jpg");
    }

    #[test]
    fn extension_not_doubled() {
        assert_eq!(render("$F.$E", 1), "régi.jpg");
        assert_eq!(render("$F.JPG", 1), "régi.JPG");
    }

    #[test]
    fn forbidden_chars_replaced() {
        assert_eq!(render("a/b", 1), "a_b.jpg");
        assert_eq!(render("a\u{0}b", 1), "a_b.jpg");
    }

    #[test]
    fn replace_text_works() {
        assert_eq!(replace_text("IMG_0001", "IMG_", "Nyaralás "), "Nyaralás 0001");
        assert_eq!(replace_text("abc", "", "x"), "abc");
    }

    fn plan(files: &[PathBuf], settings: &NameSettings, target: &Path) -> Vec<PlannedName> {
        plan_names(files, &HashMap::new(), settings, TargetDir::Folder(target), None, &|w, h| (w, h))
    }

    #[test]
    fn collision_detected() {
        let dir = temp_dir("batch-collision");
        let out = dir.join("out");
        let files = vec![dir.join("a.jpg"), dir.join("b.jpg"), dir.join("c.jpg")];
        let mut settings = NameSettings { pattern: "same".into(), ..NameSettings::default() };
        settings.replace_from = "same".into();
        settings.replace_to = "név".into();
        let ask = plan(&files, &settings, &out);
        assert!(ask.iter().all(|p| p.problem == Some(NameProblem::Collision)), "{ask:?}");
        assert_eq!(ask[0].target, out.join("név.jpg"));

        settings.collision = CollisionMode::Number;
        let numbered = plan(&files, &settings, &out);
        let names: Vec<_> =
            numbered.iter().map(|p| p.target.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["név.jpg", "név (2).jpg", "név (3).jpg"]);
        assert!(numbered.iter().all(|p| p.problem.is_none()));
    }

    #[test]
    fn converted_names_collide() {
        // a.png and a.jpg both converted to JPEG: the same new name (review point 1).
        let dir = temp_dir("batch-convert-collision");
        let files = vec![dir.join("a.png"), dir.join("a.jpg")];
        let settings = NameSettings { rename: false, ..NameSettings::default() };
        let out = dir.join("out");
        let same = |w, h| (w, h);
        let planned =
            plan_names(&files, &HashMap::new(), &settings, TargetDir::Folder(&out), Some("jpg"), &same);
        assert!(planned.iter().all(|p| p.problem == Some(NameProblem::Collision)), "{planned:?}");
    }

    #[test]
    fn exists_on_disk_detected() {
        let dir = temp_dir("batch-exists");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        touch(&out.join("x.jpg"));
        let files = vec![dir.join("x.jpg"), dir.join("y.jpg")];
        let settings = NameSettings::default();
        let planned = plan(&files, &settings, &out);
        assert_eq!(planned[0].problem, Some(NameProblem::ExistsOnDisk));
        assert_eq!(planned[1].problem, None);
        // Numbering steps over the file on disk.
        let settings = NameSettings { collision: CollisionMode::Number, ..settings };
        assert_eq!(plan(&files, &settings, &out)[0].target, out.join("x (2).jpg"));
        // Renamed in place to its own name: no problem.
        touch(&dir.join("x.jpg"));
        let settings = NameSettings::default();
        let same = |w, h| (w, h);
        let in_place = plan_names(&files[..1], &HashMap::new(), &settings, TargetDir::InPlace, None, &same);
        assert_eq!((in_place[0].problem, &in_place[0].target), (None, &files[0]));
        // The originals' own folder chosen as the output folder: the original counts as taken.
        assert_eq!(plan(&files[..1], &settings, &dir)[0].problem, Some(NameProblem::ExistsOnDisk));
    }

    #[test]
    fn overwrite_never_hits_listed_files() {
        let dir = temp_dir("batch-overwrite-plan");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        for file in [dir.join("a.jpg"), dir.join("b.jpg"), out.join("a.jpg")] {
            touch(&file);
        }
        let files = vec![dir.join("a.jpg"), dir.join("b.jpg")];
        let settings = NameSettings { collision: CollisionMode::Overwrite, ..NameSettings::default() };
        // An old file in the output folder: replaced (and marked in the preview).
        let planned = plan(&files, &settings, &out);
        assert_eq!(
            (&planned[0].target, planned[0].problem),
            (&out.join("a.jpg"), Some(NameProblem::ExistsOnDisk))
        );
        // The originals' folder: they get a number instead.
        assert_eq!(plan(&files, &settings, &dir)[0].target, dir.join("a (2).jpg"));
        // Two files with one name: the second must not replace the first.
        let same_name = NameSettings { pattern: "x".into(), ..settings };
        let planned = plan(&files, &same_name, &out);
        assert_eq!((&planned[0].target, &planned[1].target), (&out.join("x.jpg"), &out.join("x (2).jpg")));
        // Renamed in place onto another listed file (a -> b): never.
        let shift = NameSettings { pattern: "b".into(), ..same_name };
        let same = |w, h| (w, h);
        let planned = plan_names(&files[..], &HashMap::new(), &shift, TargetDir::InPlace, None, &same);
        assert_eq!(planned[0].target, dir.join("b (2).jpg"));
        assert_eq!(planned[1].target, dir.join("b.jpg"));
    }

    #[test]
    fn one_target_written_in_two_ways() {
        let dir = temp_dir("batch-two-ways");
        // Also names that differ only in case: on a memory card they are one file.
        let files = vec![dir.join("a.png"), dir.join("./A.jpg")];
        let settings = NameSettings { rename: false, ..NameSettings::default() };
        let same = |w, h| (w, h);
        let planned = plan_names(&files, &HashMap::new(), &settings, TargetDir::ExoBatch, Some("jpg"), &same);
        assert!(planned.iter().all(|p| p.problem == Some(NameProblem::Collision)), "{planned:?}");
        // In place, files that keep their names are fine.
        let files = vec![dir.join("a.jpg"), dir.join("A.jpg")];
        let planned = plan_names(&files, &HashMap::new(), &settings, TargetDir::InPlace, None, &same);
        assert!(planned.iter().all(|p| p.problem.is_none()), "{planned:?}");
    }

    #[test]
    fn skip_keeps_the_first() {
        let dir = temp_dir("batch-skip-plan");
        let files = vec![dir.join("a.jpg"), dir.join("b.jpg")];
        let settings =
            NameSettings { pattern: "x".into(), collision: CollisionMode::Skip, ..NameSettings::default() };
        let planned = plan(&files, &settings, &dir.join("out"));
        assert_eq!((planned[0].problem, planned[1].problem), (None, Some(NameProblem::Collision)));
    }

    #[test]
    fn empty_name_detected() {
        let dir = temp_dir("batch-empty");
        let settings = NameSettings { pattern: "  ".into(), ..NameSettings::default() };
        assert_eq!(plan(&[dir.join("a.jpg")], &settings, &dir)[0].problem, Some(NameProblem::Empty));
    }

    #[test]
    fn counter_start_and_step() {
        let dir = temp_dir("batch-counter");
        let files = vec![dir.join("a.jpg"), dir.join("b.jpg"), dir.join("c.jpg")];
        let settings = NameSettings {
            pattern: "p_###".into(),
            counter_start: 10,
            counter_step: 5,
            ..Default::default()
        };
        let names: Vec<_> = plan(&files, &settings, &dir)
            .iter()
            .map(|p| p.target.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["p_010.jpg", "p_015.jpg", "p_020.jpg"]);
    }
}
