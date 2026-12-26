// Drawing on the image (round 3, task 28): the elements, how they are drawn, and where the mouse finds them.
//
// The elements are kept in image pixels. The same code draws them on the canvas (with zoom and offset) and at the end
// into the image, so what is seen is what is saved.

use std::collections::BTreeMap;

use ab_glyph::{Font, OutlineCurve, PxScale, ScaleFont};
use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapMut,
    PixmapPaint, PixmapRef, Rect, SpreadMode, Stroke, Transform,
};

use super::bubble;
use super::filters::par_rows;
use super::overlay::same_kind;
use super::picture::Picture;
use crate::fonts::{load_font, plain_font};

/// A place on the image, in image pixels.
pub type Point = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Arrow,
    Line,
    Rect,
    Ellipse,
    /// Highlighter: wide and half transparent.
    Marker,
    /// Freehand.
    Pen,
    Text,
    /// A circle with a number that counts itself.
    Number,
    /// Solid colour, for hiding something.
    Redact,
    /// Freehand: what is under it becomes transparent, also the image.
    Eraser,
    /// The area of about the same colour around the click (its `size` is the tolerance in percent).
    Fill,
    /// A box with text and a tail that points at what it is about.
    Bubble,
    /// Another picture, pasted or from a file. (No tool to draw with, so it is not in `ALL`.)
    Picture,
}

impl Tool {
    /// Those the user draws with, in the order of their numbers in the panel.
    pub const ALL: [Tool; 12] = [
        Tool::Arrow,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Marker,
        Tool::Pen,
        Tool::Text,
        Tool::Number,
        Tool::Redact,
        Tool::Eraser,
        Tool::Fill,
        Tool::Bubble,
    ];

    pub fn is_freehand(self) -> bool {
        matches!(self, Tool::Marker | Tool::Pen | Tool::Eraser)
    }

    /// Its text is typed in the panel.
    pub fn has_text(self) -> bool {
        matches!(self, Tool::Text | Tool::Bubble)
    }

    pub fn has_shadow(self) -> bool {
        !matches!(self, Tool::Marker | Tool::Redact | Tool::Eraser | Tool::Fill)
    }

    /// Has an inside that can be filled.
    pub fn has_fill(self) -> bool {
        matches!(self, Tool::Rect | Tool::Ellipse | Tool::Bubble)
    }

    /// Can be see-through. What hides something never is.
    pub fn has_opacity(self) -> bool {
        self != Tool::Redact
    }
}

/// How the next element of a tool looks. `size`: thickness of the line, or height of the letters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToolStyle {
    pub color: [u8; 3],
    pub size: f32,
    pub shadow: bool,
    /// Percent; 0 (older settings): the usual one of the tool.
    #[serde(default)]
    pub opacity: u8,
    /// Size of the arrow's head in percent of the usual one.
    #[serde(default = "usual_head")]
    pub head: u16,
    /// Rectangle and ellipse: filled, not only the line. Bubble: in its colour, not white.
    #[serde(default)]
    pub fill: bool,
}

fn usual_head() -> u16 {
    100
}

impl ToolStyle {
    pub fn default_for(tool: Tool) -> ToolStyle {
        let (color, size) = match tool {
            Tool::Marker => ([255, 235, 59], 20.0),
            Tool::Text | Tool::Number | Tool::Bubble => ([229, 57, 53], 36.0),
            Tool::Redact => ([0, 0, 0], 4.0),
            Tool::Eraser => ([0, 0, 0], 30.0),
            Tool::Fill => ([229, 57, 53], 12.0),
            _ => ([229, 57, 53], 4.0),
        };
        let opacity = if tool == Tool::Marker { 49 } else { 100 };
        let shadow = tool.has_shadow() && tool != Tool::Picture;
        ToolStyle { color, size, shadow, opacity, head: usual_head(), fill: tool == Tool::Bubble }
    }
}

/// What the next drawing starts with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawSettings {
    pub tool: Tool,
    /// The last look of every tool (only the changed ones are here).
    pub styles: BTreeMap<Tool, ToolStyle>,
}

impl Default for DrawSettings {
    fn default() -> Self {
        Self { tool: Tool::Arrow, styles: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub tool: Tool,
    /// Text: the top left corner. Number: the middle. Bubble: the tip of its tail and the middle of its box. Freehand:
    /// the whole way. The others: two ends or corners.
    pub points: Vec<Point>,
    pub text: String,
    pub color: [u8; 3],
    /// In image pixels.
    pub size: f32,
    pub shadow: bool,
    /// Percent.
    pub opacity: u8,
    /// Size of the arrow's head in percent of the usual one.
    pub head: u16,
    pub fill: bool,
    pub picture: Option<Picture>,
    /// Turned around its middle, in degrees (clockwise). An arrow or a line has none: its ends are turned.
    pub angle: f64,
}

/// `p` turned around `middle`, clockwise on the screen.
fn turn(p: Point, degrees: f64, middle: Point) -> Point {
    if degrees == 0.0 {
        return p;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (x, y) = (p.0 - middle.0, p.1 - middle.1);
    (middle.0 + x * cos - y * sin, middle.1 + x * sin + y * cos)
}

/// The same direction as an angle from -180 (not included) to 180 degrees.
fn usual_angle(degrees: f64) -> f64 {
    let angle = degrees.rem_euclid(360.0);
    if angle > 180.0 {
        angle - 360.0
    } else {
        angle
    }
}

/// The numbers of the circles are not stored: they follow from the order.
fn number_of(items: &[Item], index: usize) -> usize {
    items[..=index].iter().filter(|item| item.tool == Tool::Number).count()
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn distance_to_line(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 { ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length2 } else { 0.0 };
    let t = t.clamp(0.0, 1.0);
    distance(p, (a.0 + t * dx, a.1 + t * dy))
}

/// With Shift: lines in steps of 45 degrees.
pub fn straight(from: Point, to: Point) -> Point {
    let step = std::f64::consts::FRAC_PI_4;
    let angle = ((to.1 - from.1).atan2(to.0 - from.0) / step).round() * step;
    let (sin, cos) = angle.sin_cos();
    let length = (to.0 - from.0) * cos + (to.1 - from.1) * sin;
    (from.0 + length * cos, from.1 + length * sin)
}

/// With Shift: a regular square or circle.
pub fn regular(from: Point, to: Point) -> Point {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let side = dx.abs().max(dy.abs());
    (from.0 + side.copysign(dx), from.1 + side.copysign(dy))
}

impl Item {
    pub fn new(tool: Tool, points: Vec<Point>, style: &ToolStyle) -> Item {
        Item {
            tool,
            points,
            text: String::new(),
            color: style.color,
            size: style.size,
            shadow: style.shadow && tool.has_shadow(),
            opacity: style.opacity,
            head: style.head,
            fill: style.fill && tool.has_fill(),
            picture: None,
            angle: 0.0,
        }
    }

    /// Left, top, right, bottom of the element without the thickness of its line, before it is turned. Bubble: its box.
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let first = self.points.first().copied().unwrap_or_default();
        match self.tool {
            Tool::Text => {
                let (w, h) = text_size(&self.text, self.size);
                (first.0, first.1, first.0 + f64::from(w), first.1 + f64::from(h))
            }
            Tool::Number => {
                let r = circle_radius(self.size);
                (first.0 - r, first.1 - r, first.0 + r, first.1 + r)
            }
            Tool::Bubble => {
                let middle = self.points.last().copied().unwrap_or_default();
                let layout = bubble::layout(&self.text, self.size);
                let (w, h) = (f64::from(layout.width) / 2.0, f64::from(layout.height) / 2.0);
                (middle.0 - w, middle.1 - h, middle.0 + w, middle.1 + h)
            }
            _ => self.points.iter().fold((first.0, first.1, first.0, first.1), |(l, t, r, b), p| {
                (l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1))
            }),
        }
    }

    /// The part of the image it is on, as `bounds`, but turned.
    fn area(&self) -> (f64, f64, f64, f64) {
        let (l, t, r, b) = self.bounds();
        if let (Tool::Bubble, Some(tip)) = (self.tool, self.points.first()) {
            return (l.min(tip.0), t.min(tip.1), r.max(tip.0), b.max(tip.1));
        }
        if self.angle == 0.0 {
            return (l, t, r, b);
        }
        let corners = [(l, t), (r, t), (r, b), (l, b)].map(|p| turn(p, self.angle, self.middle()));
        let first = corners[0];
        corners.iter().fold((first.0, first.1, first.0, first.1), |(l, t, r, b), p| {
            (l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1))
        })
    }

    fn middle(&self) -> Point {
        let (l, t, r, b) = self.bounds();
        ((l + r) / 2.0, (t + b) / 2.0)
    }

    fn has_two_ends(&self) -> bool {
        matches!(self.tool, Tool::Arrow | Tool::Line)
    }

    /// Can be turned: not a circle with a number (it looks the same), not a filled area (it belongs to its place) and
    /// not a bubble (its tail is pulled).
    pub fn is_turnable(&self) -> bool {
        match self.tool {
            Tool::Number | Tool::Fill | Tool::Bubble => false,
            Tool::Text => !self.points.is_empty(),
            _ => self.points.len() > 1,
        }
    }

    /// How far it is turned, in degrees; of an arrow or a line: where it points (0 = to the right).
    pub fn direction(&self) -> f64 {
        match self.points[..] {
            [a, b] if self.has_two_ends() => (b.1 - a.1).atan2(b.0 - a.0).to_degrees(),
            _ => self.angle,
        }
    }

    /// The element in this direction, turned around its middle.
    pub fn turned(&self, direction: f64) -> Item {
        let mut item = self.clone();
        if !self.is_turnable() {
            return item;
        }
        if self.has_two_ends() {
            let (middle, by) = (self.middle(), direction - self.direction());
            item.points.iter_mut().for_each(|p| *p = turn(*p, by, middle));
        } else {
            item.angle = usual_angle(direction);
        }
        item
    }

    /// The element after its turning handle was pulled from `from` to `to`; `steps`: only every 15 degrees.
    pub fn turned_by_hand(&self, from: Point, to: Point, steps: bool) -> Item {
        let middle = self.middle();
        let seen = |p: Point| (p.1 - middle.1).atan2(p.0 - middle.0).to_degrees();
        let direction = self.direction() + seen(to) - seen(from);
        self.turned(if steps { (direction / 15.0).round() * 15.0 } else { direction })
    }

    /// The handle to turn it and where its stem starts, `away` image pixels beside the element.
    pub fn turning_handle(&self, away: f64) -> Option<(Point, Point)> {
        if !self.is_turnable() {
            return None;
        }
        let middle = self.middle();
        if self.has_two_ends() {
            // Beside the middle of the line.
            let away = away + f64::from(self.size) / 2.0;
            let handle = turn((middle.0, middle.1 - away), self.direction(), middle);
            return Some((handle, middle));
        }
        let top = self.bounds().1;
        let place = |y: f64| turn((middle.0, y), self.angle, middle);
        Some((place(top - away), place(top)))
    }

    /// A turned text got longer or larger: its beginning stays where it was, not its middle.
    pub fn keep_start(&mut self, before: &Item) {
        if self.tool == Tool::Text && self.angle != 0.0 && self.angle == before.angle {
            let start =
                |item: &Item| item.points.first().map_or((0.0, 0.0), |p| turn(*p, item.angle, item.middle()));
            let (old, new) = (start(before), start(self));
            *self = self.moved(old.0 - new.0, old.1 - new.1);
        }
    }

    /// The points to pull it bigger or smaller.
    pub fn handles(&self) -> Vec<Point> {
        let mut handles = self.corners();
        if self.angle != 0.0 {
            let middle = self.middle();
            handles.iter_mut().for_each(|p| *p = turn(*p, self.angle, middle));
        }
        handles
    }

    /// The handles before it is turned.
    fn corners(&self) -> Vec<Point> {
        let (l, t, r, b) = self.bounds();
        match self.tool {
            _ if self.points.is_empty() => Vec::new(),
            // (It belongs to its place on the image.)
            Tool::Fill => Vec::new(),
            Tool::Text | Tool::Number => vec![(r, b)],
            _ if self.points.len() < 2 => Vec::new(),
            Tool::Bubble => vec![(r, b), self.points[0]],
            Tool::Arrow | Tool::Line => self.points.clone(),
            _ => vec![(l, t), (r, t), (r, b), (l, b)],
        }
    }

    /// A bubble keeps pointing at its place: only its box moves (its tail has a handle).
    pub fn moved(&self, dx: f64, dy: f64) -> Item {
        let mut item = self.clone();
        let staying = match self.tool {
            Tool::Fill => self.points.len(),
            Tool::Bubble => 1,
            _ => 0,
        };
        item.points.iter_mut().skip(staying).for_each(|p| *p = (p.0 + dx, p.1 + dy));
        item
    }

    /// The element after its handle `index` was pulled to `to`; `shift`: straight, regular.
    pub fn pulled(&self, index: usize, to: Point, shift: bool) -> Item {
        let mut item = self.clone();
        if self.angle != 0.0 {
            // Pulled as if it was not turned. Then it has another middle to turn around: moved there, so that the
            // opposite corner stays in its place.
            item.angle = 0.0;
            let middle = self.middle();
            let mut item = item.pulled(index, turn(to, -self.angle, middle), shift);
            let new = item.middle();
            let place = turn(new, self.angle, middle);
            item = item.moved(place.0 - new.0, place.1 - new.1);
            item.angle = self.angle;
            return item;
        }
        let handles = self.corners();
        let Some(&handle) = handles.get(index) else { return item };
        match self.tool {
            Tool::Arrow | Tool::Line => {
                let other = self.points[1 - index.min(1)];
                item.points[index] = if shift { straight(other, to) } else { to };
            }
            Tool::Bubble if index == 1 => item.points[0] = to,
            Tool::Text | Tool::Number | Tool::Bubble => {
                // Text grows from its top left corner, a circle and a bubble from the middle.
                let fixed = if self.tool == Tool::Bubble { self.points[1] } else { self.points[0] };
                let before = distance(fixed, handle).max(1e-6);
                let along = ((to.0 - fixed.0) * (handle.0 - fixed.0)
                    + (to.1 - fixed.1) * (handle.1 - fixed.1))
                    / before;
                item.size = (self.size * (along / before) as f32).clamp(6.0, 4000.0);
            }
            Tool::Marker | Tool::Pen | Tool::Eraser => {
                let fixed = handles[(index + 2) % 4];
                let factor = |to: f64, handle: f64, fixed: f64| {
                    // A straight stroke has no height (or width) to change.
                    if (handle - fixed).abs() < 0.5 {
                        1.0
                    } else {
                        (to - fixed) / (handle - fixed)
                    }
                };
                let (mut fx, mut fy) = (factor(to.0, handle.0, fixed.0), factor(to.1, handle.1, fixed.1));
                if shift {
                    let same = fx.abs().max(fy.abs());
                    (fx, fy) = (same.copysign(fx), same.copysign(fy));
                }
                item.points
                    .iter_mut()
                    .for_each(|p| *p = (fixed.0 + (p.0 - fixed.0) * fx, fixed.1 + (p.1 - fixed.1) * fy));
            }
            Tool::Picture => {
                // It keeps its proportions (Shift: it does not), and never turns over.
                let fixed = handles[(index + 2) % 4];
                let (w, h) = (handle.0 - fixed.0, handle.1 - fixed.1);
                let part = |to: f64, whole: f64| {
                    if whole == 0.0 {
                        1.0
                    } else {
                        (to / whole).max(4.0 / whole.abs())
                    }
                };
                let (mut fx, mut fy) = (part(to.0 - fixed.0, w), part(to.1 - fixed.1, h));
                if !shift {
                    fx = fx.max(fy);
                    fy = fx;
                }
                item.points = vec![fixed, (fixed.0 + w * fx, fixed.1 + h * fy)];
            }
            Tool::Fill => {}
            Tool::Rect | Tool::Ellipse | Tool::Redact => {
                let fixed = handles[(index + 2) % 4];
                item.points = vec![fixed, if shift { regular(fixed, to) } else { to }];
            }
        }
        item
    }

    /// The mouse is on the element; `slack`: how far beside it still counts.
    pub fn is_hit(&self, p: Point, slack: f64) -> bool {
        let reach = f64::from(self.size) / 2.0 + slack;
        let (l, t, r, b) = self.bounds();
        let p = turn(p, -self.angle, self.middle());
        match self.tool {
            Tool::Bubble
                if self.points.len() > 1 && distance_to_line(p, self.points[0], self.points[1]) <= slack =>
            {
                true
            }
            Tool::Text | Tool::Number | Tool::Redact | Tool::Picture | Tool::Bubble => {
                p.0 >= l - slack && p.0 <= r + slack && p.1 >= t - slack && p.1 <= b + slack
            }
            Tool::Fill => self.picture.as_ref().is_some_and(|picture| {
                let place = ((p.0 - l).floor(), (p.1 - t).floor());
                place.0 >= 0.0 && place.1 >= 0.0 && picture.covers(place.0 as u32, place.1 as u32)
            }),
            Tool::Rect if self.fill => {
                p.0 >= l - reach && p.0 <= r + reach && p.1 >= t - reach && p.1 <= b + reach
            }
            // Only the line: what is inside can still be reached.
            Tool::Rect => {
                let corners = [(l, t), (r, t), (r, b), (l, b)];
                (0..4).any(|i| distance_to_line(p, corners[i], corners[(i + 1) % 4]) <= reach)
            }
            Tool::Ellipse => {
                let (rx, ry) = (((r - l) / 2.0).max(0.5), ((b - t) / 2.0).max(0.5));
                let away = ((p.0 - (l + r) / 2.0) / rx).hypot((p.1 - (t + b) / 2.0) / ry);
                (self.fill && away <= 1.0) || (away - 1.0).abs() * rx.min(ry) <= reach
            }
            _ if self.points.len() < 2 => self.points.iter().any(|q| distance(*q, p) <= reach),
            _ => self.points.windows(2).any(|w| distance_to_line(p, w[0], w[1]) <= reach),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing

fn circle_radius(size: f32) -> f64 {
    f64::from(size) * 0.72
}

/// Width and height of a text with letters of this height.
fn text_size(text: &str, size: f32) -> (f32, f32) {
    match text_path(text, size, (0.0, 0.0)) {
        Some((_, w, h)) => (w, h),
        None => (size * 0.5, size),
    }
}

/// Only the width, much quicker.
pub(super) fn text_width(text: &str, size: f32) -> f32 {
    let Some(loaded) = load_font(plain_font(), true, false) else { return size * 0.5 };
    let scaled = loaded.font.as_scaled(PxScale::from(size));
    let mut previous = None;
    text.chars().fold(0.0, |width, ch| {
        let id = scaled.glyph_id(ch);
        let closer = previous.replace(id).map_or(0.0, |previous| scaled.kern(previous, id));
        width + closer + scaled.h_advance(id)
    })
}

/// The letters as one outline, the top left corner at `at`; with the width and height of the text.
fn text_path(text: &str, size: f32, at: (f32, f32)) -> Option<(Path, f32, f32)> {
    let loaded = load_font(plain_font(), true, false)?;
    let font = &loaded.font;
    let scaled = font.as_scaled(PxScale::from(size));
    let (sx, sy) = (scaled.h_scale_factor(), scaled.v_scale_factor());
    let mut path = PathBuilder::new();
    let (mut x, baseline) = (at.0, at.1 + scaled.ascent());
    let mut previous = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(previous) = previous {
            x += scaled.kern(previous, id);
        }
        // In the font y points up.
        let to = |p: ab_glyph::Point| (x + p.x * sx, baseline - p.y * sy);
        let mut end = None;
        for curve in font.outline(id).map(|outline| outline.curves).unwrap_or_default() {
            let start = match curve {
                OutlineCurve::Line(a, ..) | OutlineCurve::Quad(a, ..) | OutlineCurve::Cubic(a, ..) => a,
            };
            if end != Some(start) {
                if end.is_some() {
                    path.close();
                }
                let a = to(start);
                path.move_to(a.0, a.1);
            }
            end = Some(match curve {
                OutlineCurve::Line(_, b) => {
                    let b1 = to(b);
                    path.line_to(b1.0, b1.1);
                    b
                }
                OutlineCurve::Quad(_, b, c) => {
                    let (b, c1) = (to(b), to(c));
                    path.quad_to(b.0, b.1, c1.0, c1.1);
                    c
                }
                OutlineCurve::Cubic(_, b, c, d) => {
                    let (b, c, d1) = (to(b), to(c), to(d));
                    path.cubic_to(b.0, b.1, c.0, c.1, d1.0, d1.1);
                    d
                }
            });
        }
        if end.is_some() {
            path.close();
        }
        x += scaled.h_advance(id);
        previous = Some(id);
    }
    Some((path.finish()?, x - at.0, scaled.height()))
}

/// A shape on the canvas: filled, or a line of some width.
struct Shape {
    path: Path,
    width: Option<f32>,
}

impl Shape {
    fn filled(path: Option<Path>) -> Option<Shape> {
        path.map(|path| Shape { path, width: None })
    }

    fn line(path: Option<Path>, width: f32) -> Option<Shape> {
        path.map(|path| Shape { path, width: Some(width) })
    }
}

pub(super) fn stroke(width: f32, cap: LineCap, join: LineJoin) -> Stroke {
    Stroke { width, line_cap: cap, line_join: join, ..Stroke::default() }
}

fn paint(color: [u8; 3], alpha: u8) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(color[0], color[1], color[2], alpha);
    paint
}

/// An arrow as one polygon: shaft and head.
/// `head`: 1.0 = the usual size.
fn arrow_path(a: (f32, f32), b: (f32, f32), width: f32, head: f32) -> Option<Path> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx.hypot(dy);
    if length < 0.5 {
        return None;
    }
    let (ux, uy) = (dx / length, dy / length);
    // A short arrow gets a smaller head and a thinner shaft.
    let head = (width * 4.5 * head).min(length * 0.7);
    let half_head = head * 0.45;
    let half = (width / 2.0).min(half_head * 0.6);
    let base = length - head;
    let at = |along: f32, side: f32| (a.0 + ux * along - uy * side, a.1 + uy * along + ux * side);
    let mut path = PathBuilder::new();
    let points = [
        at(0.0, half),
        at(base + head * 0.12, half),
        at(base, half_head),
        at(length, 0.0),
        at(base, -half_head),
        at(base + head * 0.12, -half),
        at(0.0, -half),
    ];
    path.move_to(points[0].0, points[0].1);
    points[1..].iter().for_each(|p| path.line_to(p.0, p.1));
    path.close();
    path.finish()
}

/// A freehand line, rounded between its points.
pub(super) fn freehand_path(points: &[(f32, f32)]) -> Option<Path> {
    let (first, last) = (points.first()?, points.last()?);
    let mut path = PathBuilder::new();
    path.move_to(first.0, first.1);
    for pair in points.get(1..).unwrap_or_default().windows(2) {
        let (p, next) = (pair[0], pair[1]);
        path.quad_to(p.0, p.1, (p.0 + next.0) / 2.0, (p.1 + next.1) / 2.0);
    }
    // (A single click is a dot.)
    path.line_to(last.0 + 0.01, last.1);
    path.finish()
}

/// Draws the elements from number `from` on (the ones before are already on the canvas, but they count for the
/// numbers); an image pixel is `zoom` canvas pixels big, `origin` is the image place at the top left corner.
/// `behind`: the canvas without the image, it appears where something is erased.
pub fn draw_items(
    canvas: &mut PixmapMut,
    items: &[Item],
    from: usize,
    zoom: f64,
    origin: Point,
    behind: Option<PixmapRef>,
) {
    for (index, item) in items.iter().enumerate().skip(from) {
        if item.tool != Tool::Eraser {
            draw_item(canvas, item, number_of(items, index), zoom, origin);
        } else if let Some(behind) = behind {
            let opacity = f32::from(item.opacity.min(100)) / 100.0;
            let place = Transform::identity();
            let shader = Pattern::new(behind, SpreadMode::Pad, FilterQuality::Nearest, opacity, place);
            draw_eraser(canvas, item, zoom, origin, &Paint { shader, anti_alias: true, ..Paint::default() });
        }
    }
}

fn draw_eraser(canvas: &mut PixmapMut, item: &Item, zoom: f64, origin: Point, paint: &Paint) {
    let to = |p: &Point| (((p.0 - origin.0) * zoom) as f32, ((p.1 - origin.1) * zoom) as f32);
    let points: Vec<(f32, f32)> = item.points.iter().map(to).collect();
    let path = freehand_path(&points).and_then(|path| path.transform(turning(item, zoom, origin)));
    if let Some(path) = path {
        let line = stroke(item.size * zoom as f32, LineCap::Round, LineJoin::Round);
        canvas.stroke_path(&path, paint, &line, Transform::identity(), None);
    }
}

/// Turns what was drawn straight.
fn turning(item: &Item, zoom: f64, origin: Point) -> Transform {
    if item.angle == 0.0 {
        return Transform::identity();
    }
    let middle = item.middle();
    let (x, y) = ((middle.0 - origin.0) * zoom, (middle.1 - origin.1) * zoom);
    Transform::from_rotate_at(item.angle as f32, x as f32, y as f32)
}

fn wider(rect: Option<Rect>, by: f32) -> Option<Rect> {
    rect.and_then(|r| Rect::from_ltrb(r.left() - by, r.top() - by, r.right() + by, r.bottom() + by))
}

/// How far an element with its line, arrow head and shadow reaches over its ends, in image pixels.
fn reach_over(item: &Item) -> f64 {
    if item.tool == Tool::Fill {
        return 1.0;
    }
    let head = if item.tool == Tool::Arrow { f64::from(item.head) / 100.0 } else { 1.0 };
    f64::from(item.size) * 3.0 * head.max(1.0) + 60.0
}

fn draw_item(canvas: &mut PixmapMut, item: &Item, number: usize, zoom: f64, origin: Point) {
    let opacity = if item.tool.has_opacity() { item.opacity.min(100) } else { 100 };
    let shadow = item.shadow && item.tool.has_shadow();
    // One shape alone is simply painted paler. With a shadow, a number or a text under or over it, the parts would shine
    // through each other: the finished element is laid on as a whole.
    if opacity == 100 || !(shadow || matches!(item.tool, Tool::Number | Tool::Bubble)) {
        return draw_parts(canvas, item, number, zoom, origin, opacity);
    }
    let (l, t, r, b) = item.area();
    let more = reach_over(item);
    let edge = |v: f64, max: u32| (v * zoom).clamp(0.0, f64::from(max));
    let (left, top) = (
        edge(l - more - origin.0, canvas.width()).floor(),
        edge(t - more - origin.1, canvas.height()).floor(),
    );
    let (right, bottom) =
        (edge(r + more - origin.0, canvas.width()).ceil(), edge(b + more - origin.1, canvas.height()).ceil());
    // (Nothing of it is on the canvas.)
    let Some(mut layer) = Pixmap::new((right - left) as u32, (bottom - top) as u32) else { return };
    let corner = (origin.0 + left / zoom, origin.1 + top / zoom);
    draw_parts(&mut layer.as_mut(), item, number, zoom, corner, 100);
    let paler = PixmapPaint { opacity: f32::from(opacity) / 100.0, ..PixmapPaint::default() };
    canvas.draw_pixmap(left as i32, top as i32, layer.as_ref(), &paler, Transform::identity(), None);
}

fn draw_parts(canvas: &mut PixmapMut, item: &Item, number: usize, zoom: f64, origin: Point, opacity: u8) {
    let to = |p: Point| (((p.0 - origin.0) * zoom) as f32, ((p.1 - origin.1) * zoom) as f32);
    let size = item.size * zoom as f32;
    let (l, t, r, b) = item.bounds();
    let Some(&first) = item.points.first() else { return };
    let last = item.points.last().copied().unwrap_or(first);
    let turning = turning(item, zoom, origin);
    let rect = || {
        let ((l, t), (r, b)) = (to((l, t)), to((r, b)));
        Rect::from_ltrb(l, t, r, b)
    };
    if let Some(picture) = &item.picture {
        let ((l, t), (r, b)) = (to((l, t)), to((r, b)));
        let place = (l, t, r - l, b - t);
        if item.shadow {
            let soft = shadow_reach(item) * zoom as f32;
            let outline = Rect::from_ltrb(l, t, r, b).map(PathBuilder::from_rect);
            match outline.and_then(|path| path.transform(turning)) {
                Some(path) if !picture.is_see_through() => {
                    let shape = Shape { path, width: None };
                    draw_shadow(canvas, &shape, item, zoom as f32, (LineCap::Butt, LineJoin::Round));
                }
                _ => picture.draw_shadow(canvas, place, turning, soft),
            }
        }
        return picture.draw(canvas, place, turning, f32::from(opacity) / 100.0, item.tool == Tool::Fill);
    }
    let shape = match item.tool {
        Tool::Arrow => Shape::filled(arrow_path(to(first), to(last), size, f32::from(item.head) / 100.0)),
        Tool::Line => Shape::line(freehand_path(&[to(first), to(last)]), size),
        Tool::Pen | Tool::Marker => {
            let points: Vec<(f32, f32)> = item.points.iter().map(|p| to(*p)).collect();
            Shape::line(freehand_path(&points), size)
        }
        // As large as with the line alone.
        Tool::Rect if item.fill => Shape::filled(wider(rect(), size / 2.0).map(PathBuilder::from_rect)),
        Tool::Ellipse if item.fill => {
            Shape::filled(wider(rect(), size / 2.0).and_then(PathBuilder::from_oval))
        }
        Tool::Rect => Shape::line(rect().map(PathBuilder::from_rect), size),
        Tool::Ellipse => Shape::line(rect().and_then(PathBuilder::from_oval), size),
        Tool::Number => Shape::filled(rect().and_then(PathBuilder::from_oval)),
        Tool::Bubble => {
            let ((l, t), (r, b)) = (to((l, t)), to((r, b)));
            Shape::filled(bubble::outline((l, t, r, b), to(first), size))
        }
        Tool::Text => Shape::filled(text_path(&item.text, size, to(first)).map(|(path, ..)| path)),
        // Turned, its edge goes through the image pixels: wider, so that each of them is covered completely.
        Tool::Redact if item.angle != 0.0 => {
            Shape::filled(wider(rect(), 1.5 * zoom as f32).map(PathBuilder::from_rect))
        }
        Tool::Redact => {
            // Whole image pixels, so nothing shines through at the edges.
            let ((l, t), (r, b)) = (to((l.floor(), t.floor())), to((r.ceil(), b.ceil())));
            Shape::filled(Rect::from_ltrb(l, t, r, b).map(PathBuilder::from_rect))
        }
        Tool::Picture | Tool::Fill | Tool::Eraser => None,
    };
    let Some(Shape { path, width }) = shape else { return };
    let Some(shape) = path.transform(turning).map(|path| Shape { path, width }) else { return };
    let (cap, join) = match item.tool {
        Tool::Marker => (LineCap::Butt, LineJoin::Round),
        Tool::Rect => (LineCap::Butt, LineJoin::Miter),
        _ => (LineCap::Round, LineJoin::Round),
    };
    if item.shadow && item.tool.has_shadow() {
        draw_shadow(canvas, &shape, item, zoom as f32, (cap, join));
    }
    if item.tool == Tool::Bubble {
        return draw_bubble(canvas, &shape.path, item, size, to(last));
    }
    let color = paint(item.color, (f32::from(opacity) * 2.55).round() as u8);
    match shape.width {
        Some(width) => {
            canvas.stroke_path(&shape.path, &color, &stroke(width, cap, join), Transform::identity(), None)
        }
        None => canvas.fill_path(&shape.path, &color, FillRule::Winding, Transform::identity(), None),
    }
    if item.tool == Tool::Number {
        draw_number(canvas, number, item.color, size, to(first));
    }
}

/// How far the shadow reaches, in image pixels.
fn shadow_reach(item: &Item) -> f32 {
    let soft = match item.tool {
        Tool::Text | Tool::Number | Tool::Bubble => item.size * 0.07,
        _ => item.size * 0.6,
    };
    soft.clamp(1.5, 30.0)
}

/// A soft dark edge, a little down to the right: the same shape a few times, each time wider and very pale.
fn draw_shadow(
    canvas: &mut PixmapMut,
    shape: &Shape,
    item: &Item,
    zoom: f32,
    (cap, join): (LineCap, LineJoin),
) {
    // Long freehand lines are slow to draw: fewer, darker steps.
    let (steps, alpha) = if item.tool == Tool::Pen { (3, 45) } else { (5, 28) };
    let soft = shadow_reach(item) * zoom;
    let moved = Transform::from_translate(soft * 0.4, soft * 0.6);
    let color = paint([0; 3], alpha);
    for step in 1..=steps {
        let more = soft * 2.0 * step as f32 / steps as f32;
        let line = stroke(shape.width.unwrap_or(0.0) + more, cap, join);
        if shape.width.is_none() {
            canvas.fill_path(&shape.path, &color, FillRule::Winding, moved, None);
        }
        canvas.stroke_path(&shape.path, &color, &line, moved, None);
    }
}

/// White or black, whichever is easier to read on this colour.
fn ink_on(color: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = color.map(f32::from);
    if 0.299 * r + 0.587 * g + 0.114 * b > 160.0 {
        [0; 3]
    } else {
        [255; 3]
    }
}

/// The box with its tail and the lines in its middle: in its colour, or white with an edge of its colour.
fn draw_bubble(canvas: &mut PixmapMut, outline: &Path, item: &Item, size: f32, middle: (f32, f32)) {
    let (inside, ink) = if item.fill { (item.color, ink_on(item.color)) } else { ([255; 3], [0; 3]) };
    let place = Transform::identity();
    canvas.fill_path(outline, &paint(inside, 255), FillRule::Winding, place, None);
    if !item.fill {
        let edge = stroke((size * 0.09).max(1.0), LineCap::Round, LineJoin::Round);
        canvas.stroke_path(outline, &paint(item.color, 255), &edge, place, None);
    }
    // (Broken in image pixels: the same lines at every zoom.)
    let lines = bubble::layout(&item.text, item.size).lines;
    let step = size * bubble::LINE_STEP;
    let top = middle.1 - (step * (lines.len() as f32 - 1.0) + size) / 2.0;
    for (index, line) in lines.iter().enumerate() {
        let at = (middle.0 - text_width(line, size) / 2.0, top + step * index as f32);
        if let Some((letters, ..)) = text_path(line, size, at) {
            canvas.fill_path(&letters, &paint(ink, 255), FillRule::Winding, place, None);
        }
    }
}

/// The number in the middle of its circle.
fn draw_number(canvas: &mut PixmapMut, number: usize, circle: [u8; 3], size: f32, middle: (f32, f32)) {
    let text = number.to_string();
    let letters = size * [1.05, 0.9, 0.65][text.len().clamp(1, 3) - 1];
    let Some((path, ..)) = text_path(&text, letters, (0.0, 0.0)) else { return };
    let ink = path.bounds();
    let color = paint(ink_on(circle), 255);
    let place = Transform::from_translate(
        middle.0 - (ink.left() + ink.right()) / 2.0,
        middle.1 - (ink.top() + ink.bottom()) / 2.0,
    );
    canvas.fill_path(&path, &color, FillRule::Winding, place, None);
}

/// How far beside the element the handle to turn it is, in logical pixels.
pub const TURNING_HANDLE: f64 = 24.0;

/// Frame and handles of the selected element, only on the canvas. `scale`: canvas pixels per logical pixel.
pub fn draw_selection(canvas: &mut PixmapMut, item: &Item, zoom: f64, origin: Point, scale: f32) {
    let to = |p: Point| (((p.0 - origin.0) * zoom) as f32, ((p.1 - origin.1) * zoom) as f32);
    let blue = paint([33, 118, 210], 255);
    let white = paint([255; 3], 255);
    let thin = stroke(scale, LineCap::Butt, LineJoin::Miter);
    let turning_handle = item.turning_handle(TURNING_HANDLE * f64::from(scale) / zoom);
    if let Some((handle, stem)) = turning_handle {
        let ((x, y), (from_x, from_y)) = (to(handle), to(stem));
        let mut line = PathBuilder::new();
        line.move_to(from_x, from_y);
        line.line_to(x, y);
        if let Some(line) = line.finish() {
            let wide = stroke(scale * 3.0, LineCap::Butt, LineJoin::Miter);
            canvas.stroke_path(&line, &white, &wide, Transform::identity(), None);
            canvas.stroke_path(&line, &blue, &thin, Transform::identity(), None);
        }
    }
    if !item.has_two_ends() {
        let (l, t, r, b) = item.bounds();
        let ((l, t), (r, b)) = (to((l, t)), to((r, b)));
        let gap = 3.0 * scale;
        let frame = Rect::from_ltrb(l - gap, t - gap, r + gap, b + gap).map(PathBuilder::from_rect);
        if let Some(path) = frame.and_then(|path| path.transform(turning(item, zoom, origin))) {
            // White under the blue dashes: seen on every image.
            canvas.stroke_path(&path, &white, &thin, Transform::identity(), None);
            let mut dashes = thin;
            dashes.dash = tiny_skia::StrokeDash::new(vec![4.0 * scale, 4.0 * scale], 0.0);
            canvas.stroke_path(&path, &blue, &dashes, Transform::identity(), None);
        }
    }
    let half = 4.0 * scale;
    for handle in item.handles() {
        let (x, y) = to(handle);
        let Some(square) = Rect::from_ltrb(x - half, y - half, x + half, y + half) else { continue };
        let path = PathBuilder::from_rect(square);
        canvas.fill_path(&path, &white, FillRule::Winding, Transform::identity(), None);
        canvas.stroke_path(
            &path,
            &blue,
            &stroke(scale * 1.5, LineCap::Butt, LineJoin::Miter),
            Transform::identity(),
            None,
        );
    }
    // Round, so it is not taken for one that pulls.
    if let Some(((x, y), _)) = turning_handle.map(|(handle, stem)| (to(handle), stem)) {
        if let Some(path) = PathBuilder::from_circle(x, y, 5.0 * scale) {
            let line = stroke(scale * 1.5, LineCap::Butt, LineJoin::Miter);
            canvas.fill_path(&path, &white, FillRule::Winding, Transform::identity(), None);
            canvas.stroke_path(&path, &blue, &line, Transform::identity(), None);
        }
    }
}

/// The image with the drawing burnt in. Pixels without drawing stay exactly as they were.
pub fn apply_drawing(img: &DynamicImage, items: &[Item]) -> DynamicImage {
    if items.is_empty() {
        return img.clone();
    }
    let mut out = img.to_rgba8();
    let mut from = 0;
    // What lies under the eraser goes with the image; what was drawn later stays.
    for part in items.split_inclusive(|item| item.tool == Tool::Eraser) {
        let eraser = part.last().filter(|item| item.tool == Tool::Eraser);
        let drawn = part.len() - usize::from(eraser.is_some());
        if let Some((mut layer, l, t)) = layer_for(&out, &part[..drawn]) {
            draw_items(&mut layer.as_mut(), &items[..from + drawn], from, 1.0, (l as f64, t as f64), None);
            lay_over(&mut out, &layer, l, t);
        }
        if let Some((eraser, (mut layer, l, t))) = eraser.zip(layer_for(&out, &part[drawn..])) {
            let alpha = (f32::from(eraser.opacity.min(100)) * 2.55).round() as u8;
            draw_eraser(&mut layer.as_mut(), eraser, 1.0, (l as f64, t as f64), &paint([0; 3], alpha));
            erase(&mut out, &layer, l, t);
        }
        from += part.len();
    }
    // An image without transparency gets it from the eraser.
    if items.iter().any(|item| item.tool == Tool::Eraser) {
        DynamicImage::ImageRgba8(out)
    } else {
        same_kind(img, out)
    }
}

/// An empty layer for the part of the image that these elements are on, and its place. None: no part of it.
fn layer_for(img: &RgbaImage, items: &[Item]) -> Option<(Pixmap, usize, usize)> {
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let areas = items.iter().map(|item| {
        let ((l, t, r, b), more) = (item.area(), reach_over(item));
        (l - more, t - more, r + more, b + more)
    });
    let (l, t, r, b) = areas.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    let (l, t) = (l.floor().clamp(0.0, w), t.floor().clamp(0.0, h));
    let (r, b) = (r.ceil().clamp(0.0, w), b.ceil().clamp(0.0, h));
    let mut layer = Pixmap::new((r - l).max(0.0) as u32, (b - t).max(0.0) as u32)?;
    layer.fill(Color::TRANSPARENT);
    Some((layer, l as usize, t as usize))
}

/// Takes away as much of the image as the layer covers.
fn erase(img: &mut RgbaImage, layer: &Pixmap, left: usize, top: usize) {
    let stride = img.width() as usize * 4;
    let (lw, lh) = (layer.width() as usize, layer.height() as usize);
    let rows = &mut img.as_mut()[top * stride..(top + lh) * stride];
    par_rows(rows, stride, |y, row| {
        let gone = layer.data()[y * lw * 4..][..lw * 4].as_chunks::<4>().0;
        for (d, s) in row[left * 4..].as_chunks_mut::<4>().0.iter_mut().zip(gone) {
            if s[3] > 0 {
                d[3] = ((u32::from(d[3]) * u32::from(255 - s[3]) + 127) / 255) as u8;
                // Nobody finds it again in the saved file.
                if d[3] == 0 {
                    *d = [0; 4];
                }
            }
        }
    });
}
/// Lays the (premultiplied) layer over the image at (left, top).
fn lay_over(img: &mut RgbaImage, layer: &Pixmap, left: usize, top: usize) {
    let stride = img.width() as usize * 4;
    let (lw, lh) = (layer.width() as usize, layer.height() as usize);
    let rows = &mut img.as_mut()[top * stride..(top + lh) * stride];
    par_rows(rows, stride, |y, row| {
        let over = layer.data()[y * lw * 4..][..lw * 4].as_chunks::<4>().0;
        for (d, s) in row[left * 4..].as_chunks_mut::<4>().0.iter_mut().zip(over) {
            if s[3] == 0 {
                continue;
            }
            let (sa, da) = (f32::from(s[3]) / 255.0, f32::from(d[3]) / 255.0);
            let alpha = sa + da * (1.0 - sa);
            for k in 0..3 {
                let c = f32::from(s[k]) + f32::from(d[k]) * da * (1.0 - sa);
                d[k] = (c / alpha).round().clamp(0.0, 255.0) as u8;
            }
            d[3] = (alpha * 255.0).round() as u8;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba};

    fn item(tool: Tool, points: &[Point], size: f32) -> Item {
        let ToolStyle { opacity, head, .. } = ToolStyle::default_for(tool);
        let points = points.to_vec();
        let (text, color) = (String::new(), [255, 0, 0]);
        let (shadow, fill, picture, angle) = (false, false, None, 0.0);
        Item { tool, points, text, color, size, shadow, opacity, head, fill, picture, angle }
    }

    fn white(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(w, h, Rgb([255; 3])))
    }

    #[test]
    fn line_is_burnt_in_and_the_rest_stays() {
        let out = apply_drawing(&white(60, 40), &[item(Tool::Line, &[(10.0, 20.0), (50.0, 20.0)], 6.0)]);
        assert!(matches!(out, DynamicImage::ImageRgb8(_)));
        let out = out.to_rgb8();
        assert_eq!(out.get_pixel(30, 20).0, [255, 0, 0]);
        assert_eq!(out.get_pixel(30, 18).0, [255, 0, 0]);
        assert_eq!(out.get_pixel(30, 26).0, [255; 3]);
        assert_eq!(out.get_pixel(3, 20).0, [255; 3]);
    }

    #[test]
    fn a_bubble_points_at_its_place() {
        let mut bubble = item(Tool::Bubble, &[(20.0, 180.0), (200.0, 60.0)], 20.0);
        bubble.text = "Ide kattints".into();
        let (l, t, r, b) = bubble.bounds();
        assert!(l > 100.0 && r < 300.0 && t > 30.0 && b < 90.0, "{l} {t} {r} {b}");
        let at = |bubble: &Item, x: u32, y: u32| {
            apply_drawing(&white(300, 200), std::slice::from_ref(bubble)).to_rgb8().get_pixel(x, y).0
        };
        // White inside with a red edge, or filled; the tail goes to the tip.
        let left = l as u32 + 4;
        assert_eq!(at(&bubble, left, 60), [255; 3]);
        assert_eq!(at(&bubble, l as u32, 60)[0], 255);
        assert!(at(&bubble, l as u32, 60)[1] < 200);
        bubble.fill = true;
        assert_eq!(at(&bubble, left, 60), [255, 0, 0]);
        assert_eq!(at(&bubble, 80, 140), [255, 0, 0]);
        assert_eq!(at(&bubble, 10, 100), [255; 3]);
        // Its box moves, the tip stays; the tip has a handle; the corner makes the letters larger.
        let moved = bubble.moved(10.0, 5.0);
        assert_eq!(moved.points, [(20.0, 180.0), (210.0, 65.0)]);
        assert_eq!(bubble.handles(), [(r, b), (20.0, 180.0)]);
        assert_eq!(bubble.pulled(1, (30.0, 10.0), false).points, [(30.0, 10.0), (200.0, 60.0)]);
        let larger = bubble.pulled(0, (200.0 + (r - 200.0) * 2.0, 60.0 + (b - 60.0) * 2.0), false);
        assert!((larger.size - 40.0).abs() < 0.1, "{}", larger.size);
        assert!(bubble.is_hit((200.0, 60.0), 3.0) && bubble.is_hit((60.0, 153.0), 3.0));
        assert!(!bubble.is_hit((60.0, 60.0), 3.0) && !bubble.is_turnable());
    }

    #[test]
    fn transparent_image_keeps_its_pixels() {
        // Colours of half transparent pixels must not change where nothing is drawn.
        let img = RgbaImage::from_fn(40, 40, |x, y| Rgba([(x * 6) as u8, (y * 6) as u8, 77, (x + y) as u8]));
        let drawn = item(Tool::Redact, &[(10.0, 10.0), (20.0, 20.0)], 4.0);
        let out = apply_drawing(&DynamicImage::ImageRgba8(img.clone()), &[drawn]).to_rgba8();
        for (x, y, p) in out.enumerate_pixels() {
            if (10..20).contains(&x) && (10..20).contains(&y) {
                assert_eq!(p.0, [255, 0, 0, 255]);
            } else {
                assert_eq!(p, img.get_pixel(x, y));
            }
        }
    }

    #[test]
    fn redaction_covers_every_touched_pixel_completely() {
        let out =
            apply_drawing(&white(30, 30), &[item(Tool::Redact, &[(18.6, 5.4), (7.3, 15.2)], 4.0)]).to_rgb8();
        for y in 5..16 {
            for x in 7..19 {
                assert_eq!(out.get_pixel(x, y).0, [255, 0, 0], "{x},{y}");
            }
        }
        assert_eq!(out.get_pixel(6, 10).0, [255; 3]);
        assert_eq!(out.get_pixel(19, 10).0, [255; 3]);
    }

    #[test]
    fn highlighter_lets_the_image_through() {
        let mut marker = item(Tool::Marker, &[(5.0, 15.0), (45.0, 15.0)], 10.0);
        marker.color = [255, 235, 59];
        let out = apply_drawing(&white(50, 30), &[marker]).to_rgb8();
        let p = out.get_pixel(25, 15).0;
        assert!(p[0] == 255 && p[2] > 130 && p[2] < 220, "{p:?}");
    }

    #[test]
    fn opacity_of_the_whole_element() {
        for shadow in [false, true] {
            let mut line = item(Tool::Line, &[(10.0, 20.0), (50.0, 20.0)], 6.0);
            (line.opacity, line.shadow) = (50, shadow);
            let p = apply_drawing(&white(60, 40), &[line]).to_rgb8().get_pixel(30, 20).0;
            // The shadow does not shine through the line.
            assert!(p[0] >= 254 && p[1].abs_diff(128) <= 2 && p[1].abs_diff(p[2]) <= 1, "{shadow}: {p:?}");
        }
        // What hides something stays solid.
        let mut redact = item(Tool::Redact, &[(5.0, 5.0), (20.0, 20.0)], 4.0);
        redact.opacity = 10;
        assert_eq!(apply_drawing(&white(30, 30), &[redact]).to_rgb8().get_pixel(10, 10).0, [255, 0, 0]);
    }

    #[test]
    fn filled_shapes() {
        for tool in [Tool::Rect, Tool::Ellipse] {
            let mut shape = item(tool, &[(10.0, 10.0), (50.0, 40.0)], 4.0);
            let line = apply_drawing(&white(60, 50), std::slice::from_ref(&shape)).to_rgb8();
            assert_eq!(line.get_pixel(30, 25).0, [255; 3]);
            assert!(!shape.is_hit((30.0, 25.0), 2.0));
            shape.fill = true;
            let full = apply_drawing(&white(60, 50), std::slice::from_ref(&shape)).to_rgb8();
            assert_eq!(full.get_pixel(30, 25).0, [255, 0, 0]);
            assert!(shape.is_hit((30.0, 25.0), 2.0) && !shape.is_hit((1.0, 1.0), 2.0));
            // Nothing the line covered comes free (the outer edge of an oval line is not quite an oval).
            for (a, b) in line.pixels().zip(full.pixels()) {
                assert!(b.0[1] <= a.0[1].saturating_add(40), "{tool:?} {a:?} {b:?}");
            }
            assert_eq!(full.get_pixel(30, 6).0, [255; 3]);
        }
    }

    #[test]
    fn arrow_head_grows_alone() {
        let width_at = |head: u16, x: u32| {
            let mut arrow = item(Tool::Arrow, &[(10.0, 100.0), (290.0, 100.0)], 10.0);
            arrow.head = head;
            let out = apply_drawing(&white(300, 200), &[arrow]).to_rgb8();
            (0..200).filter(|y| out.get_pixel(x, *y).0 == [255, 0, 0]).count()
        };
        assert_eq!((width_at(50, 60), width_at(100, 60), width_at(300, 60)), (10, 10, 10), "the shaft");
        let widest = |head: u16| (100..290).map(|x| width_at(head, x)).max().unwrap();
        let (small, usual, big) = (widest(50), widest(100), widest(300));
        assert!(small + 10 < usual && usual * 2 < big, "{small} {usual} {big}");
    }

    #[test]
    fn older_settings_get_the_usual_look() {
        let old: ToolStyle = toml::from_str("color = [1, 2, 3]\nsize = 7.0\nshadow = false").unwrap();
        assert_eq!((old.opacity, old.head), (0, 100));
    }

    #[test]
    fn shadow_darkens_the_surroundings() {
        let mut line = item(Tool::Line, &[(10.0, 20.0), (50.0, 20.0)], 6.0);
        line.shadow = true;
        let out = apply_drawing(&white(60, 40), &[line]).to_rgb8();
        assert!(out.get_pixel(30, 25).0[0] < 230);
        assert_eq!(out.get_pixel(30, 20).0, [255, 0, 0]);
    }

    #[test]
    fn every_tool_survives_strange_input() {
        let img = white(30, 30);
        for tool in Tool::ALL {
            for points in [
                vec![],
                vec![(5.0, 5.0)],
                vec![(5.0, 5.0), (5.0, 5.0)],
                vec![(-500.0, -500.0), (-400.0, -400.0)],
                vec![(-1e6, 3.0), (1e6, 4.0)],
            ] {
                let mut i = item(tool, &points, 5.0);
                i.shadow = true;
                i.opacity = 40;
                i.fill = true;
                i.head = 300;
                i.text = "Áű 1".to_string();
                apply_drawing(&img, std::slice::from_ref(&i));
                i.is_hit((3.0, 3.0), 2.0);
                for i in [i.clone(), i.turned(33.0)] {
                    apply_drawing(&img, std::slice::from_ref(&i));
                    for h in 0..i.handles().len() {
                        i.pulled(h, (7.0, 9.0), true);
                    }
                    i.turned_by_hand((1.0, 2.0), (1.0, 2.0), true);
                }
            }
        }
    }

    #[test]
    fn numbers_follow_the_order() {
        let n = |x: f64| item(Tool::Number, &[(x, 5.0)], 10.0);
        let mut items = vec![n(1.0), item(Tool::Line, &[(0.0, 0.0), (1.0, 1.0)], 1.0), n(2.0), n(3.0)];
        assert_eq!((number_of(&items, 0), number_of(&items, 2), number_of(&items, 3)), (1, 2, 3));
        items.remove(0);
        assert_eq!((number_of(&items, 1), number_of(&items, 2)), (1, 2));
    }

    #[test]
    fn shift_makes_straight_and_regular() {
        let p = straight((0.0, 0.0), (100.0, 8.0));
        assert!((p.0 - 100.0).abs() < 1e-6 && p.1.abs() < 1e-6);
        let p = straight((0.0, 0.0), (90.0, 100.0));
        assert!((p.0 - 95.0).abs() < 1e-6 && (p.1 - 95.0).abs() < 1e-6);
        assert_eq!(regular((10.0, 10.0), (4.0, 30.0)), (-10.0, 30.0));
    }

    #[test]
    fn handles_pull_the_element() {
        let rect = item(Tool::Rect, &[(30.0, 20.0), (10.0, 10.0)], 2.0);
        assert_eq!(rect.handles(), [(10.0, 10.0), (30.0, 10.0), (30.0, 20.0), (10.0, 20.0)]);
        assert_eq!(rect.pulled(2, (50.0, 60.0), false).bounds(), (10.0, 10.0, 50.0, 60.0));
        assert_eq!(rect.pulled(2, (50.0, 60.0), true).bounds(), (10.0, 10.0, 60.0, 60.0));
        // Pulled over the opposite corner: turned round, no panic.
        assert_eq!(rect.pulled(0, (40.0, 50.0), false).bounds(), (30.0, 20.0, 40.0, 50.0));

        let line = item(Tool::Line, &[(0.0, 0.0), (10.0, 0.0)], 2.0);
        assert_eq!(line.pulled(1, (20.0, 5.0), false).points, [(0.0, 0.0), (20.0, 5.0)]);

        let pen = item(Tool::Pen, &[(0.0, 0.0), (10.0, 5.0), (20.0, 10.0)], 2.0);
        assert_eq!(pen.pulled(2, (40.0, 10.0), false).points, [(0.0, 0.0), (20.0, 5.0), (40.0, 10.0)]);
        // A level stroke keeps its height.
        let level = item(Tool::Marker, &[(0.0, 4.0), (10.0, 4.0)], 2.0);
        assert_eq!(level.pulled(2, (20.0, 90.0), false).points, [(0.0, 4.0), (20.0, 4.0)]);

        let circle = item(Tool::Number, &[(50.0, 50.0)], 20.0);
        let (_, _, r, _) = circle.bounds();
        let bigger = circle.pulled(0, (50.0 + (r - 50.0) * 2.0, 50.0 + (r - 50.0) * 2.0), false);
        assert!((bigger.size - 40.0).abs() < 0.01);
    }

    fn near(a: Point, b: Point) -> bool {
        distance(a, b) < 1e-6
    }

    #[test]
    fn an_arrow_turns_with_its_ends() {
        let arrow = item(Tool::Arrow, &[(10.0, 20.0), (30.0, 20.0)], 4.0);
        assert_eq!(arrow.direction(), 0.0);
        let down = arrow.turned(90.0);
        assert!(near(down.points[0], (20.0, 10.0)) && near(down.points[1], (20.0, 30.0)), "{down:?}");
        assert!((down.direction() - 90.0).abs() < 1e-9 && down.angle == 0.0);
        // The handle: over the middle, half of the thickness further away.
        assert_eq!(arrow.turning_handle(10.0), Some(((20.0, 8.0), (20.0, 20.0))));
        assert!(near(down.turning_handle(10.0).unwrap().0, (32.0, 20.0)));
    }

    #[test]
    fn turned_elements_are_found_and_drawn_where_they_are() {
        // A lying bar, turned upright.
        let mut bar = item(Tool::Rect, &[(10.0, 40.0), (90.0, 60.0)], 2.0);
        bar.fill = true;
        let up = bar.turned(90.0);
        assert!(bar.is_hit((15.0, 50.0), 1.0) && !up.is_hit((15.0, 50.0), 1.0));
        assert!(up.is_hit((50.0, 15.0), 1.0) && !bar.is_hit((50.0, 15.0), 1.0));
        let out = apply_drawing(&white(100, 100), &[up]).to_rgb8();
        assert_eq!(out.get_pixel(50, 15).0, [255, 0, 0]);
        assert_eq!(out.get_pixel(15, 50).0, [255; 3]);

        let mut picture = item(Tool::Picture, &[(10.0, 40.0), (90.0, 60.0)], 2.0);
        picture.picture = Picture::new(RgbaImage::from_pixel(80, 20, Rgba([0, 0, 255, 255])));
        for shadow in [false, true] {
            picture.shadow = shadow;
            let out = apply_drawing(&white(100, 100), &[picture.turned(90.0)]).to_rgb8();
            assert_eq!(out.get_pixel(50, 15).0, [0, 0, 255], "{shadow}");
            assert_eq!(out.get_pixel(15, 50).0, [255; 3], "{shadow}");
        }
    }

    #[test]
    fn a_turned_bar_hides_every_pixel_completely() {
        let bar = item(Tool::Redact, &[(20.0, 40.0), (80.0, 60.0)], 4.0).turned(30.0);
        let out = apply_drawing(&white(100, 100), std::slice::from_ref(&bar)).to_rgb8();
        for (x, y, p) in out.enumerate_pixels() {
            let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
            if corners.iter().any(|c| bar.is_hit((f64::from(x) + c.0, f64::from(y) + c.1), 0.0)) {
                assert_eq!(p.0, [255, 0, 0], "{x},{y}");
            }
        }
    }

    #[test]
    fn pulling_a_turned_element_keeps_the_opposite_corner() {
        for tool in [Tool::Rect, Tool::Picture, Tool::Pen] {
            let turned = item(tool, &[(10.0, 10.0), (50.0, 30.0)], 2.0).turned(37.0);
            let handles = turned.handles();
            let to = (handles[2].0 + 13.0, handles[2].1 + 21.0);
            let pulled = turned.pulled(2, to, false);
            assert!(near(pulled.handles()[0], handles[0]), "{tool:?}");
            assert_eq!(pulled.angle, 37.0);
            assert!(tool == Tool::Picture || near(pulled.handles()[2], to), "{tool:?}");
        }
        let mut text = item(Tool::Text, &[(10.0, 10.0)], 20.0);
        text.text = "abc".into();
        let before = text.turned(-60.0);
        let start = |item: &Item| turn(item.points[0], item.angle, item.middle());
        let mut longer = before.clone();
        longer.text = "abcdefgh".into();
        longer.keep_start(&before);
        assert!(near(start(&longer), start(&before)));
        assert!(near(start(&before.pulled(0, (300.0, -200.0), false)), start(&before)));
    }

    #[test]
    fn turning_by_hand() {
        let rect = item(Tool::Rect, &[(0.0, 0.0), (20.0, 20.0)], 2.0);
        let (from, _) = rect.turning_handle(10.0).unwrap();
        assert_eq!(from, (10.0, -10.0));
        assert!((rect.turned_by_hand(from, (40.0, 10.0), false).angle - 90.0).abs() < 1e-9);
        assert!((rect.turned_by_hand(from, (-40.0, 10.0), false).angle + 90.0).abs() < 1e-9);
        assert_eq!(rect.turned_by_hand(from, (15.0, -10.0), true).angle, 15.0);
        // Round and round: never more than half a turn.
        assert_eq!(rect.turned(350.0).angle, -10.0);
        assert_eq!(rect.turned(-180.0).angle, 180.0);
        for tool in [Tool::Number, Tool::Fill] {
            let round = item(tool, &[(5.0, 5.0), (9.0, 9.0)], 5.0);
            assert_eq!((round.turned(40.0), round.turning_handle(5.0)), (round, None));
        }
    }

    #[test]
    fn mouse_finds_the_line_but_not_the_inside() {
        let rect = item(Tool::Rect, &[(10.0, 10.0), (90.0, 90.0)], 4.0);
        assert!(rect.is_hit((12.0, 50.0), 2.0) && !rect.is_hit((50.0, 50.0), 2.0));
        let circle = item(Tool::Ellipse, &[(10.0, 10.0), (90.0, 90.0)], 4.0);
        assert!(circle.is_hit((50.0, 11.0), 2.0) && !circle.is_hit((50.0, 50.0), 2.0));
        let redact = item(Tool::Redact, &[(10.0, 10.0), (90.0, 90.0)], 4.0);
        assert!(redact.is_hit((50.0, 50.0), 2.0) && !redact.is_hit((99.0, 50.0), 2.0));
        let line = item(Tool::Arrow, &[(10.0, 10.0), (90.0, 90.0)], 4.0);
        assert!(line.is_hit((51.0, 50.0), 2.0) && !line.is_hit((60.0, 40.0), 2.0));
    }

    /// cargo test --release drawing_speed -- --ignored --nocapture
    #[test]
    #[ignore = "speed measurement"]
    fn drawing_speed() {
        let mut canvas = vec![200u8; 3840 * 2160 * 4];
        for tool in Tool::ALL {
            let points: Vec<Point> = if tool.is_freehand() {
                (0..400)
                    .map(|i| (f64::from(i) * 8.0 + 100.0, (f64::from(i) / 9.0).sin() * 700.0 + 1000.0))
                    .collect()
            } else {
                vec![(200.0, 200.0), (3500.0, 1900.0)]
            };
            let mut one = item(tool, &points, 12.0);
            one.shadow = true;
            one.text = "Some words to read".into();
            let started = std::time::Instant::now();
            for _ in 0..10 {
                let mut pixmap = PixmapMut::from_bytes(&mut canvas, 3840, 2160).unwrap();
                draw_items(&mut pixmap, std::slice::from_ref(&one), 0, 1.0, (0.0, 0.0), None);
            }
            println!("{tool:?}: {:.2} ms", started.elapsed().as_secs_f64() * 100.0);
        }
    }
    #[test]
    fn preview_and_saved_image_are_the_same() {
        let items = [
            item(Tool::Arrow, &[(5.0, 5.0), (60.0, 40.0)], 5.0),
            item(Tool::Rect, &[(20.0, 10.0), (70.0, 50.0)], 3.0),
        ];
        let img = white(80, 60);
        let saved = apply_drawing(&img, &items).to_rgba8();
        let mut canvas = img.to_rgba8();
        draw_items(
            &mut PixmapMut::from_bytes(&mut canvas, 80, 60).unwrap(),
            &items,
            0,
            1.0,
            (0.0, 0.0),
            None,
        );
        for (a, b) in saved.pixels().zip(canvas.pixels()) {
            assert!(a.0.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) <= 2), "{a:?} {b:?}");
        }
    }

    #[test]
    fn eraser_takes_the_image_and_what_was_drawn_before() {
        let line = |y: f64| item(Tool::Line, &[(5.0, y), (55.0, y)], 6.0);
        let mut eraser = item(Tool::Eraser, &[(30.0, 5.0), (30.0, 35.0)], 10.0);
        let out = apply_drawing(&white(60, 40), &[line(12.0), eraser.clone(), line(28.0)]);
        assert!(matches!(out, DynamicImage::ImageRgba8(_)));
        let out = out.to_rgba8();
        assert_eq!(out.get_pixel(30, 12).0, [0; 4], "the line before is gone");
        assert_eq!(out.get_pixel(30, 20).0, [0; 4]);
        assert_eq!(out.get_pixel(30, 28).0, [255, 0, 0, 255], "the later one is not");
        assert_eq!(out.get_pixel(15, 12).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(15, 20).0, [255; 4]);
        eraser.opacity = 50;
        let half = apply_drawing(&white(60, 40), &[eraser.clone()]).to_rgba8().get_pixel(30, 20).0;
        assert!(half[3].abs_diff(128) <= 1 && half[0] == 255, "{half:?}");
        // The canvas shows the same: half of what lies behind the image.
        let mut canvas = Pixmap::new(60, 40).unwrap();
        canvas.fill(Color::WHITE);
        let mut behind = canvas.clone();
        behind.fill(Color::BLACK);
        draw_items(&mut canvas.as_mut(), &[eraser], 0, 1.0, (0.0, 0.0), Some(behind.as_ref()));
        assert!(canvas.pixel(30, 20).unwrap().red().abs_diff(128) <= 1);
        assert_eq!(canvas.pixel(15, 20).unwrap().red(), 255);
    }
}
