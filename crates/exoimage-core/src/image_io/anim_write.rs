// Writing animations (round 3, task 34b): GIF, APNG and WebP, frame by frame, so a long one does not have to be in the
// memory. Only what changes from one frame to the next is stored.

use std::borrow::Cow;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::RgbaImage;
use libwebp_sys as webp;

use super::save::temp_path;
use super::SaveError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationFormat {
    #[default]
    Gif,
    Apng,
    WebP,
}

impl AnimationFormat {
    pub fn extension(self) -> &'static str {
        match self {
            AnimationFormat::Gif => "gif",
            AnimationFormat::Apng => "png",
            AnimationFormat::WebP => "webp",
        }
    }

    /// The longest side the format can store.
    pub fn max_side(self) -> u32 {
        match self {
            AnimationFormat::Gif => 65_535,
            AnimationFormat::Apng => 1 << 30,
            AnimationFormat::WebP => 16_383,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationOptions {
    pub format: AnimationFormat,
    /// None: for ever.
    pub plays: Option<u32>,
    /// GIF: mixes the 256 colours of a frame for smooth transitions.
    pub dither: bool,
    /// WebP: quality 0 to 100; None: lossless.
    pub quality: Option<f32>,
}

/// Writes next to the target and takes its place at the end; given up before, nothing is left.
pub struct AnimationWriter {
    target: PathBuf,
    temporary: PathBuf,
    encoder: Option<Encoder>,
    size: (u32, u32),
}

enum Encoder {
    Gif(Box<GifWriter>),
    Apng(Box<ApngWriter>),
    WebP(WebPWriter),
}

fn encode(err: impl std::fmt::Display) -> SaveError {
    SaveError::Encode(err.to_string())
}

impl AnimationWriter {
    /// `frames`: how many will come.
    pub fn create(
        target: &Path,
        size: (u32, u32),
        frames: usize,
        options: &AnimationOptions,
    ) -> Result<AnimationWriter, SaveError> {
        if size.0 == 0 || size.1 == 0 || size.0.max(size.1) > options.format.max_side() {
            return Err(SaveError::Unsupported);
        }
        let temporary = temp_path(target);
        let mut writer = AnimationWriter { target: target.to_path_buf(), temporary, encoder: None, size };
        let file = BufWriter::new(File::create(&writer.temporary)?);
        writer.encoder = Some(match options.format {
            AnimationFormat::Gif => Encoder::Gif(Box::new(GifWriter::new(file, size, options)?)),
            AnimationFormat::Apng => Encoder::Apng(Box::new(ApngWriter::new(file, size, frames, options)?)),
            AnimationFormat::WebP => Encoder::WebP(WebPWriter::new(file, size, options)?),
        });
        Ok(writer)
    }

    pub fn add(&mut self, frame: &RgbaImage, delay: Duration) -> Result<(), SaveError> {
        if frame.dimensions() != self.size {
            return Err(encode("the size of the frame"));
        }
        match self.encoder.as_mut() {
            Some(Encoder::Gif(gif)) => gif.add(frame, delay),
            Some(Encoder::Apng(png)) => png.add(frame, delay),
            Some(Encoder::WebP(webp)) => webp.add(frame, delay),
            None => Ok(()),
        }
    }

    /// The size of the file.
    pub fn finish(mut self) -> Result<u64, SaveError> {
        // Also closes the file.
        match self.encoder.take() {
            Some(Encoder::Gif(gif)) => gif.finish()?,
            Some(Encoder::Apng(png)) => png.writer.finish().map_err(encode)?,
            Some(Encoder::WebP(webp)) => webp.finish()?,
            None => return Err(encode("closed")),
        }
        let size = std::fs::metadata(&self.temporary)?.len();
        std::fs::rename(&self.temporary, &self.target)?;
        Ok(size)
    }
}

impl Drop for AnimationWriter {
    fn drop(&mut self) {
        // Closed first: Windows does not delete an open file.
        self.encoder = None;
        // After `finish` it is not there any more.
        let _ = std::fs::remove_file(&self.temporary);
    }
}

/// The smallest rectangle with all changes (left, top, width, height); None: nothing changed.
fn changed_part(before: &RgbaImage, after: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let row = before.width() as usize * 4;
    let rows = || before.as_raw().chunks_exact(row).zip(after.as_raw().chunks_exact(row));
    let top = rows().position(|(a, b)| a != b)?;
    let bottom = rows().rposition(|(a, b)| a != b)?;
    let (mut left, mut right) = (usize::MAX, 0);
    for (a, b) in rows().skip(top).take(bottom - top + 1) {
        let mut pixels = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
        if let Some(first) = pixels.clone().position(|(a, b)| a != b) {
            left = left.min(first);
            right = right.max(pixels.rposition(|(a, b)| a != b).unwrap_or(first));
        }
    }
    Some((left as u32, top as u32, (right - left + 1) as u32, (bottom - top + 1) as u32))
}

struct GifWriter {
    encoder: gif::Encoder<BufWriter<File>>,
    dither: bool,
    /// What is on the screen before the waiting frame.
    canvas: RgbaImage,
    /// Whether the screen has to be cleared after a frame is only known when the next one comes.
    waiting: Option<(RgbaImage, Duration)>,
    /// GIF counts in 1/100 s: what was lost by rounding goes to the next frame.
    late: i128,
}

impl GifWriter {
    fn new(
        file: BufWriter<File>,
        (w, h): (u32, u32),
        options: &AnimationOptions,
    ) -> Result<GifWriter, SaveError> {
        let mut encoder = gif::Encoder::new(file, w as u16, h as u16, &[]).map_err(encode)?;
        // Once: no note at all; otherwise how often after the first time.
        match options.plays {
            None => encoder.set_repeat(gif::Repeat::Infinite).map_err(encode)?,
            Some(0 | 1) => {}
            Some(n) => {
                encoder.set_repeat(gif::Repeat::Finite((n - 1).min(65_535) as u16)).map_err(encode)?;
            }
        }
        let canvas = RgbaImage::new(w, h);
        Ok(GifWriter { encoder, dither: options.dither, canvas, waiting: None, late: 0 })
    }

    fn add(&mut self, frame: &RgbaImage, delay: Duration) -> Result<(), SaveError> {
        // Only seen or not seen.
        let mut frame = frame.clone();
        for p in frame.pixels_mut() {
            p.0 = if p.0[3] < 128 { [0; 4] } else { [p.0[0], p.0[1], p.0[2], 255] };
        }
        let uncovers = |(shown, _): &(RgbaImage, Duration)| {
            shown.pixels().zip(frame.pixels()).any(|(before, after)| before.0[3] != 0 && after.0[3] == 0)
        };
        let clear = self.waiting.as_ref().is_some_and(uncovers);
        self.write_waiting(clear)?;
        self.waiting = Some((frame, delay));
        Ok(())
    }

    fn write_waiting(&mut self, clear_after: bool) -> Result<(), SaveError> {
        let Some((shown, delay)) = self.waiting.take() else { return Ok(()) };
        let (w, h) = shown.dimensions();
        // The clearing works on the rectangle of the frame: then it has to be the whole picture.
        let part = if clear_after { Some((0, 0, w, h)) } else { changed_part(&self.canvas, &shown) };
        let (left, top, w, h) = part.unwrap_or((0, 0, 1, 1));
        let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
        for y in top..top + h {
            for x in left..left + w {
                let (before, now) = (self.canvas.get_pixel(x, y).0, shown.get_pixel(x, y).0);
                // What stays is left out: smaller, and all colours are for what is new.
                pixels.extend(if before == now { [0; 4] } else { now });
            }
        }
        let mut frame = reduce_colours(w as u16, h as u16, pixels, self.dither);
        let wanted = delay.as_micros() as i128 + self.late;
        // 1/100 s would be taken for "no time" and shown for 100 ms.
        let hundredths = ((wanted + 5_000) / 10_000).clamp(2, 65_535);
        self.late = (wanted - hundredths * 10_000).clamp(-10_000, 10_000);
        frame.delay = hundredths as u16;
        (frame.left, frame.top) = (left as u16, top as u16);
        frame.dispose = if clear_after { gif::DisposalMethod::Background } else { gif::DisposalMethod::Keep };
        self.encoder.write_frame(&frame).map_err(encode)?;
        self.canvas = if clear_after { RgbaImage::new(shown.width(), shown.height()) } else { shown };
        Ok(())
    }

    fn finish(mut self) -> Result<(), SaveError> {
        self.write_waiting(false)?;
        Ok(self.encoder.into_inner().map_err(encode)?.flush()?)
    }
}

/// The best 256 colours for these pixels (alpha 0 or 255).
fn reduce_colours(w: u16, h: u16, mut pixels: Vec<u8>, dither: bool) -> gif::Frame<'static> {
    let original = if dither { pixels.clone() } else { Vec::new() };
    let mut frame = gif::Frame::from_rgba_speed(w, h, &mut pixels, 10);
    let Some(palette) = frame.palette.clone().filter(|_| dither) else { return frame };
    let palette: Vec<[i32; 3]> =
        palette.as_chunks::<3>().0.iter().map(|c| [c[0].into(), c[1].into(), c[2].into()]).collect();
    // The nearest palette colour, looked up once for each colour of 5 bits per channel.
    let mut nearest: Vec<Option<u8>> = vec![None; 32 * 32 * 32];
    let mut find = |c: [i32; 3]| -> u8 {
        let key = (c[0] as usize >> 3) << 10 | (c[1] as usize >> 3) << 5 | c[2] as usize >> 3;
        *nearest[key].get_or_insert_with(|| {
            let distance = |p: &[i32; 3]| -> i32 { (0..3).map(|i| (p[i] - c[i]).pow(2)).sum() };
            let best = palette
                .iter()
                .enumerate()
                .filter(|(i, _)| frame.transparent != Some(*i as u8))
                .min_by_key(|(_, p)| distance(p));
            best.map_or(0, |(i, _)| i as u8)
        })
    };
    // Floyd-Steinberg: the error of a pixel goes to its neighbours that are still to come.
    let width = usize::from(w);
    let mut errors = vec![[0i32; 3]; width + 2];
    let mut indexes = frame.buffer.to_vec();
    for (row, line) in original.chunks_exact(width * 4).enumerate() {
        let mut below = vec![[0i32; 3]; width + 2];
        let mut right = [0i32; 3];
        for (x, p) in line.as_chunks::<4>().0.iter().enumerate() {
            if p[3] == 0 {
                right = [0; 3];
                continue;
            }
            let index = &mut indexes[row * width + x];
            // A colour that is in the palette stays (drawings, text).
            let own = palette[usize::from(*index)];
            let pixel = [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])];
            if own == pixel {
                right = [0; 3];
                continue;
            }
            let wanted: [i32; 3] =
                std::array::from_fn(|i| (pixel[i] + (errors[x + 1][i] + right[i]) / 16).clamp(0, 255));
            *index = find(wanted);
            let got = palette[usize::from(*index)];
            for i in 0..3 {
                let error = wanted[i] - got[i];
                right[i] = error * 7;
                below[x][i] += error * 3;
                below[x + 1][i] += error * 5;
                below[x + 2][i] += error;
            }
        }
        errors = below;
    }
    frame.buffer = Cow::Owned(indexes);
    frame
}

struct ApngWriter {
    writer: png::Writer<BufWriter<File>>,
    last: Option<RgbaImage>,
}

impl ApngWriter {
    fn new(
        file: BufWriter<File>,
        (w, h): (u32, u32),
        frames: usize,
        options: &AnimationOptions,
    ) -> Result<ApngWriter, SaveError> {
        let mut encoder = png::Encoder::new(file, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(frames as u32, options.plays.unwrap_or(0)).map_err(encode)?;
        Ok(ApngWriter { writer: encoder.write_header().map_err(encode)?, last: None })
    }

    fn add(&mut self, frame: &RgbaImage, delay: Duration) -> Result<(), SaveError> {
        let whole = (0, 0, frame.width(), frame.height());
        let (x, y, w, h) =
            self.last.as_ref().map_or(whole, |last| changed_part(last, frame).unwrap_or((0, 0, 1, 1)));
        let set = |writer: &mut png::Writer<BufWriter<File>>| {
            writer.set_frame_position(0, 0)?;
            writer.set_frame_dimension(w, h)?;
            writer.set_frame_position(x, y)?;
            writer.set_blend_op(png::BlendOp::Source)?;
            writer.set_dispose_op(png::DisposeOp::None)?;
            writer.set_frame_delay(delay.as_millis().clamp(1, 65_535) as u16, 1000)
        };
        // The part of the last frame may reach further than the new one: first the place, then the size.
        set(&mut self.writer).map_err(encode)?;
        let part = image::imageops::crop_imm(frame, x, y, w, h).to_image();
        self.writer.write_image_data(part.as_raw()).map_err(encode)?;
        self.last = Some(frame.clone());
        Ok(())
    }
}

/// libwebp puts the changes together itself. It keeps the finished (small) frames in the memory until the end.
struct WebPWriter {
    file: BufWriter<File>,
    encoder: *mut webp::WebPAnimEncoder,
    config: webp::WebPConfig,
    time: i32,
}

impl Drop for WebPWriter {
    fn drop(&mut self) {
        // SAFETY: made by WebPAnimEncoderNewInternal, deleted only here (null is allowed).
        unsafe { webp::WebPAnimEncoderDelete(self.encoder) };
    }
}

impl WebPWriter {
    fn new(
        file: BufWriter<File>,
        (w, h): (u32, u32),
        options: &AnimationOptions,
    ) -> Result<WebPWriter, SaveError> {
        let mut config = webp::WebPConfig::new().map_err(|()| encode("WebP"))?;
        match options.quality {
            Some(quality) => config.quality = quality.clamp(0.0, 100.0),
            None => {
                config.lossless = 1;
                config.quality = 75.0;
            }
        }
        let mut settings = std::mem::MaybeUninit::<webp::WebPAnimEncoderOptions>::uninit();
        let version = webp::WebPGetMuxABIVersion();
        // SAFETY: the options are filled by the first call (0 = wrong version) before they are read.
        let encoder = unsafe {
            if webp::WebPAnimEncoderOptionsInitInternal(settings.as_mut_ptr(), version) == 0 {
                return Err(encode("WebP"));
            }
            let mut settings = settings.assume_init();
            settings.anim_params.loop_count = options.plays.map_or(0, |n| n.min(65_535) as i32);
            // Transparent, for programs that heed it.
            settings.anim_params.bgcolor = 0;
            webp::WebPAnimEncoderNewInternal(w as i32, h as i32, &settings, version)
        };
        if encoder.is_null() {
            return Err(encode("WebP"));
        }
        Ok(WebPWriter { file, encoder, config, time: 0 })
    }

    fn error(&self) -> SaveError {
        // SAFETY: a text inside the encoder, copied at once.
        let text = unsafe {
            let text = webp::WebPAnimEncoderGetError(self.encoder);
            if text.is_null() {
                "WebP".into()
            } else {
                std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        };
        encode(text)
    }

    fn add(&mut self, frame: &RgbaImage, delay: Duration) -> Result<(), SaveError> {
        let mut picture = webp::WebPPicture::new().map_err(|()| encode("WebP"))?;
        picture.use_argb = 1;
        (picture.width, picture.height) = (frame.width() as i32, frame.height() as i32);
        // SAFETY: the pixels are width * height * 4 bytes; the picture is freed on every way out.
        let done = unsafe {
            let done = webp::WebPPictureImportRGBA(&mut picture, frame.as_ptr(), picture.width * 4) != 0
                && webp::WebPAnimEncoderAdd(self.encoder, &mut picture, self.time, &self.config) != 0;
            webp::WebPPictureFree(&mut picture);
            done
        };
        self.time = self.time.saturating_add(delay.as_millis().clamp(1, 1_000_000) as i32);
        if done {
            Ok(())
        } else {
            Err(self.error())
        }
    }

    fn finish(mut self) -> Result<(), SaveError> {
        let mut data = webp::WebPData { bytes: std::ptr::null(), size: 0 };
        // SAFETY: an empty picture is the end (with the time of the last frame); the data are freed after writing.
        let written = unsafe {
            let added =
                webp::WebPAnimEncoderAdd(self.encoder, std::ptr::null_mut(), self.time, std::ptr::null())
                    != 0;
            if !added || webp::WebPAnimEncoderAssemble(self.encoder, &mut data) == 0 {
                return Err(self.error());
            }
            let written = self.file.write_all(std::slice::from_raw_parts(data.bytes, data.size));
            webp::WebPDataClear(&mut data);
            written
        };
        Ok(written.and_then(|()| self.file.flush())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::{animation_info, read_frames, time_on_screen};
    use crate::test_fixtures::temp_dir;
    use image::Rgba;

    /// A green square that moves over a red picture, or over nothing.
    fn frames(transparent: bool) -> Vec<RgbaImage> {
        let around = if transparent { [0; 4] } else { [255, 0, 0, 255] };
        let frame = |n: u32| {
            RgbaImage::from_fn(60, 40, |x, y| {
                let square = (n * 10..n * 10 + 12).contains(&x) && (8..20).contains(&y);
                Rgba(if square { [0, 200, 0, 255] } else { around })
            })
        };
        // The third time nothing changes.
        [0, 1, 1, 3, 0].map(frame).to_vec()
    }

    fn write(path: &Path, frames: &[RgbaImage], options: &AnimationOptions) -> u64 {
        let size = frames[0].dimensions();
        let mut writer = AnimationWriter::create(path, size, frames.len(), options).unwrap();
        for (n, frame) in frames.iter().enumerate() {
            writer.add(frame, Duration::from_millis(40 + 10 * n as u64)).unwrap();
        }
        writer.finish().unwrap()
    }

    #[test]
    fn written_and_read_again() {
        let dir = temp_dir("anim-write");
        for (format, quality) in
            [(AnimationFormat::Gif, None), (AnimationFormat::Apng, None), (AnimationFormat::WebP, None)]
        {
            for (transparent, plays) in [(false, None), (true, Some(3)), (false, Some(1))] {
                let path = dir.join(format!("a{transparent}{plays:?}.{}", format.extension()));
                let wanted = frames(transparent);
                let size = write(&path, &wanted, &AnimationOptions { format, plays, dither: true, quality });
                assert_eq!(size, std::fs::metadata(&path).unwrap().len());
                let info = animation_info(&path).unwrap();
                assert_eq!(info.plays, plays, "{format:?}");
                // WebP makes one frame of two equal ones.
                let got: Vec<_> = read_frames(&path).unwrap().map(Result::unwrap).collect();
                assert_eq!(info.frames, got.len(), "{format:?}");
                let total: u128 = got.iter().map(|f| f.delay.as_millis()).sum();
                assert_eq!(total, 300, "{format:?}");
                let mut time = 0;
                let ends = [40, 90, 150, 220, 300];
                for frame in &got {
                    let which = ends.iter().position(|end| time < *end).unwrap();
                    time += frame.delay.as_millis();
                    let (got, wanted) = (frame.image.to_rgba8(), &wanted[which]);
                    let differ = got
                        .pixels()
                        .zip(wanted.pixels())
                        .filter(|(a, b)| a != b && (a.0[3], b.0[3]) != (0, 0));
                    assert_eq!(differ.count(), 0, "{format:?} {transparent} {which}");
                }
            }
        }
        // Nothing but the finished files.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 9);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Files for trying the program by hand: `ANIMATIONS=folder cargo test animation_samples -- --ignored`.
    #[test]
    #[ignore]
    fn animation_samples() {
        let dir = PathBuf::from(std::env::var_os("ANIMATIONS").expect("ANIMATIONS=folder"));
        // A ball that rolls once around; its colour changes.
        let frame = |n: u32, transparent: bool| {
            let angle = f64::from(n) * std::f64::consts::TAU / 40.0;
            let (cx, cy) = (200.0 + 140.0 * angle.cos(), 150.0 + 90.0 * angle.sin());
            RgbaImage::from_fn(400, 300, |x, y| {
                let far = (f64::from(x) - cx).hypot(f64::from(y) - cy);
                if far < 40.0 {
                    Rgba([(n * 6) as u8, 200 - far as u8 * 3, 255 - (n * 6) as u8, 255])
                } else if transparent {
                    Rgba([0; 4])
                } else {
                    Rgba([(x / 2) as u8, (y / 2) as u8, 120, 255])
                }
            })
        };
        for (name, format, transparent, plays) in [
            ("ball.gif", AnimationFormat::Gif, false, None),
            ("twice.gif", AnimationFormat::Gif, true, Some(2)),
            ("ball.png", AnimationFormat::Apng, true, None),
            ("ball.webp", AnimationFormat::WebP, true, None),
        ] {
            let options = AnimationOptions { format, plays, dither: true, quality: Some(80.0) };
            let mut writer = AnimationWriter::create(&dir.join(name), (400, 300), 40, &options).unwrap();
            for n in 0..40 {
                writer.add(&frame(n, transparent), Duration::from_millis(50)).unwrap();
            }
            println!("{name}: {} bytes", writer.finish().unwrap());
        }
    }

    #[test]
    fn given_up_leaves_nothing() {
        let dir = temp_dir("anim-given-up");
        let options =
            AnimationOptions { format: AnimationFormat::Gif, plays: None, dither: false, quality: None };
        for format in [AnimationFormat::Gif, AnimationFormat::Apng, AnimationFormat::WebP] {
            let options = AnimationOptions { format, ..options };
            let mut writer = AnimationWriter::create(&dir.join("a.x"), (60, 40), 5, &options).unwrap();
            writer.add(&frames(false)[0], Duration::from_millis(50)).unwrap();
            assert!(writer.add(&RgbaImage::new(3, 3), Duration::ZERO).is_err());
        }
        assert!(AnimationWriter::create(&dir.join("a.x"), (70_000, 40), 5, &options).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gif_of_a_photo() {
        // Many more than 256 colours: mixed, the average colour stays much closer.
        let dir = temp_dir("anim-dither");
        let photo = RgbaImage::from_fn(128, 128, |x, y| {
            Rgba([x as u8 * 2, y as u8 * 2, ((x * y) >> 7) as u8 + 60, 255])
        });
        let mut errors = Vec::new();
        for dither in [false, true] {
            let path = dir.join("a.gif");
            let options =
                AnimationOptions { format: AnimationFormat::Gif, plays: None, dither, quality: None };
            write(&path, &[photo.clone(), frames(false)[0].clone()][..1], &options);
            let got = image::open(&path).unwrap().to_rgba8();
            let small =
                |img: &RgbaImage| image::imageops::resize(img, 16, 16, image::imageops::FilterType::Triangle);
            let (a, b) = (small(&photo), small(&got));
            errors
                .push(a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| u32::from(a.abs_diff(*b))).sum::<u32>());
        }
        assert!(errors[1] < errors[0], "{errors:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_picture_is_no_animation() {
        let dir = temp_dir("anim-one");
        for name in ["a.gif", "a.png", "a.webp", "a.jpg", "a.bmp"] {
            image::RgbImage::new(20, 20).save(dir.join(name)).unwrap();
            assert_eq!(animation_info(&dir.join(name)), None, "{name}");
        }
        std::fs::write(dir.join("b.gif"), b"GIF89a").unwrap();
        assert_eq!(animation_info(&dir.join("b.gif")), None);
        assert_eq!(time_on_screen(Duration::ZERO), Duration::from_millis(100));
        assert_eq!(time_on_screen(Duration::from_millis(20)), Duration::from_millis(20));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
