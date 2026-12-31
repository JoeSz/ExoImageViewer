// The contents of the properties panel: file data and the EXIF data of the image (camera, exposure, the
// descriptions people write into photos, GPS). Labels are keys; main.slint translates them (Tr.info-label).

use std::path::Path;

use exif::{Exif, In, Tag, Value};

use crate::image_io::{moved, shown_tag, LoadedImage, Notes, Seen};
use crate::sealed::read_exif;

/// One line of the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoLine {
    pub key: &'static str,
    pub value: String,
    pub heading: bool,
}

fn heading(key: &'static str) -> InfoLine {
    InfoLine { key, value: String::new(), heading: true }
}

fn line(key: &'static str, value: String) -> InfoLine {
    InfoLine { key, value, heading: false }
}

/// All lines for one image. Groups without any value are left out.
pub fn image_info(loaded: &LoadedImage, notes: &Notes, seen: &Seen) -> Vec<InfoLine> {
    let path = &loaded.path;
    let (w, h) = (loaded.image.width(), loaded.image.height());
    // (A new description has changed it since the picture was read.)
    let file_size = std::fs::metadata(path).map_or(loaded.file_size, |meta| meta.len());
    let megapixels = f64::from(w) * f64::from(h) / 1_000_000.0;
    let mut lines = vec![
        heading("file"),
        line("name", path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
        line("folder", path.parent().map(|p| p.display().to_string()).unwrap_or_default()),
        line("size", crate::app::human_size(file_size)),
        line("modified", crate::app::format_time(loaded.modified)),
        line("format", loaded.format.to_string()),
        line("dimensions", format!("{w} × {h} ({megapixels:.1} MP)")),
    ];
    if let Some(name) = loaded.colours.as_ref().and_then(|icc| crate::colour::name(icc)) {
        lines.push(line("colour-profile", name));
    }

    let mut texts = descriptions(notes);
    texts.extend(seen_lines(seen));
    let Some(exif) = read_exif(path) else {
        if !texts.is_empty() {
            lines.push(heading("description"));
            lines.extend(texts);
        }
        lines.push(line("no-exif", String::new()));
        return lines;
    };
    texts.extend(fields(&exif, &[("software", Tag::Software)]));

    let groups: [(&'static str, Vec<InfoLine>); 4] = [
        ("camera", fields(&exif, &[("make", Tag::Make), ("model", Tag::Model), ("lens", Tag::LensModel)])),
        (
            "exposure",
            fields(
                &exif,
                &[
                    ("taken", Tag::DateTimeOriginal),
                    ("exposure-time", Tag::ExposureTime),
                    ("aperture", Tag::FNumber),
                    ("iso", Tag::PhotographicSensitivity),
                    ("focal-length", Tag::FocalLength),
                    ("focal-length-35", Tag::FocalLengthIn35mmFilm),
                    ("flash", Tag::Flash),
                    ("orientation", Tag::Orientation),
                ],
            ),
        ),
        ("description", texts),
        ("gps", gps(&exif)),
    ];
    for (key, group) in groups {
        if !group.is_empty() {
            lines.push(heading(key));
            lines.extend(group);
        }
    }
    lines
}

/// How the photo was taken, for comparing two of them.
pub fn camera_info(path: &Path) -> Vec<InfoLine> {
    let tags = [
        ("exposure-time", Tag::ExposureTime),
        ("aperture", Tag::FNumber),
        ("iso", Tag::PhotographicSensitivity),
        ("focal-length", Tag::FocalLength),
        ("model", Tag::Model),
        ("lens", Tag::LensModel),
    ];
    read_exif(path).map(|exif| fields(&exif, &tags)).unwrap_or_default()
}

/// The given tags as readable text (with units), empty values left out.
fn fields(exif: &Exif, tags: &[(&'static str, Tag)]) -> Vec<InfoLine> {
    tags.iter()
        .filter_map(|&(key, tag)| {
            let field = exif.get_field(tag, In::PRIMARY)?;
            let text = match &field.value {
                // (Written as in the fields for editing.)
                Value::Ascii(parts) if tag == Tag::DateTimeOriginal => {
                    let text = ascii(parts);
                    moved(&text, 0).unwrap_or(text)
                }
                Value::Ascii(parts) => ascii(parts),
                _ => field.display_value().with_unit(exif).to_string(),
            };
            let text = text.trim().trim_matches('"').trim().to_string();
            (!text.is_empty()).then(|| line(key, text))
        })
        .collect()
}

/// What people have written about the picture.
fn descriptions(notes: &Notes) -> Vec<InfoLine> {
    let tags: Vec<&str> = notes.tags.iter().map(|tag| shown_tag(tag)).collect();
    let texts = [
        ("title", notes.title.clone()),
        ("image-description", notes.description.clone()),
        ("comment", notes.comment.clone()),
        ("tags", tags.join(", ")),
        ("rating", if notes.rating > 0 { format!("{} / 5", notes.rating) } else { String::new() }),
        ("artist", notes.artist.clone()),
        ("copyright", notes.copyright.clone()),
    ];
    texts.into_iter().filter(|(_, text)| !text.is_empty()).map(|(key, text)| line(key, text)).collect()
}

/// What other programs have found in the picture and written into it.
pub fn seen_lines(seen: &Seen) -> Vec<InfoLine> {
    let mut lines = Vec::new();
    for one in &seen.translations {
        let texts = [&one.title, &one.description].into_iter().filter(|text| !text.is_empty());
        let texts: Vec<&str> = texts.map(String::as_str).collect();
        lines.push(line("translation", format!("({}) {}", one.language, texts.join("\n"))));
    }
    if !seen.place.is_empty() {
        lines.push(line("place", seen.place.clone()));
    }
    let marks = [
        ("screenshot", seen.screenshot),
        ("series", seen.series == Some(false)),
        ("series-best", seen.series == Some(true)),
    ];
    lines.extend(marks.into_iter().filter(|(_, is)| *is).map(|(key, _)| line(key, String::new())));
    lines
}

/// Latitude / longitude as decimal degrees with N/S/E/W, altitude in metres.
fn gps(exif: &Exif) -> Vec<InfoLine> {
    let mut lines = Vec::new();
    for (key, tag, reference) in [
        ("latitude", Tag::GPSLatitude, Tag::GPSLatitudeRef),
        ("longitude", Tag::GPSLongitude, Tag::GPSLongitudeRef),
    ] {
        let Some(Value::Rational(parts)) = exif.get_field(tag, In::PRIMARY).map(|f| &f.value) else {
            continue;
        };
        if parts.len() < 3 {
            continue;
        }
        let degrees = parts[0].to_f64() + parts[1].to_f64() / 60.0 + parts[2].to_f64() / 3600.0;
        let side = exif
            .get_field(reference, In::PRIMARY)
            .and_then(|f| if let Value::Ascii(v) = &f.value { Some(ascii(v)) } else { None })
            .unwrap_or_default();
        lines.push(line(key, format!("{degrees:.6}° {}", side.trim())));
    }
    lines.extend(fields(exif, &[("altitude", Tag::GPSAltitude)]));
    lines
}

/// The GPS position of a photo as signed decimal degrees (latitude, longitude): south and west are negative.
pub fn gps_position(path: &Path) -> Option<(f64, f64)> {
    let exif = read_exif(path)?;
    let coordinate = |tag: Tag, reference: Tag| -> Option<f64> {
        let Value::Rational(parts) = &exif.get_field(tag, In::PRIMARY)?.value else { return None };
        if parts.len() < 3 {
            return None;
        }
        let side = exif
            .get_field(reference, In::PRIMARY)
            .and_then(|f| if let Value::Ascii(v) = &f.value { Some(ascii(v)) } else { None })
            .unwrap_or_default();
        Some(signed_degrees(parts[0].to_f64(), parts[1].to_f64(), parts[2].to_f64(), &side))
    };
    let lat = coordinate(Tag::GPSLatitude, Tag::GPSLatitudeRef)?;
    let lon = coordinate(Tag::GPSLongitude, Tag::GPSLongitudeRef)?;
    (lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

/// Degrees, minutes, seconds and N/S/E/W as one signed number.
fn signed_degrees(degrees: f64, minutes: f64, seconds: f64, side: &str) -> f64 {
    let value = degrees + minutes / 60.0 + seconds / 3600.0;
    if matches!(side.trim(), "S" | "W") {
        -value
    } else {
        value
    }
}

/// The map services of the properties panel (the keys main.slint sends).
#[cfg(test)]
pub const MAP_SERVICES: [&str; 5] =
    ["google-maps", "google-earth", "openstreetmap", "bing-maps", "apple-maps"];

/// The web page of a map service showing the position (None for an unknown service).
pub fn map_url(service: &str, lat: f64, lon: f64) -> Option<String> {
    let (la, lo) = (format!("{lat:.6}"), format!("{lon:.6}"));
    Some(match service {
        "google-maps" => format!("https://www.google.com/maps/search/?api=1&query={la},{lo}"),
        "google-earth" => format!("https://earth.google.com/web/search/{la},{lo}"),
        "openstreetmap" => format!("https://www.openstreetmap.org/?mlat={la}&mlon={lo}#map=16/{la}/{lo}"),
        "bing-maps" => format!("https://www.bing.com/maps?cp={la}~{lo}&lvl=16&sp=point.{la}_{lo}"),
        "apple-maps" => format!("https://maps.apple.com/?ll={la},{lo}&q={la},{lo}&z=16"),
        _ => return None,
    })
}

/// Brightness histogram with `bins` columns, the highest one 1.0. Every n-th pixel is counted (about 250 000
/// of them), which is plenty for the small chart and fast for big photos.
pub fn histogram(img: &image::DynamicImage, bins: usize) -> Vec<f32> {
    use image::GenericImageView;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || bins == 0 {
        return Vec::new();
    }
    let step = ((u64::from(w) * u64::from(h) / 250_000) as f64).sqrt().max(1.0) as u32;
    let mut counts = vec![0u32; bins];
    for y in (0..h).step_by(step as usize) {
        for x in (0..w).step_by(step as usize) {
            let [r, g, b, _] = img.get_pixel(x, y).0;
            // Rec. 709 luma
            let luma = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
            counts[((luma / 256.0) * bins as f32) as usize % bins] += 1;
        }
    }
    let max = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
    counts.into_iter().map(|c| c as f32 / max).collect()
}

fn ascii(parts: &[Vec<u8>]) -> String {
    parts
        .iter()
        .map(|p| String::from_utf8_lossy(p).trim_end_matches('\0').to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::load_image;
    use crate::test_fixtures::{temp_dir, write_image, write_jpeg_with_orientation};

    #[test]
    fn file_lines_and_exif_orientation() {
        let dir = temp_dir("info");
        let jpeg = dir.join("o6.jpg");
        write_jpeg_with_orientation(&jpeg, 64, 48, 6);
        let lines = image_info(&load_image(&jpeg).unwrap(), &Notes::default(), &Seen::default());
        let value = |key: &str| lines.iter().find(|l| l.key == key && !l.heading).map(|l| l.value.clone());
        assert_eq!(value("name").as_deref(), Some("o6.jpg"));
        assert_eq!(value("format").as_deref(), Some("JPEG"));
        assert!(value("dimensions").unwrap().starts_with("48 × 64"));
        assert!(value("orientation").is_some(), "{lines:?}");
        assert!(lines.iter().any(|l| l.heading && l.key == "exposure"));
        // A PNG without EXIF: the file group and a "no EXIF" line.
        let png = dir.join("a.png");
        write_image(&png, 10, 10);
        let seen = Seen { place: "Tihany".into(), series: Some(true), ..Seen::default() };
        let notes = Notes { rating: 3, ..Notes::default() };
        let lines = image_info(&load_image(&png).unwrap(), &notes, &seen);
        assert!(lines.contains(&line("place", "Tihany".into())));
        assert!(lines.contains(&line("series-best", String::new())));
        assert!(lines.iter().any(|l| l.key == "no-exif"));
        assert!(lines.contains(&line("rating", "3 / 5".into())));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gps_degrees_and_map_links() {
        assert!((signed_degrees(47.0, 30.0, 0.0, "N") - 47.5).abs() < 1e-9);
        assert!((signed_degrees(19.0, 3.0, 36.0, "W") + 19.06).abs() < 1e-9);
        assert_eq!(
            map_url("openstreetmap", 47.5, -19.06).unwrap(),
            "https://www.openstreetmap.org/?mlat=47.500000&mlon=-19.060000#map=16/47.500000/-19.060000"
        );
        for service in MAP_SERVICES {
            let url = map_url(service, 47.5, 19.06).unwrap();
            assert!(url.starts_with("https://") && url.contains("47.500000"), "{url}");
        }
        assert!(map_url("nowhere", 0.0, 0.0).is_none());
    }

    #[test]
    fn histogram_counts_brightness() {
        let mut img = image::RgbImage::new(100, 10);
        for x in 50..100 {
            for y in 0..10 {
                img.put_pixel(x, y, image::Rgb([255, 255, 255]));
            }
        }
        let hist = histogram(&image::DynamicImage::ImageRgb8(img), 64);
        assert_eq!(hist.len(), 64);
        assert_eq!((hist[0], hist[63]), (1.0, 1.0));
        assert!(hist[1..63].iter().all(|&v| v == 0.0));
    }
}
