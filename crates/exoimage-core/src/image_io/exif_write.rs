// Changing single fields of an EXIF block (a small TIFF structure; a TIFF file has the same structure, so it works
// on those too). Only the fields in question are touched: everything else keeps its place, so the maker notes of the
// cameras (they contain positions counted from the start of the block) stay readable. That is why this is not left
// to a library that writes the whole block anew.
//
// Removed data is overwritten with zeros, not only unlinked: a removed position must not stay in the file.

use std::ops::Range;

pub const TAG_ORIENTATION: u16 = 0x0112;
/// Pixels per unit, across and down, and the unit.
const TAG_X_RESOLUTION: u16 = 0x011A;
const TAG_Y_RESOLUTION: u16 = 0x011B;
const TAG_RESOLUTION_UNIT: u16 = 0x0128;
pub const TAG_ARTIST: u16 = 0x013B;
pub const TAG_XMP: u16 = 0x02BC;
pub const TAG_COPYRIGHT: u16 = 0x8298;
pub const TAG_EXIF_IFD: u16 = 0x8769;
pub const TAG_GPS_IFD: u16 = 0x8825;
/// Windows' own author field; the Explorer shows it instead of the artist.
pub const TAG_XP_AUTHOR: u16 = 0x9C9D;
pub const TAG_XP_TITLE: u16 = 0x9C9B;
pub const TAG_XP_KEYWORDS: u16 = 0x9C9E;
pub const TAG_DESCRIPTION: u16 = 0x010E;
/// Stars, and the same in percent (Windows).
pub const TAG_RATING: u16 = 0x4746;
pub const TAG_RATING_PERCENT: u16 = 0x4749;
/// IPTC and Photoshop's block (TIFF files).
pub const TAG_IPTC: u16 = 0x83BB;
pub const TAG_PHOTOSHOP: u16 = 0x8649;
/// The list of the further pictures behind a JPEG image (HDR, 3D).
const TAG_MPF_ENTRIES: u16 = 0xB002;

/// The colour profile (TIFF files).
pub const TAG_ICC: u16 = 0x8773;

const BYTE: u16 = 1;
const ASCII: u16 = 2;
const UNDEFINED: u16 = 7;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;

/// One field as stored: tag, type, count, value (or its position).
type Entry = [u8; 12];

/// Where the table of a list of fields (IFD) is and what is in it.
struct Ifd {
    at: usize,
    entries: Vec<Entry>,
    next: usize,
}

/// The lists of fields that can be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Main,
    Exif,
    Gps,
}

/// A new value for a field.
#[derive(Debug, Clone)]
pub struct Field {
    pub tag: u16,
    pub kind: u16,
    pub count: usize,
    /// Empty: the field goes.
    pub value: Vec<u8>,
}

/// A value as it is in the file.
#[derive(Debug, Clone)]
pub struct Raw {
    pub kind: u16,
    pub data: Vec<u8>,
    /// For the kinds that are numbers (fractions divided out).
    pub numbers: Vec<f64>,
    pub big_endian: bool,
}

pub struct Tiff {
    data: Vec<u8>,
    big_endian: bool,
}

impl Tiff {
    /// None if this is no (readable) TIFF structure.
    pub fn parse(data: &[u8]) -> Option<Tiff> {
        let big_endian = match data.get(..4)? {
            b"II*\0" => false,
            b"MM\0*" => true,
            _ => return None,
        };
        let tiff = Tiff { data: data.to_vec(), big_endian };
        tiff.ifd(tiff.u32(4)? as usize)?;
        Some(tiff)
    }

    /// A block without any field.
    pub fn empty() -> Tiff {
        Tiff { data: b"II*\0\x08\0\0\0\0\0\0\0\0\0".to_vec(), big_endian: false }
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.big_endian { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.big_endian { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }

    pub fn bytes16(&self, v: u16) -> [u8; 2] {
        if self.big_endian {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }

    pub fn bytes32(&self, v: u32) -> [u8; 4] {
        if self.big_endian {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }

    fn ifd(&self, at: usize) -> Option<Ifd> {
        let count = usize::from(self.u16(at)?);
        let entries = (0..count)
            .map(|i| self.data.get(at + 2 + i * 12..at + 14 + i * 12)?.try_into().ok())
            .collect::<Option<_>>()?;
        // Some programs leave out the "next" position at the very end of the block.
        let next = self.u32(at + 2 + count * 12).unwrap_or(0) as usize;
        Some(Ifd { at, entries, next })
    }

    /// The main list and those after it (thumbnail; further pages of a TIFF file).
    fn chain(&self) -> Option<Vec<usize>> {
        let mut found: Vec<usize> = Vec::new();
        let mut at = self.u32(4)? as usize;
        while at != 0 && !found.contains(&at) && found.len() < 1000 {
            // A broken list after the first one is no reason to give up.
            let Some(ifd) = self.ifd(at) else { break };
            found.push(at);
            at = ifd.next;
        }
        (!found.is_empty()).then_some(found)
    }

    /// Pages of a TIFF file; small previews of a page do not count.
    pub fn pages(&self) -> usize {
        const TAG_SUBFILE: u16 = 0x00FE;
        let chain = self.chain().unwrap_or_default();
        chain
            .iter()
            .filter_map(|at| self.ifd(*at))
            .filter(|ifd| {
                let kind = ifd.entries.iter().find(|e| self.tag(e) == TAG_SUBFILE);
                kind.is_none_or(|e| self.part32(&e[8..12]) & 1 == 0)
            })
            .count()
    }

    /// Removes the small preview of an EXIF block: after a change of the image it would show the old one (also what
    /// was cropped away).
    pub fn drop_thumbnail(&mut self) -> Option<()> {
        const JPEG_AT: u16 = 0x0201;
        const JPEG_LEN: u16 = 0x0202;
        let first = self.ifd(self.u32(4)? as usize)?;
        if first.next == 0 {
            return Some(());
        }
        if let Some(small) = self.ifd(first.next) {
            let value = |tag| {
                small.entries.iter().find(|e| self.tag(e) == tag).map(|e| self.part32(&e[8..12]) as usize)
            };
            if let (Some(at), Some(len)) = (value(JPEG_AT), value(JPEG_LEN)) {
                if let Some(bytes) = at.checked_add(len).and_then(|end| self.data.get_mut(at..end)) {
                    bytes.fill(0);
                }
            }
            self.wipe_values(&small.entries, &[]);
            let end = (small.at + 2 + small.entries.len() * 12 + 4).min(self.data.len());
            self.data[small.at..end].fill(0);
        }
        let next = first.at + 2 + first.entries.len() * 12;
        self.data.get_mut(next..next + 4)?.fill(0);
        Some(())
    }

    fn part16(&self, b: &[u8]) -> u16 {
        let b = [b[0], b[1]];
        if self.big_endian {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        }
    }

    fn part32(&self, b: &[u8]) -> u32 {
        let b = [b[0], b[1], b[2], b[3]];
        if self.big_endian {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        }
    }

    fn tag(&self, entry: &Entry) -> u16 {
        self.part16(&entry[..2])
    }

    /// Where the value of a field is, if it does not fit into the field itself.
    fn outside(&self, entry: &Entry) -> Option<Range<usize>> {
        let size = match self.part16(&entry[2..4]) {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let len = (self.part32(&entry[4..8]) as usize).checked_mul(size)?;
        let start = self.part32(&entry[8..12]) as usize;
        let end = start.checked_add(len)?;
        (len > 4 && end <= self.data.len()).then_some(start..end)
    }

    /// Zeros over the values of `entries`, except where a field that stays uses the same bytes.
    fn wipe_values(&mut self, entries: &[Entry], kept: &[Range<usize>]) {
        for range in entries.iter().filter_map(|e| self.outside(e)).collect::<Vec<_>>() {
            if !kept.iter().any(|k| k.start < range.end && range.start < k.end) {
                self.data[range].fill(0);
            }
        }
    }

    /// Removes the fields `which` names from the main list and the lists after it, with the lists they point to
    /// (EXIF, GPS). None: the structure is damaged.
    pub fn remove(&mut self, which: impl Fn(u16) -> bool) -> Option<()> {
        for at in self.chain()? {
            let ifd = self.ifd(at)?;
            let (gone, kept): (Vec<Entry>, Vec<Entry>) =
                ifd.entries.iter().copied().partition(|e| which(self.tag(e)));
            if gone.is_empty() {
                continue;
            }
            let kept_ranges: Vec<_> = kept.iter().filter_map(|e| self.outside(e)).collect();
            for entry in &gone {
                if matches!(self.tag(entry), TAG_EXIF_IFD | TAG_GPS_IFD) {
                    // A pointer into nothing: nothing to wipe.
                    if let Some(sub) = self.ifd(self.part32(&entry[8..12]) as usize) {
                        self.wipe_values(&sub.entries, &kept_ranges);
                        let end = (sub.at + 2 + sub.entries.len() * 12 + 4).min(self.data.len());
                        self.data[sub.at..end].fill(0);
                    }
                }
            }
            self.wipe_values(&gone, &kept_ranges);
            // The shorter list in the old place.
            let old_end = (at + 2 + ifd.entries.len() * 12 + 4).min(self.data.len());
            self.data[at..old_end].fill(0);
            let table = self.table(&kept, ifd.next)?;
            self.data[at..at + table.len().min(old_end - at)]
                .copy_from_slice(&table[..table.len().min(old_end - at)]);
        }
        Some(())
    }

    fn table(&self, entries: &[Entry], next: usize) -> Option<Vec<u8>> {
        let mut table = self.bytes16(u16::try_from(entries.len()).ok()?).to_vec();
        entries.iter().for_each(|e| table.extend_from_slice(e));
        table.extend_from_slice(&self.bytes32(u32::try_from(next).ok()?));
        Some(table)
    }

    /// Adds data at the end (at an even position) and returns where.
    fn append(&mut self, bytes: &[u8]) -> Option<u32> {
        if self.data.len() % 2 == 1 {
            self.data.push(0);
        }
        let at = u32::try_from(self.data.len()).ok()?;
        u32::try_from(self.data.len() + bytes.len()).ok()?;
        self.data.extend_from_slice(bytes);
        Some(at)
    }

    fn set(&mut self, tag: u16, kind: u16, count: usize, value: &[u8]) -> Option<()> {
        self.set_all(vec![Field { tag, kind, count, value: value.to_vec() }])
    }

    /// Sets fields of the main list. The list grows, so it moves to the end; nothing else moves.
    pub fn set_all(&mut self, fields: Vec<Field>) -> Option<()> {
        self.set_in(List::Main, fields)
    }

    /// Where the position of a list is stored; None: there is no such list.
    fn pointer(&self, list: List) -> Option<usize> {
        let tag = match list {
            List::Main => return Some(4),
            List::Exif => TAG_EXIF_IFD,
            List::Gps => TAG_GPS_IFD,
        };
        let main = self.ifd(self.u32(4)? as usize)?;
        let place = main.entries.iter().position(|entry| self.tag(entry) == tag)?;
        Some(main.at + 2 + place * 12 + 8)
    }

    fn list(&self, list: List) -> Option<Ifd> {
        self.ifd(self.u32(self.pointer(list)?)? as usize)
    }

    pub fn tags(&self, list: List) -> Vec<u16> {
        self.list(list)
            .map(|ifd| ifd.entries.iter().map(|entry| self.tag(entry)).collect())
            .unwrap_or_default()
    }

    pub fn value(&self, list: List, tag: u16) -> Option<Raw> {
        let ifd = self.list(list)?;
        let entry = ifd.entries.iter().find(|entry| self.tag(entry) == tag)?;
        let (kind, count) = (self.part16(&entry[2..4]), self.part32(&entry[4..8]) as usize);
        let size = match kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let length = count.checked_mul(size)?;
        let data = if length <= 4 {
            entry[8..8 + length].to_vec()
        } else {
            self.data[self.outside(entry)?].to_vec()
        };
        let numbers = data
            .chunks_exact(size)
            .filter_map(|part| match kind {
                3 => Some(f64::from(self.part16(part))),
                4 => Some(f64::from(self.part32(part))),
                5 => Some(f64::from(self.part32(part)) / f64::from(self.part32(&part[4..]))),
                10 => Some(f64::from(self.part32(part) as i32) / f64::from(self.part32(&part[4..]) as i32)),
                _ => None,
            })
            .collect();
        Some(Raw { kind, data, numbers, big_endian: self.big_endian })
    }

    /// Sets fields of one list; it is made if it is not there. The list moves to the end; nothing else moves.
    pub fn set_in(&mut self, list: List, fields: Vec<Field>) -> Option<()> {
        if self.pointer(list).is_none() {
            if fields.iter().all(|field| field.value.is_empty()) {
                return Some(());
            }
            let empty = self.table(&[], 0)?;
            let at = self.append(&empty)?;
            let tag = if list == List::Exif { TAG_EXIF_IFD } else { TAG_GPS_IFD };
            let value = self.bytes32(at).to_vec();
            self.set_in(List::Main, vec![Field { tag, kind: LONG, count: 1, value }])?;
        }
        let pointer = self.pointer(list)?;
        let first = self.u32(pointer)? as usize;
        let ifd = self.ifd(first)?;
        let (old, mut entries): (Vec<Entry>, Vec<Entry>) =
            ifd.entries.iter().copied().partition(|e| fields.iter().any(|f| f.tag == self.tag(e)));
        let kept: Vec<_> = entries.iter().filter_map(|e| self.outside(e)).collect();
        self.wipe_values(&old, &kept);
        let old_end = (first + 2 + ifd.entries.len() * 12 + 4).min(self.data.len());
        self.data[first..old_end].fill(0);
        // What an earlier change had put at the end is cut off: the block does not grow with every change.
        let mut free: Vec<Range<usize>> = old.iter().filter_map(|e| self.outside(e)).collect();
        free.retain(|range| !kept.iter().any(|k| k.start < range.end && range.start < k.end));
        free.push(first..old_end);
        free.sort_by_key(|range| std::cmp::Reverse(range.start));
        let mut cut = false;
        for range in free {
            // (Between two of them there may be a byte put in for an even position.)
            let filled = cut && range.end + 1 == self.data.len();
            if range.end >= self.data.len() || filled {
                self.data.truncate(range.start.max(8));
                cut = true;
            }
        }

        for Field { tag, kind, count, value } in fields.iter().filter(|f| !f.value.is_empty()) {
            let mut entry = [0u8; 12];
            entry[..2].copy_from_slice(&self.bytes16(*tag));
            entry[2..4].copy_from_slice(&self.bytes16(*kind));
            entry[4..8].copy_from_slice(&self.bytes32(u32::try_from(*count).ok()?));
            if value.len() <= 4 {
                entry[8..8 + value.len()].copy_from_slice(value);
            } else {
                let at = self.append(value)?;
                entry[8..12].copy_from_slice(&self.bytes32(at));
            }
            entries.push(entry);
        }
        // The standard wants the fields in this order.
        entries.sort_by_key(|e| self.tag(e));

        let table = self.table(&entries, ifd.next)?;
        let at = self.append(&table)?;
        let at = self.bytes32(at);
        self.data.get_mut(pointer..pointer + 4)?.copy_from_slice(&at);
        Some(())
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// A text field (UTF-8, as most programs write it today).
    pub fn set_text(&mut self, tag: u16, text: &str) -> Option<()> {
        let mut value = text.replace('\0', " ").into_bytes();
        value.push(0);
        self.set(tag, ASCII, value.len(), &value)
    }

    /// A text for `set_all`; an empty one removes the field.
    pub fn text(tag: u16, text: &str) -> Field {
        let mut value = text.replace('\0', " ").into_bytes();
        if !value.is_empty() {
            value.push(0);
        }
        Field { tag, kind: ASCII, count: value.len(), value }
    }

    /// A text of one of Windows' own fields.
    pub fn windows_text(tag: u16, text: &str) -> Field {
        let units = text.encode_utf16().filter(|unit| *unit != 0).chain([0]);
        let value: Vec<u8> = units.flat_map(u16::to_le_bytes).collect();
        let value = if value.len() > 2 { value } else { Vec::new() };
        Field { tag, kind: BYTE, count: value.len(), value }
    }

    /// 0 removes the field.
    pub fn number(&self, tag: u16, number: u16) -> Field {
        let value = if number == 0 { Vec::new() } else { self.bytes16(number).to_vec() };
        Field { tag, kind: SHORT, count: 1, value }
    }

    pub fn bytes(tag: u16, value: Vec<u8>) -> Field {
        Field { tag, kind: if tag == TAG_XMP { BYTE } else { UNDEFINED }, count: value.len(), value }
    }

    /// The list of further pictures: the image in front of them has become longer by `longer`, and the part between
    /// this list and them by `farther` bytes.
    pub fn move_pictures(&mut self, longer: i64, farther: i64) {
        for range in self.value_ranges(TAG_MPF_ENTRIES) {
            for (i, at) in range.step_by(16).enumerate() {
                // Kind, length, position (0 for the first one).
                let (at, by) = if i == 0 { (at + 4, longer) } else { (at + 8, farther) };
                let new = self.u32(at).and_then(|old| u32::try_from(i64::from(old) + by).ok());
                if let Some(new) = new.filter(|_| self.u32(at) != Some(0)) {
                    let new = self.bytes32(new);
                    self.data[at..at + 4].copy_from_slice(&new);
                }
            }
        }
    }

    pub fn set_orientation(&mut self, orientation: u8) -> Option<()> {
        let value = self.bytes16(u16::from(orientation));
        self.set(TAG_ORIENTATION, SHORT, 1, &value)
    }

    /// The resolution noted in the main list, in dots per inch.
    pub fn dpi(&self) -> Option<f64> {
        let ifd = self.ifd(self.u32(4)? as usize)?;
        let entry = |tag| ifd.entries.iter().find(|e| self.tag(e) == tag);
        let at = self.outside(entry(TAG_X_RESOLUTION)?)?.start;
        let value = f64::from(self.u32(at)?) / f64::from(self.u32(at + 4)?.max(1));
        match entry(TAG_RESOLUTION_UNIT).map_or(2, |e| self.part16(&e[8..10])) {
            2 => Some(value),
            3 => Some(value * 2.54),
            _ => None,
        }
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Option<()> {
        if self.dpi() == Some(f64::from(dpi)) {
            return Some(());
        }
        let value = [self.bytes32(u32::from(dpi)), self.bytes32(1)].concat();
        self.set(TAG_X_RESOLUTION, RATIONAL, 1, &value)?;
        self.set(TAG_Y_RESOLUTION, RATIONAL, 1, &value)?;
        let inch = self.bytes16(2);
        self.set(TAG_RESOLUTION_UNIT, SHORT, 1, &inch)
    }

    pub fn set_icc(&mut self, profile: &[u8]) -> Option<()> {
        self.set(TAG_ICC, UNDEFINED, profile.len(), profile)
    }

    /// Where the values of a field are, in every list (only values that are stored outside of the field).
    pub fn value_ranges(&self, tag: u16) -> Vec<Range<usize>> {
        let lists = self.chain().unwrap_or_default();
        let entries = lists.iter().filter_map(|at| self.ifd(*at)).flat_map(|ifd| ifd.entries);
        entries.filter(|e| self.tag(e) == tag).filter_map(|e| self.outside(&e)).collect()
    }

    pub fn bytes_mut(&mut self, range: Range<usize>) -> &mut [u8] {
        &mut self.data[range]
    }
}
