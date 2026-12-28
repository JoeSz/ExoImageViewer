//! ComfyUI: it has no form for "change this part", it runs graphs of nodes. Here is one for FLUX.2 klein, made of nodes that
//! every ComfyUI has. The picture goes into its temporary folder, and what it draws, too: ComfyUI empties it when it starts.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::{Rgba, RgbaImage};
use serde_json::{json, Value};

use super::part::Piece;
use super::server::Server;

/// Longer than any drawing takes, with loading the model from a slow disk.
const LONGEST: Duration = Duration::from_secs(1800);
const PAUSE: Duration = Duration::from_millis(400);

/// What the nodes need besides the model that draws.
#[derive(Debug, Clone, PartialEq)]
pub struct Parts {
    pub model: String,
    pub text: String,
    pub vae: String,
}

/// How a model wants to be asked: steps and guidance.
fn manner(model: &str) -> (u32, f32) {
    // (The one that was not shortened needs more steps, and guidance.)
    if model.to_lowercase().contains("base") {
        (20, 5.0)
    } else {
        (4, 1.0)
    }
}

/// The models that this graph can use. (FLUX.3 klein has other parts, and nodes of its own.)
pub fn usable(models: &Value) -> Vec<String> {
    let fits = |name: &&str| {
        let name = name.to_lowercase();
        let other = name.replace(['-', '_', '.'], "").contains("flux3");
        name.contains("klein") && !other && name.ends_with(".safetensors")
    };
    names(models).into_iter().filter(fits).map(str::to_string).collect()
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// The file with the text part: 4B and 9B have different ones.
pub fn parts(model: &str, texts: &Value, vaes: &Value) -> Result<Parts, String> {
    let simple = |name: &str| name.to_lowercase().replace(['_', '-', '.'], "");
    let text = if simple(model).contains("9b") { "qwen38b" } else { "qwen34b" };
    let find = |list: &Value, part: &str| {
        names(list).into_iter().find(|name| simple(name).contains(part)).map(str::to_string)
    };
    Ok(Parts {
        model: model.into(),
        text: find(texts, text).ok_or("missing in ComfyUI: text_encoders/qwen_3")?,
        vae: find(vaes, "flux2").ok_or("missing in ComfyUI: vae/flux2-vae")?,
    })
}

/// The picture with the mask in it: see-through is what changes. (The colours stay below it: the node reads both.)
pub fn with_mask(piece: &Piece) -> RgbaImage {
    RgbaImage::from_fn(piece.picture.width(), piece.picture.height(), |x, y| {
        let [r, g, b] = piece.picture.get_pixel(x, y).0;
        Rgba([r, g, b, 255 - piece.mask.get_pixel(x, y).0[0]])
    })
}

/// The graph. "picture" is the name that the upload has given.
pub fn graph(parts: &Parts, picture: &str, (width, height): (u32, u32), wish: &str, seed: u64) -> Value {
    let (steps, guidance) = manner(&parts.model);
    let node = |kind: &str, inputs: Value| json!({ "class_type": kind, "inputs": inputs });
    json!({
        "model": node("UNETLoader", json!({ "unet_name": parts.model, "weight_dtype": "default" })),
        "clip": node("CLIPLoader", json!({ "clip_name": parts.text, "type": "flux2", "device": "default" })),
        "vae": node("VAELoader", json!({ "vae_name": parts.vae })),
        "picture": node("LoadImage", json!({ "image": format!("{picture} [temp]") })),
        "wish": node("CLIPTextEncode", json!({ "text": wish, "clip": ["clip", 0] })),
        "nothing": node("ConditioningZeroOut", json!({ "conditioning": ["wish", 0] })),
        "seen": node("VAEEncode", json!({ "pixels": ["picture", 0], "vae": ["vae", 0] })),
        "part": node("SetLatentNoiseMask", json!({ "samples": ["seen", 0], "mask": ["picture", 1] })),
        "yes": node("ReferenceLatent", json!({ "conditioning": ["wish", 0], "latent": ["seen", 0] })),
        "no": node("ReferenceLatent", json!({ "conditioning": ["nothing", 0], "latent": ["seen", 0] })),
        "steps": node("Flux2Scheduler", json!({ "steps": steps, "width": width, "height": height })),
        "sampler": node("KSamplerSelect", json!({ "sampler_name": "euler" })),
        "noise": node("RandomNoise", json!({ "noise_seed": seed })),
        "guide": node("CFGGuider", json!({ "model": ["model", 0], "positive": ["yes", 0], "negative": ["no", 0], "cfg": guidance })),
        "draw": node("SamplerCustomAdvanced", json!({ "noise": ["noise", 0], "guider": ["guide", 0], "sampler": ["sampler", 0],
            "sigmas": ["steps", 0], "latent_image": ["part", 0] })),
        "decode": node("VAEDecode", json!({ "samples": ["draw", 0], "vae": ["vae", 0] })),
        // (Not SaveImage: this one writes into the temporary folder.)
        "done": node("PreviewImage", json!({ "images": ["decode", 0] })),
    })
}

/// The work that runs in a program, to stop it when the user cancels ("" = one that does not give numbers).
static RUNNING: Mutex<Option<(Server, String)>> = Mutex::new(None);

pub fn running(work: Option<(Server, String)>) {
    *RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = work;
}

/// Ends what runs in the program for this plugin.
pub fn stop() {
    let running = RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    running.iter().for_each(|(server, id)| server.stop(id));
}

/// What the history says about the work: nothing yet, the picture, or why there is none.
pub fn outcome(history: &Value, id: &str) -> Option<Result<Value, String>> {
    let work = history.get(id)?;
    if let Some(picture) = work["outputs"]["done"]["images"].get(0) {
        return Some(Ok(picture.clone()));
    }
    let said = work["status"]["messages"].as_array().into_iter().flatten();
    let why = said.filter_map(|one| one[1]["exception_message"].as_str()).next();
    match (why, work["status"]["status_str"].as_str(), work["status"]["completed"].as_bool()) {
        (Some(why), ..) => Some(Err(why.trim().chars().take(300).collect())),
        (None, Some("error"), _) | (None, _, Some(true)) => {
            Some(Err("the server has sent no picture".into()))
        }
        _ => None,
    }
}

/// Asks again and again until the work is done.
pub fn wait(id: &str, mut history: impl FnMut() -> Result<Value, String>) -> Result<Value, String> {
    let began = Instant::now();
    let mut lost = 0;
    while began.elapsed() < LONGEST {
        match history() {
            Ok(history) => {
                lost = 0;
                if let Some(outcome) = outcome(&history, id) {
                    return outcome;
                }
            }
            // (While a model is loaded it may not answer for a while.)
            Err(why) if lost >= 20 => return Err(why),
            Err(_) => lost += 1,
        }
        std::thread::sleep(PAUSE);
    }
    Err("the server has not answered in time".into())
}

/// Why the graph was refused: {"error":{"message"},"node_errors":{"model":{"errors":[{"message","details"}]}}}.
pub fn refused(answer: &Value) -> Option<String> {
    let of_nodes = answer["node_errors"].as_object().into_iter().flatten();
    let first = of_nodes.filter_map(|(_, node)| node["errors"].get(0)).next();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let why = match first {
        Some(error) => format!("{} {}", text(&error["message"]), text(&error["details"])),
        None => text(&answer["error"]["message"]),
    };
    (!why.trim().is_empty()).then(|| why.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_and_their_parts() {
        let models = json!([
            "flux-2-klein-4b-fp8.safetensors",
            "flux-3-klein.safetensors",
            "klein/Flux2-Klein-9B.safetensors"
        ]);
        assert_eq!(usable(&models), ["flux-2-klein-4b-fp8.safetensors", "klein/Flux2-Klein-9B.safetensors"]);
        let texts = json!(["clip_l.safetensors", "qwen_3_8b.safetensors", "qwen_3_4b_fp4_flux2.safetensors"]);
        let vaes = json!(["ae.safetensors", "flux2-vae.safetensors"]);
        let small = parts("flux-2-klein-4b-fp8.safetensors", &texts, &vaes).unwrap();
        assert_eq!(
            (small.text.as_str(), small.vae.as_str()),
            ("qwen_3_4b_fp4_flux2.safetensors", "flux2-vae.safetensors")
        );
        assert_eq!(parts("Flux2-Klein-9B.safetensors", &texts, &vaes).unwrap().text, "qwen_3_8b.safetensors");
        assert!(parts("flux-2-klein-4b.safetensors", &texts, &json!([])).is_err());
    }

    #[test]
    fn every_node_gets_what_is_there() {
        let parts = Parts { model: "klein".into(), text: "t".into(), vae: "v".into() };
        let graph = graph(&parts, "a.png", (640, 480), "a \"red\" boat", 7);
        let nodes = graph.as_object().unwrap();
        for (name, node) in nodes {
            for input in node["inputs"].as_object().unwrap().values() {
                if let Some(from) = input.get(0) {
                    assert!(nodes.contains_key(from.as_str().unwrap()), "{name}: {from}");
                }
            }
        }
        assert_eq!(graph["picture"]["inputs"]["image"], "a.png [temp]");
        assert_eq!(graph["wish"]["inputs"]["text"], "a \"red\" boat");
    }

    #[test]
    fn what_comes_of_it() {
        let picture = json!({ "filename": "x.png", "subfolder": "", "type": "temp" });
        assert_eq!(outcome(&json!({}), "1"), None);
        let done = json!({ "1": { "outputs": { "done": { "images": [picture] } }, "status": { "completed": true } } });
        assert_eq!(outcome(&done, "1"), Some(Ok(picture)));
        let broken = json!({ "1": { "outputs": {}, "status": { "status_str": "error", "completed": false,
            "messages": [["execution_start", {}], ["execution_error", { "exception_message": "out of memory\n" }]] } } });
        assert_eq!(outcome(&broken, "1"), Some(Err("out of memory".into())));
        let answer = json!({ "error": { "message": "Prompt outputs failed validation" }, "node_errors": { "model": { "errors": [
            { "message": "Value not in list", "details": "unet_name: 'x'" }] } } });
        assert_eq!(refused(&answer).unwrap(), "Value not in list unet_name: 'x'");
        assert_eq!(refused(&json!({ "error": "short" })), None);
    }
}
