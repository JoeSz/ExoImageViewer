// The monitors of a KDE session as KScreen sees them (`kscreen-doctor -j`) and the layout of a full screenshot:
// every monitor at its NATIVE resolution, placed next to each other as in the system settings, nothing scaled.
// (A compositor screenshot of the whole desktop scales all monitors to one factor, which blurs mixed scaling.)

use image::RgbaImage;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct OutputInfo {
    pub name: String,
    /// Position in the logical desktop coordinates.
    pub x: i32,
    pub y: i32,
    pub logical_w: u32,
    pub logical_h: u32,
    /// Native pixels (the current mode, rotated as shown).
    pub pixel_w: u32,
    pub pixel_h: u32,
    pub scale: f64,
}

/// The connected and enabled outputs of `kscreen-doctor -j`.
pub fn parse_kscreen_json(json: &str) -> Vec<OutputInfo> {
    let Ok(root) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let Some(outputs) = root.get("outputs").and_then(Value::as_array) else { return Vec::new() };
    outputs.iter().filter_map(parse_output).collect()
}

fn parse_output(o: &Value) -> Option<OutputInfo> {
    if !o.get("connected")?.as_bool()? || !o.get("enabled")?.as_bool()? {
        return None;
    }
    let size_of = |v: &Value| -> Option<(u32, u32)> {
        Some((v.get("width")?.as_u64()? as u32, v.get("height")?.as_u64()? as u32))
    };
    // The current mode's size; "size" as a fallback.
    let current = o.get("currentModeId").map(|id| match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    });
    let mode_size = o.get("modes").and_then(Value::as_array).and_then(|modes| {
        modes.iter().find_map(|m| {
            let id = match m.get("id")? {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            (Some(&id) == current.as_ref()).then(|| m.get("size").and_then(size_of)).flatten()
        })
    });
    let (mut pw, mut ph) = mode_size.or_else(|| o.get("size").and_then(size_of))?;
    // KScreen rotation: 1 none, 2 left (90°), 4 upside down, 8 right (270°).
    if matches!(o.get("rotation").and_then(Value::as_u64), Some(2 | 8)) {
        std::mem::swap(&mut pw, &mut ph);
    }
    let scale = o.get("scale").and_then(Value::as_f64).filter(|s| *s > 0.0).unwrap_or(1.0);
    let pos = o.get("pos")?;
    Some(OutputInfo {
        name: o.get("name")?.as_str()?.to_string(),
        x: pos.get("x")?.as_i64()? as i32,
        y: pos.get("y")?.as_i64()? as i32,
        logical_w: (f64::from(pw) / scale).round() as u32,
        logical_h: (f64::from(ph) / scale).round() as u32,
        pixel_w: pw,
        pixel_h: ph,
        scale,
    })
}

/// The monitors of this session (KDE), from `kscreen-doctor -j`.
pub fn read_outputs() -> Result<Vec<OutputInfo>, String> {
    let out = std::process::Command::new("kscreen-doctor")
        .arg("-j")
        .output()
        .map_err(|e| format!("kscreen-doctor: {e}"))?;
    let outputs = parse_kscreen_json(&String::from_utf8_lossy(&out.stdout));
    if outputs.is_empty() {
        return Err("kscreen-doctor reported no monitor".into());
    }
    Ok(outputs)
}

/// Native-pixel position of every output (index into `outputs`, x, y). An output starts right after the native
/// extent of the outputs that lie completely left of it (and overlap it vertically); the same for y. So monitors
/// with different scaling sit side by side without gaps or overlaps, each at its full resolution.
pub fn layout_pixels(outputs: &[OutputInfo]) -> Vec<(usize, u32, u32)> {
    let mut order: Vec<usize> = (0..outputs.len()).collect();
    order.sort_by_key(|&i| (outputs[i].x, outputs[i].y));
    let mut placed: Vec<(usize, u32, u32)> = Vec::new();
    for &i in &order {
        let o = &outputs[i];
        let overlaps_v = |p: &OutputInfo| p.y < o.y + o.logical_h as i32 && o.y < p.y + p.logical_h as i32;
        let overlaps_h = |p: &OutputInfo| p.x < o.x + o.logical_w as i32 && o.x < p.x + p.logical_w as i32;
        let x = placed
            .iter()
            .filter(|(j, _, _)| {
                let p = &outputs[*j];
                p.x + p.logical_w as i32 <= o.x && overlaps_v(p)
            })
            .map(|(j, px, _)| px + outputs[*j].pixel_w)
            .max()
            .unwrap_or(0);
        // Above: outputs placed earlier or later; take all known ones (sorting by x first places columns first).
        let y = outputs
            .iter()
            .enumerate()
            .filter(|(j, p)| *j != i && p.y + p.logical_h as i32 <= o.y && overlaps_h(p))
            .map(|(j, p)| native_bottom(outputs, j, p))
            .max()
            .unwrap_or(0);
        placed.push((i, x, y));
    }
    placed.sort_by_key(|(i, _, _)| *i);
    placed
}

/// Native y extent (top + height) of output `j`, following the chain of outputs above it.
fn native_bottom(outputs: &[OutputInfo], j: usize, p: &OutputInfo) -> u32 {
    let overlaps_h = |q: &OutputInfo| q.x < p.x + p.logical_w as i32 && p.x < q.x + q.logical_w as i32;
    let top = outputs
        .iter()
        .enumerate()
        .filter(|(k, q)| *k != j && q.y + q.logical_h as i32 <= p.y && overlaps_h(q))
        .map(|(k, q)| native_bottom(outputs, k, q))
        .max()
        .unwrap_or(0);
    top + p.pixel_h
}

/// One picture of all monitors (native pixels, the parts placed by `layout_pixels`; uncovered parts transparent).
pub fn compose(parts: &[(OutputInfo, RgbaImage)]) -> RgbaImage {
    let outputs: Vec<OutputInfo> = parts.iter().map(|(o, _)| o.clone()).collect();
    let layout = layout_pixels(&outputs);
    let width = layout.iter().map(|&(i, x, _)| x + parts[i].1.width()).max().unwrap_or(1).max(1);
    let height = layout.iter().map(|&(i, _, y)| y + parts[i].1.height()).max().unwrap_or(1).max(1);
    let mut canvas = RgbaImage::new(width, height);
    for (i, x, y) in layout {
        image::imageops::replace(&mut canvas, &parts[i].1, i64::from(x), i64::from(y));
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/kscreen/{name}", env!("CARGO_MANIFEST_DIR")))
            .unwrap()
    }

    fn output(name: &str, x: i32, y: i32, pw: u32, ph: u32, scale: f64) -> OutputInfo {
        OutputInfo {
            name: name.into(),
            x,
            y,
            logical_w: (f64::from(pw) / scale).round() as u32,
            logical_h: (f64::from(ph) / scale).round() as u32,
            pixel_w: pw,
            pixel_h: ph,
            scale,
        }
    }

    #[test]
    fn parse_two_outputs() {
        let outputs = parse_kscreen_json(&fixture("two-same-scale.json"));
        assert_eq!(outputs.len(), 2);
        assert_eq!((outputs[0].name.as_str(), outputs[0].pixel_w, outputs[0].pixel_h), ("eDP-1", 1920, 1200));
        assert_eq!((outputs[1].name.as_str(), outputs[1].pixel_w, outputs[1].pixel_h), ("DP-2", 3440, 1440));
        assert_eq!(outputs[1].x, 1920);
    }

    #[test]
    fn parse_skips_disconnected() {
        assert_eq!(parse_kscreen_json(&fixture("laptop-only.json")).len(), 1);
    }

    #[test]
    fn parse_mixed_scale_and_rotation() {
        let outputs = parse_kscreen_json(&fixture("two-mixed-scale.json"));
        assert_eq!((outputs[0].logical_w, outputs[0].logical_h, outputs[0].scale), (1536, 960, 1.25));
        let rotated = parse_kscreen_json(&fixture("three-outputs.json"));
        let portrait = rotated.iter().find(|o| o.name == "HDMI-1").unwrap();
        assert_eq!((portrait.pixel_w, portrait.pixel_h), (1080, 1920));
    }

    #[test]
    fn layout_side_by_side_same_scale() {
        let outputs = [output("laptop", 0, 0, 1920, 1200, 1.0), output("wide", 1920, 0, 3440, 1440, 1.0)];
        assert_eq!(layout_pixels(&outputs), vec![(0, 0, 0), (1, 1920, 0)]);
    }

    #[test]
    fn layout_mixed_scale() {
        let outputs = [output("laptop", 0, 0, 1920, 1200, 1.25), output("wide", 1536, 0, 3440, 1440, 1.0)];
        assert_eq!(layout_pixels(&outputs), vec![(0, 0, 0), (1, 1920, 0)]);
        let parts: Vec<(OutputInfo, RgbaImage)> =
            outputs.iter().map(|o| (o.clone(), RgbaImage::new(o.pixel_w, o.pixel_h))).collect();
        assert_eq!(compose(&parts).dimensions(), (5360, 1440));
    }

    #[test]
    fn layout_stacked_vertically() {
        let outputs = [output("top", 0, 0, 1920, 1080, 1.0), output("bottom", 0, 1080, 2560, 1440, 1.0)];
        assert_eq!(layout_pixels(&outputs), vec![(0, 0, 0), (1, 0, 1080)]);
    }

    #[test]
    fn compose_places_pixels() {
        let red = image::Rgba([255, 0, 0, 255]);
        let blue = image::Rgba([0, 0, 255, 255]);
        let parts = vec![
            (output("a", 0, 0, 4, 2, 1.0), RgbaImage::from_pixel(4, 2, red)),
            (output("b", 4, 0, 3, 3, 1.0), RgbaImage::from_pixel(3, 3, blue)),
        ];
        let canvas = compose(&parts);
        assert_eq!(canvas.dimensions(), (7, 3));
        assert_eq!(*canvas.get_pixel(0, 0), red);
        assert_eq!(*canvas.get_pixel(5, 2), blue);
        assert_eq!(canvas.get_pixel(1, 2)[3], 0, "the corner under the smaller monitor stays transparent");
    }
}
