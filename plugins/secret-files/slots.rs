//! The row of values of a carrier (colours of pixels, numbers of a JPEG file) as a place for bits, and the order in which they
//! are used. The salt lies in the lowest bits of the first 128 values; then come the lowest bits of all others in an order that
//! only the password gives, then the second lowest bits, and so on.

use ring::digest::{digest, SHA256};

use crate::keys::{carrier_keys, random, Head, Key, Kind, HEAD, SALT, TAG};

const SALT_SLOTS: u64 = SALT as u64 * 8;
const HEAD_SLOTS: u64 = HEAD as u64 * 8;
/// Fewer values cannot even take a piece of one byte.
pub const LEAST: u64 = SALT_SLOTS + (HEAD + TAG + 1) as u64 * 8;

pub trait Values {
    fn count(&self) -> u64;
    fn most_planes(&self) -> u8;
    /// The lowest bits of a value.
    fn low_bits(&self, index: u64) -> u8;
    /// Changes the value as little as possible, so that its `planes` lowest bits are these.
    fn set_low_bits(&mut self, index: u64, planes: u8, bits: u8, chance: &mut Chance);
}

/// Random numbers for what is only a matter of taste (one up or one down).
pub struct Chance(u64);

impl Chance {
    pub fn new() -> Chance {
        Chance(u64::from_le_bytes(random()))
    }

    pub fn yes(&mut self) -> bool {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (mixed ^ (mixed >> 31)) & 1 == 1
    }
}

/// An order of the numbers 0..count that only the key gives (a Feistel network).
struct Order {
    keys: [u64; 4],
    count: u64,
    half: u32,
}

impl Order {
    fn new(key: &[u8], count: u64) -> Order {
        let hash = digest(&SHA256, key);
        let mut keys = [0; 4];
        for (key, bytes) in keys.iter_mut().zip(hash.as_ref().as_chunks::<8>().0) {
            *key = u64::from_be_bytes(*bytes);
        }
        let bits = (64 - (count - 1).leading_zeros()).max(2);
        Order { keys, count, half: bits.div_ceil(2) }
    }

    fn at(&self, place: u64) -> u64 {
        if self.count == 1 {
            return 0;
        }
        let mask = (1 << self.half) - 1;
        let mut value = place;
        loop {
            let (mut left, mut right) = (value >> self.half, value & mask);
            for key in self.keys {
                let mut mixed = (right ^ key).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                mixed ^= mixed >> 31;
                mixed = mixed.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                mixed ^= mixed >> 29;
                (left, right) = (right, left ^ (mixed & mask));
            }
            value = left << self.half | right;
            if value < self.count {
                return value;
            }
        }
    }
}

/// Where the bits of the head and of the piece lie: (which of the lowest bits, from 0; which value).
struct Places {
    orders: Vec<Order>,
    count: u64,
}

impl Places {
    fn new(key: &Key, count: u64, planes: u8) -> Places {
        let order = |plane: u8| {
            let of_plane = digest(&SHA256, &[&key[..], &[plane]].concat());
            Order::new(of_plane.as_ref(), if plane == 1 { count - SALT_SLOTS } else { count })
        };
        Places { orders: (1..=planes).map(order).collect(), count }
    }

    fn at(&self, slot: u64) -> (u8, u64) {
        let first = self.count - SALT_SLOTS;
        if slot < first {
            return (0, self.orders[0].at(slot) + SALT_SLOTS);
        }
        let plane = 1 + (slot - first) / self.count;
        (plane as u8, self.orders[plane as usize].at((slot - first) % self.count))
    }

    fn read(&self, values: &impl Values, first: u64, bytes: usize) -> Vec<u8> {
        let byte = |start: u64| {
            (0..8).fold(0, |byte, bit| {
                let (plane, index) = self.at(start + bit);
                byte << 1 | (values.low_bits(index) >> plane & 1)
            })
        };
        (0..bytes as u64).map(|i| byte(first + i * 8)).collect()
    }
}

/// The most bytes a piece can have here, before encryption.
pub fn room(count: u64, planes: u8) -> u64 {
    if count < LEAST || planes < 1 {
        return 0;
    }
    ((u64::from(planes) * count - SALT_SLOTS) / 8).saturating_sub((HEAD + TAG) as u64)
}

pub fn planes_for(count: u64, bytes: u64, most: u8) -> Option<u8> {
    (1..=most).find(|planes| room(count, *planes) >= bytes)
}

pub fn write(values: &mut impl Values, password: &Key, head: &Head, piece: &[u8]) -> Result<(), String> {
    let count = values.count();
    if head.planes < 1
        || head.planes > values.most_planes()
        || room(count, head.planes) + (TAG as u64) < piece.len() as u64
    {
        return Err("the piece does not fit".into());
    }
    let salt: [u8; SALT] = random();
    let (head_key, order_key) = carrier_keys(password, &salt);
    // For every value how many of its lowest bits are wanted, and which.
    let mut wanted = vec![(0u8, 0u8); count as usize];
    let bits = |bytes: &[u8]| -> Vec<u8> {
        bytes.iter().flat_map(|byte| (0..8).rev().map(move |bit| byte >> bit & 1)).collect()
    };
    for (value, bit) in wanted.iter_mut().zip(bits(&salt)) {
        *value = (1, bit);
    }
    let places = Places::new(&order_key, count, head.planes);
    let mut slot = 0;
    for part in [&head.sealed(&head_key), piece] {
        for byte in part {
            for bit in (0..8).rev() {
                let (plane, index) = places.at(slot);
                let value = &mut wanted[index as usize];
                value.0 = value.0.max(plane + 1);
                value.1 |= (byte >> bit & 1) << plane;
                slot += 1;
            }
        }
    }
    let mut chance = Chance::new();
    for (index, (planes, bits)) in wanted.into_iter().enumerate() {
        if planes > 0 {
            values.set_low_bits(index as u64, planes, bits, &mut chance);
        }
    }
    Ok(())
}

/// None: this password opens nothing here.
pub fn read(values: &impl Values, password: &Key) -> Option<(Head, Vec<u8>)> {
    let count = values.count();
    if count < LEAST {
        return None;
    }
    let salt: Vec<u8> = (0..SALT as u64)
        .map(|i| (0..8).fold(0, |byte, bit| byte << 1 | values.low_bits(i * 8 + bit) & 1))
        .collect();
    let (head_key, order_key) = carrier_keys(password, &salt);
    let places = Places::new(&order_key, count, values.most_planes());
    let head = Head::opened(&places.read(values, 0, HEAD), &head_key)?;
    let fits = HEAD_SLOTS + u64::from(head.piece) * 8 <= u64::from(head.planes) * count - SALT_SLOTS;
    if head.kind != Kind::Slots || head.planes < 1 || head.planes > values.most_planes() || !fits {
        return None;
    }
    let piece = places.read(values, HEAD_SLOTS, head.piece as usize);
    Some((head, piece))
}
