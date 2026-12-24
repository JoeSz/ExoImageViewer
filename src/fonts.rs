// System fonts for text and text watermarks (task 16): the family list for the dialog, and loading one face.
// fontdb finds the fonts (fontconfig folders on Linux, C:\Windows\Fonts on Windows); ab_glyph draws them.
// The font database is read once (it takes a moment), loaded faces are kept.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ab_glyph::{FontArc, FontVec};
use fontdb::{Database, Family, Query, Style, Weight};

pub fn database() -> Arc<Database> {
    static DB: OnceLock<Arc<Database>> = OnceLock::new();
    let db = DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        name_families(&mut db);
        Arc::new(db)
    });
    Arc::clone(db)
}

/// "serif", "monospace" ... stand for installed fonts, also where fontdb's own choice is missing (texts of drawings
/// would disappear).
fn name_families(db: &mut Database) {
    let installed = |db: &Database, names: &[&str]| {
        let there =
            |name: &&&str| db.query(&Query { families: &[Family::Name(name)], ..Query::default() }).is_some();
        names.iter().find(there).map(|name| name.to_string())
    };
    let missing = |db: &Database, family: Family| {
        db.query(&Query { families: &[family], ..Query::default() }).is_none()
    };
    let sans = ["Noto Sans", "DejaVu Sans", "Segoe UI", "Arial", "Liberation Sans", "Adwaita Sans"];
    let any = installed(db, &sans).or_else(|| Some(db.faces().next()?.families.first()?.0.clone()));
    let Some(any) = any else { return };
    if missing(db, Family::SansSerif) {
        db.set_sans_serif_family(any.clone());
    }
    if missing(db, Family::Serif) {
        let serif = ["Noto Serif", "DejaVu Serif", "Times New Roman", "Liberation Serif", "Georgia"];
        db.set_serif_family(installed(db, &serif).unwrap_or_else(|| any.clone()));
    }
    if missing(db, Family::Monospace) {
        let mono = ["Noto Sans Mono", "DejaVu Sans Mono", "Consolas", "Courier New", "Liberation Mono"];
        db.set_monospace_family(installed(db, &mono).unwrap_or_else(|| any.clone()));
    }
    if missing(db, Family::Cursive) {
        db.set_cursive_family(any.clone());
    }
    if missing(db, Family::Fantasy) {
        db.set_fantasy_family(any);
    }
}

/// The font families of the system, sorted, each once.
pub fn system_fonts() -> Vec<String> {
    let mut names: Vec<String> =
        database().faces().filter_map(|face| face.families.first().map(|(name, _)| name.clone())).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// A family whose letters are all equally wide (the name "monospace" alone does not lead to one everywhere).
pub fn mono_font() -> String {
    let db = database();
    let chosen = db
        .query(&Query { families: &[Family::Monospace], ..Query::default() })
        .and_then(|id| db.face(id))
        .filter(|face| face.monospaced);
    let family = |face: &fontdb::FaceInfo| Some(face.families.first()?.0.clone());
    // Some of them do not say it of themselves; their names do.
    let by_name = || {
        let mut names: Vec<String> = db.faces().filter_map(family).collect();
        names.retain(|name| name.split(' ').any(|word| word == "Mono"));
        names.sort_by_key(|name| (!name.starts_with("Noto Sans Mono"), name.clone()));
        names.into_iter().next()
    };
    chosen
        .and_then(family)
        .or_else(by_name)
        .or_else(|| family(db.faces().find(|face| face.monospaced && face.style == Style::Normal)?))
        .unwrap_or_else(|| "monospace".to_string())
}

/// A plain, easily readable family out of the installed ones.
pub fn default_font(fonts: &[String]) -> String {
    for wanted in ["Noto Sans", "DejaVu Sans", "Segoe UI", "Arial", "Adwaita Sans"] {
        if fonts.iter().any(|f| f == wanted) {
            return wanted.to_string();
        }
    }
    fonts.first().cloned().unwrap_or_else(|| "sans-serif".into())
}

/// The same for drawing on the image (looked up once).
pub fn plain_font() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| default_font(&system_fonts()))
}

/// A loaded face and whether it really is bold (if not, the drawing makes it bolder itself).
#[derive(Clone)]
pub struct LoadedFont {
    pub font: FontArc,
    pub is_bold: bool,
}

/// Family, bold, italic.
type FontKey = (String, bool, bool);

/// The face of `family` in the asked weight / style; the system's sans-serif if the family is missing.
/// None only when the system has no usable font at all.
pub fn load_font(family: &str, bold: bool, italic: bool) -> Option<LoadedFont> {
    static CACHE: OnceLock<Mutex<HashMap<FontKey, LoadedFont>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (family.to_string(), bold, italic);
    if let Some(found) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return Some(found);
    }
    let db = database();
    let families = [Family::Name(family), Family::SansSerif, Family::Serif];
    let query = Query {
        families: &families,
        weight: if bold { Weight::BOLD } else { Weight::NORMAL },
        style: if italic { Style::Italic } else { Style::Normal },
        ..Query::default()
    };
    // Some systems have no sans-serif alias: then any face at all.
    let id = db.query(&query).or_else(|| db.faces().next().map(|face| face.id))?;
    let is_bold = db.face(id).is_some_and(|face| face.weight.0 >= 600);
    let font =
        db.with_face_data(id, |data, index| FontVec::try_from_vec_and_index(data.to_vec(), index).ok())??;
    let loaded = LoadedFont { font: FontArc::new(font), is_bold };
    if let Ok(mut c) = cache.lock() {
        c.insert(key, loaded.clone());
    }
    Some(loaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_family_falls_back() {
        // The build machine has at least one font (Slint needs one too).
        assert!(!system_fonts().is_empty());
        assert!(load_font("No Such Font 12345", false, false).is_some());
    }

    #[test]
    fn letters_of_the_mono_font_are_equally_wide() {
        use ab_glyph::Font;
        let name = mono_font();
        println!("mono font: {name}");
        // (A build machine may have none.)
        if name != "monospace" {
            let font = load_font(&name, false, false).unwrap().font;
            let width = |letter| font.h_advance_unscaled(font.glyph_id(letter));
            assert_eq!(width('i'), width('W'), "{name}");
        }
    }
}
