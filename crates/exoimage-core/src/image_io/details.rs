// The camera data of a file (EXIF) as fields that can be changed, and taking the position or everything out of one file. The
// pixels are not touched, the file keeps its time.

use std::fs::File;
use std::path::Path;

use super::exif_fields::{read, write, NotUnderstood, Shown, ALTITUDE, POSITION, TAKEN_KEY};
use super::exif_write::Tiff;
use super::notes::{change_fields, read_notes, write_notes, FieldChange, NotesEdit};
use super::{
    edit_metadata, place, read_metadata, write_atomic, Clean, MetaEdit, MetaError, Place, SaveError,
};

#[derive(Debug, thiserror::Error)]
pub enum DetailsError {
    /// The keys of the fields whose text makes no sense.
    #[error("not understood: {0:?}")]
    NotUnderstood(Vec<String>),
    #[error(transparent)]
    Save(#[from] SaveError),
}

impl From<MetaError> for DetailsError {
    fn from(err: MetaError) -> Self {
        DetailsError::Save(err.into())
    }
}

/// The fields as they are now; None: they cannot be changed in this file.
pub fn read_details(path: &Path) -> Option<Vec<Shown>> {
    if place(path) != Place::File {
        return None;
    }
    let data = super::opened::read(path).ok()?;
    // (A TIFF file has the fields in itself.)
    let is_tiff = data.starts_with(b"II*\0") || data.starts_with(b"MM\0*");
    let exif = if is_tiff { Some(data) } else { read_metadata(path).exif };
    let tiff = match exif {
        // Damaged: not written over.
        Some(exif) => Tiff::parse(&exif)?,
        None => Tiff::empty(),
    };
    let mut fields = read(&tiff);
    // The comment can be in other places, too.
    let comment = read_notes(path).comment;
    fields.iter_mut().filter(|field| field.key == "comment").for_each(|field| field.text = comment.clone());
    Some(fields)
}

/// Writes the changed fields (key and new text; an empty one removes the field).
pub fn write_details(path: &Path, changes: &[(String, String)]) -> Result<(), DetailsError> {
    if changes.is_empty() {
        return Ok(());
    }
    if place(path) != Place::File {
        return Err(MetaError::Unsupported.into());
    }
    let changed = |key: &str| changes.iter().any(|(changed, _)| changed == key);
    let mut wrong = None;
    let data = super::opened::read(path).map_err(SaveError::from)?;
    let change = FieldChange {
        fields: &mut |tiff| {
            write(tiff, changes).map_err(|NotUnderstood(keys)| {
                wrong = Some(keys);
                MetaError::Damaged
            })
        },
        // The same in other words would be out of date.
        stale: &|space, name| says_the_same(space, name, &changed),
        dates: changed(TAKEN_KEY),
        comments: changed("comment"),
    };
    let new = match change_fields(&data, path, change) {
        Ok(new) => new,
        Err(err) => {
            return Err(match wrong.filter(|keys| !keys.is_empty()) {
                Some(keys) => DetailsError::NotUnderstood(keys),
                None => err.into(),
            });
        }
    };
    keep_time(path, &new)?;
    Ok(())
}

/// Properties of the XMP text that say what one of the changed fields says.
fn says_the_same(space: &str, name: &str, changed: &dyn Fn(&str) -> bool) -> bool {
    let key = match (space, name) {
        ("http://ns.adobe.com/exif/1.0/", "DateTimeOriginal" | "DateTimeDigitized")
        | ("http://ns.adobe.com/photoshop/1.0/", "DateCreated")
        | ("http://ns.adobe.com/xap/1.0/", "CreateDate") => TAKEN_KEY,
        ("http://ns.adobe.com/exif/1.0/", "GPSAltitude" | "GPSAltitudeRef") => ALTITUDE,
        ("http://ns.adobe.com/exif/1.0/", name) if name.starts_with("GPS") => POSITION,
        ("http://ns.adobe.com/exif/1.0/", "ExposureTime" | "ShutterSpeedValue") => "exposure-time",
        ("http://ns.adobe.com/exif/1.0/", "FNumber" | "ApertureValue") => "aperture",
        ("http://ns.adobe.com/exif/1.0/", "ISOSpeedRatings") => "iso",
        ("http://ns.adobe.com/exif/1.0/", "FocalLength") => "focal-length",
        ("http://ns.adobe.com/exif/1.0/", "FocalLengthIn35mmFilm") => "focal-length-35",
        ("http://ns.adobe.com/exif/1.0/", "UserComment") => "comment",
        ("http://ns.adobe.com/tiff/1.0/", "Make") => "make",
        ("http://ns.adobe.com/tiff/1.0/", "Model") => "model",
        ("http://ns.adobe.com/exif/1.0/aux/", "Lens") | ("http://cipa.jp/exif/1.0/", "LensModel") => "lens",
        ("http://ns.adobe.com/exif/1.0/aux/", "OwnerName") => "camera-owner",
        ("http://ns.adobe.com/exif/1.0/aux/", "SerialNumber") => "camera-number",
        ("http://ns.adobe.com/xap/1.0/", "CreatorTool") => "software",
        ("http://ns.adobe.com/xap/1.0/", "ModifyDate") => "date-changed",
        _ => return false,
    };
    changed(key)
}

/// Takes the position or everything out of one file. True: something had to go as a whole because a position was in it.
pub fn clean_file(path: &Path, clean: Clean) -> Result<bool, SaveError> {
    let data = super::opened::read(path)?;
    let edited = edit_metadata(&data, &MetaEdit { clean, ..MetaEdit::default() })?;
    keep_time(path, &edited.data)?;
    if clean == Clean::All {
        // Also what KDE keeps beside the file.
        let nothing = NotesEdit {
            title: Some(String::new()),
            description: Some(String::new()),
            tags: Some(Vec::new()),
            rating: Some(0),
            artist: Some(String::new()),
            copyright: Some(String::new()),
        };
        write_notes(path, &nothing)?;
    }
    Ok(edited.extras_dropped)
}

fn keep_time(path: &Path, data: &[u8]) -> Result<(), SaveError> {
    let modified = std::fs::metadata(path).and_then(|meta| meta.modified());
    write_atomic(path, data)?;
    // Not essential.
    if let Ok(modified) = modified {
        let _ = File::options().write(true).open(path).and_then(|file| file.set_modified(modified));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::{load_image, Notes};
    use crate::test_fixtures::{camera_file, temp_dir};
    use image::ImageFormat;

    fn text(path: &Path, key: &str) -> String {
        let fields = read_details(path).unwrap();
        fields.into_iter().find(|field| field.key == key).map(|field| field.text).unwrap_or_default()
    }

    fn change(path: &Path, changes: &[(&str, &str)]) -> Result<(), DetailsError> {
        let changes: Vec<_> = changes.iter().map(|(key, text)| (key.to_string(), text.to_string())).collect();
        write_details(path, &changes)
    }

    fn files(name: &str) -> Vec<std::path::PathBuf> {
        let dir = temp_dir(name);
        let formats =
            [("a.jpg", ImageFormat::Jpeg), ("a.png", ImageFormat::Png), ("a.webp", ImageFormat::WebP)];
        let mut files: Vec<_> = formats
            .iter()
            .map(|(name, format)| {
                std::fs::write(dir.join(name), camera_file(*format, 6)).unwrap();
                dir.join(name)
            })
            .collect();
        let tiff = dir.join("a.tif");
        image::DynamicImage::ImageRgb8(crate::test_fixtures::red_corner_image(64, 48)).save(&tiff).unwrap();
        files.push(tiff);
        files
    }

    const NEW: [(&str, &str); 6] = [
        ("taken", "2024-08-17 06:42:10"),
        ("position", "46.8467, 17.7234"),
        ("lens", "FE 24-70mm F2.8"),
        ("exposure-time", "1/250"),
        ("comment", "stég, reggel"),
        ("make", "Sony"),
    ];

    #[test]
    fn changed_in_every_format() {
        for path in files("details") {
            let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
            File::options().write(true).open(&path).unwrap().set_modified(long_ago).unwrap();
            let pixels = |path: &Path| load_image(path).unwrap().image.to_rgba8().into_raw();
            let before = pixels(&path);
            change(&path, &NEW).unwrap();
            for (key, value) in NEW {
                assert_eq!(text(&path, key), value, "{path:?} {key}");
            }
            // One more change, and the description beside it.
            let notes = Notes { title: "Tó".into(), ..read_notes(&path) };
            write_notes(&path, &NotesEdit::between(&read_notes(&path), &notes)).unwrap();
            change(&path, &[("taken", "2024-08-17 07:42:10")]).unwrap();
            assert_eq!(text(&path, "taken"), "2024-08-17 07:42:10");
            assert_eq!(text(&path, "lens"), "FE 24-70mm F2.8");
            assert_eq!(read_notes(&path).title, "Tó", "{path:?}");
            assert_eq!(read_notes(&path).comment, "stég, reggel", "{path:?}");
            assert_eq!(pixels(&path), before, "{path:?}");
            assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), long_ago);
        }
    }

    #[test]
    fn nothing_is_written_if_a_field_is_not_understood() {
        for path in files("details-wrong") {
            let before = std::fs::read(&path).unwrap();
            let result = change(&path, &[("make", "Sony"), ("taken", "yesterday"), ("iso", "many")]);
            assert!(
                matches!(result, Err(DetailsError::NotUnderstood(keys)) if keys == ["taken", "iso"]),
                "{path:?}"
            );
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
    }

    #[test]
    fn the_position_or_everything_taken_out() {
        for path in files("details-clean") {
            change(&path, &NEW).unwrap();
            let notes = Notes { title: "Tó".into(), tags: vec!["fog".into()], ..read_notes(&path) };
            write_notes(&path, &NotesEdit::between(&read_notes(&path), &notes)).unwrap();
            clean_file(&path, Clean::Gps).unwrap();
            assert_eq!(text(&path, "position"), "", "{path:?}");
            assert_eq!(text(&path, "lens"), "FE 24-70mm F2.8", "{path:?}");
            assert_eq!(read_notes(&path).title, "Tó");
            clean_file(&path, Clean::All).unwrap();
            assert_eq!(read_notes(&path), Notes::default(), "{path:?}");
            let left: Vec<_> = read_details(&path).unwrap();
            assert!(left.iter().all(|field| field.text.is_empty()), "{path:?} {left:?}");
            load_image(&path).unwrap();
        }
    }

    #[test]
    fn the_same_in_other_words_does_not_stay_behind() {
        let path = files("details-xmp").remove(0);
        let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
            <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:CreateDate="2020-01-01T10:00:00"
            xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" photoshop:DateCreated="2020-01-01" photoshop:City="Tihany"/>
            </rdf:RDF></x:xmpmeta>"#;
        let data = super::super::notes::carry(&std::fs::read(&path).unwrap(), Some(xmp), None).unwrap();
        std::fs::write(&path, data).unwrap();
        change(&path, &[("taken", "2024-08-17 06:42:10")]).unwrap();
        let data = std::fs::read(&path).unwrap();
        let has = |what: &[u8]| data.windows(what.len()).any(|part| part == what);
        assert!(!has(b"CreateDate") && !has(b"DateCreated") && has(b"Tihany"));
    }
}
