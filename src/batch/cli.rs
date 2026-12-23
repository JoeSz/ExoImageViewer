// The batch run from the command line (round 2, task 20), without a window:
//   exoimageviewer --no-gui --batch ~/Pictures/*.jpg --batch-resize 1920 --batch-format jpg --output-dir small
// or with a recipe saved in the batch window (round 3, task 38); switches given with it go before the recipe:
//   exoimageviewer --no-gui --batch-recipe "For the web" ~/Pictures/holiday
// Nothing else is taken from the batch window's settings (only the saved watermark and the background colour).

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

use clap::{ArgGroup, Args, ValueEnum};

use super::{
    default_threads, find_recipe, plan, read_facts, system_trash, BatchList, BatchOptions, BatchReport,
    BatchRun, BatchSettings, CollisionMode, DateSource, Made, NameProblem, OutFormat, PlannedName, Recipes,
    ResizeSpec, Turn,
};
use crate::edit::{Enhance, Look};
use crate::image_io::Clean;
use crate::settings::{PngLevel, Settings, SortOrder};

#[derive(Debug, Args)]
#[command(next_help_heading = "Batch processing")]
#[command(group(ArgGroup::new("batch_input").args(["batch", "batch_recipe"]).multiple(true)))]
pub struct BatchArgs {
    /// Images and folders (their images) to process; with --no-gui.
    #[arg(long, value_name = "FILE|FOLDER", num_args = 1.., requires = "no_gui", conflicts_with = "screenshot")]
    pub batch: Vec<PathBuf>,
    /// Use the settings saved under this name in the batch window ("Save as…"), without a window. Then the images and
    /// folders. Further switches go before the recipe.
    #[arg(long, value_names = ["NAME", "FILE|FOLDER"], num_args = 1.., conflicts_with = "screenshot")]
    pub batch_recipe: Vec<OsString>,
    /// The subfolders of the given folders too.
    #[arg(long, requires = "batch_input")]
    batch_recursive: bool,
    /// Turn the images as their EXIF orientation says (JPEG: without loss).
    #[arg(long, requires = "batch_input")]
    batch_fix_orientation: bool,
    /// Rotate (clockwise) or flip (JPEG: without loss).
    #[arg(long, value_enum, requires = "batch_input")]
    batch_rotate: Option<TurnArg>,
    /// New size: 1920 (width), x1080 (height), 1920x1080 (fits into this box) or 50%.
    #[arg(long, value_name = "SIZE", value_parser = parse_size, requires = "batch_input")]
    batch_resize: Option<ResizeSpec>,
    /// --batch-resize never makes an image larger.
    #[arg(long, requires = "batch_resize")]
    batch_only_shrink: bool,
    /// --batch-resize 1920x1080 gives exactly this size, even if it distorts the image.
    #[arg(long, requires = "batch_resize")]
    batch_stretch: bool,
    /// Improve the images: light, contrast, haze, colours.
    #[arg(long, value_enum, value_name = "LOOK", requires = "batch_input")]
    batch_enhance: Option<LookArg>,
    /// Strength of --batch-enhance in percent.
    #[arg(long, value_name = "PERCENT", default_value_t = 80, value_parser = clap::value_parser!(u8).range(1..=100))]
    batch_enhance_strength: u8,
    /// Draw the watermark that was saved in the program ("Save as default").
    #[arg(long, requires = "batch_input")]
    batch_watermark: bool,
    /// Convert to this format.
    #[arg(long, value_enum, value_name = "FORMAT", requires = "batch_input")]
    batch_format: Option<OutFormat>,
    /// JPEG and WebP quality [default: 90].
    #[arg(long, value_name = "PERCENT", value_parser = clap::value_parser!(u8).range(1..=100))]
    batch_quality: Option<u8>,
    /// PNG compression [default: default].
    #[arg(long, value_enum)]
    batch_png: Option<PngArg>,
    /// WebP without loss.
    #[arg(long)]
    batch_webp_lossless: bool,
    /// Remove the position (GPS), also from XMP and hidden extras.
    #[arg(long, requires = "batch_input")]
    batch_remove_gps: bool,
    /// Remove all metadata but the colour profile.
    #[arg(long, requires = "batch_input")]
    batch_remove_metadata: bool,
    /// Write this artist (author) into the EXIF data.
    #[arg(long, value_name = "NAME", requires = "batch_input")]
    batch_artist: Option<String>,
    /// Write this copyright text into the EXIF data.
    #[arg(long, value_name = "TEXT", requires = "batch_input")]
    batch_copyright: Option<String>,
    /// Set the time of the new file to the date the photo was taken.
    #[arg(long, requires = "batch_input")]
    batch_file_time: bool,
    /// Name pattern: $F name, $E extension, $Y $y year, $M month, $D day, $H hour, $m minute, $S second, $w $h size,
    /// ### counter, $$ = $ (put it in single quotes).
    #[arg(long, value_name = "PATTERN", requires = "batch_input")]
    batch_name: Option<String>,
    /// First number of the ### counter [default: 1].
    #[arg(long, value_name = "N")]
    batch_counter_start: Option<u64>,
    /// Step of the ### counter [default: 1].
    #[arg(long, value_name = "N")]
    batch_counter_step: Option<u64>,
    /// Dates in the name from the file's date, not from the EXIF data.
    #[arg(long)]
    batch_file_date: bool,
    /// Replace a text in the new names.
    #[arg(long, num_args = 2, value_names = ["FROM", "TO"], requires = "batch_input")]
    batch_replace: Vec<String>,
    /// Output folder (default: a folder "exo-batch" next to each image).
    #[arg(long, value_name = "FOLDER", requires = "batch_input")]
    output_dir: Option<PathBuf>,
    /// Replace the originals. An original replaced by a file with another name goes to the trash.
    #[arg(long, requires = "batch_input", conflicts_with_all = ["output_dir", "trash_originals"])]
    overwrite_originals: bool,
    /// Put the originals into the trash, only after their new file was written.
    #[arg(long, requires = "batch_input")]
    trash_originals: bool,
    /// When a new name is already taken [default: stop].
    #[arg(long, value_enum)]
    on_conflict: Option<ConflictArg>,
    /// Only show what would be written.
    #[arg(long, requires = "batch_input")]
    dry_run: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum TurnArg {
    #[value(name = "90")]
    Right,
    #[value(name = "180")]
    Half,
    #[value(name = "270")]
    Left,
    FlipH,
    FlipV,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum LookArg {
    Natural,
    /// Postcard: depth, deep sky, strong colours.
    Wow,
    /// Photos taken in the dark (noise is smoothed too).
    Dark,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PngArg {
    Fast,
    Default,
    Best,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ConflictArg {
    /// Do nothing at all, only list the names.
    Stop,
    /// name (2).jpg
    Number,
    /// Leave the file out.
    Skip,
    /// Replace files that were there before (never one of the given files or one of this run).
    Overwrite,
}

/// "1920", "x1080", "1920x1080", "50%"
fn parse_size(text: &str) -> Result<ResizeSpec, String> {
    let wrong = || format!("'{text}' is no size (examples: 1920, x1080, 1920x1080, 50%)");
    let base = ResizeSpec { width: 0, height: 0, percent: None, keep_aspect: true, only_shrink: false };
    if let Some(percent) = text.strip_suffix('%') {
        let percent: f32 = percent.trim().parse().map_err(|_| wrong())?;
        if !(percent > 0.0 && percent <= 1000.0) {
            return Err(wrong());
        }
        return Ok(ResizeSpec { percent: Some(percent), ..base });
    }
    let side = |part: &str| if part.is_empty() { Ok(0) } else { part.parse::<u32>().map_err(|_| wrong()) };
    let (width, height) = match text.split_once(['x', 'X']) {
        Some((w, h)) => (side(w)?, side(h)?),
        None => (side(text)?, 0),
    };
    if width == 0 && height == 0 {
        return Err(wrong());
    }
    Ok(ResizeSpec { width, height, ..base })
}

impl BatchArgs {
    /// Is there a batch to run?
    pub fn wanted(&self) -> bool {
        !self.batch.is_empty() || !self.batch_recipe.is_empty()
    }

    /// The recipe (else the defaults), changed by the switches that were given.
    fn settings(&self, recipes: &Recipes) -> anyhow::Result<BatchSettings> {
        let mut s = match self.batch_recipe.first() {
            Some(name) => self.recipe(&name.to_string_lossy(), recipes)?,
            None => BatchSettings::default(),
        };
        s.ops.fix_orientation |= self.batch_fix_orientation;
        if let Some(turn) = self.batch_rotate {
            s.ops.turn = match turn {
                TurnArg::Right => Turn::Right,
                TurnArg::Half => Turn::Half,
                TurnArg::Left => Turn::Left,
                TurnArg::FlipH => Turn::FlipH,
                TurnArg::FlipV => Turn::FlipV,
            };
        }
        if let Some(resize) = self.batch_resize {
            s.ops.do_resize = true;
            s.ops.resize = ResizeSpec {
                keep_aspect: !self.batch_stretch,
                only_shrink: self.batch_only_shrink,
                ..resize
            };
        }
        if let Some(look) = self.batch_enhance {
            s.ops.do_enhance = true;
            s.ops.enhance = Enhance {
                look: match look {
                    LookArg::Natural => Look::Natural,
                    LookArg::Wow => Look::Wow,
                    LookArg::Dark => Look::Dark,
                },
                strength: f32::from(self.batch_enhance_strength) / 100.0,
                denoise: matches!(look, LookArg::Dark),
            };
        }
        s.ops.do_watermark |= self.batch_watermark;
        s.ops.convert = self.batch_format.or(s.ops.convert);
        s.ops.quality = self.batch_quality.unwrap_or(s.ops.quality);
        if let Some(level) = self.batch_png {
            s.ops.png_compression = match level {
                PngArg::Fast => PngLevel::Fast,
                PngArg::Default => PngLevel::Default,
                PngArg::Best => PngLevel::Best,
            };
        }
        s.ops.webp_lossless |= self.batch_webp_lossless;
        let exif = &mut s.ops.exif;
        if self.batch_remove_metadata {
            exif.clean = Clean::All;
        } else if self.batch_remove_gps && exif.clean == Clean::Keep {
            exif.clean = Clean::Gps;
        }
        if let Some(artist) = &self.batch_artist {
            exif.artist = artist.clone();
        }
        if let Some(copyright) = &self.batch_copyright {
            exif.copyright = copyright.clone();
        }
        exif.file_time_from_exif |= self.batch_file_time;
        if let Some(dir) = &self.output_dir {
            s.ops.folder = Some(crate::settings::expand_home(&dir.to_string_lossy()));
            s.ops.overwrite_originals = false;
        }
        s.ops.overwrite_originals |= self.overwrite_originals;
        s.ops.trash_originals |= self.trash_originals;
        if let Some(pattern) = &self.batch_name {
            s.names.rename = true;
            s.names.pattern = pattern.clone();
        }
        s.names.counter_start = self.batch_counter_start.unwrap_or(s.names.counter_start);
        s.names.counter_step = self.batch_counter_step.unwrap_or(s.names.counter_step);
        if self.batch_file_date {
            s.names.date_source = DateSource::Modified;
        }
        if let [from, to] = self.batch_replace.as_slice() {
            s.names.replace_from = from.clone();
            s.names.replace_to = to.clone();
        }
        if let Some(conflict) = self.on_conflict {
            s.names.collision = match conflict {
                ConflictArg::Stop => CollisionMode::Ask,
                ConflictArg::Number => CollisionMode::Number,
                ConflictArg::Skip => CollisionMode::Skip,
                ConflictArg::Overwrite => CollisionMode::Overwrite,
            };
        }
        Ok(s)
    }

    fn recipe(&self, name: &str, recipes: &Recipes) -> anyhow::Result<BatchSettings> {
        let Some(recipe) = find_recipe(recipes, name) else {
            if recipes.is_empty() {
                anyhow::bail!("there is no recipe yet: save one in the batch window (\"Save as…\")");
            }
            let known: Vec<String> = recipes.keys().map(|known| format!("\"{known}\"")).collect();
            anyhow::bail!("there is no recipe \"{name}\"; there are: {}", known.join(", "));
        };
        // Here nobody is asked before the start, so it has to be said once more.
        anyhow::ensure!(
            !recipe.ops.overwrite_originals || self.overwrite_originals || self.output_dir.is_some(),
            "the recipe \"{name}\" replaces the originals: add --overwrite-originals before --batch-recipe if you \
             want that, or --output-dir FOLDER"
        );
        Ok(recipe.clone())
    }

    /// `order`: how the recipe sorts them; None: as they were given.
    fn files(&self, order: Option<SortOrder>) -> anyhow::Result<Vec<PathBuf>> {
        let mut list = BatchList::default();
        let after_recipe = self.batch_recipe.iter().skip(1).map(PathBuf::from);
        for path in self.batch.iter().cloned().chain(after_recipe) {
            let path = &path;
            if path.is_dir() {
                list.add_folder(path, self.batch_recursive)
                    .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
            } else {
                anyhow::ensure!(path.is_file(), "{}: no such file", path.display());
                if list.add_files([path.clone()]) == 0 && !list.files.contains(path) {
                    eprintln!("left out (no image): {}", path.display());
                }
            }
        }
        anyhow::ensure!(!list.files.is_empty(), "there are no images to process");
        if let Some(order) = order {
            list.sort(order);
        }
        Ok(list.files)
    }
}

fn problem_text(problem: NameProblem) -> &'static str {
    match problem {
        NameProblem::Collision => "another file gets the same name",
        NameProblem::Empty => "the new name is empty",
        NameProblem::ExistsOnDisk => "already exists",
    }
}

/// Runs the batch; an error (exit code 1) when any file failed.
pub fn run(args: &BatchArgs) -> anyhow::Result<()> {
    let saved = Settings::load();
    let batch = args.settings(&saved.batch_recipes)?;
    let opts =
        BatchOptions { ops: batch.ops.clone(), watermark: saved.watermark, background: saved.fill_color };
    if opts.ops.do_watermark {
        let Some(mark) = &opts.watermark else {
            anyhow::bail!(
                "no watermark is saved yet (in the program: Image > Watermark, \"Save as default\")"
            );
        };
        crate::edit::draw_watermark(&image::DynamicImage::new_rgb8(1, 1), mark)
            .map_err(|e| anyhow::anyhow!("watermark: {e:?}"))?;
    }
    let files = args.files((!args.batch_recipe.is_empty()).then_some(batch.sort))?;
    let facts: HashMap<_, _> = files.iter().map(|f| (f.clone(), read_facts(f))).collect();
    let planned = plan(&files, &facts, &batch);
    if args.dry_run {
        for p in &planned {
            let note = p.problem.map(|p| format!("  ({})", problem_text(p))).unwrap_or_default();
            println!("{} -> {}{note}", p.source.display(), p.target.display());
        }
        return Ok(());
    }
    let mode = batch.names.collision;
    let blocked: Vec<&PlannedName> = planned.iter().filter(|p| p.problem.is_some()).collect();
    if mode == CollisionMode::Ask && !blocked.is_empty() {
        for p in &blocked {
            let why = p.problem.map_or("", problem_text);
            eprintln!("{} -> {}: {why}", p.source.display(), p.target.display());
        }
        anyhow::bail!(
            "{} of {} names cannot be used, nothing was written (see --on-conflict number|skip|overwrite)",
            blocked.len(),
            planned.len()
        );
    }
    let report = BatchRun::start(planned, mode, opts, default_threads(), system_trash).finish();
    print_report(&report);
    anyhow::ensure!(report.failed.is_empty(), "{} files failed", report.failed.len());
    Ok(())
}

fn print_report(report: &BatchReport) {
    for done in &report.ok {
        println!("{} -> {}", done.source.display(), done.target.display());
        if done.made == Made::Recompressed {
            eprintln!(
                "note: {} could not be turned without loss, it was compressed again",
                done.source.display()
            );
        }
        if done.notes.extras_lost {
            eprintln!(
                "note: {}: the video or HDR data hidden in the photo could not be taken over",
                done.target.display()
            );
        }
        if done.notes.first_only {
            eprintln!(
                "note: {}: only the first picture of an animation or of several pages (the original stays)",
                done.target.display()
            );
        }
        if done.notes.extras_dropped {
            eprintln!(
                "note: {}: hidden extras (XMP, motion photo video, HDR data) held a position and were removed",
                done.target.display()
            );
        }
        if done.notes.time_failed {
            eprintln!("note: {}: the file time could not be set", done.target.display());
        }
        if let Some(err) = &done.trash_error {
            eprintln!("note: {} is still there, it could not go to the trash: {err}", done.source.display());
        }
    }
    for (file, why) in &report.skipped {
        eprintln!("skipped: {}: {}", file.display(), problem_text(*why));
    }
    for (file, why) in &report.failed {
        eprintln!("failed: {}: {why}", file.display());
    }
    eprintln!(
        "done: {}, skipped: {}, failed: {}",
        report.ok.len(),
        report.skipped.len(),
        report.failed.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn args(line: &str) -> Result<crate::Cli, clap::Error> {
        crate::Cli::try_parse_from(line.split(' '))
    }

    #[test]
    fn sizes_parsed() {
        let sides = |text| parse_size(text).map(|s| (s.width, s.height, s.percent));
        assert_eq!(sides("1920"), Ok((1920, 0, None)));
        assert_eq!(sides("x1080"), Ok((0, 1080, None)));
        assert_eq!(sides("1920x1080"), Ok((1920, 1080, None)));
        assert_eq!(sides("50%"), Ok((0, 0, Some(50.0))));
        for wrong in ["", "x", "0", "-5", "abc", "0%", "12x-3", "NaN%"] {
            assert!(parse_size(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn command_line_to_settings() {
        let cli = args(
            "exo --no-gui --batch a.jpg b.jpg --batch-resize 1920 --batch-format jpeg --output-dir out \
             --batch-remove-gps --batch-artist anna --batch-enhance wow \
             --batch-replace IMG_ Trip --batch-name $F_### --on-conflict number",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(cli.batch.batch, [PathBuf::from("a.jpg"), PathBuf::from("b.jpg")]);
        let s = cli.batch.settings(&Recipes::new()).unwrap();
        assert!(s.ops.do_resize && !s.ops.resize.only_shrink && s.ops.resize.keep_aspect);
        assert_eq!((s.ops.do_enhance, s.ops.enhance.look), (true, Look::Wow));
        assert_eq!(s.ops.convert, Some(OutFormat::Jpg));
        assert_eq!((s.ops.exif.clean, s.ops.exif.artist.as_str()), (Clean::Gps, "anna"));
        assert_eq!(s.ops.folder, Some(PathBuf::from("out")));
        assert_eq!((s.names.replace_from.as_str(), s.names.replace_to.as_str()), ("IMG_", "Trip"));
        assert_eq!((s.names.pattern.as_str(), s.names.collision), ("$F_###", CollisionMode::Number));
    }

    #[test]
    fn command_line_mistakes_refused() {
        assert!(args("exo --batch a.jpg").is_err(), "needs --no-gui");
        assert!(args("exo --no-gui --batch-resize 50%").is_err(), "needs --batch");
        assert!(args("exo --no-gui --batch a.jpg --overwrite-originals --output-dir x").is_err());
        assert!(args("exo picture.jpg").is_ok(), "the usual start is not touched");
    }

    fn recipes() -> Recipes {
        let mut web = BatchSettings::default();
        web.ops.do_resize = true;
        web.ops.resize = ResizeSpec { width: 800, height: 0, ..ResizeSpec::default() };
        web.ops.convert = Some(OutFormat::Webp);
        web.ops.quality = 70;
        web.ops.exif.clean = Clean::All;
        let mut mine = web.clone();
        mine.ops.overwrite_originals = true;
        Recipes::from([("Webre 1920".into(), web), ("Saját".into(), mine)])
    }

    #[test]
    fn a_recipe_and_switches_before_it() {
        let run = |line: &[&str]| {
            let cli = crate::Cli::try_parse_from(line).unwrap_or_else(|e| panic!("{e}"));
            assert!(cli.batch.wanted());
            cli.batch
        };
        let plain = run(&["exo", "--batch-recipe", "webre 1920", "a folder", "b.jpg"]);
        assert_eq!(plain.settings(&recipes()).unwrap(), recipes()["Webre 1920"]);
        assert_eq!(plain.batch_recipe[1..], ["a folder", "b.jpg"]);

        let line =
            ["exo", "--batch-quality", "95", "--batch-remove-gps", "--batch-recipe", "Webre 1920", "b.jpg"];
        let changed = run(&line).settings(&recipes()).unwrap();
        assert_eq!((changed.ops.quality, changed.ops.convert), (95, Some(OutFormat::Webp)));
        assert_eq!(changed.ops.exif.clean, Clean::All, "removes more than the switch asks for");
    }

    #[test]
    fn recipes_that_are_not_run() {
        let settings = |line: &[&str], recipes: &Recipes| {
            crate::Cli::try_parse_from(line).unwrap().batch.settings(recipes).map_err(|e| e.to_string())
        };
        let unknown = settings(&["exo", "--batch-recipe", "Web", "a.jpg"], &recipes()).unwrap_err();
        assert!(unknown.contains("\"Webre 1920\"") && unknown.contains("\"Saját\""), "{unknown}");
        assert!(settings(&["exo", "--batch-recipe", "Web"], &Recipes::new()).is_err());
        // Replacing the originals: only when it is said on the command line too.
        assert!(settings(&["exo", "--batch-recipe", "Saját", "a.jpg"], &recipes()).is_err());
        let sure = ["exo", "--overwrite-originals", "--batch-recipe", "Saját", "a.jpg"];
        assert!(settings(&sure, &recipes()).unwrap().ops.overwrite_originals);
        let folder = ["exo", "--output-dir", "x", "--batch-recipe", "Saját", "a.jpg"];
        assert!(!settings(&folder, &recipes()).unwrap().ops.overwrite_originals);
    }
}
