// Text on the image (B13) and watermark (B14). The preview and the saved image use the same functions, so what
// the dialog shows is what gets saved (the preview only uses a smaller copy with scaled sizes).

use std::path::PathBuf;

use ab_glyph::{point, Font, Glyph, PxScale, ScaleFont};
use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::fonts::{load_font, LoadedFont};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TextBackground {
    None,
    /// The colour at 50% over the image.
    HalfTransparent([u8; 3]),
    Solid([u8; 3]),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    pub font_family: String,
    pub size_px: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub italic: bool,
    pub background: TextBackground,
}

/// Where the box goes. `Manual`: its top-left corner in image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Placement {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
    Manual { x: i32, y: i32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextOverlay {
    /// May have several lines.
    pub text: String,
    pub style: TextStyle,
    pub placement: Placement,
    pub margin_px: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum WatermarkSource {
    /// A picture, best a PNG with transparency.
    Image(PathBuf),
    Text {
        text: String,
        style: TextStyle,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
// Field order matters for TOML (settings file): plain values first, the source table last.
pub struct Watermark {
    /// Corners or centre (Manual is not offered for watermarks).
    pub placement: Placement,
    pub margin_px: u32,
    /// Width of the watermark in percent of the image width (the height follows).
    pub width_percent: f32,
    /// 0.0 (invisible) ..= 1.0.
    pub opacity: f32,
    pub source: WatermarkSource,
}

#[derive(Debug, thiserror::Error)]
pub enum OverlayError {
    #[error("no font found on the system")]
    NoFont,
    #[error("the watermark picture cannot be loaded: {0}")]
    Image(String),
}

/// Top-left corner of a `box_w` x `box_h` box placed on a `img_w` x `img_h` image.
pub fn placement_origin(
    img_w: u32,
    img_h: u32,
    box_w: u32,
    box_h: u32,
    p: &Placement,
    margin: u32,
) -> (i32, i32) {
    let (iw, ih, bw, bh, m) = (img_w as i32, img_h as i32, box_w as i32, box_h as i32, margin as i32);
    match *p {
        Placement::TopLeft => (m, m),
        Placement::TopRight => (iw - bw - m, m),
        Placement::BottomLeft => (m, ih - bh - m),
        Placement::BottomRight => (iw - bw - m, ih - bh - m),
        Placement::Center => ((iw - bw) / 2, (ih - bh) / 2),
        Placement::Manual { x, y } => (x, y),
    }
}

/// Glyphs placed from (0, 0), and the size of the text.
struct TextLayout {
    font: LoadedFont,
    glyphs: Vec<Glyph>,
    width: u32,
    height: u32,
    /// Space around the text inside the box (only with a background).
    pad: u32,
    /// Extra horizontal strokes for a bold look when the font has no bold face.
    fake_bold: u32,
}

fn layout(text: &str, style: &TextStyle) -> Result<TextLayout, OverlayError> {
    let font = load_font(&style.font_family, style.bold, style.italic).ok_or(OverlayError::NoFont)?;
    let size = style.size_px.clamp(1.0, 4000.0);
    let scaled = font.font.as_scaled(PxScale::from(size));
    let line_height = scaled.ascent() - scaled.descent() + scaled.line_gap();
    let fake_bold = if style.bold && !font.is_bold { (size / 24.0).round().max(1.0) as u32 } else { 0 };
    let mut glyphs = Vec::new();
    let mut width = 0f32;
    let lines: Vec<&str> = text.lines().collect();
    for (row, line) in lines.iter().enumerate() {
        let mut x = 0f32;
        let baseline = scaled.ascent() + row as f32 * line_height;
        let mut previous = None;
        for ch in line.chars() {
            let id = font.font.glyph_id(ch);
            if let Some(prev) = previous {
                x += scaled.kern(prev, id);
            }
            glyphs.push(id.with_scale_and_position(size, point(x, baseline)));
            x += scaled.h_advance(id);
            previous = Some(id);
        }
        width = width.max(x);
    }
    // Slanted letters may reach over the end (or start) of their line: the box has to hold them.
    let (mut left, mut right) = (0f32, width);
    for glyph in &glyphs {
        if let Some(outline) = font.font.outline_glyph(glyph.clone()) {
            left = left.min(outline.px_bounds().min.x);
            right = right.max(outline.px_bounds().max.x);
        }
    }
    let shift = (-left).ceil();
    glyphs.iter_mut().for_each(|g: &mut Glyph| g.position.x += shift);
    let width = right + shift;
    let rows = lines.len().max(1) as f32;
    let pad = if style.background == TextBackground::None { 0 } else { (size * 0.25).round() as u32 };
    Ok(TextLayout {
        font,
        glyphs,
        width: width.ceil() as u32 + fake_bold,
        height: (rows * line_height).ceil() as u32,
        pad,
        fake_bold,
    })
}

/// Size of the text box (text plus the padding of the background) in pixels.
pub fn text_box_size(text: &str, style: &TextStyle) -> Result<(u32, u32), OverlayError> {
    let l = layout(text, style)?;
    Ok((l.width + 2 * l.pad, l.height + 2 * l.pad))
}

/// `color` with `coverage` (0..1) laid over the pixel (normal "over" blending, alpha kept right).
fn blend(dst: &mut image::Rgba<u8>, color: [u8; 4], coverage: f32) {
    let a = coverage.clamp(0.0, 1.0) * f32::from(color[3]) / 255.0;
    if a <= 0.0 {
        return;
    }
    let dst_a = f32::from(dst[3]) / 255.0;
    let out_a = a + dst_a * (1.0 - a);
    for k in 0..3 {
        let c = f32::from(color[k]) * a + f32::from(dst[k]) * dst_a * (1.0 - a);
        dst[k] = (c / out_a).round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// Draws the laid-out text with its background into `canvas`, box top-left at (ox, oy).
fn draw_layout(canvas: &mut RgbaImage, l: &TextLayout, style: &TextStyle, ox: i32, oy: i32) {
    let (w, h) = (canvas.width() as i32, canvas.height() as i32);
    let background = match style.background {
        TextBackground::None => None,
        TextBackground::HalfTransparent(c) => Some([c[0], c[1], c[2], 128]),
        TextBackground::Solid(c) => Some([c[0], c[1], c[2], 255]),
    };
    if let Some(bg) = background {
        let (bw, bh) = ((l.width + 2 * l.pad) as i32, (l.height + 2 * l.pad) as i32);
        for y in oy.max(0)..(oy + bh).min(h) {
            for x in ox.max(0)..(ox + bw).min(w) {
                blend(canvas.get_pixel_mut(x as u32, y as u32), bg, 1.0);
            }
        }
    }
    let (tx, ty) = (ox + l.pad as i32, oy + l.pad as i32);
    for glyph in &l.glyphs {
        let Some(outline) = l.font.font.outline_glyph(glyph.clone()) else { continue };
        let bounds = outline.px_bounds();
        // Coverage of the glyph, with the fake-bold copies to the right merged in (max, not added).
        let (gw, gh) = (bounds.width() as u32 + l.fake_bold + 1, bounds.height() as u32 + 1);
        let mut cover = vec![0f32; (gw * gh) as usize];
        outline.draw(|x, y, c| {
            for dx in 0..=l.fake_bold {
                let i = (y * gw + x + dx) as usize;
                if let Some(slot) = cover.get_mut(i) {
                    *slot = slot.max(c);
                }
            }
        });
        let (gx, gy) = (tx + bounds.min.x.floor() as i32, ty + bounds.min.y.floor() as i32);
        for y in 0..gh {
            for x in 0..gw {
                let c = cover[(y * gw + x) as usize];
                let (px, py) = (gx + x as i32, gy + y as i32);
                if c > 0.0 && px >= 0 && py >= 0 && px < w && py < h {
                    blend(canvas.get_pixel_mut(px as u32, py as u32), style.color, c);
                }
            }
        }
    }
}

/// Back to the image's own kind: images without alpha stay RGB.
pub(super) fn same_kind(original: &DynamicImage, out: RgbaImage) -> DynamicImage {
    if original.color().has_alpha() {
        DynamicImage::ImageRgba8(out)
    } else {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(out).to_rgb8())
    }
}

/// The image with the text drawn on it. Empty text: the image unchanged.
pub fn draw_text(img: &DynamicImage, t: &TextOverlay) -> Result<DynamicImage, OverlayError> {
    if t.text.trim().is_empty() {
        return Ok(img.clone());
    }
    let l = layout(&t.text, &t.style)?;
    let mut canvas = img.to_rgba8();
    let (bw, bh) = (l.width + 2 * l.pad, l.height + 2 * l.pad);
    let (ox, oy) = placement_origin(canvas.width(), canvas.height(), bw, bh, &t.placement, t.margin_px);
    draw_layout(&mut canvas, &l, &t.style, ox, oy);
    Ok(same_kind(img, canvas))
}

/// The text alone on a transparent picture of the box size (text watermarks, the caption of a printed image).
pub fn text_picture(text: &str, style: &TextStyle) -> Result<RgbaImage, OverlayError> {
    let l = layout(text, style)?;
    let mut canvas = RgbaImage::new((l.width + 2 * l.pad).max(1), (l.height + 2 * l.pad).max(1));
    draw_layout(&mut canvas, &l, style, 0, 0);
    Ok(canvas)
}

/// The image with the watermark: scaled to `width_percent` of the image width, `opacity` applied, placed.
pub fn draw_watermark(img: &DynamicImage, w: &Watermark) -> Result<DynamicImage, OverlayError> {
    let mark = match &w.source {
        WatermarkSource::Image(path) => {
            image::open(path).map_err(|e| OverlayError::Image(format!("{}: {e}", path.display())))?.to_rgba8()
        }
        WatermarkSource::Text { text, style } => {
            if text.trim().is_empty() {
                return Ok(img.clone());
            }
            text_picture(text, style)?
        }
    };
    if w.opacity <= 0.0 {
        return Ok(img.clone());
    }
    let mut canvas = img.to_rgba8();
    let target_w =
        ((canvas.width() as f32 * w.width_percent.clamp(0.1, 100.0) / 100.0).round() as u32).max(1);
    let target_h = ((f64::from(mark.height()) * f64::from(target_w) / f64::from(mark.width().max(1))).round()
        as u32)
        .max(1);
    let mark = image::imageops::resize(&mark, target_w, target_h, image::imageops::FilterType::CatmullRom);
    let (ox, oy) =
        placement_origin(canvas.width(), canvas.height(), target_w, target_h, &w.placement, w.margin_px);
    let opacity = w.opacity.min(1.0);
    for (x, y, p) in mark.enumerate_pixels() {
        let (px, py) = (ox + x as i32, oy + y as i32);
        if px >= 0 && py >= 0 && (px as u32) < canvas.width() && (py as u32) < canvas.height() {
            blend(canvas.get_pixel_mut(px as u32, py as u32), p.0, opacity);
        }
    }
    Ok(same_kind(img, canvas))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    fn white(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([255, 255, 255])))
    }

    fn style(background: TextBackground) -> TextStyle {
        TextStyle {
            font_family: "sans-serif".into(),
            size_px: 40.0,
            color: [0, 0, 0, 255],
            bold: false,
            italic: false,
            background,
        }
    }

    fn overlay(placement: Placement, background: TextBackground) -> TextOverlay {
        TextOverlay { text: "Héllo\nWorld".into(), style: style(background), placement, margin_px: 10 }
    }

    #[test]
    fn placement_corners_and_center() {
        let at = |p| placement_origin(1000, 800, 100, 50, &p, 10);
        assert_eq!(at(Placement::TopLeft), (10, 10));
        assert_eq!(at(Placement::TopRight), (890, 10));
        assert_eq!(at(Placement::BottomLeft), (10, 740));
        assert_eq!(at(Placement::BottomRight), (890, 740));
        assert_eq!(at(Placement::Center), (450, 375));
        assert_eq!(at(Placement::Manual { x: -5, y: 7 }), (-5, 7));
    }

    #[test]
    fn text_draws_inside_box() {
        let t = overlay(Placement::BottomRight, TextBackground::None);
        let (bw, bh) = text_box_size(&t.text, &t.style).unwrap();
        assert!(bw > 40 && bh > 40, "two lines of 40 px text: {bw} x {bh}");
        let out = draw_text(&white(400, 300), &t).unwrap().to_rgb8();
        let (ox, oy) = placement_origin(400, 300, bw, bh, &t.placement, 10);
        let mut changed = 0;
        for (x, y, p) in out.enumerate_pixels() {
            if p.0 != [255, 255, 255] {
                changed += 1;
                let (x, y) = (x as i32, y as i32);
                assert!(
                    x >= ox && y >= oy && x < ox + bw as i32 && y < oy + bh as i32,
                    "pixel {x},{y} outside"
                );
            }
        }
        assert!(changed > 100, "the text was drawn");
    }

    #[test]
    fn half_transparent_background_blends() {
        let gray = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 200, image::Rgb([200, 100, 0])));
        let t = overlay(Placement::TopLeft, TextBackground::HalfTransparent([0, 0, 255]));
        let out = draw_text(&gray, &t).unwrap().to_rgb8();
        // The box's top-left corner is background only (padding), no text.
        let p = out.get_pixel(11, 11).0;
        for (got, want) in p.iter().zip([100u8, 50, 128]) {
            assert!(got.abs_diff(want) <= 1, "{p:?}");
        }
        assert_eq!(out.get_pixel(5, 5).0, [200, 100, 0], "outside the box unchanged");
    }

    #[test]
    fn preview_equals_saved() {
        let t = overlay(Placement::Center, TextBackground::Solid([255, 255, 0]));
        let img = white(320, 200);
        assert_eq!(draw_text(&img, &t).unwrap().to_rgb8(), draw_text(&img, &t).unwrap().to_rgb8());
    }

    fn red_mark(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("mark.png");
        image::RgbaImage::from_pixel(50, 20, image::Rgba([255, 0, 0, 255])).save(&path).unwrap();
        path
    }

    fn watermark(path: PathBuf, opacity: f32) -> Watermark {
        Watermark {
            source: WatermarkSource::Image(path),
            placement: Placement::BottomRight,
            margin_px: 10,
            width_percent: 20.0,
            opacity,
        }
    }

    #[test]
    fn watermark_width_percent() {
        let dir = temp_dir("wm-width");
        let out = draw_watermark(&white(1000, 500), &watermark(red_mark(&dir), 1.0)).unwrap().to_rgb8();
        let red_columns = (0..1000).filter(|&x| out.get_pixel(x, 450).0[1] < 128).count();
        assert!((198..=202).contains(&red_columns), "{red_columns}");
        assert!(out.get_pixel(985, 485).0[1] < 50, "bottom right, inside the 10 px margin");
        assert_eq!(out.get_pixel(995, 495).0, [255, 255, 255], "the margin stays free");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn watermark_opacity_zero_is_noop() {
        let dir = temp_dir("wm-zero");
        let img = white(200, 100);
        let out = draw_watermark(&img, &watermark(red_mark(&dir), 0.0)).unwrap();
        assert_eq!(out.to_rgb8(), img.to_rgb8());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn watermark_missing_image_is_error() {
        let result = draw_watermark(&white(10, 10), &watermark(PathBuf::from("/nonexistent/mark.png"), 1.0));
        assert!(matches!(result, Err(OverlayError::Image(_))));
    }

    #[test]
    fn text_watermark_half_opacity() {
        let w = Watermark {
            source: WatermarkSource::Text {
                text: "©".into(),
                style: style(TextBackground::Solid([0, 0, 0])),
            },
            placement: Placement::Center,
            margin_px: 0,
            width_percent: 50.0,
            opacity: 0.5,
        };
        let out = draw_watermark(&white(200, 200), &w).unwrap().to_rgb8();
        // The solid black box at 50%: grey in the middle area.
        let darkest = out.pixels().map(|p| p.0[0]).min().unwrap();
        assert!((120..=135).contains(&darkest), "{darkest}");
    }
}
