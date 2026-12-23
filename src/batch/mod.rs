// Batch processing (round 2, tasks 19-21): the file list, renaming with a name pattern, the operations on each file
// and the run on worker threads. Used by the batch window (src/app/batch_window.rs) and the command line (cli.rs).

pub mod cli;
pub mod list;
pub mod naming;
pub mod ops;
pub mod place;
pub mod run;
pub mod steps;

pub use list::{read_facts, BatchList, FileFacts};
pub use naming::{CollisionMode, DateSource, NameProblem, NameSettings, PlannedName};
pub use ops::{plan, BatchError, BatchOps, BatchOptions, ExifSpec, Made, OutFormat, ResizeSpec, Turn};
pub use run::{default_threads, system_trash, BatchReport, BatchRun, Failure};
pub use steps::{full_order, Anchor, AutoTone, MoreOps, Shape, StepKind};

/// The batch window's settings, kept in the settings file.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BatchSettings {
    pub sort: crate::settings::SortOrder,
    pub names: NameSettings,
    pub ops: BatchOps,
}

/// Saved settings of the batch window under a name ("recipes", round 3, task 38).
pub type Recipes = std::collections::BTreeMap<String, BatchSettings>;

/// A recipe by its name; upper and lower case only matter if two names differ in nothing else.
pub fn find_recipe<'a>(recipes: &'a Recipes, name: &str) -> Option<&'a BatchSettings> {
    let name = name.trim();
    let same = |other: &String| other.to_lowercase() == name.to_lowercase();
    recipes.get(name).or_else(|| recipes.iter().find(|(other, _)| same(other)).map(|(_, found)| found))
}
