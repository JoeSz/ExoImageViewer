//! Keys, the encrypted head of every carrier and the encrypted pieces: format version 1 of crypt-tool-stego, never to be changed.
//!
//! The password goes through Argon2id once (slow on purpose). Every carrier has a random salt; from both come the key of its
//! head and the key of the order in which its values are used. The pieces of one set have a key of their own.

use argon2::{Algorithm, Argon2, Params, Version};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::hkdf::{KeyType, Salt, HKDF_SHA256};
use ring::rand::{SecureRandom, SystemRandom};

pub const SALT: usize = 16;
pub const TAG: usize = 16;
const PLAIN_HEAD: usize = 44;
pub const HEAD: usize = PLAIN_HEAD + TAG;
/// What comes before a piece.
pub const BEFORE_PIECE: usize = SALT + HEAD;
pub const COMPRESSED: u8 = 1;
const VERSION: u8 = 1;

pub type Key = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Slots,
    Container,
}

/// What is said about a piece in front of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub flags: u8,
    /// How many of the lowest bits of a value are used (0: container).
    pub planes: u8,
    pub kind: Kind,
    pub set: [u8; 16],
    pub index: u16,
    pub count: u16,
    /// With the tag.
    pub piece: u32,
    /// Of all pieces together, before encryption.
    pub total: u64,
    pub nonce: [u8; 8],
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).expect("the system has random numbers");
    bytes
}

/// The slow step, once per run.
pub fn password_key(secret: &[u8]) -> Result<Key, String> {
    let salt = ring::digest::digest(&ring::digest::SHA256, b"crypt-tool-stego v1");
    let mut key = [0; 32];
    let params = Params::new(262_144, 3, 4, Some(32)).map_err(|e| e.to_string())?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(secret, &salt.as_ref()[..16], &mut key)
        .map_err(|e| e.to_string())?;
    Ok(key)
}

struct Long32;

impl KeyType for Long32 {
    fn len(&self) -> usize {
        32
    }
}

pub fn derived(from: &[u8], salt: &[u8], purpose: &[u8]) -> Key {
    let mut key = [0; 32];
    let extracted = Salt::new(HKDF_SHA256, salt).extract(from);
    extracted.expand(&[purpose], Long32).and_then(|long| long.fill(&mut key)).expect("32 bytes are allowed");
    key
}

/// The key of the head and that of the order.
pub fn carrier_keys(password: &Key, salt: &[u8]) -> (Key, Key) {
    (derived(password, salt, b"ctstego v1 header"), derived(password, salt, b"ctstego v1 perm"))
}

pub fn data_key(password: &Key, set: &[u8; 16]) -> Key {
    derived(password, set, b"ctstego v1 data")
}

fn sealed(key: &Key, nonce: [u8; 12], about: &[u8], plain: &[u8]) -> Vec<u8> {
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("32 bytes"));
    let mut data = plain.to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(about), &mut data)
        .expect("not too long");
    data
}

fn opened(key: &Key, nonce: [u8; 12], about: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("32 bytes"));
    let mut data = sealed.to_vec();
    let length =
        key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(about), &mut data).ok()?.len();
    data.truncate(length);
    Some(data)
}

/// (Every key of a head is used once, so its nonce can always be the same.)
const HEAD_NONCE: [u8; 12] = [0; 12];
const HEAD_ABOUT: &[u8] = b"ctstego-hdr";

impl Head {
    pub fn sealed(&self, key: &Key) -> Vec<u8> {
        let mut plain = vec![VERSION, self.flags, self.planes, u8::from(self.kind == Kind::Container)];
        plain.extend(self.set);
        plain.extend(self.index.to_be_bytes());
        plain.extend(self.count.to_be_bytes());
        plain.extend(self.piece.to_be_bytes());
        plain.extend(self.total.to_be_bytes());
        plain.extend(self.nonce);
        sealed(key, HEAD_NONCE, HEAD_ABOUT, &plain)
    }

    /// None: the wrong password, or there is nothing.
    pub fn opened(data: &[u8], key: &Key) -> Option<Head> {
        let plain: [u8; PLAIN_HEAD] = opened(key, HEAD_NONCE, HEAD_ABOUT, data)?.try_into().ok()?;
        let head = Head {
            flags: plain[1],
            planes: plain[2],
            kind: match plain[3] {
                0 => Kind::Slots,
                1 => Kind::Container,
                _ => return None,
            },
            set: plain[4..20].try_into().ok()?,
            index: u16::from_be_bytes(plain[20..22].try_into().ok()?),
            count: u16::from_be_bytes(plain[22..24].try_into().ok()?),
            piece: u32::from_be_bytes(plain[24..28].try_into().ok()?),
            total: u64::from_be_bytes(plain[28..36].try_into().ok()?),
            nonce: plain[36..44].try_into().ok()?,
        };
        (plain[0] == VERSION && head.index < head.count && head.piece as usize >= TAG).then_some(head)
    }

    /// The nonce of the piece, and what is sealed with it so that no piece can be exchanged for another.
    fn piece_nonce(&self) -> ([u8; 12], Vec<u8>) {
        let mut nonce = [0; 12];
        nonce[..8].copy_from_slice(&self.nonce);
        nonce[8..].copy_from_slice(&u32::from(self.index).to_be_bytes());
        let mut about = self.set.to_vec();
        about.extend(self.index.to_be_bytes());
        about.extend(self.count.to_be_bytes());
        about.extend(self.total.to_be_bytes());
        (nonce, about)
    }

    pub fn seal_piece(&self, key: &Key, plain: &[u8]) -> Vec<u8> {
        let (nonce, about) = self.piece_nonce();
        sealed(key, nonce, &about, plain)
    }

    pub fn open_piece(&self, key: &Key, piece: &[u8]) -> Option<Vec<u8>> {
        let (nonce, about) = self.piece_nonce();
        opened(key, nonce, &about, piece)
    }
}
