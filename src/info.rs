// The contents of the properties panel: file data and the EXIF data of the image (camera, exposure, the
// descriptions people write into photos, GPS). Labels are keys; main.slint translates them (Tr.info-label).

use std::path::Path;

use exif::{Context, Exif, In, Tag, Value};

use crate::image_io::{read_exif, LoadedImage};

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

/// The comment written into a JPEG file itself (not EXIF), as old programs and IrfanView do.
fn jpeg_comment(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut start = [0; 2];
    file.read_exact(&mut start).ok()?;
    if start != [0xFF, 0xD8] {
        return None;
    }
    let mut texts = Vec::new();
    let mut head = [0; 4];
    // The parts in front of the picture: marker, length, data.
    while texts.len() < 20 && file.read_exact(&mut head).is_ok() && head[0] == 0xFF && head[1] != 0xDA {
        let length = u16::from_be_bytes([head[2], head[3]]).checked_sub(2)?;
        if head[1] == 0xFE {
            let mut data = vec![0; usize::from(length)];
            file.read_exact(&mut data).ok()?;
            let text = match String::from_utf8(data) {
                Ok(text) => text,
                // Old programs: one byte per letter.
                Err(err) => err.into_bytes().into_iter().map(char::from).collect(),
            };
            let text = text.trim_matches(['\0', ' ', '\r', '\n']).to_string();
            if !text.is_empty() {
                texts.push(text);
            }
        } else {
            file.seek(SeekFrom::Current(i64::from(length))).ok()?;
        }
    }
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// All lines for one image. Groups without any value are left out.
pub fn image_info(loaded: &LoadedImage) -> Vec<InfoLine> {
    let path = &loaded.path;
    let (w, h) = (loaded.image.width(), loaded.image.height());
    let megapixels = f64::from(w) * f64::from(h) / 1_000_000.0;
    let mut lines = vec![
        heading("file"),
        line("name", path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
        line("folder", path.parent().map(|p| p.display().to_string()).unwrap_or_default()),
        line("size", crate::app::human_size(loaded.file_size)),
        line("modified", crate::app::format_time(loaded.modified)),
        line("format", loaded.format.to_string()),
        line("dimensions", format!("{w} × {h} ({megapixels:.1} MP)")),
    ];

    let comment = jpeg_comment(path).map(|text| line("file-comment", text));
    let Some(exif) = read_exif(path) else {
        if let Some(comment) = comment {
            lines.extend([heading("description"), comment]);
        }
        lines.push(line("no-exif", String::new()));
        return lines;
    };
    let mut texts = descriptions(&exif);
    texts.extend(comment);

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
                Value::Ascii(parts) => ascii(parts),
                _ => field.display_value().with_unit(exif).to_string(),
            };
            let text = text.trim().trim_matches('"').trim().to_string();
            (!text.is_empty()).then(|| line(key, text))
        })
        .collect()
}

/// The descriptions: EXIF image description and user comment, the Windows title / subject / comment / keywords /
/// author fields (XP tags, set in the Explorer's file properties), artist, copyright, software.
fn descriptions(exif: &Exif) -> Vec<InfoLine> {
    let mut lines = fields(exif, &[("image-description", Tag::ImageDescription)]);
    if let Some(text) = exif.get_field(Tag::UserComment, In::PRIMARY).and_then(|f| user_comment(&f.value)) {
        lines.push(line("user-comment", text));
    }
    for (key, id) in [("title", 0x9c9b), ("subject", 0x9c9f), ("comment", 0x9c9c), ("keywords", 0x9c9e)] {
        if let Some(text) =
            exif.get_field(Tag(Context::Tiff, id), In::PRIMARY).and_then(|f| xp_text(&f.value))
        {
            lines.push(line(key, text));
        }
    }
    let author = fields(exif, &[("artist", Tag::Artist)]);
    if author.is_empty() {
        // Windows writes the author into XPAuthor.
        if let Some(text) =
            exif.get_field(Tag(Context::Tiff, 0x9c9d), In::PRIMARY).and_then(|f| xp_text(&f.value))
        {
            lines.push(line("artist", text));
        }
    } else {
        lines.extend(author);
    }
    lines.extend(fields(exif, &[("copyright", Tag::Copyright), ("software", Tag::Software)]));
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

/// UserComment: 8 bytes saying the character set, then the text.
fn user_comment(value: &Value) -> Option<String> {
    let Value::Undefined(bytes, _) = value else { return None };
    if bytes.len() <= 8 {
        return None;
    }
    let (charset, text) = bytes.split_at(8);
    let text =
        if charset.starts_with(b"UNICODE") { utf16le(text) } else { String::from_utf8_lossy(text).into() };
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
    (!text.is_empty()).then_some(text)
}

/// The Windows XP* tags: UTF-16LE text, ended by a zero.
fn xp_text(value: &Value) -> Option<String> {
    let Value::Byte(bytes) = value else { return None };
    let text = utf16le(bytes).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
    (!text.is_empty()).then_some(text)
}

fn utf16le(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    String::from_utf16_lossy(&units)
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
        let lines = image_info(&load_image(&jpeg).unwrap());
        let value = |key: &str| lines.iter().find(|l| l.key == key && !l.heading).map(|l| l.value.clone());
        assert_eq!(value("name").as_deref(), Some("o6.jpg"));
        assert_eq!(value("format").as_deref(), Some("JPEG"));
        assert!(value("dimensions").unwrap().starts_with("48 × 64"));
        assert!(value("orientation").is_some(), "{lines:?}");
        assert!(lines.iter().any(|l| l.heading && l.key == "exposure"));
        // A PNG without EXIF: the file group and a "no EXIF" line.
        let png = dir.join("a.png");
        write_image(&png, 10, 10);
        let lines = image_info(&load_image(&png).unwrap());
        assert!(lines.iter().any(|l| l.key == "no-exif"));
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

    #[test]
    fn comment_in_a_jpeg() {
        let dir = crate::test_fixtures::temp_dir("jpeg-comment");
        let file = dir.join("a.jpg");
        let segment = |marker: u8, data: &[u8]| {
            let length = (data.len() as u16 + 2).to_be_bytes();
            [&[0xFF, marker], &length[..], data].concat()
        };
        let parts = [&[0xFF, 0xD8][..], &segment(0xE0, &[1, 2, 3]), &segment(0xFE, "Szia ő\0".as_bytes())];
        std::fs::write(&file, [parts.concat(), segment(0xFE, b"f\xFCr"), segment(0xDA, b"x")].concat())
            .unwrap();
        assert_eq!(jpeg_comment(&file).as_deref(), Some("Szia ő\nfür"));
        std::fs::write(&file, b"\x89PNG").unwrap();
        assert_eq!(jpeg_comment(&file), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn text_decoders() {
        let mut bytes = b"ASCII\0\0\0Hello\0".to_vec();
        assert_eq!(user_comment(&Value::Undefined(bytes.clone(), 0)).as_deref(), Some("Hello"));
        bytes = b"UNICODE\0".to_vec();
        bytes.extend("Szia é".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(user_comment(&Value::Undefined(bytes, 0)).as_deref(), Some("Szia é"));
        let xp: Vec<u8> = "Cím ő".encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        assert_eq!(xp_text(&Value::Byte(xp)).as_deref(), Some("Cím ő"));
        assert_eq!(user_comment(&Value::Undefined(vec![0; 12], 0)), None);
    }
}
