// The single fields of an EXIF block as text that can be changed: date, position, camera, exposure, comment, and all others
// that hold a text or a number. What belongs to the structure of the file (sizes, compression) and the maker's own block are
// left alone: with a wrong value there the picture could not be opened any more.

use chrono::{Duration, NaiveDateTime};
use exif::{Context, Tag};

use super::exif_write::{Field, List, Raw, Tiff};

const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;
const SIGNED_RATIONAL: u16 = 10;

const DATE: u16 = 0x0132;
const TAKEN: u16 = 0x9003;
pub const TAKEN_KEY: &str = "taken";
const DIGITIZED: u16 = 0x9004;
const COMMENT: u16 = 0x9286;
const EXPOSURE_TIME: u16 = 0x829A;

/// One field of the picture. `key` is what the window knows it by.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub key: String,
    /// The English name of a field that the window has no word for; else empty.
    pub name: String,
    pub text: String,
}

/// The fields that every picture can have, in the order of the window: key, list, tag, and what a new one is stored as.
const KNOWN: [(&str, List, u16, u16); 14] = [
    ("taken", List::Exif, TAKEN, ASCII),
    ("make", List::Main, 0x010F, ASCII),
    ("model", List::Main, 0x0110, ASCII),
    ("lens", List::Exif, 0xA434, ASCII),
    ("exposure-time", List::Exif, EXPOSURE_TIME, RATIONAL),
    ("aperture", List::Exif, 0x829D, RATIONAL),
    ("iso", List::Exif, 0x8827, SHORT),
    ("focal-length", List::Exif, 0x920A, RATIONAL),
    ("focal-length-35", List::Exif, 0xA405, SHORT),
    ("comment", List::Exif, COMMENT, UNDEFINED),
    ("software", List::Main, 0x0131, ASCII),
    ("camera-owner", List::Exif, 0xA430, ASCII),
    ("camera-number", List::Exif, 0xA431, ASCII),
    ("date-changed", List::Main, DATE, ASCII),
];
pub const POSITION: &str = "position";
pub const ALTITUDE: &str = "altitude";

/// Not offered: the structure of the file, pointers, other blocks (also those that the "Description" card writes).
fn is_closed(list: List, tag: u16) -> bool {
    match list {
        List::Main => matches!(
            tag,
            0x00FE..=0x0107 | 0x010A | 0x010E | 0x0111..=0x011D | 0x0128 | 0x012D | 0x013B | 0x013D..=0x0145 | 0x014A
                ..=0x0159 | 0x015B | 0x0200..=0x0214 | 0x02BC | 0x4746 | 0x4749 | 0x8298 | 0x83BB | 0x8649 | 0x8769
                | 0x8773 | 0x8825 | 0x9C9B..=0x9C9F | 0xC4A5 | 0xC612..=0xC7FF
        ),
        List::Exif => {
            matches!(tag, 0x9000 | 0x9101 | 0x927C | 0xA000..=0xA003 | 0xA005 | 0xA20B..=0xA20C | 0xA302)
        }
        List::Gps => true,
    }
}

/// The keys of the fields whose text was not taken; empty: the block is damaged.
#[derive(Debug, PartialEq)]
pub struct NotUnderstood(pub Vec<String>);

/// All fields that can be changed, the known ones first (also those that the picture does not have), then the others.
pub fn read(tiff: &Tiff) -> Vec<Shown> {
    let shown = |key: &str, name: &str, text: String| Shown { key: key.into(), name: name.into(), text };
    let mut all: Vec<Shown> = Vec::new();
    for (key, list, tag, _) in KNOWN {
        let text = tiff.value(list, tag).and_then(|raw| text_of(tag, &raw)).unwrap_or_default();
        all.push(shown(key, "", text));
        if key == "taken" {
            let place = position(tiff).map(|(lat, lon)| format!("{}, {}", short(lat, 6), short(lon, 6)));
            all.push(shown(POSITION, "", place.unwrap_or_default()));
            all.push(shown(ALTITUDE, "", altitude(tiff).map(|metres| short(metres, 1)).unwrap_or_default()));
        }
    }
    for list in [List::Main, List::Exif] {
        for tag in tiff.tags(list) {
            if is_closed(list, tag) || KNOWN.iter().any(|(_, of, known, _)| (*of, *known) == (list, tag)) {
                continue;
            }
            let Some(text) = tiff.value(list, tag).and_then(|raw| text_of(tag, &raw)) else { continue };
            let context = if list == List::Main { Context::Tiff } else { Context::Exif };
            let name = Tag(context, tag).description().map_or(format!("0x{tag:04X}"), str::to_string);
            let name = if tag == DIGITIZED { "Digitized".to_string() } else { name };
            let list = if list == List::Main { "main" } else { "exif" };
            all.push(shown(&format!("{list}-{tag:04x}"), &name, text));
        }
    }
    all
}

/// Writes the changed fields (key and new text); an empty text removes the field. Nothing is written if one of them is not
/// understood.
pub fn write(tiff: &mut Tiff, changes: &[(String, String)]) -> Result<(), NotUnderstood> {
    let mut lists: [(List, Vec<Field>); 3] =
        [(List::Main, Vec::new()), (List::Exif, Vec::new()), (List::Gps, Vec::new())];
    let mut wrong = Vec::new();
    for (key, text) in changes {
        if fields_for(tiff, key, text.trim(), &mut lists).is_none() {
            wrong.push(key.clone());
        }
    }
    if !wrong.is_empty() {
        return Err(NotUnderstood(wrong));
    }
    for (list, fields) in lists {
        if !fields.is_empty() {
            tiff.set_in(list, fields).ok_or(NotUnderstood(Vec::new()))?;
        }
    }
    Ok(())
}

/// What one changed text means for the lists (main, EXIF, GPS). None: it is not understood.
fn fields_for(tiff: &Tiff, key: &str, text: &str, lists: &mut [(List, Vec<Field>); 3]) -> Option<()> {
    if key == POSITION {
        lists[2].1.extend(position_fields(tiff, text)?);
        return Some(());
    }
    if key == ALTITUDE {
        lists[2].1.extend(altitude_fields(tiff, text)?);
        return Some(());
    }
    let (list, tag, usual) = place_of(key)?;
    let old = tiff.value(list, tag);
    let field = field_of(tiff, tag, old.as_ref().map_or(usual, |raw| raw.kind), text)?;
    // Most cameras write the date twice; both mean the photo.
    if tag == TAKEN && tiff.value(list, DIGITIZED).map(|raw| raw.data) == old.map(|raw| raw.data) {
        lists[1].1.push(Field { tag: DIGITIZED, ..field.clone() });
    }
    lists.iter_mut().find(|(of, _)| *of == list)?.1.push(field);
    Some(())
}

fn place_of(key: &str) -> Option<(List, u16, u16)> {
    if let Some((_, list, tag, kind)) = KNOWN.iter().find(|(known, ..)| *known == key) {
        return Some((*list, *tag, *kind));
    }
    let (list, tag) = key.split_once('-')?;
    let list = match list {
        "main" => List::Main,
        "exif" => List::Exif,
        _ => return None,
    };
    let tag = u16::from_str_radix(tag, 16).ok()?;
    (!is_closed(list, tag)).then_some((list, tag, ASCII))
}

// ---------------------------------------------------------------------------------------------------------------
// Values as text and back

fn text_of(tag: u16, raw: &Raw) -> Option<String> {
    let number = |at: usize| raw.numbers.get(at).copied();
    let text = match raw.kind {
        ASCII if matches!(tag, DATE | TAKEN | DIGITIZED) => {
            let text = ascii(&raw.data);
            parse_date(&text).map_or(text, |date| date.format("%Y-%m-%d %H:%M:%S").to_string())
        }
        ASCII => ascii(&raw.data),
        UNDEFINED if tag == COMMENT => comment(raw)?,
        SHORT | LONG if raw.numbers.len() == 1 => short(number(0)?, 0),
        RATIONAL if tag == EXPOSURE_TIME => {
            let seconds = number(0)?;
            let seconds: f64 = seconds;
            if seconds > 0.0 && seconds < 0.3 {
                format!("1/{}", (1.0 / seconds).round())
            } else {
                short(seconds, 2)
            }
        }
        RATIONAL | SIGNED_RATIONAL if raw.numbers.len() == 1 => short(number(0)?, 4),
        _ => return None,
    };
    Some(text)
}

fn ascii(data: &[u8]) -> String {
    let end = data.iter().position(|byte| *byte == 0).unwrap_or(data.len());
    let data = &data[..end];
    match std::str::from_utf8(data) {
        Ok(text) => text.trim().to_string(),
        // Latin 1, as older programs wrote it.
        Err(_) => data.iter().map(|byte| char::from(*byte)).collect::<String>().trim().to_string(),
    }
}

/// The comment says in its first 8 bytes how it is written.
fn comment(raw: &Raw) -> Option<String> {
    let (head, text) = raw.data.split_at_checked(8)?;
    if head.starts_with(b"UNICODE") {
        let units = |big: bool| -> Vec<u16> {
            let unit = |two: &[u8; 2]| if big { u16::from_be_bytes(*two) } else { u16::from_le_bytes(*two) };
            text.as_chunks().0.iter().map(unit).take_while(|unit| *unit != 0).collect()
        };
        // Some write it in the other order than the rest of the block: then there are no usual letters in it.
        let usual = |units: &[u16]| units.iter().filter(|unit| **unit < 0x250).count() * 2 >= units.len();
        let (own, other) = (units(raw.big_endian), units(!raw.big_endian));
        let units = if usual(&own) || !usual(&other) { own } else { other };
        return Some(String::from_utf16_lossy(&units).trim().to_string());
    }
    Some(ascii(text))
}

fn field_of(tiff: &Tiff, tag: u16, kind: u16, text: &str) -> Option<Field> {
    let gone = Field { tag, kind, count: 0, value: Vec::new() };
    if text.is_empty() {
        return Some(gone);
    }
    if matches!(tag, DATE | TAKEN | DIGITIZED) {
        let date = parse_date(text)?.format("%Y:%m:%d %H:%M:%S").to_string();
        return Some(Tiff::text(tag, &date));
    }
    if tag == COMMENT {
        let mut value = Vec::new();
        if text.is_ascii() {
            value.extend(b"ASCII\0\0\0");
            value.extend(text.bytes());
        } else {
            value.extend(b"UNICODE\0");
            text.encode_utf16().for_each(|unit| value.extend(tiff.bytes16(unit)));
        }
        return Some(Field { tag, kind: UNDEFINED, count: value.len(), value });
    }
    match kind {
        ASCII => Some(Tiff::text(tag, text)),
        SHORT => {
            let number: u16 = text.parse().ok()?;
            Some(Field { tag, kind, count: 1, value: tiff.bytes16(number).to_vec() })
        }
        LONG => {
            let number: u32 = text.parse().ok()?;
            Some(Field { tag, kind, count: 1, value: tiff.bytes32(number).to_vec() })
        }
        RATIONAL | SIGNED_RATIONAL => {
            let (over, under) = fraction(text, kind == SIGNED_RATIONAL)?;
            let value = [tiff.bytes32(over as u32), tiff.bytes32(under)].concat();
            Some(Field { tag, kind, count: 1, value })
        }
        _ => None,
    }
}

/// "1/250", "2.8", "2,8", also with a sign in front.
fn fraction(text: &str, signed: bool) -> Option<(i64, u32)> {
    let text = text.replace(',', ".");
    let (over, under) = match text.split_once('/') {
        Some((over, under)) => {
            (over.trim().parse::<i64>().ok()?, under.trim().parse::<u32>().ok().filter(|n| *n > 0)?)
        }
        None => {
            let number: f64 = text.trim().parse().ok().filter(|number: &f64| number.is_finite())?;
            let places = text.split_once('.').map_or(0, |(_, places)| places.trim().len().min(6)) as u32;
            let under = 10u32.pow(places);
            ((number * f64::from(under)).round() as i64, under)
        }
    };
    let room = if signed { i64::from(i32::MIN)..=i64::from(i32::MAX) } else { 0..=i64::from(u32::MAX) };
    room.contains(&over).then_some((over, under))
}

/// Without zeros at the end.
fn short(number: f64, places: usize) -> String {
    let text = format!("{number:.places$}");
    if places == 0 {
        return text;
    }
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_string()
}

/// "2024-08-17 06:42:10", also with other signs between the numbers, without seconds, or only the day.
pub fn parse_date(text: &str) -> Option<NaiveDateTime> {
    let only = |sign: char| sign.is_ascii_digit() || " -:./T\t".contains(sign);
    if !text.trim().chars().all(only) {
        return None;
    }
    let numbers: Vec<u32> = text
        .split(|sign: char| !sign.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let at = |place: usize| numbers.get(place).copied().unwrap_or(0);
    if !(3..=6).contains(&numbers.len()) || numbers.len() == 4 || !(1800..=9999).contains(&at(0)) {
        return None;
    }
    chrono::NaiveDate::from_ymd_opt(at(0) as i32, at(1), at(2))?.and_hms_opt(at(3), at(4), at(5))
}

/// The date in the field, moved (a camera with a wrong clock).
pub fn moved(text: &str, hours: i64) -> Option<String> {
    let date = parse_date(text)?.checked_add_signed(Duration::try_hours(hours)?)?;
    Some(date.format("%Y-%m-%d %H:%M:%S").to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// The position

const GPS_VERSION: u16 = 0;
const LATITUDE: u16 = 2;
const LONGITUDE: u16 = 4;
const HEIGHT_SIDE: u16 = 5;
const HEIGHT: u16 = 6;

fn position(tiff: &Tiff) -> Option<(f64, f64)> {
    let one = |tag: u16| {
        let parts = tiff.value(List::Gps, tag)?.numbers;
        let degrees =
            parts.first()? + parts.get(1).unwrap_or(&0.0) / 60.0 + parts.get(2).unwrap_or(&0.0) / 3600.0;
        let side = ascii(&tiff.value(List::Gps, tag - 1)?.data);
        Some(if matches!(side.as_str(), "S" | "W") { -degrees } else { degrees })
    };
    let (lat, lon) = (one(LATITUDE)?, one(LONGITUDE)?);
    is_on_earth(lat, lon).then_some((lat, lon))
}

fn is_on_earth(lat: f64, lon: f64) -> bool {
    lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0
}

fn altitude(tiff: &Tiff) -> Option<f64> {
    let metres = *tiff.value(List::Gps, HEIGHT)?.numbers.first()?;
    let below = tiff.value(List::Gps, HEIGHT_SIDE).is_some_and(|raw| raw.data.first() == Some(&1));
    metres.is_finite().then_some(if below { -metres } else { metres })
}

fn position_fields(tiff: &Tiff, text: &str) -> Option<Vec<Field>> {
    let gone = |tag| Field { tag, kind: ASCII, count: 0, value: Vec::new() };
    if text.is_empty() {
        return Some((1..=4).map(gone).collect());
    }
    let (lat, lon) = parse_position(text)?;
    let one = |tag: u16, value: f64, sides: [&str; 2]| {
        // Degrees, minutes, and ten thousandths of a second (3 mm).
        let whole = (value.abs() * 36_000_000.0).round() as u64;
        let parts = [(whole / 36_000_000, 1), (whole / 600_000 % 60, 1), (whole % 600_000, 10_000)];
        let value_bytes = parts
            .iter()
            .flat_map(|(over, under)| [tiff.bytes32(*over as u32), tiff.bytes32(*under)].concat());
        let side = Tiff::text(tag - 1, sides[usize::from(value < 0.0)]);
        [side, Field { tag, kind: RATIONAL, count: 3, value: value_bytes.collect() }]
    };
    let mut fields = vec![Field { tag: GPS_VERSION, kind: 1, count: 4, value: vec![2, 3, 0, 0] }];
    fields.extend(one(LATITUDE, lat, ["N", "S"]));
    fields.extend(one(LONGITUDE, lon, ["E", "W"]));
    Some(fields)
}

fn altitude_fields(tiff: &Tiff, text: &str) -> Option<Vec<Field>> {
    if text.is_empty() {
        let gone = |tag| Field { tag, kind: ASCII, count: 0, value: Vec::new() };
        return Some(vec![gone(HEIGHT_SIDE), gone(HEIGHT)]);
    }
    let (over, under) = fraction(text.trim_end_matches('m').trim(), true)?;
    let value = [tiff.bytes32(over.unsigned_abs() as u32), tiff.bytes32(under)].concat();
    Some(vec![
        Field { tag: HEIGHT_SIDE, kind: 1, count: 1, value: vec![u8::from(over < 0)] },
        Field { tag: HEIGHT, kind: RATIONAL, count: 1, value },
    ])
}

/// What map services give: "46.8467, 17.7234", "46,8467 17,7234", 46°50'48.1"N 17°43'24.2"E, or the address of a map page.
pub fn parse_position(text: &str) -> Option<(f64, f64)> {
    let mut text = text.trim();
    if text.contains("://") || text.starts_with("geo:") {
        // ".../@46.84,17.72,15z", "...?q=46.84,17.72", "#map=15/46.84/17.72"
        let after = |sign: &str| text.find(sign).map(|at| at + sign.len());
        let start = after("#map=").and_then(|at| Some(at + text[at..].find('/')? + 1));
        let start =
            start.or(after("/@")).or(after("query=")).or(after("q=")).or(after("ll=")).or(after("geo:"))?;
        text = &text[start..];
        let end = text.find(|sign: char| !sign.is_ascii_digit() && !",.-+/%2C".contains(sign));
        let text = text[..end.unwrap_or(text.len())].replace("%2C", ",").replace('/', ",");
        let mut parts = text.split(',').map(str::parse::<f64>);
        let (lat, lon) = (parts.next()?.ok()?, parts.next()?.ok()?);
        return is_on_earth(lat, lon).then_some((lat, lon));
    }
    let sides: Vec<char> =
        text.chars().filter(|sign| sign.is_alphabetic()).map(|sign| sign.to_ascii_uppercase()).collect();
    // A comma parts the two, or stands in a number: "46,8467 17,7234", "46,8467, 17,7234".
    let comma_in_number = !text.contains('.') && text.matches(',').count() != 1;
    let mut numbers: Vec<f64> = Vec::new();
    let mut number = String::new();
    let signs: Vec<char> = text.chars().chain([' ']).collect();
    for (at, sign) in signs.iter().enumerate() {
        let next_is_digit = signs.get(at + 1).is_some_and(char::is_ascii_digit);
        match sign {
            '0'..='9' => number.push(*sign),
            '-' | '+' if number.is_empty() && next_is_digit => number.push(*sign),
            '.' if next_is_digit => number.push('.'),
            ',' if comma_in_number && next_is_digit && !number.is_empty() => number.push('.'),
            _ if !number.is_empty() => {
                numbers.push(number.parse().ok()?);
                number.clear();
            }
            _ => {}
        }
    }
    let (lat, lon) = match (numbers.as_slice(), sides.as_slice()) {
        ([lat, lon], []) => (*lat, *lon),
        (numbers, [first, second]) if !numbers.is_empty() && numbers.len() % 2 == 0 && numbers.len() <= 6 => {
            let one = |parts: &[f64], side: &char| {
                let value: f64 = parts.iter().zip([1.0, 60.0, 3600.0]).map(|(part, unit)| part / unit).sum();
                if matches!(side, 'S' | 'W') {
                    -value
                } else {
                    value
                }
            };
            let (a, b) = numbers.split_at(numbers.len() / 2);
            match (first, second) {
                ('N' | 'S', 'E' | 'W') => (one(a, first), one(b, second)),
                ('E' | 'W', 'N' | 'S') => (one(b, second), one(a, first)),
                _ => return None,
            }
        }
        _ => return None,
    };
    is_on_earth(lat, lon).then_some((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::{In, Reader};

    fn changed(tiff: &mut Tiff, changes: &[(&str, &str)]) -> Result<(), NotUnderstood> {
        let changes: Vec<_> = changes.iter().map(|(key, text)| (key.to_string(), text.to_string())).collect();
        write(tiff, &changes)
    }

    fn text(tiff: &Tiff, key: &str) -> String {
        read(tiff).into_iter().find(|field| field.key == key).map(|field| field.text).unwrap_or_default()
    }

    fn both() -> [Tiff; 2] {
        [Tiff::empty(), Tiff::parse(b"MM\0*\0\0\0\x08\0\0\0\0\0\0").unwrap()]
    }

    const ALL: [(&str, &str); 13] = [
        ("taken", "2024-08-17 06:42:10"),
        (POSITION, "46.8467, -17.7234"),
        (ALTITUDE, "-12.5"),
        ("make", "Sony"),
        ("model", "ILCE-7M4"),
        ("lens", "FE 24-70mm F2.8"),
        ("exposure-time", "1/250"),
        ("aperture", "2.8"),
        ("iso", "100"),
        ("focal-length", "35.5"),
        ("focal-length-35", "35"),
        ("comment", "stég, reggel"),
        ("software", "ExoImageViewer"),
    ];

    #[test]
    fn written_and_read_again_in_both_byte_orders() {
        for mut tiff in both() {
            changed(&mut tiff, &ALL).unwrap();
            for (key, value) in ALL {
                assert_eq!(text(&tiff, key), value, "{key}");
            }
            // Another program sees the same.
            let exif = Reader::new().read_raw(tiff.into_data()).unwrap();
            let seen = |tag| exif.get_field(tag, In::PRIMARY).unwrap().display_value().to_string();
            assert_eq!(seen(Tag::DateTimeOriginal), "2024-08-17 06:42:10");
            assert_eq!(seen(Tag::ExposureTime), "1/250");
            assert_eq!(seen(Tag::GPSLongitudeRef), "W");
            assert_eq!(seen(Tag::PhotographicSensitivity), "100");
        }
    }

    #[test]
    fn one_change_leaves_the_others_and_does_not_grow_the_block() {
        for mut tiff in both() {
            changed(&mut tiff, &ALL).unwrap();
            let first = Tiff::parse(&tiff.into_data()).unwrap();
            let length = first.len();
            let mut tiff = first;
            for hour in 1..40 {
                let date = moved("2024-08-17 06:42:10", hour).unwrap();
                changed(&mut tiff, &[("taken", &date)]).unwrap();
            }
            assert_eq!(text(&tiff, "taken"), "2024-08-18 21:42:10");
            for (key, value) in ALL.iter().skip(1) {
                assert_eq!(text(&tiff, key), *value, "{key}");
            }
            assert!(tiff.len() < length + 400, "{} from {length}", tiff.len());
        }
    }

    #[test]
    fn an_empty_text_removes_the_field_and_its_bytes() {
        for mut tiff in both() {
            changed(&mut tiff, &ALL).unwrap();
            let gone: Vec<_> = ALL.iter().map(|(key, _)| (*key, "")).collect();
            changed(&mut tiff, &gone).unwrap();
            assert!(read(&tiff).iter().all(|field| field.text.is_empty()), "{:?}", read(&tiff));
            let data = tiff.into_data();
            for word in [&b"Sony"[..], b"ILCE", b"2024:08", b"FE 24"] {
                assert!(!data.windows(word.len()).any(|part| part == word), "{word:?} is still in the file");
            }
        }
    }

    #[test]
    fn both_dates_move_together_only_if_they_were_the_same() {
        let mut tiff = Tiff::empty();
        changed(&mut tiff, &[("taken", "2024-01-01 10:00"), ("exif-9004", "2024-01-01 10:00")]).unwrap();
        changed(&mut tiff, &[("taken", "2024-01-01 11:00")]).unwrap();
        assert_eq!(text(&tiff, "exif-9004"), "2024-01-01 11:00:00");
        // A slide from 1970, scanned today.
        changed(&mut tiff, &[("exif-9004", "2026-05-05 10:00")]).unwrap();
        changed(&mut tiff, &[("taken", "1970-07-01 12:00")]).unwrap();
        assert_eq!(text(&tiff, "exif-9004"), "2026-05-05 10:00:00");
    }

    #[test]
    fn what_is_not_understood_changes_nothing() {
        let mut tiff = Tiff::empty();
        changed(&mut tiff, &ALL).unwrap();
        let before = read(&tiff);
        for (key, value) in [
            ("taken", "yesterday"),
            ("taken", "2024-13-01 10:00"),
            ("iso", "much"),
            ("iso", "70000"),
            ("aperture", "f"),
            ("exposure-time", "1/0"),
            (POSITION, "Balaton"),
            (POSITION, "95.0, 17.0"),
            ("main-0111", "5"),
            ("exif-927c", "x"),
            ("nonsense", "x"),
        ] {
            assert_eq!(
                changed(&mut tiff, &[("make", "Other"), (key, value)]),
                Err(NotUnderstood(vec![key.into()]))
            );
            assert_eq!(read(&tiff), before, "{key} {value}");
        }
    }

    #[test]
    fn positions_as_maps_give_them() {
        let near = |text: &str, lat: f64, lon: f64| {
            let (a, b) = parse_position(text).unwrap_or_else(|| panic!("{text}"));
            assert!((a - lat).abs() < 1e-4 && (b - lon).abs() < 1e-4, "{text}: {a} {b}");
        };
        for text in [
            "46.8467, 17.7234",
            "46.8467 17.7234",
            "46,8467 17,7234",
            "46,8467, 17,7234",
            "46,8467; 17,7234",
            "46°50'48.1\"N 17°43'24.2\"E",
            "N 46° 50' 48.1\" E 17° 43' 24.2\"",
            "46.8467 N, 17.7234 E",
            "https://www.google.com/maps/@46.8467,17.7234,15z",
            "https://www.google.com/maps/search/?api=1&query=46.8467,17.7234",
            "https://www.openstreetmap.org/#map=15/46.8467/17.7234",
            "geo:46.8467,17.7234?z=15",
        ] {
            near(text, 46.8467, 17.7234);
        }
        near("-33.8568, -70.6483", -33.8568, -70.6483);
        near("33°51'24.5\"S 70°38'53.9\"W", -33.8568, -70.6483);
        for text in ["", "46.8", "1, 2, 3", "46.8 N 17.7 N", "https://example.org/"] {
            assert_eq!(parse_position(text), None, "{text}");
        }
    }

    #[test]
    fn dates_as_people_write_them() {
        for text in
            ["2024:08:17 06:42:10", "2024-08-17T06:42:10", "2024.08.17. 06:42:10", "2024/08/17 06:42:10"]
        {
            assert_eq!(moved(text, 0).as_deref(), Some("2024-08-17 06:42:10"), "{text}");
        }
        assert_eq!(moved("2024-08-17", 1).as_deref(), Some("2024-08-17 01:00:00"));
        assert_eq!(moved("2024-01-01 00:30:00", -1).as_deref(), Some("2023-12-31 23:30:00"));
        for text in ["", "2024", "17.08.2024 06:42", "0000:00:00 00:00:00", "2024-08-17 25:00:00"] {
            assert_eq!(parse_date(text), None, "{text}");
        }
    }
}
