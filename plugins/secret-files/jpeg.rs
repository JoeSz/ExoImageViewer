//! The numbers inside a JPEG file (the coefficients of its blocks), read and written without losing anything: the picture is
//! never turned into pixels and packed again. Baseline and progressive files, 8 bits, Huffman. A file that is written has the
//! same parts, the same scans and, where they fit, the same code tables as the one it was read from.

use std::ops::Range;

/// The place in a block (across, then down) of the numbers in the order of the file.
const NATURAL: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7,
    14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39,
    46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// More pixels than this are not read.
const MOST_PIXELS: u64 = 1 << 29;

type Block = [i16; 64];

fn damaged<T>(what: &str) -> Result<T, String> {
    Err(format!("damaged JPEG file: {what}"))
}

pub struct Component {
    id: u8,
    across: usize,
    down: usize,
    /// Blocks that belong to the picture.
    pub wide: usize,
    pub high: usize,
    /// Blocks in one row, with those that only fill up the last group.
    stride: usize,
    pub blocks: Vec<Block>,
}

impl Component {
    /// The blocks of the picture, row by row.
    pub fn places(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.high).flat_map(move |y| (0..self.wide).map(move |x| y * self.stride + x))
    }
}

#[derive(Clone, Debug)]
struct Scan {
    /// Component, its table for the first number, its table for the others.
    parts: Vec<(usize, usize, usize)>,
    first: usize,
    last: usize,
    high: u32,
    low: u32,
}

enum Item {
    /// Any segment, as it is in the file.
    Segment(Range<usize>),
    Scan(Range<usize>, Scan),
}

pub struct Jpeg<'a> {
    data: &'a [u8],
    items: Vec<Item>,
    pub components: Vec<Component>,
    progressive: bool,
    groups: (usize, usize),
    /// Where the picture ends in the file.
    pub end: usize,
}

/// A code table: for reading by length, for writing by symbol.
#[derive(Clone)]
struct Table {
    /// Largest code of each length (-1: none) and what to add to a code for its place in `symbols`.
    largest: [i32; 17],
    offset: [i32; 17],
    symbols: Vec<u8>,
    /// Code and length of each symbol; length 0: it has none.
    codes: [(u16, u8); 256],
}

impl Table {
    fn new(counts: &[u8], symbols: &[u8]) -> Option<Table> {
        let mut table =
            Table { largest: [-1; 17], offset: [0; 17], symbols: symbols.to_vec(), codes: [(0, 0); 256] };
        let (mut code, mut place) = (0i32, 0usize);
        for length in 1..=16 {
            let count = usize::from(counts[length - 1]);
            table.offset[length] = place as i32 - code;
            for _ in 0..count {
                if code >= 1 << length {
                    return None;
                }
                table.codes[usize::from(*symbols.get(place)?)] = (code as u16, length as u8);
                code += 1;
                place += 1;
            }
            if count > 0 {
                table.largest[length] = code - 1;
            }
            code <<= 1;
        }
        Some(table)
    }

    /// The best table for symbols that are used so often (the way of the JPEG standard, annex K.2): its segment, too.
    fn best(used: &[u32; 256], class_and_id: u8) -> (Table, Vec<u8>) {
        let mut often: Vec<u64> = used.iter().map(|count| u64::from(*count)).collect();
        // One more symbol, so that no code is only ones.
        often.push(1);
        let mut size = [0usize; 257];
        let mut next = [usize::MAX; 257];
        loop {
            let least = |other: usize| {
                let found = (0..257).filter(|i| often[*i] > 0 && *i != other);
                found.min_by_key(|i| (often[*i], std::cmp::Reverse(*i)))
            };
            let Some(mut a) = least(usize::MAX) else { break };
            let Some(mut b) = least(a) else { break };
            often[a] += often[b];
            often[b] = 0;
            loop {
                size[a] += 1;
                if next[a] == usize::MAX {
                    break;
                }
                a = next[a];
            }
            next[a] = b;
            loop {
                size[b] += 1;
                if next[b] == usize::MAX {
                    break;
                }
                b = next[b];
            }
        }
        let mut counts = [0usize; 258];
        size.iter().filter(|size| **size > 0).for_each(|size| counts[*size] += 1);
        // No code may be longer than 16.
        for length in (17..=257).rev() {
            while counts[length] > 0 {
                let mut shorter = length - 2;
                while counts[shorter] == 0 {
                    shorter -= 1;
                }
                counts[length] -= 2;
                counts[length - 1] += 1;
                counts[shorter + 1] += 2;
                counts[shorter] -= 1;
            }
        }
        // The additional symbol goes again; it has the longest code.
        if let Some(longest) = (1..=16).rev().find(|length| counts[*length] > 0) {
            counts[longest] -= 1;
        }
        let mut symbols: Vec<u8> = (0..256).filter(|i| size[*i] > 0).map(|i| i as u8).collect();
        symbols.sort_by_key(|symbol| (size[usize::from(*symbol)], *symbol));
        let counts: Vec<u8> = counts[1..=16].iter().map(|count| *count as u8).collect();
        let table = Table::new(&counts, &symbols).expect("made to fit");
        let length = (2 + 1 + 16 + symbols.len()) as u16;
        let segment = [&[0xFF, 0xC4][..], &length.to_be_bytes(), &[class_and_id], &counts, &symbols].concat();
        (table, segment)
    }
}

/// The tables as they are at a place in the file: first the four for the first numbers, then those for the others.
type Tables = [Option<Table>; 8];

fn read_tables(mut body: &[u8], tables: &mut Tables) -> Result<(), String> {
    while !body.is_empty() {
        let (Some(head), Some(counts)) = (body.first(), body.get(1..17)) else {
            return damaged("code table");
        };
        let (class, id) = (usize::from(head >> 4), usize::from(head & 15));
        let count: usize = counts.iter().map(|count| usize::from(*count)).sum();
        let Some(symbols) = body.get(17..17 + count).filter(|_| class < 2 && id < 4 && count <= 256) else {
            return damaged("code table");
        };
        let Some(table) = Table::new(counts, symbols) else { return damaged("code table") };
        tables[class * 4 + id] = Some(table);
        body = &body[17 + count..];
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    hold: u32,
    count: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> i32 {
        if self.count == 0 {
            // At a marker there are only zeros (a file that is cut off).
            let byte = match (self.data.get(self.at), self.data.get(self.at + 1)) {
                (Some(0xFF), Some(0)) => {
                    self.at += 2;
                    0xFF
                }
                (Some(0xFF), _) | (None, _) => 0,
                (Some(byte), _) => {
                    self.at += 1;
                    *byte
                }
            };
            (self.hold, self.count) = (u32::from(byte), 8);
        }
        self.count -= 1;
        (self.hold >> self.count & 1) as i32
    }

    fn bits(&mut self, count: u32) -> i32 {
        (0..count).fold(0, |value, _| value << 1 | self.bit())
    }

    /// A number of so many bits; those that begin with 0 are negative.
    fn number(&mut self, count: u32) -> i32 {
        if count == 0 {
            return 0;
        }
        let value = self.bits(count);
        if value < 1 << (count - 1) {
            value - (1 << count) + 1
        } else {
            value
        }
    }

    fn symbol(&mut self, table: &Table) -> Result<u8, String> {
        let mut code = 0;
        for length in 1..=16 {
            code = code << 1 | self.bit();
            if code <= table.largest[length] {
                let place = (code + table.offset[length]) as usize;
                return table.symbols.get(place).copied().ok_or_else(|| "damaged JPEG file: code".into());
            }
        }
        damaged("code")
    }
}

/// What goes on from block to block.
#[derive(Default)]
struct Run {
    /// The first number of the block before, per component.
    before: [i32; 4],
    /// So many blocks have nothing (more) in this scan.
    empty: u32,
}

fn read_block(
    bits: &mut Bits,
    block: &mut Block,
    scan: &Scan,
    progressive: bool,
    before: &mut i32,
    empty: &mut u32,
    (dc, ac): (Option<&Table>, Option<&Table>),
) -> Result<(), String> {
    let place = |k: usize| usize::from(NATURAL[k]);
    if !progressive || scan.first == 0 {
        if progressive && scan.high > 0 {
            if bits.bit() == 1 {
                block[0] |= 1 << scan.low;
            }
            return Ok(());
        }
        let Some(dc) = dc else { return damaged("no code table") };
        let size = u32::from(bits.symbol(dc)?);
        if size > 15 {
            return damaged("number");
        }
        *before = before.wrapping_add(bits.number(size));
        block[0] = (*before << scan.low) as i16;
        if progressive {
            return Ok(());
        }
    }
    let Some(ac) = ac else { return damaged("no code table") };
    if !progressive {
        let mut k = 1;
        while k < 64 {
            let symbol = bits.symbol(ac)?;
            let (run, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
            if size == 0 {
                if run < 15 {
                    break;
                }
                k += 16;
                continue;
            }
            k += run;
            if k > 63 {
                return damaged("number");
            }
            block[place(k)] = bits.number(size) as i16;
            k += 1;
        }
        return Ok(());
    }
    let mut k = scan.first;
    if scan.high == 0 {
        if *empty > 0 {
            *empty -= 1;
            return Ok(());
        }
        while k <= scan.last {
            let symbol = bits.symbol(ac)?;
            let (run, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
            if size == 0 {
                if run < 15 {
                    *empty = (1 << run) - 1 + bits.bits(run as u32) as u32;
                    break;
                }
                k += 16;
                continue;
            }
            k += run;
            if k > 63 {
                return damaged("number");
            }
            block[place(k)] = (bits.number(size) << scan.low) as i16;
            k += 1;
        }
        return Ok(());
    }
    // One more digit for the numbers that are there, and new ones that are 1 or -1 in this digit.
    let digit = 1i16 << scan.low;
    let refine = |bits: &mut Bits, value: &mut i16| {
        if bits.bit() == 1 && *value & digit == 0 {
            *value += if *value > 0 { digit } else { -digit };
        }
    };
    if *empty == 0 {
        while k <= scan.last {
            let symbol = bits.symbol(ac)?;
            let (mut run, size) = (i32::from(symbol >> 4), symbol & 15);
            let new = match size {
                0 if run < 15 => {
                    *empty = (1 << run) + bits.bits(run as u32) as u32;
                    break;
                }
                0 => 0,
                1 => {
                    if bits.bit() == 1 {
                        digit
                    } else {
                        -digit
                    }
                }
                _ => return damaged("number"),
            };
            while k <= scan.last {
                let value = &mut block[place(k)];
                if *value != 0 {
                    refine(bits, value);
                } else {
                    if run == 0 {
                        *value = new;
                        k += 1;
                        break;
                    }
                    run -= 1;
                }
                k += 1;
            }
        }
    }
    if *empty > 0 {
        while k <= scan.last {
            let value = &mut block[place(k)];
            if *value != 0 {
                refine(bits, value);
            }
            k += 1;
        }
        *empty -= 1;
    }
    Ok(())
}

/// The blocks of a scan in their order: one group after the other, in each its (component, block) pairs.
fn groups<'s>(
    components: &'s [Component],
    size: (usize, usize),
    scan: &'s Scan,
) -> Box<dyn Iterator<Item = Vec<(usize, usize)>> + 's> {
    if let [(only, ..)] = scan.parts[..] {
        return Box::new(components[only].places().map(move |block| vec![(only, block)]));
    }
    Box::new((0..size.0 * size.1).map(move |group| {
        let (gx, gy) = (group % size.0, group / size.0);
        let mut blocks = Vec::with_capacity(6);
        for (index, ..) in &scan.parts {
            let part = &components[*index];
            for y in 0..part.down {
                for x in 0..part.across {
                    blocks.push((*index, (gy * part.down + y) * part.stride + gx * part.across + x));
                }
            }
        }
        blocks
    }))
}

impl<'a> Jpeg<'a> {
    pub fn read(data: &'a [u8]) -> Result<Jpeg<'a>, String> {
        if !data.starts_with(&[0xFF, 0xD8]) {
            return Err("not a JPEG file".into());
        }
        let mut jpeg = Jpeg {
            data,
            items: Vec::new(),
            components: Vec::new(),
            progressive: false,
            groups: (0, 0),
            end: data.len(),
        };
        let mut tables: Tables = Default::default();
        let (mut at, mut restart) = (2, 0);
        loop {
            let Some(&[first, code]) = data.get(at..at + 2).and_then(|two| two.first_chunk::<2>()) else {
                return damaged("no end");
            };
            if first != 0xFF {
                return damaged("marker");
            }
            match code {
                0xFF => {
                    at += 1;
                    continue;
                }
                0xD9 => {
                    jpeg.end = at + 2;
                    break;
                }
                0x01 | 0xD0..=0xD7 => {
                    at += 2;
                    continue;
                }
                _ => {}
            }
            let Some(length) =
                data.get(at + 2..at + 4).map(|two| usize::from(two[0]) << 8 | usize::from(two[1]))
            else {
                return damaged("segment");
            };
            let segment = at..at + 2 + length;
            let Some(body) = data.get(at + 4..segment.end).filter(|_| length >= 2) else {
                return damaged("segment");
            };
            at = segment.end;
            match code {
                0xC4 => read_tables(body, &mut tables)?,
                0xDD => {
                    let Some(two) = body.first_chunk::<2>() else { return damaged("segment") };
                    restart = usize::from(u16::from_be_bytes(*two));
                }
                0xC0..=0xC2 => jpeg.frame(code, body)?,
                0xC3 | 0xC5..=0xCF => return Err("this kind of JPEG file is not supported".into()),
                0xDA => {
                    let scan = jpeg.scan(body)?;
                    at = jpeg.read_scan(&scan, &tables, restart, at)?;
                    jpeg.items.push(Item::Scan(segment, scan));
                    continue;
                }
                _ => {}
            }
            jpeg.items.push(Item::Segment(segment));
        }
        if jpeg.components.is_empty() || !jpeg.items.iter().any(|item| matches!(item, Item::Scan(..))) {
            return damaged("no picture");
        }
        Ok(jpeg)
    }

    fn frame(&mut self, code: u8, body: &[u8]) -> Result<(), String> {
        let (Some(head), true) = (body.first_chunk::<6>(), self.components.is_empty()) else {
            return damaged("frame");
        };
        let (high, wide) = (
            usize::from(head[1]) << 8 | usize::from(head[2]),
            usize::from(head[3]) << 8 | usize::from(head[4]),
        );
        if head[0] != 8 || !matches!(head[5], 1 | 3) {
            return Err("only grey and colour JPEG files with 8 bits are supported".into());
        }
        if high == 0 || wide == 0 || (high * wide) as u64 > MOST_PIXELS {
            return damaged("size");
        }
        let parts: Vec<&[u8; 3]> = body[6..].as_chunks::<3>().0.iter().take(usize::from(head[5])).collect();
        let factors: Vec<(usize, usize)> =
            parts.iter().map(|part| (usize::from(part[1] >> 4), usize::from(part[1] & 15))).collect();
        let right = |factor: &usize| (1..=4).contains(factor);
        if parts.len() != usize::from(head[5]) || !factors.iter().all(|(a, d)| right(a) && right(d)) {
            return damaged("frame");
        }
        let most_across = factors.iter().map(|(across, _)| *across).max().unwrap_or(1);
        let most_down = factors.iter().map(|(_, down)| *down).max().unwrap_or(1);
        self.groups = (wide.div_ceil(8 * most_across), high.div_ceil(8 * most_down));
        for (part, (across, down)) in parts.iter().zip(factors) {
            let stride = self.groups.0 * across;
            self.components.push(Component {
                id: part[0],
                across,
                down,
                wide: (wide * across).div_ceil(most_across).div_ceil(8),
                high: (high * down).div_ceil(most_down).div_ceil(8),
                stride,
                blocks: vec![[0; 64]; stride * self.groups.1 * down],
            });
        }
        self.progressive = code == 0xC2;
        Ok(())
    }

    fn scan(&self, body: &[u8]) -> Result<Scan, String> {
        let count = usize::from(*body.first().unwrap_or(&0));
        let (Some(parts), Some(tail)) = (body.get(1..1 + count * 2), body.get(1 + count * 2..4 + count * 2))
        else {
            return damaged("scan");
        };
        let mut scan = Scan {
            parts: Vec::new(),
            first: usize::from(tail[0]),
            last: usize::from(tail[1]),
            high: u32::from(tail[2] >> 4),
            low: u32::from(tail[2] & 15),
        };
        for [id, tables] in parts.as_chunks::<2>().0 {
            let Some(index) = self.components.iter().position(|part| part.id == *id) else {
                return damaged("scan");
            };
            scan.parts.push((index, usize::from(tables >> 4), 4 + usize::from(tables & 15)));
        }
        let twice = (1..count).any(|i| scan.parts[..i].iter().any(|part| part.0 == scan.parts[i].0));
        let tables = scan.parts.iter().all(|(_, dc, ac)| *dc < 4 && *ac < 8);
        let range = if self.progressive {
            scan.first <= scan.last
                && scan.last < 64
                && scan.low < 14
                && (scan.first > 0 || scan.last == 0)
                && (scan.first == 0 || count == 1)
        } else {
            (scan.first, scan.high, scan.low) == (0, 0, 0)
        };
        if count == 0 || twice || !tables || !range {
            return damaged("scan");
        }
        Ok(scan)
    }

    /// Reads the numbers of a scan; where it ends.
    fn read_scan(
        &mut self,
        scan: &Scan,
        tables: &Tables,
        restart: usize,
        at: usize,
    ) -> Result<usize, String> {
        let mut bits = Bits { data: self.data, at, hold: 0, count: 0 };
        let mut run = Run::default();
        let order: Vec<Vec<(usize, usize)>> = if scan.parts.len() == 1 {
            Vec::new()
        } else {
            groups(&self.components, self.groups, scan).collect()
        };
        let only: Vec<usize> = if scan.parts.len() == 1 {
            self.components[scan.parts[0].0].places().collect()
        } else {
            Vec::new()
        };
        let count = order.len().max(only.len());
        for group in 0..count {
            if restart > 0 && group > 0 && group % restart == 0 {
                bits.count = 0;
                match self.data.get(bits.at..bits.at + 2) {
                    Some([0xFF, 0xD0..=0xD7]) => bits.at += 2,
                    _ => return damaged("restart"),
                }
                run = Run::default();
            }
            let single = only.get(group).map(|block| [(scan.parts[0].0, *block)]);
            let blocks: &[(usize, usize)] = match &single {
                Some(single) => single,
                None => order.get(group).map_or(&[], Vec::as_slice),
            };
            for (index, block) in blocks {
                let (_, dc, ac) = scan.parts.iter().find(|part| part.0 == *index).expect("of this scan");
                read_block(
                    &mut bits,
                    &mut self.components[*index].blocks[*block],
                    scan,
                    self.progressive,
                    &mut run.before[*index],
                    &mut run.empty,
                    (tables[*dc].as_ref(), tables[*ac].as_ref()),
                )?;
            }
        }
        // To the next marker (that is none inside of a scan).
        let mut end = bits.at;
        while let Some(two) = self.data.get(end..end + 2) {
            if two[0] == 0xFF && !matches!(two[1], 0 | 0xD0..=0xD7) {
                return Ok(end);
            }
            end += 1;
        }
        damaged("no end")
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Writing

/// Where symbols and digits go: first they are only counted, then written.
trait Sink {
    fn symbol(&mut self, table: usize, symbol: u8);
    fn bits(&mut self, value: u32, count: u32);
    fn restart(&mut self, number: usize);
}

struct Count([[u32; 256]; 8]);

impl Sink for Count {
    fn symbol(&mut self, table: usize, symbol: u8) {
        self.0[table][usize::from(symbol)] += 1;
    }
    fn bits(&mut self, _: u32, _: u32) {}
    fn restart(&mut self, _: usize) {}
}

struct Write<'t> {
    out: Vec<u8>,
    hold: u64,
    count: u32,
    tables: &'t Tables,
}

impl Write<'_> {
    fn fill_up(&mut self) {
        // With ones, as every writer of JPEG files does.
        if self.count > 0 {
            self.bits(0x7F, 8 - self.count);
        }
    }
}

impl Sink for Write<'_> {
    fn symbol(&mut self, table: usize, symbol: u8) {
        let (code, length) = self.tables[table].as_ref().expect("made before").codes[usize::from(symbol)];
        self.bits(u32::from(code), u32::from(length));
    }

    fn bits(&mut self, value: u32, count: u32) {
        if count == 0 {
            return;
        }
        self.hold = self.hold << count | u64::from(value) & ((1 << count) - 1);
        self.count += count;
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.hold >> self.count) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0);
            }
        }
        self.hold &= (1 << self.count) - 1;
    }

    fn restart(&mut self, number: usize) {
        self.fill_up();
        self.out.extend([0xFF, 0xD0 + (number % 8) as u8]);
    }
}

/// The length of a number in bits, and the bits that are written for it.
fn digits(value: i32) -> (u32, u32) {
    let size = 32 - value.unsigned_abs().leading_zeros();
    (size, if value < 0 { (value - 1) as u32 } else { value as u32 })
}

/// Blocks without anything (more), and the additional digits that belong to them.
#[derive(Default)]
struct Empty {
    blocks: u32,
    digits: Vec<bool>,
}

impl Empty {
    fn tell(&mut self, sink: &mut impl Sink, ac: usize) {
        if self.blocks > 0 {
            let size = 31 - self.blocks.leading_zeros();
            sink.symbol(ac, (size << 4) as u8);
            sink.bits(self.blocks, size);
            self.blocks = 0;
        }
        self.digits.drain(..).for_each(|digit| sink.bits(digit.into(), 1));
    }
}

fn write_block(
    sink: &mut impl Sink,
    block: &Block,
    scan: &Scan,
    progressive: bool,
    before: &mut i32,
    empty: &mut Empty,
    (dc, ac): (usize, usize),
) {
    let at = |k: usize| i32::from(block[usize::from(NATURAL[k])]);
    if !progressive || scan.first == 0 {
        if progressive && scan.high > 0 {
            sink.bits((at(0) >> scan.low) as u32 & 1, 1);
            return;
        }
        let value = at(0) >> scan.low;
        let (size, written) = digits(value - *before);
        *before = value;
        sink.symbol(dc, size as u8);
        sink.bits(written, size);
        if progressive {
            return;
        }
    }
    let (first, last) = if progressive { (scan.first, scan.last) } else { (1, 63) };
    // Without the digits that come later (towards 0, not down).
    let cut = |k: usize| at(k).abs() >> scan.low;
    let mut run = 0u32;
    if scan.high == 0 {
        for k in first..=last {
            let size_of = cut(k);
            if size_of == 0 {
                run += 1;
                continue;
            }
            empty.tell(sink, ac);
            while run > 15 {
                sink.symbol(ac, 0xF0);
                run -= 16;
            }
            let (size, written) = digits(if at(k) < 0 { -size_of } else { size_of });
            sink.symbol(ac, (run << 4 | size) as u8);
            sink.bits(written, size);
            run = 0;
        }
        if run > 0 {
            if progressive {
                empty.blocks += 1;
                if empty.blocks == 0x7FFF {
                    empty.tell(sink, ac);
                }
            } else {
                sink.symbol(ac, 0);
            }
        }
        return;
    }
    // One more digit. After the last new number of the block the rest can wait for the next blocks.
    let last_new = (first..=last).rev().find(|k| cut(*k) == 1).unwrap_or(0);
    let mut waiting: Vec<bool> = Vec::new();
    for k in first..=last {
        let value = cut(k);
        if value == 0 {
            run += 1;
            continue;
        }
        while run > 15 && k <= last_new {
            empty.tell(sink, ac);
            sink.symbol(ac, 0xF0);
            run -= 16;
            waiting.drain(..).for_each(|digit| sink.bits(digit.into(), 1));
        }
        if value > 1 {
            waiting.push(value & 1 == 1);
            continue;
        }
        empty.tell(sink, ac);
        sink.symbol(ac, (run << 4 | 1) as u8);
        sink.bits((at(k) > 0).into(), 1);
        waiting.drain(..).for_each(|digit| sink.bits(digit.into(), 1));
        run = 0;
    }
    if run > 0 || !waiting.is_empty() {
        empty.blocks += 1;
        empty.digits.append(&mut waiting);
        // (So many digits can wait in every other program, too.)
        if empty.blocks == 0x7FFF || empty.digits.len() > 1000 - 63 {
            empty.tell(sink, ac);
        }
    }
}

impl Jpeg<'_> {
    fn write_scan(&self, sink: &mut impl Sink, scan: &Scan, restart: usize) {
        let mut before = [0i32; 4];
        let mut empty = Empty::default();
        // (More than one component only without runs of empty blocks: they always have the same table.)
        let ac_of_all = scan.parts[0].2;
        for (group, blocks) in groups(&self.components, self.groups, scan).enumerate() {
            if restart > 0 && group > 0 && group % restart == 0 {
                empty.tell(sink, ac_of_all);
                sink.restart(group / restart - 1);
                before = [0; 4];
            }
            for (index, block) in blocks {
                let (_, dc, ac) = scan.parts.iter().find(|part| part.0 == index).expect("of this scan");
                let block = &self.components[index].blocks[block];
                write_block(sink, block, scan, self.progressive, &mut before[index], &mut empty, (*dc, *ac));
            }
        }
        empty.tell(sink, ac_of_all);
    }

    /// The file with the numbers as they are now; nothing behind its end.
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.end + self.end / 50);
        out.extend([0xFF, 0xD8]);
        let mut tables: Tables = Default::default();
        let mut restart = 0;
        for item in &self.items {
            let (segment, scan) = match item {
                Item::Segment(segment) => {
                    let bytes = &self.data[segment.clone()];
                    match bytes[1] {
                        0xC4 => read_tables(&bytes[4..], &mut tables).expect("read before"),
                        0xDD => restart = usize::from(u16::from_be_bytes([bytes[4], bytes[5]])),
                        _ => {}
                    }
                    out.extend_from_slice(bytes);
                    continue;
                }
                Item::Scan(segment, scan) => (segment, scan),
            };
            let mut count = Count([[0; 256]; 8]);
            self.write_scan(&mut count, scan, restart);
            for (index, used) in count.0.iter().enumerate() {
                let fits = |table: &Table| (0..256).all(|s| used[s] == 0 || table.codes[s].1 > 0);
                if used.iter().any(|used| *used > 0) && !tables[index].as_ref().is_some_and(fits) {
                    let (table, segment) = Table::best(used, (((index / 4) << 4) | (index % 4)) as u8);
                    out.extend(segment);
                    tables[index] = Some(table);
                }
            }
            out.extend_from_slice(&self.data[segment.clone()]);
            let mut write = Write { out, hold: 0, count: 0, tables: &tables };
            self.write_scan(&mut write, scan, restart);
            write.fill_up();
            out = write.out;
        }
        out.extend([0xFF, 0xD9]);
        out
    }
}

/// Where the picture ends, without reading its numbers. (An end inside of a small preview does not count.)
pub fn end(data: &[u8]) -> Option<usize> {
    let mut at = 2;
    if !data.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    loop {
        let [0xFF, code] = *data.get(at..)?.first_chunk::<2>()? else { return None };
        at += match code {
            0xFF => 1,
            0xD9 => return Some(at + 2),
            0x01 | 0xD0..=0xD7 => 2,
            _ => 2 + usize::from(u16::from_be_bytes(*data.get(at + 2..)?.first_chunk::<2>()?)),
        };
        if code == 0xDA {
            let inside = |two: &[u8]| two[0] != 0xFF || matches!(two[1], 0 | 0xD0..=0xD7 | 0xFF);
            at += data.get(at..)?.windows(2).position(|two| !inside(two))?;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// As a carrier

/// The lowest bit of every number that is not 0, without the first one of each block (that is the brightness of the block).
pub struct Numbers<'a> {
    pub jpeg: Jpeg<'a>,
    /// Component, block, place in the block.
    places: Vec<(u8, u32, u8)>,
}

impl<'a> Numbers<'a> {
    pub fn new(jpeg: Jpeg<'a>) -> Numbers<'a> {
        let mut places = Vec::new();
        for (index, part) in jpeg.components.iter().enumerate() {
            for block in part.places() {
                let numbers =
                    part.blocks[block].iter().enumerate().skip(1).filter(|(_, number)| **number != 0);
                places.extend(numbers.map(|(at, _)| (index as u8, block as u32, at as u8)));
            }
        }
        Numbers { jpeg, places }
    }
}

impl crate::slots::Values for Numbers<'_> {
    fn count(&self) -> u64 {
        self.places.len() as u64
    }

    fn most_planes(&self) -> u8 {
        1
    }

    fn low_bits(&self, index: u64) -> u8 {
        let (part, block, at) = self.places[index as usize];
        self.jpeg.components[usize::from(part)].blocks[block as usize][usize::from(at)] as u8
    }

    /// One up or one down, but never to 0: then the place would be none any more.
    fn set_low_bits(&mut self, index: u64, _: u8, bits: u8, chance: &mut crate::slots::Chance) {
        let (part, block, at) = self.places[index as usize];
        let number = &mut self.jpeg.components[usize::from(part)].blocks[block as usize][usize::from(at)];
        if (*number & 1) as u8 != bits & 1 {
            *number += match *number {
                1 | ..=-1023 => 1,
                -1 | 1023.. => -1,
                _ if chance.yes() => 1,
                _ => -1,
            };
        }
    }
}
