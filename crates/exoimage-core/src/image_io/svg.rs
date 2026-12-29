// SVG drawings (round 3, task 33): only for viewing. The drawing is kept as it is, so every zoom can be drawn sharp;
// `load_image` also makes a picture of its natural size, which everything else works with (selection, editing, copying).
//
// A drawing from the internet may be made to do harm. So: nothing outside the file is loaded, the size of the file
// and of embedded pictures is limited, the memory for drawing is estimated first, and everything runs in a thread of
// its own that is given up after a while (a thread cannot be stopped; it ends on its own some time).

use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;
use resvg::usvg::{self, ImageHrefResolver, ImageKind, Node, Options, Paint};
use tiny_skia::{PixmapMut, Transform};

use super::LoadError;

/// Largest file, also after unpacking a .svgz.
const MAX_FILE: u64 = 50_000_000;
/// Longest side of the picture made when loading.
const MAX_SIDE: f32 = 8192.0;
/// Memory for one drawing with all its layers, in pixels (4 bytes each).
const MAX_LAYER_PIXELS: f64 = 400_000_000.0;
/// Pixels of one embedded picture.
const MAX_EMBEDDED: u64 = 100_000_000;
/// Drawings inside of drawings.
const MAX_NESTED: usize = 3;
/// A drawing that needs longer is not shown (or not sharp).
const MAX_TIME: Duration = Duration::from_secs(10);
/// That many threads may hang before no more drawings are opened.
const MAX_HANGING: usize = 4;
/// Deeply nested groups need much stack (only what is used takes memory).
const STACK: usize = 256 * 1024 * 1024;

pub struct SvgImage {
    tree: usvg::Tree,
    /// Pixels of the image (at 100%) per unit of the drawing.
    scale: (f32, f32),
    cost: Cost,
    /// Took too long once: from then on only the picture from loading is shown.
    slow: AtomicBool,
}

/// SVG by its first bytes; those of a packed file only say something together with the name.
pub fn is_svg(head: &[u8], path: &Path) -> bool {
    let named =
        crate::filetypes::usual_ending(path).is_some_and(|ending| ending == "svg" || ending == "svgz");
    if head.starts_with(&[0x1f, 0x8b]) {
        return named;
    }
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with('<') && (named || text.contains("<svg"))
}

/// The drawing and its picture in natural size.
pub fn load(path: &Path) -> Result<(Arc<SvgImage>, RgbaImage), LoadError> {
    let text = read_text(path)?;
    in_time(move || open(&text)).unwrap_or(Err(LoadError::TooComplex))
}

/// The same with a file that is in the memory.
pub fn load_data(data: Vec<u8>) -> Result<(Arc<SvgImage>, RgbaImage), LoadError> {
    let text = text_of(data)?;
    in_time(move || open(&text)).unwrap_or(Err(LoadError::TooComplex))
}

fn read_text(path: &Path) -> Result<String, LoadError> {
    let mut data = Vec::new();
    std::fs::File::open(path)?.take(MAX_FILE + 1).read_to_end(&mut data)?;
    text_of(data)
}

fn text_of(mut data: Vec<u8>) -> Result<String, LoadError> {
    if data.starts_with(&[0x1f, 0x8b]) {
        let mut unpacked = Vec::new();
        let packed = flate2::read::MultiGzDecoder::new(&data[..]);
        packed.take(MAX_FILE + 1).read_to_end(&mut unpacked).map_err(|e| LoadError::Decode(e.to_string()))?;
        data = unpacked;
    }
    if data.len() as u64 > MAX_FILE {
        return Err(LoadError::TooComplex);
    }
    // Old files in other encodings: better a wrong letter than no drawing.
    Ok(String::from_utf8(data).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn open(text: &str) -> Result<(Arc<SvgImage>, RgbaImage), LoadError> {
    let tree = usvg::Tree::from_str(text, &options(text)).map_err(|e| LoadError::Decode(e.to_string()))?;
    let size = tree.size();
    let cost = Cost::of(tree.root());
    let mut factor = (MAX_SIDE / size.width().max(size.height())).min(1.0);
    // Smaller if the layers would not fit into the memory.
    let pixels = |factor: f32| {
        let canvas = f64::from(size.width() * factor) * f64::from(size.height() * factor);
        cost.pixels(f64::from(factor).powi(2), canvas)
    };
    while pixels(factor) > MAX_LAYER_PIXELS {
        factor /= 2.0;
        if factor < 0.01 {
            return Err(LoadError::TooComplex);
        }
    }
    let side = |length: f32| (length * factor).round().max(1.0);
    let (w, h) = (side(size.width()), side(size.height()));
    let scale = (w / size.width(), h / size.height());
    let svg = SvgImage { tree, scale, cost, slow: AtomicBool::new(false) };
    let mut picture = svg.draw(0.0, 0.0, 1.0, w as u32, h as u32).ok_or(LoadError::TooComplex)?;
    straight_alpha(&mut picture);
    Ok((Arc::new(svg), picture))
}

fn options(text: &str) -> Options<'static> {
    let nested = AtomicUsize::new(0);
    let from_data = ImageHrefResolver::default_data_resolver();
    let mut options = Options {
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(move |mime, data, options| {
                let size = image::ImageReader::new(std::io::Cursor::new(data.as_slice()))
                    .with_guessed_format()
                    .ok()
                    .and_then(|reader| reader.into_dimensions().ok());
                if size.is_some_and(|(w, h)| u64::from(w) * u64::from(h) > MAX_EMBEDDED) {
                    return None;
                }
                let inside = nested.fetch_add(1, Ordering::Relaxed) < MAX_NESTED;
                let kind = inside.then(|| from_data(mime, data, options)).flatten();
                nested.fetch_sub(1, Ordering::Relaxed);
                kind
            }),
            // Other files and addresses: never.
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    };
    // Reading the system's fonts takes a moment: only for a drawing with text.
    if text.contains("text") {
        options.fontdb = crate::fonts::database();
        options.font_family = crate::fonts::plain_font().to_string();
    }
    options
}

impl SvgImage {
    /// The part of the drawing at `left`, `top` (image pixels) with `zoom` as a picture of w x h, premultiplied and
    /// transparent where nothing is drawn. None if it would need too much memory.
    fn draw(&self, left: f64, top: f64, zoom: f64, w: u32, h: u32) -> Option<RgbaImage> {
        let area = f64::from(self.scale.0 * self.scale.1) * zoom * zoom;
        if self.cost.pixels(area, f64::from(w) * f64::from(h)) > MAX_LAYER_PIXELS {
            return None;
        }
        let mut picture = RgbaImage::new(w, h);
        let mut pixmap = PixmapMut::from_bytes(&mut picture, w, h)?;
        let zoom32 = zoom as f32;
        let transform = Transform::from_row(
            self.scale.0 * zoom32,
            0.0,
            0.0,
            self.scale.1 * zoom32,
            (-left * zoom) as f32,
            (-top * zoom) as f32,
        );
        resvg::render(&self.tree, transform, &mut pixmap);
        Some(picture)
    }

    /// The same for the screen, with the time limit.
    pub fn draw_in_time(
        self: &Arc<SvgImage>,
        left: f64,
        top: f64,
        zoom: f64,
        (w, h): (u32, u32),
    ) -> Option<RgbaImage> {
        if self.slow.load(Ordering::Relaxed) {
            return None;
        }
        let svg = Arc::clone(self);
        let picture = in_time(move || svg.draw(left, top, zoom, w, h));
        if picture.is_none() {
            self.slow.store(true, Ordering::Relaxed);
        }
        picture.flatten()
    }
}

fn straight_alpha(picture: &mut RgbaImage) {
    for p in picture.pixels_mut().filter(|p| !matches!(p.0[3], 0 | 255)) {
        let alpha = u32::from(p.0[3]);
        for c in &mut p.0[..3] {
            *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

/// Runs `work` in a thread of its own; None if it takes too long or fails badly (panics).
fn in_time<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    static HANGING: AtomicUsize = AtomicUsize::new(0);
    if HANGING.load(Ordering::Relaxed) >= MAX_HANGING {
        return None;
    }
    let (sender, receiver) = channel();
    let given_up = Arc::new(AtomicBool::new(false));
    let late = Arc::clone(&given_up);
    let thread = std::thread::Builder::new().name("svg".into()).stack_size(STACK).spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        let _ = sender.send(result.ok());
        if late.load(Ordering::Acquire) {
            HANGING.fetch_sub(1, Ordering::Relaxed);
        }
    });
    if let Err(err) = thread {
        eprintln!("exoimageviewer: no thread for the drawing: {err}");
        return None;
    }
    match receiver.recv_timeout(MAX_TIME) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => {
            HANGING.fetch_add(1, Ordering::Relaxed);
            given_up.store(true, Ordering::Release);
            None
        }
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

/// What drawing needs besides the canvas: the layers that exist at the same time (transparent groups, masks, clips,
/// effects) and the tiles of patterns, as areas in the units of the drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Cost {
    layers: f64,
    /// How many layers lie on each other.
    depth: f64,
    patterns: f64,
}

impl Cost {
    fn of(group: &usvg::Group) -> Cost {
        group.children().iter().fold(Cost::default(), |most, node| most.max(Cost::of_node(node)))
    }

    fn of_node(node: &Node) -> Cost {
        match node {
            Node::Group(group) => {
                let mut cost = Cost::of(group);
                let mut mask = group.mask();
                let mut count = 0.0;
                while let Some(m) = mask {
                    cost = cost.max(Cost::of(m.root()));
                    count += 2.0;
                    mask = m.mask();
                }
                let mut clip = group.clip_path();
                while let Some(c) = clip {
                    cost = cost.max(Cost::of(c.root()));
                    count += 1.0;
                    clip = c.clip_path();
                }
                if !group.filters().is_empty() {
                    count += 4.0;
                }
                if group.should_isolate() {
                    let area = group.abs_layer_bounding_box();
                    cost.layers += (count + 1.0) * f64::from(area.width()) * f64::from(area.height());
                    cost.depth += count + 1.0;
                }
                cost
            }
            Node::Path(path) => {
                let paints = [path.fill().map(|f| f.paint()), path.stroke().map(|s| s.paint())];
                paints.into_iter().flatten().fold(Cost::default(), |most, paint| {
                    let Paint::Pattern(pattern) = paint else { return most };
                    let mut cost = Cost::of(pattern.root());
                    let (sx, sy) = path.abs_transform().pre_concat(pattern.transform()).get_scale();
                    let rect = pattern.rect();
                    cost.patterns += f64::from(rect.width() * sx) * f64::from(rect.height() * sy);
                    most.max(cost)
                })
            }
            Node::Image(image) => match image.kind() {
                ImageKind::SVG(tree) => Cost::of(tree.root()),
                _ => Cost::default(),
            },
            Node::Text(text) => Cost::of(text.flattened()),
        }
    }

    fn max(self, other: Cost) -> Cost {
        Cost {
            layers: self.layers.max(other.layers),
            depth: self.depth.max(other.depth),
            patterns: self.patterns.max(other.patterns),
        }
    }

    /// The pixels for a canvas of that many pixels; `area`: pixels per unit of area. A layer is cut to five times the
    /// width and height of the canvas by resvg.
    fn pixels(&self, area: f64, canvas: f64) -> f64 {
        canvas + (self.layers * area).min(self.depth * 25.0 * canvas) + self.patterns * area
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::{load_image, FileFormat, LoadedImage};
    use crate::test_fixtures::temp_dir;
    use std::time::Instant;

    fn load_text(name: &str, svg: &str) -> Result<LoadedImage, LoadError> {
        let dir = temp_dir(name);
        let path = dir.join("drawing.svg");
        std::fs::write(&path, svg).unwrap();
        let loaded = load_image(&path);
        std::fs::remove_dir_all(dir).unwrap();
        loaded
    }

    fn svg(attributes: &str, content: &str) -> String {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
             {attributes}>{content}</svg>"
        )
    }

    #[test]
    fn natural_size_and_transparency() {
        let half = "<rect width='10' height='20' fill='red' fill-opacity='0.5'/>";
        let loaded = load_text("svg-size", &svg("width='40' height='20'", half)).unwrap();
        assert_eq!(loaded.format, FileFormat::Svg);
        assert_eq!((loaded.image.width(), loaded.image.height()), (40, 20));
        let image = loaded.image.to_rgba8();
        assert_eq!(image.get_pixel(5, 5).0, [255, 0, 0, 128]);
        assert_eq!(image.get_pixel(30, 5).0[3], 0);
        // Without a size: the one of the viewBox. A huge one is made smaller.
        let loaded = load_text("svg-box", &svg("viewBox='0 0 64 32'", half)).unwrap();
        assert_eq!((loaded.image.width(), loaded.image.height()), (64, 32));
        let loaded = load_text("svg-huge", &svg("width='80000' height='8000'", half)).unwrap();
        assert_eq!((loaded.image.width(), loaded.image.height()), (8192, 819));
    }

    #[test]
    fn sharp_at_every_zoom() {
        let loaded =
            load_text("svg-sharp", &svg("width='10' height='10'", "<circle cx='5' cy='5' r='4'/>")).unwrap();
        let drawing = loaded.svg.unwrap();
        // The right half of the circle, 30 times as large.
        let part = drawing.draw_in_time(5.0, 0.0, 30.0, (150, 300)).unwrap();
        let soft = part.pixels().filter(|p| !matches!(p.0[3], 0 | 255)).count();
        let full = part.pixels().filter(|p| p.0[3] == 255).count();
        // Half of 4² π, 900 pixels per unit.
        assert!((21_500..23_000).contains(&full), "{full}");
        assert!(soft < 700, "{soft}");
        assert_eq!(part.get_pixel(119, 150).0[3], 255);
        assert_eq!(part.get_pixel(121, 150).0[3], 0);
    }

    #[test]
    fn packed_file() {
        use std::io::Write;
        let dir = temp_dir("svgz");
        let path = dir.join("drawing.svgz");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(svg("width='12' height='7'", "<rect width='5' height='5'/>").as_bytes()).unwrap();
        std::fs::write(&path, gz.finish().unwrap()).unwrap();
        let loaded = load_image(&path).unwrap();
        assert_eq!((loaded.format, loaded.image.width()), (FileFormat::Svg, 12));
        // A small file that becomes a huge one.
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let spaces = vec![b' '; 1_000_000];
        (0..60).for_each(|_| gz.write_all(&spaces).unwrap());
        std::fs::write(&path, gz.finish().unwrap()).unwrap();
        assert!(matches!(load_image(&path), Err(LoadError::TooComplex)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recognised_by_content() {
        let name = |name: &str| std::path::PathBuf::from(name);
        assert!(is_svg(b"\xef\xbb\xbf<?xml version='1.0'?>\n<!-- x --><svg ", &name("a.txt")));
        assert!(is_svg(b"<?xml version='1.0'?><!DOCTYPE svg", &name("a.SVG")));
        assert!(!is_svg(b"<html><body>", &name("a.html")));
        assert!(!is_svg(b"\x89PNG\r\n", &name("a.svg")));
        assert!(is_svg(&[0x1f, 0x8b, 8], &name("a.svgz")) && !is_svg(&[0x1f, 0x8b, 8], &name("a.gz")));
    }

    #[test]
    fn text_is_drawn() {
        for family in ["sans-serif", "No Such Font", "Arial, serif"] {
            let text = format!("<text x='2' y='30' font-size='30' font-family='{family}'>Hello</text>");
            let loaded = load_text("svg-text", &svg("width='100' height='40'", &text)).unwrap();
            assert!(loaded.image.to_rgba8().pixels().any(|p| p.0[3] > 200), "{family}");
        }
    }

    #[test]
    fn nothing_outside_is_loaded() {
        let dir = temp_dir("svg-outside");
        let photo = dir.join("photo.png");
        crate::test_fixtures::write_image(&photo, 20, 20);
        for href in [photo.display().to_string(), "photo.png".into(), format!("file://{}", photo.display())] {
            let path = dir.join("drawing.svg");
            let image = format!("<image width='20' height='20' xlink:href='{href}'/>");
            std::fs::write(&path, svg("width='20' height='20'", &image)).unwrap();
            let image = load_image(&path).unwrap().image.to_rgba8();
            assert!(image.pixels().all(|p| p.0[3] == 0), "{href}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hostile_files_do_no_harm() {
        let start = Instant::now();
        let damaged = ["<svg", "<svg xmlns='http://www.w3.org/2000/svg'><g></svg>", "< svg >"];
        for text in damaged {
            assert!(load_text("svg-damaged", text).is_err(), "{text}");
        }
        // Deep nesting; each group with a layer of its own.
        for group in ["<g>", "<g opacity='0.9'>"] {
            let deep = group.repeat(900) + "<rect width='5000' height='5000'/>" + &"</g>".repeat(900);
            let _ = load_text("svg-deep", &svg("width='5000' height='5000'", &deep));
            let deep = group.repeat(200_000) + &"</g>".repeat(200_000);
            let _ = load_text("svg-deeper", &svg("width='50' height='50'", &deep));
        }
        // Copies of copies.
        let mut uses = String::from("<g id='a0'><rect width='1' height='1'/></g>");
        for i in 1..12 {
            uses += &format!("<g id='a{i}'>{}</g>", format!("<use xlink:href='#a{}'/>", i - 1).repeat(10));
        }
        let _ = load_text("svg-copies", &svg("width='50' height='50'", &uses));
        // A pattern with a gigantic tile, an itself-containing one, a gigantic drawing.
        let pattern = "<pattern id='p' width='900000' height='900000' patternUnits='userSpaceOnUse'>\
                       <rect width='9' height='9' fill='url(#p)'/></pattern><rect width='50' height='50' fill='url(#p)'/>";
        let _ = load_text("svg-pattern", &svg("width='50' height='50'", pattern));
        let _ =
            load_text("svg-gigantic", &svg("width='1e30' height='1e-30'", "<rect width='9' height='9'/>"));
        let blur = "<filter id='f'><feGaussianBlur stdDeviation='900000'/></filter>\
                    <rect width='50' height='50' filter='url(#f)'/>";
        let _ = load_text("svg-blur", &svg("width='50' height='50'", blur));
        assert!(start.elapsed() < Duration::from_secs(60), "{:?}", start.elapsed());
    }

    #[test]
    fn work_that_fails_is_given_up() {
        assert_eq!(in_time(|| 5), Some(5));
        assert_eq!(in_time(|| -> i32 { panic!("on purpose") }), None);
    }
}
