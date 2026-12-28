//! The form of Automatic1111 (`/sdapi/v1`): its own program, Forge, SD.Next and others have it. These run Stable Diffusion
//! models, which draw the masked part anew from noise; they need not understand an order, only what shall be there.

use std::io::Cursor;

use base64::prelude::{Engine, BASE64_STANDARD};
use image::{DynamicImage, ImageFormat};
use serde_json::{json, Value};

use super::part::Piece;

/// How a model wants to be asked. Its name is all that is known about it.
#[derive(Debug, PartialEq)]
struct Manner {
    steps: u32,
    guidance: f32,
    /// The number of pixels that it was made for.
    pixels: u32,
}

fn manner(model: &str) -> Manner {
    let name = model.to_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
    let fast = has(&["turbo", "lightning", "schnell", "klein", "lcm", "hyper"]);
    let new = has(&["flux", "klein", "z-image", "z_image", "qwen", "chroma"]);
    let large = new || has(&["xl", "pony", "illustrious", "noob", "sd3", "sd_3"]);
    Manner {
        steps: if fast { 8 } else { 25 },
        guidance: if fast || new { 1.0 } else { 6.5 },
        // (Stable Diffusion 1.5 draws things twice when the picture is larger.)
        pixels: if large { 1024 * 1024 } else { 640 * 640 },
    }
}

/// The size for the model: never larger than the piece, sides that can be divided by 16.
fn size((width, height): (u32, u32), pixels: u32) -> (u32, u32) {
    let scale = (f64::from(pixels) / (f64::from(width) * f64::from(height))).sqrt().min(1.0);
    let side = |length: u32| (((f64::from(length) * scale) / 16.0).round() as u32 * 16).max(64);
    (side(width), side(height))
}

/// The names that the server knows its models by.
pub fn titles(list: &Value) -> Vec<String> {
    let title = |one: &Value| one["title"].as_str().or(one["model_name"].as_str()).map(str::to_string);
    list.as_array().into_iter().flatten().filter_map(title).collect()
}

/// Somebody else's work runs there now: it must not be stopped with ours.
pub fn is_busy(progress: &Value) -> bool {
    progress["progress"].as_f64().unwrap_or(0.0) > 0.0
        || progress["state"]["job_count"].as_i64().unwrap_or(0) > 0
}

pub fn order(model: &str, piece: &Piece, wish: &str) -> Result<Value, String> {
    let Manner { steps, guidance, pixels } = manner(model);
    let (width, height) = size(piece.picture.dimensions(), pixels);
    let text = |picture: DynamicImage| {
        let mut file = Cursor::new(Vec::new());
        picture.write_to(&mut file, ImageFormat::Png).map_err(|err| err.to_string())?;
        Ok::<_, String>(BASE64_STANDARD.encode(file.into_inner()))
    };
    Ok(json!({
        "init_images": [text(piece.picture.clone().into())?],
        // White is drawn anew.
        "mask": text(piece.mask.clone().into())?,
        "prompt": wish,
        "width": width,
        "height": height,
        "steps": steps,
        "cfg_scale": guidance,
        "seed": -1,
        // It begins from what is there now, but almost nothing of that stays.
        "inpainting_fill": 1,
        "denoising_strength": 0.9,
        // Not cut out once more: this is the piece already.
        "inpaint_full_res": false,
        "mask_blur": 4,
        "override_settings": { "sd_model_checkpoint": model },
        "override_settings_restore_afterwards": false,
        "save_images": false,
        "send_images": true,
        "include_init_images": false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_in_its_own_way() {
        assert_eq!(manner("v1-5-pruned-emaonly.safetensors [6ce0161689]").pixels, 640 * 640);
        assert_eq!(
            manner("juggernautXL_v9.safetensors"),
            Manner { steps: 25, guidance: 6.5, pixels: 1024 * 1024 }
        );
        assert_eq!(manner("flux1-schnell"), Manner { steps: 8, guidance: 1.0, pixels: 1024 * 1024 });
        assert_eq!(size((1024, 1024), 640 * 640), (640, 640));
        assert_eq!(size((512, 384), 640 * 640), (512, 384));
        assert_eq!(size((1600, 640), 1024 * 1024), (1600, 640));
    }

    #[test]
    fn what_is_sent_and_what_is_told() {
        let mask = image::GrayImage::from_pixel(64, 64, image::Luma([255]));
        let picture = image::RgbImage::new(64, 64);
        let order = order("m [1]", &Piece { place: (0, 0, 64, 64), picture, mask }, "a red boat").unwrap();
        assert_eq!(
            (&order["prompt"], &order["width"], &order["save_images"]),
            (&json!("a red boat"), &json!(64), &json!(false))
        );
        assert_eq!(order["override_settings"]["sd_model_checkpoint"], "m [1]");
        let list = json!([{ "title": "m [1]", "model_name": "m" }, { "model_name": "n" }, {}]);
        assert_eq!(titles(&list), ["m [1]", "n"]);
        assert!(
            is_busy(&json!({ "progress": 0.4 }))
                && !is_busy(&json!({ "progress": 0.0, "state": { "job_count": 0 } }))
        );
    }
}
