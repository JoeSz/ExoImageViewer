use std::fs;
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::jpeg::{Jpeg, Numbers};
use crate::keys::{password_key, random};
use crate::plan::{Way, Wish};
use crate::slots::Values;
use crate::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("secret-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn quiet() -> Work {
    Work { quiet: true, ..Work::default() }
}

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("samples").join(name)
}

/// A picture with some noise, always the same; a part of it is transparent if wished.
fn picture(width: u32, height: u32, hole: bool) -> DynamicImage {
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        let mixed = (x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D);
        let n = (mixed >> 24) as u8 % 16;
        let opaque = if hole && x < width / 3 && y < height / 3 { 0 } else { 255 };
        Rgba([(x * 2) as u8 ^ n, (y * 2) as u8 ^ n, (x + y) as u8 ^ n, opaque])
    });
    if hole {
        DynamicImage::ImageRgba8(picture)
    } else {
        DynamicImage::ImageRgba8(picture).into_rgb8().into()
    }
}

const ALL: Wish = Wish { most_planes: 3, spread: false, convert: false, container: true };

#[test]
fn a_jpeg_file_is_written_as_it_was_read() {
    for name in ["progressive.jpg", "restarts.jpg"] {
        let data = fs::read(sample(name)).unwrap();
        let jpeg = Jpeg::read(&data).unwrap();
        let again = jpeg.write();
        let read = Jpeg::read(&again).unwrap();
        for (one, other) in jpeg.components.iter().zip(&read.components) {
            assert!(one.blocks == other.blocks, "{name}");
        }
        assert_eq!(jpeg::end(&data), Some(data.len()));
        assert_eq!(jpeg.end, data.len());
        // Nearly as long: it has the same scans.
        assert!(again.len().abs_diff(data.len()) < 200, "{name}: {} and {}", again.len(), data.len());
        assert_eq!(
            image::load_from_memory(&data).unwrap(),
            image::load_from_memory(&again).unwrap(),
            "{name}"
        );
        assert!(Numbers::new(jpeg).count() > 1000, "{name}");
        // What is cut off or changed is refused or read, but never a crash.
        for cut in (0..data.len()).step_by(7) {
            let _ = Jpeg::read(&data[..cut]);
            let mut other = data.clone();
            other[cut] ^= 0x55;
            let _ = Jpeg::read(&other);
        }
    }
}

#[test]
fn what_the_other_tools_have_written_is_found() {
    let folder = Folder::new("others");
    let work = quiet();
    let key = password_key("próba 123".as_bytes()).unwrap();
    let sets = hide::find(&[sample("hidden.png")], &key, &work).unwrap();
    assert_eq!((sets.len(), sets[0].count(), sets[0].missing()), (1, 1, vec![]));
    let written = sets[0].unpacked(&key, &folder.0, &work).unwrap();
    assert_eq!(written, [folder.0.join("titok.txt")]);
    let text = "Ez itt egy titok.";
    assert_eq!(fs::read_to_string(&written[0]).unwrap().lines().collect::<Vec<_>>(), [text; 3]);
    assert!(hide::find(&[sample("hidden.png")], &[1; 32], &work).unwrap().is_empty(), "another password");

    let copy = folder.0.join("titok.txt.age");
    fs::copy(sample("sample.age"), &copy).unwrap();
    let written = age::decrypt(&copy, &folder.0, "próba 123".as_bytes(), &work).unwrap();
    assert_eq!(written, [folder.0.join("titok (2).txt")], "nothing is written over");
    assert_eq!(fs::read_to_string(&written[0]).unwrap(), format!("{text}\n"));
    assert_eq!(age::decrypt(&copy, &folder.0, b"other", &work), Err(age::WRONG.to_string()));
}

#[test]
fn hidden_in_every_kind_of_file() {
    let folder = Folder::new("kinds");
    let (carriers, secret) = (folder.0.join("carriers"), folder.0.join("secret"));
    fs::create_dir_all(secret.join("belső")).unwrap();
    fs::create_dir_all(&carriers).unwrap();
    let bytes: Vec<u8> = (0..60).flat_map(|_| random::<32>()).collect();
    fs::write(secret.join("belső/ő.bin"), &bytes).unwrap();
    for (name, format, hole) in [
        ("a.png", ImageFormat::Png, true),
        ("b.webp", ImageFormat::WebP, true),
        ("c.bmp", ImageFormat::Bmp, false),
        ("d.tif", ImageFormat::Tiff, false),
        ("e.jpg", ImageFormat::Jpeg, false),
        ("f.gif", ImageFormat::Gif, false),
    ] {
        // (In a JPEG file there is much less room.)
        let (width, height) = if name == "e.jpg" { (480, 360) } else { (150, 110) };
        picture(width, height, hole).save_with_format(carriers.join(name), format).unwrap();
    }
    let grey = DynamicImage::ImageLuma8(picture(200, 180, false).into_luma8());
    grey.save(carriers.join("g.png")).unwrap();
    let frame = [&[0xFF, 0xFB, 0x90, 0][..], &[0; 413]].concat();
    fs::write(carriers.join("m.mp3"), frame.repeat(4)).unwrap();
    let film =
        [&16u32.to_be_bytes()[..], b"ftypisom\0\0\0\0", &12u32.to_be_bytes(), b"mdat\0\0\0\0"].concat();
    fs::write(carriers.join("v.mp4"), film).unwrap();
    let (key, work) = ([7; 32], quiet());
    let packed = payload::pack(std::slice::from_ref(&secret), &work).unwrap();
    let mut files: Vec<PathBuf> =
        fs::read_dir(&carriers).unwrap().map(|entry| entry.unwrap().path()).collect();
    files.sort();
    assert_eq!(files.len(), 9);
    for file in &files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let candidates = [plan::look(file).unwrap()];
        for container in [false, true] {
            let mut data = packed.data.clone();
            // (Much more: only the additional place can take it.)
            data.resize(if container { 300_000 } else { data.len() }, 5);
            let packed = payload::Packed { raw: data.len(), data, compressed: packed.compressed };
            let shares = plan::make(&candidates, packed.data.len() as u64, &Wish { container, ..ALL });
            let able = if container {
                matches!(&*name, "b.webp" | "e.jpg" | "m.mp3" | "v.mp4")
            } else {
                !matches!(&*name, "m.mp3" | "v.mp4")
            };
            let Ok(shares) = shares else {
                assert!(!able, "{name} {container}");
                continue;
            };
            assert!(able, "{name} {container}");
            // The rest beside what is in the values of the same file.
            assert_eq!(shares.iter().any(|share| share.way == Way::Container), container, "{name}");
            let to = folder.0.join(format!("{name}-{container}"));
            let written = hide::hide(&packed, &shares, &key, &to, &work).unwrap();
            assert_eq!(written.len(), 1, "{name}: one file");
            let sets = hide::find(&written, &key, &work).unwrap();
            assert_eq!((sets.len(), sets[0].missing()), (1, vec![]), "{name}");
            if !container {
                sets[0].unpacked(&key, &to, &work).unwrap();
                assert_eq!(fs::read(to.join("secret/belső/ő.bin")).unwrap(), bytes, "{name}");
                // The picture looks the same: no colour is changed by more than half of eight.
                let (one, other) = (image::open(file).unwrap(), image::open(&written[0]).unwrap());
                let (one, other) = (one.into_rgba8(), other.into_rgba8());
                let seen = one.pixels().zip(other.pixels()).filter(|(one, _)| one.0[3] > 0);
                let far: Vec<u8> =
                    seen.flat_map(|(one, other)| (0..4).map(|i| one.0[i].abs_diff(other.0[i]))).collect();
                let most = u32::from(*far.iter().max().unwrap());
                let usual = far.iter().map(|far| u32::from(*far)).sum::<u32>() / far.len() as u32;
                // (In a JPEG file a number stands for a whole block, and here all of them are changed a little.)
                assert!(if name == "e.jpg" { usual < 10 } else { most <= 4 }, "{name}: {most} {usual}");
            }
            assert_eq!(
                fs::read_dir(&to).unwrap().count(),
                if container { 1 } else { 2 },
                "nothing half done"
            );
        }
    }

    // All together, each a little.
    let candidates: Vec<_> = files.iter().filter_map(|file| plan::look(file)).collect();
    let wish = Wish { spread: true, container: false, ..ALL };
    let shares = plan::make(&candidates, packed.data.len() as u64, &wish).unwrap();
    assert!(shares.len() > 4 && shares.iter().all(|share| matches!(share.way, Way::Slots { planes: 1, .. })));
    let to = folder.0.join("all");
    let written = hide::hide(&packed, &shares, &key, &to, &work).unwrap();
    let sets = hide::find(&written[1..], &key, &work).unwrap();
    assert_eq!(sets[0].missing().len(), 1, "one file is gone, and it is said which");
    // Too much: what would help is said.
    let much = plan::make(&candidates, 1 << 20, &wish).unwrap_err();
    assert_eq!((much.with_convert, much.with_container, much.need), (false, true, 1 << 20));
}

#[test]
fn additional_data_is_seen() {
    let folder = Folder::new("extras");
    let zip = [b"PK\x03\x04", &[7u8; 500][..]].concat();
    for (name, format) in [
        ("a.png", ImageFormat::Png),
        ("b.webp", ImageFormat::WebP),
        ("c.jpg", ImageFormat::Jpeg),
        ("d.gif", ImageFormat::Gif),
        ("e.bmp", ImageFormat::Bmp),
    ] {
        let path = folder.0.join(name);
        picture(150, 110, false).save_with_format(&path, format).unwrap();
        let found = examine::examine(&path).unwrap();
        assert_eq!((found.extras.len(), found.in_numbers), (0, false), "{name}: {found:?}");
        let mut data = fs::read(&path).unwrap();
        data.extend_from_slice(&zip);
        fs::write(&path, data).unwrap();
        let found = examine::examine(&path).unwrap().extras;
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!((found[0].place, found[0].kind, found[0].bytes), ("behind", "zip", 504), "{name}");
    }
    // What this plugin itself puts behind a picture.
    let path = folder.0.join("f.jpg");
    picture(150, 110, false).save_with_format(&path, ImageFormat::Jpeg).unwrap();
    let block: Vec<u8> = (0..200).flat_map(|_| random::<32>()).collect();
    container::write(&path, formats::Format::Jpeg, &block, &path).unwrap();
    assert_eq!(examine::examine(&path).unwrap().extras[0].kind, "random");
    assert!(examine::examine(&sample("sample.age")).is_none(), "no picture");
    // Damaged files are no reason to crash.
    for name in ["a.png", "b.webp", "c.jpg", "d.gif", "e.bmp"] {
        let data = fs::read(folder.0.join(name)).unwrap();
        for cut in (0..data.len()).step_by(data.len() / 40 + 1) {
            fs::write(&path, &data[..cut]).unwrap();
            let _ = examine::examine(&path);
        }
    }
}

#[test]
fn encrypted_and_back() {
    let folder = Folder::new("age");
    let work = quiet();
    for length in [0, 1, 65_536, 65_537, 200_000] {
        let file = folder.0.join(format!("{length}.bin"));
        let bytes: Vec<u8> = random::<32>().into_iter().cycle().take(length).collect();
        fs::write(&file, &bytes).unwrap();
        let written = age::encrypt(&file, &folder.0.join(age::name_for(&file)), b"pw", &work).unwrap();
        let to = folder.0.join("back");
        let back = age::decrypt(&written, &to, b"pw", &work).unwrap();
        assert_eq!(back, [to.join(format!("{length}.bin"))]);
        assert_eq!(fs::read(&back[0]).unwrap(), bytes);
        // One other bit anywhere, or a cut end: refused, and nothing is left.
        let whole = fs::read(&written).unwrap();
        for at in [whole.len() - 1, whole.len() / 2, 30, 100] {
            let mut other = whole.clone();
            other[at] ^= 1;
            fs::write(&written, other).unwrap();
            assert!(age::decrypt(&written, &folder.0.join("no"), b"pw", &work).is_err(), "{length} {at}");
        }
        fs::write(&written, &whole[..whole.len() - 1]).unwrap();
        assert!(age::decrypt(&written, &folder.0.join("no"), b"pw", &work).is_err());
        assert_eq!(fs::read_dir(folder.0.join("no")).map_or(0, Iterator::count), 0);
    }
}

#[test]
fn a_folder_with_everything_in_it() {
    let folder = Folder::new("folder");
    let photos = folder.0.join("képek");
    fs::create_dir_all(photos.join("nyár")).unwrap();
    fs::write(photos.join("a.jpg"), "a").unwrap();
    fs::write(photos.join("nyár/b.jpg"), "b").unwrap();
    let list = |path: &Path| serde_json::to_string(&[FileName::from(path)]).unwrap();
    let order = |action: &str, path: &Path, each: &str, password: &str| {
        let set = [("files", list(path)), ("each", each.into()), ("password", password.into())];
        run(action, &set.map(|(name, value)| (name.to_string(), value)).into(), &quiet()).unwrap()
    };
    // Every file on its own.
    let done = order("encrypt", &photos, "1", "pw");
    assert_eq!((done["written"].as_array().unwrap().len(), done["failed"].to_string()), (2, "[]".into()));
    let closed = folder.0.join("képek.age");
    assert!(closed.join("a.jpg.age").is_file() && closed.join("nyár/b.jpg.age").is_file());
    let done = order("decrypt", &closed, "1", "pw");
    assert_eq!(done["written"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read_to_string(folder.0.join("képek (2)/nyár/b.jpg")).unwrap(), "b");
    // As one file; the password is wrong first.
    let done = order("encrypt", &photos, "0", "pw");
    assert_eq!(done["failed"].to_string(), "[]");
    let one = folder.0.join("képek.tar.gz.age");
    assert_eq!(order("decrypt", &one, "0", "no")["failed"][0]["why"], age::WRONG);
    order("decrypt", &one, "0", "pw");
    assert_eq!(fs::read_to_string(folder.0.join("képek (3)/nyár/b.jpg")).unwrap(), "b");
    assert!(run("encrypt", &[("files".to_string(), list(&photos))].into(), &quiet()).is_err(), "no password");
}

#[test]
fn an_archive_cannot_write_outside() {
    let folder = Folder::new("outside");
    let mut tar = tar::Builder::new(Vec::new());
    let mut head = tar::Header::new_gnu();
    head.set_size(1);
    let name = b"../evil.txt";
    head.as_old_mut().name[..name.len()].copy_from_slice(name);
    head.set_cksum();
    tar.append(&head, &b"x"[..]).unwrap();
    let data = tar.into_inner().unwrap();
    let to = folder.0.join("to");
    assert!(payload::unpack(&data, false, &to, &quiet()).unwrap_err().starts_with("refused"));
    assert!(!folder.0.join("evil.txt").exists());
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
}
