//! Files encrypted with a password in the format of age (age-encryption.org/v1), so that every program for it can open them.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use base64::prelude::{Engine, BASE64_STANDARD, BASE64_STANDARD_NO_PAD};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use ring::digest;
use ring::hmac;

use crate::files::{free, Part};
use crate::keys::{derived, random, Key};
use crate::payload::{archive, extract};
use crate::Work;

const INTRO: &str = "age-encryption.org/v1";
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
/// The password is made slow with 2 to the power of this: about a second and 256 MB of memory.
#[cfg(not(test))]
const SLOWNESS: u8 = 18;
#[cfg(test)]
const SLOWNESS: u8 = 10;
/// More is not read (a file could stop the computer with it).
const MOST_SLOWNESS: u8 = 22;

pub const WRONG: &str = "wrong password";

fn key_of_password(password: &[u8], salt: &[u8], slowness: u8) -> Result<LessSafeKey, String> {
    let params = scrypt::Params::new(slowness, 8, 1, 32).map_err(|e| e.to_string())?;
    let mut key = [0; 32];
    let salt = [b"age-encryption.org/v1/scrypt", salt].concat();
    scrypt::scrypt(password, &salt, &params, &mut key).map_err(|e| e.to_string())?;
    Ok(cipher(&key))
}

fn cipher(key: &Key) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("32 bytes"))
}

fn head_key(file_key: &[u8]) -> hmac::Key {
    hmac::Key::new(hmac::HMAC_SHA256, &derived(file_key, &[], b"header"))
}

/// The number of a chunk and whether it is the last one.
fn nonce(number: u64, last: bool) -> Nonce {
    let mut bytes = [0; 12];
    bytes[3..11].copy_from_slice(&number.to_be_bytes());
    bytes[11] = last.into();
    Nonce::assume_unique_for_key(bytes)
}

struct Encrypt<W: Write> {
    to: W,
    key: LessSafeKey,
    chunk: Vec<u8>,
    number: u64,
}

impl<W: Write> Encrypt<W> {
    /// The start of the file and the key for the rest: the slow part.
    fn head(password: &[u8]) -> Result<(Vec<u8>, LessSafeKey), String> {
        let (file_key, salt, start): ([u8; 16], [u8; 16], [u8; 16]) = (random(), random(), random());
        let mut body = file_key.to_vec();
        key_of_password(password, &salt, SLOWNESS)?
            .seal_in_place_append_tag(nonce(0, false), Aad::empty(), &mut body)
            .expect("not too long");
        let base64 = |bytes: &[u8]| BASE64_STANDARD_NO_PAD.encode(bytes);
        let head = format!("{INTRO}\n-> scrypt {} {SLOWNESS}\n{}\n---", base64(&salt), base64(&body));
        let sum = hmac::sign(&head_key(&file_key), head.as_bytes());
        let whole = [head.as_bytes(), b" ", base64(sum.as_ref()).as_bytes(), b"\n", &start].concat();
        Ok((whole, cipher(&derived(&file_key, &start, b"payload"))))
    }

    fn write_chunk(&mut self, last: bool) -> io::Result<()> {
        self.key
            .seal_in_place_append_tag(nonce(self.number, last), Aad::empty(), &mut self.chunk)
            .map_err(|_| io::Error::other("too long"))?;
        self.to.write_all(&self.chunk)?;
        self.chunk.clear();
        self.number += 1;
        Ok(())
    }

    fn finish(mut self) -> io::Result<W> {
        self.write_chunk(true)?;
        self.to.flush()?;
        Ok(self.to)
    }
}

impl<W: Write> Write for Encrypt<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        // A full chunk waits until it is clear that it is not the last one.
        if self.chunk.len() == CHUNK && !data.is_empty() {
            self.write_chunk(false)?;
        }
        let length = data.len().min(CHUNK - self.chunk.len());
        self.chunk.extend_from_slice(&data[..length]);
        Ok(length)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Decrypt<R: Read> {
    from: R,
    key: LessSafeKey,
    /// What is decrypted and not given on yet, from `at` on.
    chunk: Vec<u8>,
    at: usize,
    /// The first byte of the next chunk.
    next: Option<u8>,
    number: u64,
    last: bool,
}

impl<R: BufRead> Decrypt<R> {
    fn new(mut from: R, password: &[u8]) -> Result<Decrypt<R>, String> {
        let mut head = Vec::new();
        let mut line = |head: &mut Vec<u8>| -> Result<String, String> {
            let start = head.len();
            (&mut from).take(4096).read_until(b'\n', head).map_err(|e| e.to_string())?;
            let line = std::str::from_utf8(&head[start..]).ok().and_then(|line| line.strip_suffix('\n'));
            line.map(String::from).ok_or_else(|| "damaged".into())
        };
        if line(&mut head).ok().as_deref() != Some(INTRO) {
            return Err("not encrypted".into());
        }
        let kind = line(&mut head)?;
        let words: Vec<&str> = kind.split(' ').collect();
        let ["->", "scrypt", salt, slowness] = words[..] else { return Err("not for a password".into()) };
        let base64 = |text: &str| BASE64_STANDARD_NO_PAD.decode(text).map_err(|_| "damaged".to_string());
        let slowness: u8 = slowness.parse().map_err(|_| "damaged")?;
        if !(1..=MOST_SLOWNESS).contains(&slowness) {
            return Err("too slow".into());
        }
        let salt = base64(salt)?;
        let mut body = base64(&line(&mut head)?)?;
        let end = line(&mut head)?;
        let sum = base64(end.strip_prefix("--- ").ok_or("damaged")?)?;
        let file_key = key_of_password(password, &salt, slowness)?
            .open_in_place(nonce(0, false), Aad::empty(), &mut body)
            .map_err(|_| WRONG)?
            .to_vec();
        let signed = &head[..head.len() - end.len() - 1 + 3];
        hmac::verify(&head_key(&file_key), signed, &sum).map_err(|_| "damaged")?;
        let mut start = [0; 16];
        from.read_exact(&mut start).map_err(|_| "damaged")?;
        let key = cipher(&derived(&file_key, &start, b"payload"));
        Ok(Decrypt { from, key, chunk: Vec::new(), at: 0, next: None, number: 0, last: false })
    }

    fn read_chunk(&mut self) -> io::Result<()> {
        let damaged = || io::Error::new(io::ErrorKind::InvalidData, "damaged");
        let mut chunk: Vec<u8> = self.next.take().into_iter().collect();
        (&mut self.from).take((CHUNK + TAG + 1 - chunk.len()) as u64).read_to_end(&mut chunk)?;
        self.last = chunk.len() <= CHUNK + TAG;
        if !self.last {
            self.next = chunk.pop();
        }
        let open = self.key.open_in_place(nonce(self.number, self.last), Aad::empty(), &mut chunk);
        let length = open.map_err(|_| damaged())?.len();
        // Only a file without anything in it ends with an empty chunk.
        if length == 0 && self.number > 0 {
            return Err(damaged());
        }
        chunk.truncate(length);
        (self.chunk, self.at) = (chunk, 0);
        self.number += 1;
        Ok(())
    }
}

impl<R: BufRead> Read for Decrypt<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        while self.at == self.chunk.len() && !self.last {
            self.read_chunk()?;
        }
        let length = to.len().min(self.chunk.len() - self.at);
        to[..length].copy_from_slice(&self.chunk[self.at..self.at + length]);
        self.at += length;
        Ok(length)
    }
}

/// Adds up what goes through, and stops when the user has stopped it.
struct Through<'w, T> {
    inner: T,
    sum: digest::Context,
    work: &'w Work,
}

impl<'w, T> Through<'w, T> {
    fn new(inner: T, work: &'w Work) -> Self {
        Through { inner, sum: digest::Context::new(&digest::SHA256), work }
    }
}

impl<T: Write> Write for Through<'_, T> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.work.check().map_err(io::Error::other)?;
        let length = self.inner.write(data)?;
        self.sum.update(&data[..length]);
        Ok(length)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

const FOLDER: &str = "tar.gz.age";

/// Encrypts a file, or a folder as one archive; the name of the new file.
pub fn encrypt(from: &Path, to: &Path, password: &[u8], work: &Work) -> Result<PathBuf, String> {
    let text = |e: io::Error| e.to_string();
    let (head, key) = Encrypt::<File>::head(password)?;
    work.check()?;
    let part = Part::new(to.parent().unwrap_or(Path::new(".")))?;
    let mut file = BufWriter::new(File::create_new(&part.path).map_err(text)?);
    file.write_all(&head).map_err(text)?;
    let chunk = Vec::with_capacity(CHUNK + TAG);
    let mut through = Through::new(Encrypt { to: file, key, chunk, number: 0 }, work);
    if from.is_dir() {
        let mut zip = GzEncoder::new(through, flate2::Compression::default());
        archive(&[from.to_path_buf()], &mut zip, work)?;
        through = zip.finish().map_err(text)?;
    } else {
        io::copy(&mut File::open(from).map_err(text)?, &mut through).map_err(text)?;
    }
    let sum = through.sum.finish();
    let file = through.inner.finish().map_err(text)?.into_inner().map_err(|e| e.to_string())?;
    file.sync_all().map_err(text)?;
    // Read again before it counts: the original may be deleted after this.
    let written = Decrypt::new(BufReader::new(File::open(&part.path).map_err(text)?), password)?;
    let mut again = Through::new(io::sink(), work);
    io::copy(&mut BufReader::with_capacity(CHUNK, written), &mut again).map_err(text)?;
    if again.sum.finish().as_ref() != sum.as_ref() {
        return Err("reading it again gave something else".into());
    }
    part.finish(to, Some(from))
}

/// The encrypted content, also of a file that is written as text.
fn sealed(from: &Path) -> Result<Box<dyn BufRead>, String> {
    let text = |e: io::Error| e.to_string();
    let mut file: Box<dyn BufRead> = Box::new(BufReader::new(File::open(from).map_err(text)?));
    let armor: &[u8] = b"-----BEGIN AGE ENCRYPTED FILE-----";
    if file.fill_buf().map_err(text)?.starts_with(armor) {
        let mut all = String::new();
        file.read_to_string(&mut all).map_err(text)?;
        let inside: String = all.lines().map(str::trim).filter(|line| !line.starts_with("-----")).collect();
        file = Box::new(Cursor::new(BASE64_STANDARD.decode(inside).map_err(|_| "damaged")?));
    }
    Ok(file)
}

/// Decrypts a file into the memory, nowhere else: with the first of these passwords that fits. How long it is, and which password it was.
pub fn open(
    from: &Path,
    passwords: &[Vec<u8>],
    to: &mut [u8],
    work: &Work,
) -> Result<(usize, usize), String> {
    for (which, password) in passwords.iter().enumerate() {
        work.check()?;
        let mut plain = match Decrypt::new(sealed(from)?, password) {
            Err(why) if why == WRONG => continue,
            plain => plain?,
        };
        let mut length = 0;
        while length < to.len() {
            work.check()?;
            match plain.read(&mut to[length..]).map_err(|e| e.to_string())? {
                0 => return Ok((length, which)),
                count => length += count,
            }
        }
        return Err("damaged".into());
    }
    Err(WRONG.into())
}

/// Encrypts what is in the memory, for a file that the viewer writes itself. It is read again before it counts: the file from before is
/// gone after this.
pub fn seal(data: &[u8], password: &[u8]) -> Result<Vec<u8>, String> {
    let text = |e: io::Error| e.to_string();
    let (head, key) = Encrypt::<Vec<u8>>::head(password)?;
    let mut to = Encrypt { to: head, key, chunk: Vec::with_capacity(CHUNK + TAG), number: 0 };
    to.write_all(data).map_err(text)?;
    let sealed = to.finish().map_err(text)?;
    let mut again = Vec::with_capacity(data.len());
    Decrypt::new(Cursor::new(&sealed), password)?.read_to_end(&mut again).map_err(text)?;
    if again != data {
        return Err("reading it again gave something else".into());
    }
    Ok(sealed)
}

/// Decrypts a file; an archive of a folder becomes the folder again.
pub fn decrypt(from: &Path, folder: &Path, password: &[u8], work: &Work) -> Result<Vec<PathBuf>, String> {
    let text = |e: io::Error| e.to_string();
    let mut plain = Decrypt::new(sealed(from)?, password)?;
    let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let lower = name.to_lowercase();
    if lower.ends_with(FOLDER) || lower.ends_with("tgz.age") {
        return extract(GzDecoder::new(plain), folder, work);
    }
    let name =
        match [".age.txt", ".age"].into_iter().find(|end| lower.ends_with(end) && lower.len() > end.len()) {
            Some(end) => name[..name.len() - end.len()].to_string(),
            None => format!("{name}.decrypted"),
        };
    let part = Part::new(folder)?;
    let mut to = Through::new(BufWriter::new(File::create_new(&part.path).map_err(text)?), work);
    io::copy(&mut plain, &mut to).and_then(|_| to.flush()).map_err(text)?;
    drop(to);
    Ok(vec![part.finish(&free(&folder.join(name)), Some(from))?])
}

/// Is it a file of this format?
pub fn is_age(path: &Path) -> bool {
    let mut head = Vec::new();
    let read = File::open(path).and_then(|file| file.take(40).read_to_end(&mut head));
    read.is_ok() && (head.starts_with(INTRO.as_bytes()) || head.starts_with(b"-----BEGIN AGE ENCRYPTED"))
}

/// The name of the encrypted file for a file or a folder.
pub fn name_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(if path.is_dir() { ".tar.gz.age" } else { ".age" });
    name.into()
}
