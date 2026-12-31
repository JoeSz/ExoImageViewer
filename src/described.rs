// What the script photo-describe knows about a picture and keeps only in its database (SQLite, only read here). What stands in the
// picture itself always comes first; this only adds what is missing there. Off unless it is switched on in the settings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

use crate::image_io::{is_ai_tag, shown_tag, Notes, Seen};
use crate::info::InfoLine;

/// The columns of the picture's row that are not empty. (An older database does not have all of them.)
pub type Row = HashMap<String, String>;

/// A code, and its names in English, Hungarian and German; those of the categories as the script writes them as tags.
type Named = (&'static str, [&'static str; 3]);

const QUALITY: &[Named] = &[
    ("good", ["good", "jó", "gut"]),
    ("ok", ["ok", "közepes", "mittel"]),
    ("poor", ["poor", "gyenge", "schlecht"]),
];

const ISSUES: &[Named] = &[
    ("blurry", ["blurry", "elmosódott", "verschwommen"]),
    ("motion_blur", ["motion blur", "bemozdult", "verwackelt"]),
    ("out_of_focus", ["out of focus", "életlen", "unscharf"]),
    ("too_dark", ["too dark", "sötét", "zu dunkel"]),
    ("overexposed", ["overexposed", "beégett", "überbelichtet"]),
    ("noisy", ["noisy", "zajos", "verrauscht"]),
    ("low_contrast", ["low contrast", "fakó", "kontrastarm"]),
    ("tilted", ["tilted", "ferde", "schief"]),
    ("eyes_closed", ["eyes closed", "csukott szem", "Augen zu"]),
    ("cut_off", ["cut off", "levágott", "abgeschnitten"]),
];

const KINDS: &[Named] = &[
    ("photo", ["photo", "fotó", "Foto"]),
    ("screenshot", ["screenshot", "képernyőkép", "Bildschirmfoto"]),
    ("document", ["document", "dokumentum", "Dokument"]),
    ("receipt", ["receipt", "számla, blokk", "Rechnung, Beleg"]),
    ("meme", ["meme", "mém", "Meme"]),
    ("drawing", ["drawing", "rajz, grafika", "Zeichnung, Grafik"]),
    ("other", ["other", "egyéb", "Sonstiges"]),
];

const PERSONAL: &[Named] = &[
    ("id_document", ["identity document", "személyi okmány", "Ausweis"]),
    ("bank_card", ["bank card", "bankkártya", "Bankkarte"]),
    (
        "personal_document",
        ["document with personal data", "személyes adat", "Dokument mit persönlichen Daten"],
    ),
];

const CATEGORIES: &[Named] = &[
    ("indoor", ["indoor", "beltér", "drinnen"]),
    ("outdoor", ["outdoor", "kültér", "draußen"]),
    ("day", ["day", "nappal", "Tag"]),
    ("night", ["night", "éjszaka", "Nacht"]),
    ("city", ["city", "város", "Stadt"]),
    ("landscape", ["landscape", "táj", "Landschaft"]),
    ("beach", ["beach", "tengerpart", "Strand"]),
    ("mountain", ["mountain", "hegy", "Berge"]),
    ("snow", ["snow", "hó", "Schnee"]),
    ("forest", ["forest", "erdő", "Wald"]),
    ("water", ["water", "víz", "Wasser"]),
    ("garden", ["garden", "kert", "Garten"]),
    ("home", ["home", "otthon", "Zuhause"]),
    ("restaurant", ["restaurant", "étterem", "Restaurant"]),
    ("landmark", ["landmark", "nevezetesség", "Sehenswürdigkeit"]),
    ("selfie", ["selfie", "szelfi", "Selfie"]),
    ("portrait", ["portrait", "portré", "Porträt"]),
    ("group_photo", ["group photo", "csoportkép", "Gruppenfoto"]),
    ("child", ["child", "gyerek", "Kind"]),
    ("pet", ["pet", "háziállat", "Haustier"]),
    ("animal", ["animal", "állat", "Tier"]),
    ("food", ["food", "étel", "Essen"]),
    ("drink", ["drink", "ital", "Getränk"]),
    ("plant", ["plant", "növény", "Pflanze"]),
    ("vehicle", ["vehicle", "jármű", "Fahrzeug"]),
    ("architecture", ["architecture", "építészet", "Architektur"]),
    ("art", ["art", "művészet", "Kunst"]),
    ("sport", ["sport", "sport", "Sport"]),
    ("birthday", ["birthday", "születésnap", "Geburtstag"]),
    ("wedding", ["wedding", "esküvő", "Hochzeit"]),
    ("party", ["party", "buli", "Party"]),
    ("christmas", ["christmas", "karácsony", "Weihnachten"]),
    ("travel", ["travel", "utazás", "Reise"]),
    ("concert", ["concert", "koncert", "Konzert"]),
];

/// The database that counts for this picture, as photo-describe chooses it: that of the nearest folder above the picture that has
/// one of its own (also when nothing is in it yet), otherwise the usual one. `typed`: from the settings, instead of the usual one.
pub fn file_for(picture: &Path, typed: Option<&Path>) -> Option<PathBuf> {
    let mut above = picture.ancestors().skip(1).map(|folder| folder.join(".photo_describe"));
    let folder = above.find(|folder| folder.is_dir()).map(|folder| folder.join("photos.db"));
    folder.or_else(|| typed.map(Path::to_path_buf)).or_else(usual).filter(|file| file.is_file())
}

/// Where the script keeps it when nothing else is said: the folder of its configuration, that of the environment, its own.
pub fn usual() -> Option<PathBuf> {
    let home = directories::BaseDirs::new()?.home_dir().to_path_buf();
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let configs = set("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let config = ["joe/photo_describe/photo_describe.conf", "photo_describe.conf"];
    let config = config.iter().find_map(|name| std::fs::read_to_string(configs.join(name)).ok());
    if let Some(folder) = config.and_then(|text| folder_in(&text, &home)).or_else(|| set("PHOTO_DATA_DIR")) {
        return Some(folder.join("photos.db"));
    }
    let new = set("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")).join("joe/photo_describe");
    let old = home.join(".local/share/photo_describe");
    Some(if !new.exists() && old.exists() { old } else { new }.join("photos.db"))
}

/// PHOTO_DATA_DIR in the configuration, a file for the shell. (Only a plain path can be understood here.)
fn folder_in(config: &str, home: &Path) -> Option<PathBuf> {
    let lines = config.lines().map(|line| line.trim_start().trim_start_matches("export "));
    let value = lines.filter_map(|line| line.strip_prefix("PHOTO_DATA_DIR=")).next_back()?;
    let value = match value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        Some(quote) => value[1..].split(quote).next(),
        None => value.split([' ', '\t', '#']).next(),
    }?;
    let below = ["~/", "$HOME/", "${HOME}/"].iter().find_map(|start| value.strip_prefix(start));
    let folder = below.map_or_else(|| PathBuf::from(value), |rest| home.join(rest));
    (!value.is_empty() && !folder.to_string_lossy().contains('$')).then_some(folder)
}

/// None: nothing is known about the picture, or the database cannot be read.
pub fn read(file: &Path, picture: &Path) -> Option<Row> {
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let _ = db.busy_timeout(Duration::from_secs(1));
    // (The script writes the real path, the viewer may have come through a link.)
    let real = || row(&db, std::fs::canonicalize(picture).ok()?.to_str()?);
    row(&db, picture.to_str()?).or_else(real)
}

fn row(db: &Connection, path: &str) -> Option<Row> {
    let mut question = db.prepare("SELECT * FROM photos WHERE path = ?1").ok()?;
    let columns: Vec<String> = question.column_names().map(str::to_string).collect();
    let mut rows = question.query([path]).ok()?;
    let row = rows.next().ok()??;
    let value = |place: usize| match row.get_ref(place).ok()? {
        ValueRef::Integer(number) => Some(number.to_string()),
        ValueRef::Text(text) => Some(String::from_utf8_lossy(text).trim().to_string()),
        _ => None,
    };
    let values = columns.into_iter().enumerate().filter_map(|(place, name)| Some((name, value(place)?)));
    Some(values.filter(|(_, value)| !value.is_empty()).collect())
}

/// What the picture itself does not say. `language`: "hu", "de", otherwise English.
pub fn lines(row: &Row, notes: &Notes, seen: &Seen, has_position: bool, language: &str) -> Vec<InfoLine> {
    let at = match language {
        "hu" => 1,
        "de" => 2,
        _ => 0,
    };
    let get = |name: &str| row.get(name).map_or("", String::as_str);
    let is_on = |name: &str| get(name) == "1";
    let list = |name: &str| get(name).split(';').map(str::trim).filter(|one| !one.is_empty());
    let named = |code: &str, names: &[Named]| {
        names.iter().find(|(known, _)| *known == code).map_or(code.to_string(), |(_, names)| names[at].into())
    };
    let tags: Vec<String> = notes.tags.iter().map(|tag| shown_tag(tag).to_lowercase()).collect();
    // The script writes the rest as tags, too: "minőség: jó". What the picture says about it counts.
    let says = |names: [&str; 3]| {
        tags.iter().any(|tag| tag.split_once(':').is_some_and(|(name, _)| names.contains(&name.trim())))
    };

    let mut out: Vec<(&'static str, String)> = Vec::new();
    if notes.title.is_empty() {
        out.push(("title", get("title").into()));
    }
    if notes.description.is_empty() {
        out.push(("image-description", get("description").into()));
    }
    let second = get("lang2");
    if !second.is_empty() && seen.translations.is_empty() {
        let texts = [get("title2"), get("description2")].into_iter().filter(|text| !text.is_empty());
        let text = texts.collect::<Vec<_>>().join("\n");
        if !text.is_empty() && notes.description != get("description2") {
            out.push(("translation", format!("({second}) {text}")));
        }
    }
    if !notes.tags.iter().any(|tag| is_ai_tag(tag)) {
        let new = |name: &&str| !tags.contains(&name.to_lowercase());
        out.push(("tags", list("tags").chain(list("tags2")).filter(new).collect::<Vec<_>>().join(", ")));
        let categories = list("cats").filter(|code| {
            let names = CATEGORIES.iter().find(|(known, _)| known == code).map(|(_, names)| names);
            !names.into_iter().flatten().any(|name| tags.contains(&name.to_lowercase()))
        });
        let categories: Vec<String> = categories.map(|code| named(code, CATEGORIES)).collect();
        out.push(("categories", categories.join(", ")));
    }
    if !seen.screenshot && !says(["type", "típus", "typ"]) && !get("kind").is_empty() {
        out.push(("kind", named(get("kind"), KINDS)));
    }
    if get("people") != "0" && !says(["people", "emberek", "personen"]) {
        out.push(("people", get("people").into()));
    }
    if !get("quality").is_empty() && !says(["quality", "minőség", "qualität"]) {
        let issues: Vec<String> = list("issues").map(|code| named(code, ISSUES)).collect();
        let quality = named(get("quality"), QUALITY);
        let text = if issues.is_empty() { quality } else { format!("{quality} ({})", issues.join(", ")) };
        out.push(("quality", text));
    }
    let guessed = get("place_src") == "model";
    // (A guess is worth nothing where the camera has written the position.)
    if seen.place.is_empty() && !(guessed && has_position) {
        let mut place: Vec<&str> =
            ["place", "region", "country"].map(get).into_iter().filter(|name| !name.is_empty()).collect();
        place.dedup();
        out.push((if guessed { "place-estimated" } else { "place" }, place.join(", ")));
    }
    if !says(["sensitive", "érzékeny", "sensibel"]) {
        let personal: Vec<String> = list("sensitive").map(|code| named(code, PERSONAL)).collect();
        out.push(("personal", personal.join(", ")));
    }
    out.push(("text-in-picture", get("ocr_text").into()));
    out.retain(|(_, text)| !text.is_empty());
    if seen.series.is_none() && !get("burst_id").is_empty() {
        out.push((if is_on("burst_best") { "series-best" } else { "series" }, String::new()));
    }
    if !get("sim_id").is_empty() {
        out.push((if is_on("sim_best") { "similar-best" } else { "similar" }, String::new()));
    }
    out.into_iter().map(|(key, value)| InfoLine { key, value, heading: false }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    fn database(folder: &Path, picture: &Path) -> PathBuf {
        std::fs::create_dir_all(folder).unwrap();
        let file = folder.join("photos.db");
        let db = Connection::open(&file).unwrap();
        db.execute_batch(
            "CREATE TABLE photos (path TEXT PRIMARY KEY, title TEXT, description TEXT, tags TEXT, cats TEXT, kind TEXT,
             people INTEGER, quality TEXT, issues TEXT, place TEXT, region TEXT, country TEXT, place_src TEXT, sensitive TEXT,
             burst_id INTEGER, burst_best INTEGER, sim_id INTEGER, ocr_text TEXT, lang2 TEXT, title2 TEXT, description2 TEXT)",
        )
        .unwrap();
        db.execute(
            "INSERT INTO photos VALUES (?1, 'Kutya a parton', 'Egy kutya fut.', 'kutya;tó', 'beach;outdoor', 'photo', 2, 'poor',
             'blurry;too_dark', 'Siófok', '', 'Magyarország', 'model', 'bank_card', 5, 1, 7, 'Speisekarte', 'en', 'Dog', 'A dog runs.')",
            [picture.to_str().unwrap()],
        )
        .unwrap();
        file
    }

    fn keys(lines: &[InfoLine]) -> Vec<&'static str> {
        lines.iter().map(|line| line.key).collect()
    }

    #[test]
    fn the_picture_comes_first() {
        let dir = temp_dir("described");
        let picture = dir.join("a.jpg");
        let row = read(&database(&dir, &picture), &picture).unwrap();
        let all = lines(&row, &Notes::default(), &Seen::default(), false, "hu");
        let texts: Vec<(&str, &str)> = all.iter().map(|line| (line.key, line.value.as_str())).collect();
        assert_eq!(
            texts,
            [
                ("title", "Kutya a parton"),
                ("image-description", "Egy kutya fut."),
                ("translation", "(en) Dog\nA dog runs."),
                ("tags", "kutya, tó"),
                ("categories", "tengerpart, kültér"),
                ("kind", "fotó"),
                ("people", "2"),
                ("quality", "gyenge (elmosódott, sötét)"),
                ("place-estimated", "Siófok, Magyarország"),
                ("personal", "bankkártya"),
                ("text-in-picture", "Speisekarte"),
                ("series-best", ""),
                ("similar", ""),
            ]
        );
        // Everything the script has written into the picture: only what it keeps for itself is left.
        let tags = [
            "AI/kutya",
            "AI/minőség: jó",
            "AI/típus: dokumentum",
            "AI/emberek: 1",
            "AI/érzékeny: bankkártya",
        ];
        let notes = Notes {
            title: "Saját cím".into(),
            description: "Saját leírás".into(),
            tags: tags.map(String::from).to_vec(),
            ..Notes::default()
        };
        let translation = crate::image_io::Translation { language: "en".into(), ..Default::default() };
        let seen = Seen {
            translations: vec![translation],
            place: "Tihany".into(),
            screenshot: false,
            series: Some(false),
        };
        assert_eq!(keys(&lines(&row, &notes, &seen, false, "")), ["text-in-picture", "similar"]);
        // The user's own tags: the others are added.
        let notes = Notes { tags: vec!["Kutya".into(), "Strand".into()], ..Notes::default() };
        let all = lines(&row, &notes, &Seen::default(), true, "");
        let of = |key: &str| all.iter().find(|line| line.key == key).map(|line| line.value.as_str());
        assert_eq!((of("tags"), of("categories")), (Some("tó"), Some("outdoor")));
        assert_eq!(of("place-estimated"), None);
    }

    #[test]
    fn the_database_of_the_folder_counts() {
        let dir = temp_dir("described-folders");
        let picture = dir.join("scans/2026/a.jpg");
        let usual = database(&dir.join("usual"), &picture);
        assert_eq!(file_for(&picture, Some(&usual)), Some(usual.clone()));
        assert_eq!(read(&usual, &dir.join("other.jpg")), None);
        // An own one without anything in it: the usual one does not count for this folder any more.
        let own = dir.join("scans/.photo_describe");
        std::fs::create_dir_all(&own).unwrap();
        assert_eq!(file_for(&picture, Some(&usual)), None);
        let own = database(&own, &picture);
        assert_eq!(file_for(&picture, Some(&usual)), Some(own));
        assert_eq!(file_for(&dir.join("b.jpg"), Some(&usual)), Some(usual));
    }

    #[test]
    fn folder_of_the_configuration() {
        let home = Path::new("/home/anna");
        let folder = |text: &str| folder_in(text, home);
        assert_eq!(folder("#PHOTO_DATA_DIR=\"$HOME/x\"\nPHOTO_TAGS=1"), None);
        assert_eq!(folder("PHOTO_DATA_DIR=\"$HOME/my photos\" # here"), Some(home.join("my photos")));
        assert_eq!(folder("PHOTO_DATA_DIR=/a\nexport PHOTO_DATA_DIR=~/b # x"), Some(home.join("b")));
        assert_eq!(folder("PHOTO_DATA_DIR='/mnt/x'"), Some("/mnt/x".into()));
        assert_eq!(folder("PHOTO_DATA_DIR=\"$OTHER/x\""), None);
        assert_eq!(folder("PHOTO_DATA_DIR="), None);
    }
}
