// Plugins (round 4, task 44): those of this program, and where they lie. What a plugin is, how it is found and run is the same in
// ExoImageBrowser: crates/exoimage-core/src/plugins. For those who write one: docs/plugins.md. The window's part is app/plugins.rs.

use std::path::{Path, PathBuf};

use image::DynamicImage;

pub use exoimage_core::plugins::{
    command, end_kept, in_language, read_picture, run, spawn, Answer, Area, Found, Input, Job, Kind, Needed,
    Output, Plugin, Problem, Progress, Switched, Used, OLDER,
};

use crate::view::{mixed, Selection, Shape};

/// The plugin for videos.
pub const VIDEOS: &str = "video-player";
/// The one for enlarging and the like with small models.
pub const IMAGE_AI: &str = "image-ai";
/// The one for PDF and DjVu.
pub const DOCUMENTS: &str = "pdf-djvu";
/// The one for Photoshop, Krita, OpenRaster and GIMP (src/layers.rs).
pub const LAYERS: &str = "layered-pictures";
/// The one for text files, office files and books; it is loaded down on request (src/downloads.rs).
pub const TEXTS: &str = "text-documents";
/// The one that writes texts about a picture with a language model (src/assistant.rs).
pub const ASSISTANT: &str = "ai-assistant";
/// The one that changes a painted part of the picture with a model that draws (src/image_editor.rs).
pub const IMAGE_EDIT: &str = "ai-image-edit";
/// The one for services in the internet: it does the work of the two before for models there (src/app/cloud.rs).
pub const CLOUD: &str = "cloud-services";
/// The one that encrypts files and hides them in pictures (src/app/secret.rs).
pub const SECRET: &str = "secret-files";
/// Those of this project: on until the user switches them off. All others are off until they are switched on.
const OWN: [&str; 9] = [VIDEOS, IMAGE_AI, DOCUMENTS, LAYERS, TEXTS, ASSISTANT, IMAGE_EDIT, CLOUD, SECRET];

/// The one where the user puts plugins: beside the settings.
pub fn own_folder() -> Option<PathBuf> {
    own_folder_of("plugins")
}

/// The same for `kind`: "plugins" or "skins".
pub fn own_folder_of(kind: &str) -> Option<PathBuf> {
    Some(crate::settings::Settings::path().parent()?.join(kind))
}

/// Beside the program (for the AppImage: beside the file and inside it; in the app of macOS: with its other files).
fn program_folders(kind: &str) -> Vec<PathBuf> {
    let (program, running) = (crate::integrate::program_file(), crate::integrate::running_file());
    let beside = |file: &Path| Some(file.parent()?.join(kind));
    let mut folders: Vec<PathBuf> = [beside(&program), beside(&running)].into_iter().flatten().collect();
    if cfg!(target_os = "macos") {
        folders.extend(
            running.parent().and_then(Path::parent).map(|contents| contents.join("Resources").join(kind)),
        );
    }
    folders
}

/// The user's own one first. `kind`: "plugins" or "skins".
pub fn folders(kind: &str) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in own_folder_of(kind).into_iter().chain(program_folders(kind)) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

fn host() -> exoimage_core::plugins::Host {
    exoimage_core::plugins::Host {
        folders: folders("plugins"),
        program: program_folders("plugins"),
        own: &OWN,
        elsewhere: Some(loaded),
        kept: 1,
    }
}

/// Where the program of one is that does not come with the viewer (src/downloads.rs).
fn loaded(folder: &Path, id: &str) -> Vec<PathBuf> {
    if crate::downloads::is_one(id) {
        crate::downloads::folders_of(folder, id)
    } else {
        Vec::new()
    }
}

/// Everything that is there, by name.
pub fn all() -> Vec<Found> {
    let mut found = host().all();
    // (Not loaded yet: the settings offer it, see src/downloads.rs.)
    found.retain(|found| !(found.own && crate::downloads::is_one(&found.id) && found.plugin.is_err()));
    found
}

/// Only the files of those that are switched on are read.
pub fn switched_on(switched: &Switched) -> Vec<Plugin> {
    host().switched_on(switched)
}

#[cfg(test)]
pub fn read(folder: &Path) -> Result<Plugin, String> {
    host().read(folder)
}

impl From<Selection> for Area {
    fn from(part: Selection) -> Area {
        Area { x: part.x, y: part.y, w: part.w, h: part.h }
    }
}

/// The image with this part of it changed, but only inside of the form.
pub fn put_back(image: &DynamicImage, part: Area, shape: &Shape, new: &DynamicImage) -> DynamicImage {
    let mut whole = if image.color().has_alpha() || new.color().has_alpha() {
        DynamicImage::ImageRgba8(image.to_rgba8())
    } else {
        DynamicImage::ImageRgb8(image.to_rgb8())
    };
    use image::{GenericImage, GenericImageView};
    if shape.is_rectangle() {
        image::imageops::replace(&mut whole, new, i64::from(part.x), i64::from(part.y));
        return whole;
    }
    let place = (0.0, 0.0, f64::from(part.w), f64::from(part.h));
    let mask = shape.mask(place, (0, 0, part.w as usize, part.h as usize));
    for ((x, y, new), inside) in new.to_rgba8().enumerate_pixels().zip(mask) {
        let (x, y) = (part.x + x, part.y + y);
        let old = whole.get_pixel(x, y).0;
        whole.put_pixel(x, y, image::Rgba([0, 1, 2, 3].map(|c| mixed(old[c], new.0[c], inside))));
    }
    whole
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;
    use std::sync::{Arc, Mutex};

    fn plugin_in(folder: &Path, toml: &str) -> PathBuf {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("plugin.toml"), toml).unwrap();
        folder.to_path_buf()
    }

    /// A server that speaks as Ollama does, for one picture.
    fn small_ollama() -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let (mut asked, mut block) = (Vec::new(), [0; 65536]);
                loop {
                    let count = stream.read(&mut block).unwrap_or(0);
                    asked.extend_from_slice(&block[..count]);
                    let text = String::from_utf8_lossy(&asked);
                    if count == 0 || text.starts_with("GET") || text.ends_with('}') {
                        break;
                    }
                }
                let asked = String::from_utf8_lossy(&asked);
                let said = |title: &str| {
                    let notes = serde_json::json!({ "title": title, "description": "a\nb", "tags": ["x"] });
                    serde_json::json!({ "message": { "content": notes.to_string() }, "done": true })
                        .to_string()
                };
                let answer = if asked.starts_with("GET") {
                    r#"{"models":[{"name":"eyes","capabilities":["vision"]},{"name":"words","capabilities":[]}]}"#.into()
                } else if asked.contains("\"images\"") {
                    said("Red")
                } else {
                    said("Piros")
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                );
                let _ = stream.write_all((head + &answer).as_bytes());
            }
        });
        url
    }

    /// A plugin of this project as it was built together with the tests. (Only a build of the whole workspace has all of them.)
    /// `test`: a folder for each test, they run at the same time.
    pub fn built(id: &str, test: &str) -> Option<Plugin> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(id).join("plugin.toml");
        let folder = plugin_in(
            &temp_dir(&format!("plugins-{test}-{id}")).join(id),
            &std::fs::read_to_string(source).unwrap(),
        );
        let name = format!("{id}{}", std::env::consts::EXE_SUFFIX);
        let tests = std::env::current_exe().unwrap();
        let built = tests.ancestors().skip(1).map(|dir| dir.join(&name)).find(|file| file.is_file())?;
        std::fs::copy(built, folder.join(&name)).unwrap();
        Some(read(&folder).unwrap())
    }

    /// The one for the internet does the same work with the same code.
    #[test]
    fn both_plugins_describe_and_translate() {
        for id in [ASSISTANT, CLOUD] {
            built(id, "describe").iter().for_each(describes_and_translates);
        }
    }

    fn describes_and_translates(plugin: &Plugin) {
        let ask = |server: &str| {
            let chosen = crate::assistant::AssistantSettings {
                server: server.into(),
                model: "eyes".into(),
                translator: "words".into(),
                // (All of it is allowed: what a plugin cannot do is its own limit.)
                reach: "internet".into(),
                ..Default::default()
            };
            let job = Job {
                action: "describe".into(),
                image: Some(Arc::new(DynamicImage::ImageRgb8(image::RgbImage::new(50, 40)))),
                part: None,
                path: PathBuf::new(),
                set: chosen.told("hu"),
            };
            let steps = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&steps);
            let progress = Progress {
                report: Box::new(|_| ()),
                cancelled: Arc::default(),
                used: Mutex::default(),
                other: Some(Box::new(move |said| {
                    let kind = said["type"].as_str().unwrap();
                    if kind != "piece" {
                        seen.lock().unwrap().push(format!("{kind} {}", said[kind].as_str().unwrap_or("")));
                    }
                })),
            };
            let answer = run(plugin, &job, &progress);
            let steps = steps.lock().unwrap().clone();
            (answer, steps)
        };
        let (answer, steps) = ask(&small_ollama());
        let Ok(Answer::Data(json)) = answer else { panic!("{answer:?}") };
        let written = crate::assistant::Written::read(&json.to_string()).unwrap();
        assert_eq!((written.title.as_str(), written.description.as_str()), ("Piros", "a\nb"));
        let names: Vec<_> =
            steps.iter().filter(|step| !step.starts_with("notes")).map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "step picture",
                "place here",
                "step load",
                "step describe",
                "place here",
                "step load",
                "step translate"
            ]
        );
        // Nobody there.
        assert!(
            matches!(ask("http://127.0.0.1:9").0, Err(Problem::Said(why)) if why.starts_with("no answer: "))
        );
        // The one that comes with the program never goes into the internet, the other one never without encryption. (An address for
        // documentation.)
        assert!(
            matches!(ask("http://203.0.113.7").0, Err(Problem::Said(why)) if why.starts_with("not allowed: "))
        );
        if plugin.id == ASSISTANT {
            assert!(
                matches!(ask("https://203.0.113.7").0, Err(Problem::Said(why)) if why == "not allowed: outside of this computer")
            );
        }
    }

    #[test]
    fn what_the_plugin_for_the_internet_is_asked() {
        let Some(plugin) = built(CLOUD, "asked") else { return };
        let ask = |action: &str, set: &[(&'static str, &str)]| {
            let set = set.iter().map(|(name, value)| (*name, value.to_string())).collect();
            let job = Job { action: action.into(), image: None, part: None, path: PathBuf::new(), set };
            let progress = Progress {
                report: Box::new(|_| ()),
                cancelled: Arc::default(),
                used: Mutex::default(),
                other: None,
            };
            run(&plugin, &job, &progress)
        };
        // Not allowed: it looks for no service. The order says for whom it works.
        for of in ["assistant", "editor"] {
            assert_eq!(ask("servers", &[("of", of)]).unwrap(), Answer::Data(serde_json::json!([])));
        }
        let wish = ask("change", &[("of", "editor")]);
        assert!(matches!(wish, Err(Problem::Said(why)) if why == "no wish"));
        assert!(matches!(ask("change", &[]), Err(Problem::Said(why)) if why == "unknown action"));
    }

    /// The description of the plugin for images, and the plugin itself if the models are on this computer (the folder in
    /// EXOIMAGEVIEWER_MODELS).
    #[test]
    fn the_plugin_for_images() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/image-ai/plugin.toml");
        let folder =
            plugin_in(&temp_dir("plugins-ai").join(IMAGE_AI), &std::fs::read_to_string(source).unwrap());
        let name = format!("image-ai{}", std::env::consts::EXE_SUFFIX);
        // (Built together with the program of the tests, in a folder above it.)
        let tests = std::env::current_exe().unwrap();
        let built = tests.ancestors().skip(1).map(|dir| dir.join(&name)).find(|file| file.is_file());
        match &built {
            Some(built) => std::fs::copy(built, folder.join(&name)).map(|_| ()).unwrap(),
            None => std::fs::write(folder.join(&name), "x").unwrap(),
        }
        let plugin = read(&folder).unwrap();
        assert_eq!(in_language(&plugin.names, &plugin.name, "hu"), "AI-képjavító");
        assert_eq!(in_language(&plugin.names, &plugin.name, "en"), "AI image tools");
        for action in &plugin.actions {
            assert!(!plugin.is_ready(action, &folder), "nothing is loaded yet");
            assert!(action.needs.iter().all(|id| plugin.models.iter().any(|model| model.id == *id)));
        }
        let Some(models) = std::env::var_os("EXOIMAGEVIEWER_MODELS").filter(|_| built.is_some()) else {
            return;
        };
        let models = Path::new(&models).join(IMAGE_AI);
        let image = image::RgbaImage::from_fn(90, 60, |x, y| {
            image::Rgba([x as u8 * 2, y as u8 * 4, 90, 255 - x as u8])
        });
        let small = Arc::new(DynamicImage::ImageRgba8(image));
        for (action, factor) in [("upscale-fast-2", 2), ("upscale-fast-4", 4)] {
            let ready = plugin.actions.iter().find(|a| a.id == action).unwrap();
            assert!(plugin.is_ready(ready, &models));
            let last = Arc::new(Mutex::new(0.0));
            let seen = Arc::clone(&last);
            let report = Box::new(move |part| *seen.lock().unwrap() = part);
            let progress =
                Progress { report, cancelled: Arc::default(), used: Mutex::default(), other: None };
            let set = vec![("models", models.display().to_string()), ("device", "processor".into())];
            let job = Job {
                action: action.into(),
                image: Some(Arc::clone(&small)),
                part: None,
                path: PathBuf::new(),
                set,
            };
            let Ok(Answer::Image(large)) = run(&plugin, &job, &progress) else { panic!("{action}") };
            assert_eq!((large.width(), large.height()), (90 * factor, 60 * factor));
            // Still the same picture, only larger.
            let (large, small) = (large.to_rgba8(), small.to_rgba8());
            for (x, y) in [(5, 5), (45, 30), (84, 55)] {
                let (a, b) = (small.get_pixel(x, y).0, large.get_pixel(x * factor, y * factor).0);
                assert!((0..4).all(|c| a[c].abs_diff(b[c]) < 14), "{action} {x},{y}: {a:?} {b:?}");
            }
            assert_eq!(*last.lock().unwrap(), 1.0);
            let used = progress.used.lock().unwrap().clone();
            assert_eq!(used, Some(Used { graphics: false, why: String::new() }));
        }
        // A page that is flat already stays as it is, up to its own edges (white, with a dark desk around it).
        let page = image::RgbImage::from_fn(600, 800, |x, y| {
            let inside = (60..540).contains(&x) && (70..730).contains(&y);
            let line = inside && y % 40 < 6 && (110..490).contains(&x) && (120..690).contains(&y);
            image::Rgb(if line {
                [30; 3]
            } else if inside {
                [240; 3]
            } else {
                [90, 60, 40]
            })
        });
        let job = Job {
            action: "flatten-page".into(),
            image: Some(Arc::new(DynamicImage::ImageRgb8(page))),
            part: None,
            path: PathBuf::new(),
            set: vec![("models", models.display().to_string()), ("device", "processor".into())],
        };
        let progress = Progress {
            report: Box::new(|_| ()),
            cancelled: Arc::default(),
            used: Mutex::default(),
            other: None,
        };
        let Ok(Answer::Image(flat)) = run(&plugin, &job, &progress) else { panic!("flatten-page") };
        let flat = flat.to_rgb8();
        assert!(
            (400..560).contains(&flat.width()) && (560..760).contains(&flat.height()),
            "{:?}",
            flat.dimensions()
        );
        let light = flat.pixels().filter(|pixel| pixel[0] > 200).count() as f32
            / (flat.width() * flat.height()) as f32;
        assert!(light > 0.75, "{light}: the desk is gone");
        // A red disc on green: the disc stays.
        let disc = image::RgbImage::from_fn(500, 400, |x, y| {
            let inside = (x as f32 - 250.0).hypot(y as f32 - 200.0) < 110.0;
            image::Rgb(if inside { [200, 30, 20 + (x / 4) as u8] } else { [60, 150 + (y / 8) as u8, 70] })
        });
        let job = Job {
            action: "remove-background".into(),
            image: Some(Arc::new(DynamicImage::ImageRgb8(disc))),
            part: None,
            path: PathBuf::new(),
            set: vec![("models", models.display().to_string()), ("device", "processor".into())],
        };
        let progress = Progress {
            report: Box::new(|_| {}),
            cancelled: Arc::default(),
            used: Mutex::default(),
            other: None,
        };
        match run(&plugin, &job, &progress) {
            Ok(Answer::Image(cut)) => {
                let cut = cut.to_rgba8();
                assert_eq!((cut.dimensions(), cut.get_pixel(10, 10)[3]), ((500, 400), 0));
                assert_eq!(cut.get_pixel(250, 200).0, [200, 30, 82, 255]);
            }
            // (Other work on this computer needs the memory just now.)
            Err(Problem::Memory(_)) => {}
            other => panic!("{:?}", other.err()),
        }
        // A box on a field that gets brighter from top to bottom; it is marked, and goes.
        let field = |y: u32| image::Rgba([60, 90 + (y / 4) as u8, 120, 255]);
        let boxed = image::RgbaImage::from_fn(700, 600, |x, y| {
            let inside = (300..380).contains(&x) && (250..330).contains(&y);
            if inside {
                image::Rgba([250, 20, 20, 0])
            } else {
                field(y)
            }
        });
        let job = Job { action: "remove-object".into(), image: Some(Arc::new(boxed.into())), ..job };
        let Ok(Answer::Image(empty)) = run(&plugin, &job, &progress) else { panic!("remove-object") };
        let empty = empty.to_rgba8();
        assert_eq!(empty.dimensions(), (700, 600));
        for (x, y, pixel) in empty.enumerate_pixels() {
            let (right, near) = (field(y), (280..400).contains(&x) && (230..350).contains(&y));
            let away = if near { 14 } else { 0 };
            assert!((0..4).all(|c| pixel[c].abs_diff(right[c]) <= away), "{x},{y}: {pixel:?}");
        }
        // Dots on an even field: gently half of them goes, strongly nearly all.
        let dots = image::RgbImage::from_fn(230, 100, |x, y| {
            // (Any three bytes of this number are as good as a die; their mean is noise like that of a camera.)
            let mixed =
                (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)).wrapping_mul(1_274_126_177);
            let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(2_246_822_519);
            let dot = mixed.to_le_bytes()[..3].iter().map(|byte| i32::from(*byte)).sum::<i32>() / 6 - 64;
            image::Rgb([90, 120, 150].map(|value| (value + dot) as u8))
        });
        let away = |image: &image::RgbImage| {
            image.pixels().map(|pixel| f64::from(pixel[1].abs_diff(120))).sum::<f64>() / 23_000.0
        };
        let before = away(&dots);
        let dots = Arc::new(DynamicImage::ImageRgb8(dots));
        for (action, most) in [("remove-noise-half", 0.62), ("remove-noise", 0.25)] {
            let set = job.set.clone();
            let job = Job {
                action: action.into(),
                image: Some(Arc::clone(&dots)),
                part: None,
                path: "".into(),
                set,
            };
            let Ok(Answer::Image(clean)) = run(&plugin, &job, &progress) else { panic!("{action}") };
            let left = away(&clean.to_rgb8()) / before;
            assert!(left < most, "{action}: {left}");
        }
        // Two drawn faces: the eyes of both, each with the room in which the pupil can be.
        let faces = image::load_from_memory(include_bytes!("../plugins/image-ai/faces.jpg")).unwrap();
        let set = job.set.clone();
        let job = Job {
            action: "find-eyes".into(),
            image: Some(Arc::new(faces)),
            part: None,
            path: "".into(),
            set,
        };
        let Ok(Answer::Data(eyes)) = run(&plugin, &job, &progress) else { panic!("find-eyes") };
        let number = |eye: &serde_json::Value, name: &str| eye[name].as_i64().unwrap() as i32;
        let eyes = eyes.as_array().unwrap().iter();
        let eyes: Vec<Vec<i32>> =
            eyes.map(|eye| ["x", "y", "reach"].map(|name| number(eye, name)).to_vec()).collect();
        assert_eq!(eyes.len(), 4, "{eyes:?}");
        for (x, y) in [(121, 135), (159, 135), (316, 149), (346, 149)] {
            let near = |eye: &Vec<i32>| {
                (eye[0] - x).abs() < 6 && (eye[1] - y).abs() < 6 && (8..20).contains(&eye[2])
            };
            assert!(eyes.iter().any(near), "{x} {y}: {eyes:?}");
        }
        end_kept(|id| id != IMAGE_AI);
    }
}
