// The steps of a batch run that change the picture (round 3, task 38). Every step is there once, switched on or off, in
// an order the user can change; what is not changed runs in the order of `StepKind::ALL`, which holds the order of the
// first versions (rotate, resize, improve, watermark). Fixing the orientation always comes first, the format last.

use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use super::ops::{BatchError, BatchOps, BatchOptions, Turn};
use crate::edit::tone::{auto_contrast, auto_levels, samples};
use crate::edit::{
    apply, denoise, draw_watermark, flatten_alpha, Adjustments, EditOp, Effect, EffectKind, Filter, Tone,
};
use crate::image_io::{LoadError, MAX_PIXELS};
use crate::view::Selection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StepKind {
    Turn,
    /// Cuts off an edge in one colour.
    Trim,
    Crop,
    Resize,
    Denoise,
    Enhance,
    AutoTone,
    Adjust,
    Filter,
    Blur,
    Sharpen,
    /// Transparent places get a colour.
    Background,
    Canvas,
    Frame,
    Watermark,
}

impl StepKind {
    /// Every step, in the usual order.
    pub const ALL: [StepKind; 15] = [
        StepKind::Turn,
        StepKind::Trim,
        StepKind::Crop,
        StepKind::Resize,
        StepKind::Denoise,
        StepKind::Enhance,
        StepKind::AutoTone,
        StepKind::Adjust,
        StepKind::Filter,
        StepKind::Blur,
        StepKind::Sharpen,
        StepKind::Background,
        StepKind::Canvas,
        StepKind::Frame,
        StepKind::Watermark,
    ];
}

/// Every step once: a step missing in `saved` (settings of an earlier version) comes after its usual neighbour.
pub fn full_order(saved: &[StepKind]) -> Vec<StepKind> {
    let mut order: Vec<StepKind> = Vec::with_capacity(StepKind::ALL.len());
    for kind in saved {
        if !order.contains(kind) {
            order.push(*kind);
        }
    }
    for (i, kind) in StepKind::ALL.iter().enumerate() {
        if !order.contains(kind) {
            let before = i.checked_sub(1).and_then(|i| order.iter().position(|k| *k == StepKind::ALL[i]));
            order.insert(before.map_or(0, |at| at + 1), *kind);
        }
    }
    order
}

/// Which part stays when something is cut off, and where the picture stands on a larger canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    /// Where the smaller side begins in the larger one.
    fn offset(self, room_x: u32, room_y: u32) -> (u32, u32) {
        let x = match self {
            Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => 0,
            Anchor::Top | Anchor::Center | Anchor::Bottom => room_x / 2,
            _ => room_x,
        };
        let y = match self {
            Anchor::TopLeft | Anchor::Top | Anchor::TopRight => 0,
            Anchor::Left | Anchor::Center | Anchor::Right => room_y / 2,
            _ => room_y,
        };
        (x, y)
    }
}

/// A shape, given as proportions or in pixels: what crop leaves and canvas makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shape {
    /// `ratio_w` : `ratio_h`, else `width` x `height` pixels.
    pub by_ratio: bool,
    pub ratio_w: u32,
    pub ratio_h: u32,
    /// 0 = as the picture.
    pub width: u32,
    pub height: u32,
    /// Lying for a landscape picture, standing for a portrait one.
    pub turn_with_image: bool,
    pub anchor: Anchor,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            by_ratio: true,
            ratio_w: 3,
            ratio_h: 2,
            width: 1000,
            height: 1000,
            turn_with_image: true,
            anchor: Anchor::Center,
        }
    }
}

impl Shape {
    fn sides(&self, w: u32, h: u32) -> (u32, u32) {
        let (a, b) = if self.by_ratio { (self.ratio_w, self.ratio_h) } else { (self.width, self.height) };
        let other_way = (w > h && b > a) || (h > w && a > b);
        // With a free side (0) there is no lying or standing.
        if self.turn_with_image && other_way && a > 0 && b > 0 {
            (b, a)
        } else {
            (a, b)
        }
    }

    /// The largest part of a `w` x `h` picture in this shape.
    pub fn inside(&self, w: u32, h: u32) -> (u32, u32) {
        let (a, b) = self.sides(w, h);
        if !self.by_ratio {
            let side = |wanted: u32, has: u32| if wanted == 0 { has } else { wanted.min(has) };
            return (side(a, w), side(b, h));
        }
        match self.follow(w, h, a, b) {
            Some((width, _)) if width <= w => (width, h),
            Some((_, height)) => (w, height.min(h)),
            None => (w, h),
        }
    }

    /// The smallest canvas in this shape that holds a `w` x `h` picture (nothing is cut off).
    pub fn around(&self, w: u32, h: u32) -> (u32, u32) {
        let (a, b) = self.sides(w, h);
        if !self.by_ratio {
            return (a.max(w), b.max(h));
        }
        match self.follow(w, h, a, b) {
            Some((width, _)) if width >= w => (width, h),
            Some((_, height)) => (w, height.max(h)),
            None => (w, h),
        }
    }

    /// The width that belongs to the height `h`, and the height that belongs to the width `w`.
    fn follow(&self, w: u32, h: u32, a: u32, b: u32) -> Option<(u32, u32)> {
        let side = |of: u32, up: u32, down: u32| {
            ((f64::from(of) * f64::from(up) / f64::from(down)).round() as u32).max(1)
        };
        (a > 0 && b > 0).then(|| (side(h, a, b), side(w, b, a)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AutoTone {
    /// Darkest to black, lightest to white; the colours stay.
    #[default]
    Contrast,
    /// The same for every channel: takes a colour cast away.
    Levels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Look {
    #[default]
    Gray,
    Sepia,
    Negative,
}

/// The steps that came with task 38: switches and values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoreOps {
    pub do_trim: bool,
    /// How far a colour may be from the edge's colour, in percent.
    pub trim_tolerance: u8,
    pub do_crop: bool,
    pub do_denoise: bool,
    /// Percent.
    pub denoise: u8,
    pub do_auto_tone: bool,
    pub auto_tone: AutoTone,
    pub do_adjust: bool,
    pub do_filter: bool,
    pub filter: Look,
    pub do_blur: bool,
    /// Radius in pixels.
    pub blur: u32,
    pub do_sharpen: bool,
    /// Percent.
    pub sharpen: u32,
    pub do_background: bool,
    pub background: [u8; 3],
    pub do_canvas: bool,
    pub canvas_transparent: bool,
    pub canvas_color: [u8; 3],
    pub do_frame: bool,
    pub frame: u32,
    /// `frame` is in percent of the longer side, not in pixels.
    pub frame_percent: bool,
    pub frame_color: [u8; 3],
    pub crop: Shape,
    pub canvas: Shape,
    pub adjust: Adjustments,
}

impl Default for MoreOps {
    fn default() -> Self {
        MoreOps {
            do_trim: false,
            trim_tolerance: 10,
            do_crop: false,
            do_denoise: false,
            denoise: 80,
            do_auto_tone: false,
            auto_tone: AutoTone::Contrast,
            do_adjust: false,
            do_filter: false,
            filter: Look::Gray,
            do_blur: false,
            blur: 5,
            do_sharpen: false,
            sharpen: 30,
            do_background: false,
            background: [255, 255, 255],
            do_canvas: false,
            canvas_transparent: false,
            canvas_color: [255, 255, 255],
            do_frame: false,
            frame: 20,
            frame_percent: false,
            frame_color: [255, 255, 255],
            crop: Shape::default(),
            canvas: Shape { ratio_w: 1, ratio_h: 1, ..Shape::default() },
            adjust: Adjustments::default(),
        }
    }
}

impl MoreOps {
    fn frame_width(&self, w: u32, h: u32) -> u32 {
        if self.frame_percent {
            ((f64::from(w.max(h)) * f64::from(self.frame.min(100)) / 100.0).round() as u32).max(1)
        } else {
            self.frame
        }
    }
}

impl BatchOps {
    /// The steps that are switched on, in their order.
    pub fn steps(&self) -> Vec<StepKind> {
        full_order(&self.order).into_iter().filter(|kind| self.is_on(*kind)).collect()
    }

    pub fn is_on(&self, kind: StepKind) -> bool {
        let more = &self.more;
        match kind {
            StepKind::Turn => self.turn != Turn::None,
            StepKind::Trim => more.do_trim,
            StepKind::Crop => more.do_crop,
            StepKind::Resize => self.do_resize,
            StepKind::Denoise => more.do_denoise,
            StepKind::Enhance => self.do_enhance,
            StepKind::AutoTone => more.do_auto_tone,
            StepKind::Adjust => more.do_adjust,
            StepKind::Filter => more.do_filter,
            StepKind::Blur => more.do_blur,
            StepKind::Sharpen => more.do_sharpen,
            StepKind::Background => more.do_background,
            StepKind::Canvas => more.do_canvas,
            StepKind::Frame => more.do_frame,
            StepKind::Watermark => self.do_watermark,
        }
    }

    /// The size of a `w` x `h` picture after this step. Trimming depends on the picture: it is left out here.
    fn step_size(&self, kind: StepKind, w: u32, h: u32) -> (u32, u32) {
        let more = &self.more;
        match kind {
            StepKind::Turn if matches!(self.turn, Turn::Right | Turn::Left) => (h, w),
            // Unknown.
            _ if w == 0 || h == 0 => (w, h),
            StepKind::Crop => more.crop.inside(w, h),
            StepKind::Resize => self.resize.target(w, h),
            StepKind::Canvas => more.canvas.around(w, h),
            StepKind::Frame => {
                let edge = more.frame_width(w, h).saturating_mul(2);
                (w.saturating_add(edge), h.saturating_add(edge))
            }
            _ => (w, h),
        }
    }

    /// The size after all steps (`w` x `h`: as the image is seen); used for the names.
    pub fn size_after(&self, w: u32, h: u32) -> (u32, u32) {
        self.steps().into_iter().fold((w, h), |(w, h), kind| self.step_size(kind, w, h))
    }

    /// False: no step but turning can change a picture of this size, so there is no reason to open it.
    pub(super) fn may_change(&self, w: u32, h: u32) -> Result<bool, BatchError> {
        let (mut size, mut may) = ((w, h), false);
        for kind in self.steps() {
            let new = self.step_size(kind, size.0, size.1);
            may |= match kind {
                StepKind::Turn => false,
                StepKind::Crop | StepKind::Resize | StepKind::Canvas | StepKind::Frame => new != size,
                StepKind::Adjust => !self.more.adjust.is_identity(),
                // From here on the size is only known when the picture is open.
                StepKind::Trim => return Ok(true),
                _ => true,
            };
            size = checked(new)?;
        }
        Ok(may)
    }
}

fn checked(size: (u32, u32)) -> Result<(u32, u32), BatchError> {
    if u64::from(size.0) * u64::from(size.1) > MAX_PIXELS {
        return Err(LoadError::TooLarge { width: size.0, height: size.1 }.into());
    }
    Ok(size)
}

/// All steps on a picture; true if one of them, besides turning, changed it.
pub(super) fn run_steps(
    mut img: DynamicImage,
    opts: &BatchOptions,
) -> Result<(DynamicImage, bool), BatchError> {
    let mut changed = false;
    for kind in opts.ops.steps() {
        if let Some(new) = run_step(kind, &img, opts)? {
            img = new;
            changed |= kind != StepKind::Turn;
        }
    }
    Ok((img, changed))
}

/// None: there was nothing to do.
fn run_step(
    kind: StepKind,
    img: &DynamicImage,
    opts: &BatchOptions,
) -> Result<Option<DynamicImage>, BatchError> {
    let (ops, more) = (&opts.ops, &opts.ops.more);
    let old = (img.width(), img.height());
    let size = checked(ops.step_size(kind, old.0, old.1))?;
    let edit = |op: EditOp| Some(apply(img, &op));
    let effect = |kind, strength: u32| {
        edit(EditOp::Effect(Effect {
            kind,
            strength: strength as f32,
            edge: 0.0,
            area: None,
            shape: Default::default(),
        }))
    };
    Ok(match kind {
        StepKind::Turn => ops.turn.op().and_then(edit),
        StepKind::Trim => trimmed(img, more.trim_tolerance),
        StepKind::Crop if size != old => {
            let (x, y) = more.crop.anchor.offset(old.0 - size.0, old.1 - size.1);
            edit(EditOp::Crop(Selection { x, y, w: size.0, h: size.1 }))
        }
        StepKind::Resize if size != old => edit(EditOp::Resize { w: size.0, h: size.1 }),
        StepKind::Denoise => denoise(img, f32::from(more.denoise.min(100)) / 100.0),
        StepKind::Enhance => edit(EditOp::Enhance(ops.enhance)),
        StepKind::AutoTone => {
            let samples = samples(img);
            let levels = match more.auto_tone {
                AutoTone::Contrast => auto_contrast(&samples),
                AutoTone::Levels => auto_levels(&samples),
            };
            let tone = Tone { levels, ..Tone::default() };
            (!tone.is_identity()).then(|| EditOp::Tone(Box::new(tone))).and_then(edit)
        }
        StepKind::Adjust if !more.adjust.is_identity() => {
            edit(EditOp::Tone(Box::new(Tone { adjust: more.adjust, ..Tone::default() })))
        }
        StepKind::Filter => edit(EditOp::Filter(match more.filter {
            Look::Gray => Filter::Grayscale,
            Look::Sepia => Filter::Sepia,
            Look::Negative => Filter::Invert,
        })),
        StepKind::Blur if more.blur > 0 => effect(EffectKind::Blur, more.blur.min(100)),
        StepKind::Sharpen if more.sharpen > 0 => effect(EffectKind::Sharpen, more.sharpen.min(200)),
        StepKind::Background if img.color().has_alpha() => Some(flatten_alpha(img, more.background)),
        StepKind::Canvas if size != old => {
            let [r, g, b] = more.canvas_color;
            let color = if more.canvas_transparent { [0; 4] } else { [r, g, b, 255] };
            Some(on_canvas(img, size, more.canvas.anchor, color))
        }
        StepKind::Frame if size != old => {
            let [r, g, b] = more.frame_color;
            Some(on_canvas(img, size, Anchor::Center, [r, g, b, 255]))
        }
        StepKind::Watermark => {
            let mark = opts.watermark.as_ref().ok_or(BatchError::NoWatermark)?;
            Some(draw_watermark(img, mark).map_err(BatchError::Watermark)?)
        }
        _ => None,
    })
}

/// The picture as it is on a larger one in one colour.
fn on_canvas(img: &DynamicImage, size: (u32, u32), anchor: Anchor, color: [u8; 4]) -> DynamicImage {
    let (x, y) = anchor.offset(size.0 - img.width(), size.1 - img.height());
    let (x, y) = (i64::from(x), i64::from(y));
    if img.color().has_alpha() || color[3] < 255 {
        let mut out = RgbaImage::from_pixel(size.0, size.1, Rgba(color));
        image::imageops::replace(&mut out, &img.to_rgba8(), x, y);
        DynamicImage::ImageRgba8(out)
    } else {
        let mut out = RgbImage::from_pixel(size.0, size.1, Rgb([color[0], color[1], color[2]]));
        image::imageops::replace(&mut out, &img.to_rgb8(), x, y);
        DynamicImage::ImageRgb8(out)
    }
}

/// Without the rows and columns at the edge that are all in the colour of their corner. None: there are none, or the
/// whole picture is one colour.
fn trimmed(img: &DynamicImage, tolerance: u8) -> Option<DynamicImage> {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let most = (u32::from(tolerance.min(100)) * 255 / 100) as u8;
    let like = |a: Rgba<u8>, b: Rgba<u8>| {
        (a.0[3] == 0 && b.0[3] == 0) || (0..4).all(|k| a.0[k].abs_diff(b.0[k]) <= most)
    };
    let row = |y: u32, colour| (0..w).all(|x| like(*rgba.get_pixel(x, y), colour));
    let (first, last) = (*rgba.get_pixel(0, 0), *rgba.get_pixel(w - 1, h - 1));
    let top = (0..h).find(|y| !row(*y, first))?;
    let bottom = (top..h).rev().find(|y| !row(*y, last))?;
    let column = |x: u32, colour| (top..=bottom).all(|y| like(*rgba.get_pixel(x, y), colour));
    let (first, last) = (*rgba.get_pixel(0, top), *rgba.get_pixel(w - 1, bottom));
    let left = (0..w).find(|x| !column(*x, first))?;
    let right = (left..w).rev().find(|x| !column(*x, last))?;
    let part = Selection { x: left, y: top, w: right - left + 1, h: bottom - top + 1 };
    ((part.w, part.h) != (w, h)).then(|| apply(img, &EditOp::Crop(part)))
}

#[cfg(test)]
mod tests {
    use super::super::ops::{process_one, Made, OutFormat, ResizeSpec};
    use super::*;
    use crate::edit::{Placement, Watermark, WatermarkSource};
    use crate::test_fixtures::{temp_dir, write_image};

    fn options(ops: BatchOps) -> BatchOptions {
        BatchOptions { ops, watermark: None, background: [255, 255, 255] }
    }

    fn more(more: MoreOps) -> BatchOps {
        BatchOps { more, ..BatchOps::default() }
    }

    fn run(img: &DynamicImage, ops: BatchOps) -> (DynamicImage, bool) {
        run_steps(img.clone(), &options(ops)).unwrap()
    }

    fn plain(w: u32, h: u32, colour: [u8; 3]) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(w, h, Rgb(colour)))
    }

    #[test]
    fn order_is_completed() {
        assert_eq!(full_order(&[]), StepKind::ALL);
        assert_eq!(full_order(&StepKind::ALL), StepKind::ALL);
        let mixed =
            full_order(&[StepKind::Watermark, StepKind::Resize, StepKind::Watermark, StepKind::Canvas]);
        assert_eq!(mixed.len(), StepKind::ALL.len());
        let at = |kind| mixed.iter().position(|k| *k == kind).unwrap();
        assert!(
            at(StepKind::Watermark) < at(StepKind::Resize) && at(StepKind::Resize) < at(StepKind::Canvas)
        );
        assert_eq!(at(StepKind::Frame), at(StepKind::Canvas) + 1);
    }

    #[test]
    fn settings_of_earlier_versions() {
        let old = "fix_orientation = true\nturn = \"right\"\ndo_resize = true\n[resize]\nwidth = 800\n";
        let ops: BatchOps = toml::from_str(old).unwrap();
        assert_eq!(ops.steps(), [StepKind::Turn, StepKind::Resize]);
        assert_eq!(ops.more, MoreOps::default());
        let text = toml::to_string_pretty(&ops).unwrap();
        assert_eq!(toml::from_str::<BatchOps>(&text).unwrap(), ops);
    }

    #[test]
    fn shapes() {
        let ratio = |ratio_w, ratio_h| Shape { ratio_w, ratio_h, ..Shape::default() };
        assert_eq!(ratio(3, 2).inside(4000, 3000), (4000, 2667));
        assert_eq!(ratio(3, 2).inside(3000, 4000), (2667, 4000), "turned with the picture");
        assert_eq!(ratio(16, 9).inside(1000, 100), (178, 100));
        assert_eq!(ratio(3, 2).inside(600, 400), (600, 400));
        assert_eq!(ratio(1, 1).around(600, 400), (600, 600));
        assert_eq!(ratio(1, 1).around(400, 600), (600, 600));
        assert_eq!(ratio(0, 5).around(400, 600), (400, 600));
        let fixed = Shape { turn_with_image: false, ..ratio(3, 2) };
        assert_eq!(fixed.inside(3000, 4000), (3000, 2000));
        let pixels = |width, height| Shape { by_ratio: false, width, height, ..Shape::default() };
        assert_eq!(pixels(300, 200).inside(1000, 100), (300, 100));
        assert_eq!(pixels(300, 200).inside(100, 1000), (100, 300));
        assert_eq!(pixels(0, 200).inside(100, 1000), (100, 200));
        assert_eq!(pixels(300, 200).around(1000, 100), (1000, 200), "the canvas cuts nothing off");
    }

    #[test]
    fn size_follows_the_order() {
        let resize = ResizeSpec { width: 100, height: 100, ..ResizeSpec::default() };
        let mut ops =
            BatchOps { do_resize: true, resize, ..more(MoreOps { do_frame: true, ..MoreOps::default() }) };
        assert_eq!(ops.size_after(400, 200), (140, 90));
        ops.order = vec![StepKind::Frame, StepKind::Resize];
        // 440 x 240, then into 100 x 100.
        assert_eq!(ops.size_after(400, 200), (100, 55));
        let (img, changed) = run(&plain(400, 200, [9; 3]), ops);
        assert_eq!((img.width(), img.height(), changed), (100, 55, true));
        assert_eq!(BatchOps { turn: Turn::Left, ..BatchOps::default() }.size_after(0, 0), (0, 0));
    }

    #[test]
    fn crop_and_canvas_keep_the_wanted_part() {
        let two =
            DynamicImage::ImageRgb8(RgbImage::from_fn(
                40,
                20,
                |x, _| Rgb([if x < 20 { 200 } else { 10 }; 3]),
            ));
        let crop = |anchor| {
            let crop = Shape { ratio_w: 1, ratio_h: 1, anchor, ..Shape::default() };
            run(&two, more(MoreOps { do_crop: true, crop, ..MoreOps::default() })).0.to_rgb8()
        };
        assert_eq!(crop(Anchor::Left), RgbImage::from_pixel(20, 20, Rgb([200; 3])));
        assert_eq!(crop(Anchor::Right), RgbImage::from_pixel(20, 20, Rgb([10; 3])));
        let canvas = |canvas_transparent| MoreOps {
            do_canvas: true,
            canvas_transparent,
            canvas_color: [1, 2, 3],
            canvas: Shape { ratio_w: 1, ratio_h: 1, anchor: Anchor::Bottom, ..Shape::default() },
            ..MoreOps::default()
        };
        let out = run(&two, more(canvas(false))).0;
        assert_eq!((out.width(), out.height(), out.color().has_alpha()), (40, 40, false));
        let rgb = out.to_rgb8();
        assert_eq!((rgb.get_pixel(0, 19).0, rgb.get_pixel(0, 20).0), ([1, 2, 3], [200; 3]));
        assert_eq!(run(&two, more(canvas(true))).0.to_rgba8().get_pixel(5, 5).0, [0; 4]);
    }

    #[test]
    fn trimming() {
        let mut img = RgbImage::from_pixel(60, 50, Rgb([250, 250, 250]));
        for (x, y, p) in img.enumerate_pixels_mut() {
            if (10..40).contains(&x) && (5..45).contains(&y) {
                *p = Rgb([x as u8, y as u8, 90]);
            } else if (x + y) % 3 == 0 {
                // Not quite even, as in a JPEG file.
                *p = Rgb([243, 246, 249]);
            }
        }
        let trim = |tolerance| MoreOps { do_trim: true, trim_tolerance: tolerance, ..MoreOps::default() };
        let img = DynamicImage::ImageRgb8(img);
        let (out, changed) = run(&img, more(trim(10)));
        assert_eq!((out.width(), out.height(), changed), (30, 40, true));
        assert_eq!(run(&img, more(trim(0))).0, img, "an uneven edge needs some tolerance");
        let one = plain(20, 20, [7; 3]);
        assert_eq!(run(&one, more(trim(10))), (one, false));
    }

    #[test]
    fn colours() {
        let grey = DynamicImage::ImageRgb8(RgbImage::from_fn(64, 8, |x, _| Rgb([80 + x as u8; 3])));
        let ends = |img: &DynamicImage| {
            let raw = img.to_rgb8().into_raw();
            (*raw.iter().min().unwrap(), *raw.iter().max().unwrap())
        };
        for auto_tone in [AutoTone::Contrast, AutoTone::Levels] {
            let ops = more(MoreOps { do_auto_tone: true, auto_tone, ..MoreOps::default() });
            assert_eq!(ends(&run(&grey, ops).0), (0, 255));
        }
        let adjust = Adjustments { brightness: 50, ..Adjustments::default() };
        let ops = more(MoreOps { do_adjust: true, adjust, ..MoreOps::default() });
        assert!(ends(&run(&grey, ops).0).0 > 150);
        assert!(!run(&grey, more(MoreOps { do_adjust: true, ..MoreOps::default() })).1);
        let red = plain(4, 4, [255, 0, 0]);
        let look = |filter| {
            let ops = more(MoreOps { do_filter: true, filter, ..MoreOps::default() });
            run(&red, ops).0.to_rgb8().get_pixel(0, 0).0
        };
        assert_eq!(look(Look::Negative), [0, 255, 255]);
        assert_eq!(look(Look::Gray), [76; 3]);
        let sepia = look(Look::Sepia);
        assert!(sepia[0] > sepia[2]);
    }

    #[test]
    fn background_only_where_it_is_transparent() {
        let ops = more(MoreOps { do_background: true, background: [0, 0, 200], ..MoreOps::default() });
        let clear = DynamicImage::ImageRgba8(RgbaImage::from_pixel(4, 4, Rgba([9, 9, 9, 0])));
        let (out, changed) = run(&clear, ops.clone());
        assert!(changed && !out.color().has_alpha());
        assert_eq!(out.to_rgb8().get_pixel(1, 1).0, [0, 0, 200]);
        assert!(!run(&plain(4, 4, [1; 3]), ops).1);
    }

    #[test]
    fn sharpen_blur_and_denoise() {
        let edge =
            DynamicImage::ImageRgb8(RgbImage::from_fn(
                40,
                40,
                |x, _| Rgb([if x < 20 { 60 } else { 180 }; 3]),
            ));
        let ops = more(MoreOps { do_sharpen: true, sharpen: 50, ..MoreOps::default() });
        assert!(run(&edge, ops).0.to_rgb8().get_pixel(19, 20).0[0] < 60);
        let ops = more(MoreOps { do_blur: true, blur: 4, ..MoreOps::default() });
        assert!(run(&edge, ops).0.to_rgb8().get_pixel(19, 20).0[0] > 80);
        let quiet = more(MoreOps { do_denoise: true, ..MoreOps::default() });
        assert!(!run(&edge, quiet.clone()).1, "no noise, nothing to do");
        let mut seed = 1u32;
        let noisy = DynamicImage::ImageRgb8(RgbImage::from_fn(80, 80, |_, _| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            Rgb([100 + ((seed >> 16) % 40) as u8; 3])
        }));
        let spread = |img: &DynamicImage| {
            let raw = img.to_rgb8().into_raw();
            raw.iter().map(|v| (f64::from(*v) - 119.5).powi(2)).sum::<f64>() / raw.len() as f64
        };
        let (out, changed) = run(&noisy, quiet);
        assert!(changed && spread(&out) < spread(&noisy) / 3.0);
    }

    #[test]
    fn a_step_without_effect_leaves_the_file_alone() {
        let dir = temp_dir("batch-steps-nothing");
        let src = dir.join("a.jpg");
        write_image(&src, 64, 48);
        let idle = MoreOps {
            do_crop: true,
            crop: Shape { ratio_w: 4, ratio_h: 3, ..Shape::default() },
            do_background: true,
            do_adjust: true,
            ..MoreOps::default()
        };
        let done = process_one(&src, &dir.join("out/a.jpg"), &options(more(idle.clone())), false).unwrap();
        assert_eq!(done.made, Made::Copied);
        // Together with turning: still without loss.
        let turn = BatchOps { turn: Turn::Right, ..more(idle) };
        let done = process_one(&src, &dir.join("out/b.jpg"), &options(turn), false).unwrap();
        assert_eq!(done.made, Made::Lossless);
        assert_eq!(image::image_dimensions(dir.join("out/b.jpg")).unwrap(), (48, 64));
    }

    #[test]
    fn too_large_results_are_refused() {
        let dir = temp_dir("batch-steps-large");
        let src = dir.join("a.png");
        write_image(&src, 20, 10);
        let canvas = Shape { by_ratio: false, width: 4_000_000, height: 4_000_000, ..Shape::default() };
        let ops = more(MoreOps { do_canvas: true, canvas, ..MoreOps::default() });
        let out = dir.join("out.png");
        let result = process_one(&src, &out, &options(ops), false);
        assert!(matches!(result, Err(BatchError::Load(LoadError::TooLarge { .. }))));
        assert!(!out.exists());
    }

    #[test]
    fn watermark_before_or_after_resizing() {
        let dir = temp_dir("batch-steps-order");
        let (src, logo) = (dir.join("a.png"), dir.join("logo.png"));
        plain(400, 200, [255; 3]).save(&src).unwrap();
        plain(10, 10, [0, 160, 0]).save(&logo).unwrap();
        let crop =
            Shape { by_ratio: false, width: 100, height: 100, anchor: Anchor::Left, ..Shape::default() };
        let ops = BatchOps {
            do_watermark: true,
            convert: Some(OutFormat::Png),
            ..more(MoreOps { do_crop: true, crop, ..MoreOps::default() })
        };
        let mut opts = options(ops);
        opts.watermark = Some(Watermark {
            placement: Placement::BottomRight,
            margin_px: 0,
            width_percent: 20.0,
            opacity: 1.0,
            source: WatermarkSource::Image(logo),
        });
        let corner = |opts: &BatchOptions, name: &str| {
            let out = dir.join(name);
            process_one(&src, &out, opts, false).unwrap();
            image::open(&out).unwrap().to_rgb8().get_pixel(98, 98).0
        };
        assert_eq!(corner(&opts, "after.png"), [0, 160, 0]);
        opts.ops.order = vec![StepKind::Watermark, StepKind::Crop];
        assert_eq!(corner(&opts, "before.png"), [255; 3], "drawn first, then cut away");
    }
}
