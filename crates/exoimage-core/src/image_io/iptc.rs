// IPTC: the older way to keep title, description and keywords in a file (press agencies, older photo programs). In a
// JPEG file it is a part of the block of Photoshop.

/// Record and number of a field.
type Id = (u8, u8);

pub const TITLE: Id = (2, 5);
pub const KEYWORDS: Id = (2, 25);
pub const AUTHOR: Id = (2, 80);
/// Town, region and country.
pub const PLACE: [Id; 3] = [(2, 90), (2, 95), (2, 101)];
pub const COPYRIGHT: Id = (2, 116);
/// Day and time of the photo.
pub const DATES: [Id; 2] = [(2, 55), (2, 60)];
pub const CAPTION: Id = (2, 120);

const CHARACTER_SET: Id = (1, 90);
const VERSION: Id = (2, 0);
const UTF8: &[u8] = b"\x1B%G";

#[derive(Debug, Default)]
pub struct Iptc {
    fields: Vec<(Id, Vec<u8>)>,
}

impl Iptc {
    /// None: damaged.
    pub fn parse(data: &[u8]) -> Option<Iptc> {
        let mut fields = Vec::new();
        let mut rest = data;
        // What follows the last field is only filling.
        while let [0x1C, record, number, high, low, more @ ..] = rest {
            let mut len = usize::from(u16::from_be_bytes([*high, *low]));
            let mut more = more;
            if len & 0x8000 != 0 {
                // A long field: the length of the length, then the length.
                let digits = more.get(..len & 0x7FFF).filter(|digits| digits.len() <= 4)?;
                more = &more[digits.len()..];
                len = digits.iter().fold(0, |sum, digit| sum << 8 | usize::from(*digit));
            }
            fields.push(((*record, *number), more.get(..len)?.to_vec()));
            rest = &more[len..];
        }
        Some(Iptc { fields })
    }

    pub fn texts(&self, id: Id) -> Vec<String> {
        let texts = self.fields.iter().filter(|(field, _)| *field == id).map(|(_, value)| decoded(value));
        texts.map(|text| text.trim().to_string()).filter(|text| !text.is_empty()).collect()
    }

    /// The field, or several of it (keywords), gets new values. Everything is UTF-8 from then on.
    pub fn set(&mut self, id: Id, values: &[String]) {
        if self.fields.iter().all(|(id, value)| *id != CHARACTER_SET || value != UTF8) {
            self.fields.retain(|(id, _)| *id != CHARACTER_SET);
            for ((record, number), value) in &mut self.fields {
                // (Number 200 and above: a small preview.)
                if *record == 2 && *number != 0 && *number < 200 {
                    *value = decoded(value).into_bytes();
                }
            }
            self.fields.insert(0, (CHARACTER_SET, UTF8.to_vec()));
        }
        if !self.fields.iter().any(|(id, _)| *id == VERSION) {
            self.fields.push((VERSION, vec![0, 4]));
        }
        self.fields.retain(|(field, _)| *field != id);
        self.fields.extend(values.iter().filter(|v| !v.is_empty()).map(|v| (id, v.as_bytes().to_vec())));
        self.fields.sort_by_key(|(id, _)| id.0);
    }

    pub fn into_data(self) -> Vec<u8> {
        let mut out = Vec::new();
        for ((record, number), value) in self.fields {
            out.extend_from_slice(&[0x1C, record, number]);
            match u16::try_from(value.len()) {
                Ok(len) if len < 0x8000 => out.extend_from_slice(&len.to_be_bytes()),
                _ => {
                    out.extend_from_slice(&[0x80, 4]);
                    out.extend_from_slice(&(value.len() as u32).to_be_bytes());
                }
            }
            out.extend_from_slice(&value);
        }
        out
    }
}

/// Files without a word about their character set are UTF-8 or, from older programs, one byte per letter.
fn decoded(value: &[u8]) -> String {
    match std::str::from_utf8(value) {
        Ok(text) => text.to_string(),
        Err(_) => value.iter().copied().map(char::from).collect(),
    }
}

const PART_IPTC: u16 = 0x0404;
/// A checksum of the IPTC part. Without it programs trust the XMP text, and both say the same here.
const PART_DIGEST: u16 = 0x0425;

/// One part of Photoshop's block.
struct Part<'a> {
    id: u16,
    /// Mark, number and name.
    head: &'a [u8],
    data: &'a [u8],
}

/// None: damaged.
fn parts(block: &[u8]) -> Option<Vec<Part<'_>>> {
    let mut parts = Vec::new();
    let mut rest = block;
    while rest.len() >= 12 {
        let id = u16::from_be_bytes([rest[4], rest[5]]);
        let name = 1 + usize::from(rest[6]);
        let head = 6 + name + name % 2;
        let len = u32::from_be_bytes(rest.get(head..head + 4)?.try_into().ok()?) as usize;
        let end = (head + 4).checked_add(len)?;
        parts.push(Part { id, head: &rest[..head], data: rest.get(head + 4..end)? });
        rest = rest.get(end + len % 2..).unwrap_or_default();
    }
    Some(parts)
}

/// The IPTC part of Photoshop's block.
pub fn in_photoshop(block: &[u8]) -> Option<Vec<u8>> {
    parts(block)?.iter().find(|part| part.id == PART_IPTC).map(|part| part.data.to_vec())
}

/// Photoshop's block with another IPTC part. None: the block is damaged.
pub fn put_in_photoshop(block: &[u8], iptc: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(block.len() + iptc.len() + 12);
    let mut add = |head: &[u8], data: &[u8]| {
        out.extend_from_slice(head);
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    };
    add(b"8BIM\x04\x04\0\0", iptc);
    for part in parts(block)?.iter().filter(|part| !matches!(part.id, PART_IPTC | PART_DIGEST)) {
        add(part.head, part.data);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields() {
        // An older program: one byte per letter, and a field this program does not know.
        let old =
            b"\x1C\x02\x05\0\x03C\xEDm\x1C\x02\x5A\0\x04Gy\xF5r\x1C\x02\x19\0\x01a\x1C\x02\x19\0\x01b\0\0";
        let mut iptc = Iptc::parse(old).unwrap();
        assert_eq!(iptc.texts(TITLE), ["Cím"]);
        assert_eq!(iptc.texts(KEYWORDS), ["a", "b"]);
        let long = "á".repeat(20_000);
        iptc.set(KEYWORDS, &["ő".into(), "c".into(), String::new()]);
        iptc.set(CAPTION, std::slice::from_ref(&long));
        let data = iptc.into_data();
        assert!(data.starts_with(b"\x1C\x01\x5A\0\x03\x1B%G"));
        let iptc = Iptc::parse(&data).unwrap();
        assert_eq!(iptc.texts(TITLE), ["Cím"]);
        assert_eq!(iptc.texts((2, 90)), ["Gyõr"]);
        assert_eq!(iptc.texts(KEYWORDS), ["ő", "c"]);
        assert_eq!(iptc.texts(CAPTION), [long]);
        assert!(Iptc::parse(b"\x1C\x02\x05\0\x09abc").is_none());
        assert!(Iptc::parse(b"\x1C\x02\x05\xFF\xFFabc").is_none());
    }

    #[test]
    fn photoshop() {
        let old =
            b"8BIM\x03\xED\0\0\0\0\0\x03abc\x008BIM\x04\x25\0\0\0\0\0\x02xy8BIM\x04\x04\x01n\0\0\0\x01z";
        assert_eq!(in_photoshop(old).unwrap(), b"z");
        let new = put_in_photoshop(old, b"other").unwrap();
        assert_eq!(new, b"8BIM\x04\x04\0\0\0\0\0\x05other\x008BIM\x03\xED\0\0\0\0\0\x03abc\0");
        assert!(put_in_photoshop(b"8BIM\x03\xED\0\0\0\0\xFF\xFFabc", b"z").is_none());
        assert_eq!(in_photoshop(&put_in_photoshop(b"", b"z").unwrap()).unwrap(), b"z");
    }
}
