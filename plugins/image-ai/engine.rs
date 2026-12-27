// ONNX Runtime: opens the models and runs them, on the graphics card if that works, else on the processor.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ort::environment::Environment;
use ort::memory::DeviceType;
use ort::session::Session;
use ort::value::TensorRef;

use crate::Stop;

/// The folder of this version of the engine, as in plugin.toml.
const FOLDER: &str = "engine-1.32.0";
const LIBRARY: &str = if cfg!(windows) {
    "onnxruntime.dll"
} else if cfg!(target_os = "macos") {
    "libonnxruntime.dylib"
} else {
    "libonnxruntime.so"
};
/// The part for graphics cards (WebGPU: Vulkan, Direct3D 12 or Metal).
const GRAPHICS: &str = if cfg!(windows) {
    "onnxruntime_providers_webgpu.dll"
} else if cfg!(target_os = "macos") {
    "libonnxruntime_providers_webgpu.dylib"
} else {
    "libonnxruntime_providers_webgpu.so"
};

/// (The viewer knows this text: src/app/plugins.rs.)
const NO_CARD: &str = "no graphics card found";

/// A file with a model.
#[derive(Clone, Copy)]
pub struct Network {
    pub file: &'static str,
    /// What the processor needs for one run, in bytes, if that is much; 0: little.
    pub memory: u64,
    /// Worth a graphics card.
    pub graphics: bool,
}

struct Loaded {
    session: Session,
    graphics: bool,
}

pub struct Engine {
    environment: Environment,
    models: PathBuf,
    /// Why not the graphics card; "": the user wants the processor.
    refused: Option<String>,
    loaded: BTreeMap<&'static str, Loaded>,
}

impl Engine {
    pub fn start(models: &Path) -> Result<Engine, String> {
        let folder = models.join(FOLDER);
        let environment = ort::init_from(folder.join(LIBRARY)).map_err(|err| err.to_string())?;
        let environment = environment.with_telemetry(false).build().map_err(|err| err.to_string())?;
        let added = environment.register_ep_library("webgpu", folder.join(GRAPHICS));
        let refused = added.err().map(|err| short(&err.to_string()));
        Ok(Engine { environment, models: models.to_path_buf(), refused, loaded: BTreeMap::new() })
    }

    pub fn use_processor(&mut self, wanted: bool) {
        let by_user = self.refused.as_deref() == Some("");
        if wanted && self.refused.is_none() {
            self.refused = Some(String::new());
            self.loaded.clear();
        } else if !wanted && by_user {
            self.refused = None;
            self.loaded.clear();
        }
    }

    pub fn is_on_graphics(&self) -> bool {
        self.refused.is_none()
    }

    /// Why it was the processor, for the user.
    pub fn refusal(&self) -> &str {
        self.refused.as_deref().unwrap_or_default()
    }

    /// Where the models are.
    pub fn folder(&self) -> &Path {
        &self.models
    }

    /// The user has loaded this model down.
    pub fn has(&self, model: Network) -> bool {
        self.models.join(model.file).is_file()
    }

    /// Runs a model with these inputs (shape and values). The result goes into `output`; returns its shape.
    pub fn run(
        &mut self,
        model: Network,
        inputs: &[([usize; 4], &[f32])],
        output: &mut Vec<f32>,
    ) -> Result<Vec<usize>, Stop> {
        self.run_all(model, inputs, &[], std::slice::from_mut(output))
    }

    /// The same for a model with several results: those with these names go into `outputs`; no names: the first one.
    pub fn run_all(
        &mut self,
        model: Network,
        inputs: &[([usize; 4], &[f32])],
        names: &[&str],
        outputs: &mut [Vec<f32>],
    ) -> Result<Vec<usize>, Stop> {
        loop {
            let result =
                self.open(model).and_then(|loaded| Ok(once(&mut loaded.session, inputs, names, outputs)?));
            let on_graphics = self.loaded.get(model.file).is_some_and(|loaded| loaded.graphics);
            match result {
                // Too little memory on the card, a driver that gives up: the processor can do it, too.
                Err(Stop::Failed(why)) if on_graphics => {
                    self.refused = Some(short(&why));
                    self.loaded.clear();
                }
                result => return result,
            }
        }
    }

    fn open(&mut self, model: Network) -> Result<&mut Loaded, Stop> {
        if !self.loaded.contains_key(model.file) {
            let file = self.models.join(model.file);
            let mut loaded = None;
            if self.refused.is_none() && model.graphics {
                match session(&self.environment, &file, true, true) {
                    Ok(session) => loaded = Some(Loaded { session, graphics: true }),
                    Err(why) => self.refused = Some(short(&why)),
                }
            }
            let loaded = match loaded {
                Some(loaded) => loaded,
                None => Loaded {
                    session: session(&self.environment, &file, false, model.memory == 0)?,
                    graphics: false,
                },
            };
            self.loaded.insert(model.file, loaded);
        }
        let loaded = self.loaded.get_mut(model.file).ok_or_else(|| model.file.to_string())?;
        if !loaded.graphics && crate::memory::free().is_some_and(|free| free < model.memory) {
            return Err(Stop::Memory(model.memory));
        }
        Ok(loaded)
    }
}

/// `keep`: the memory of a run stays for the next one. That is faster for many small squares; for a model that sees the whole
/// picture it would be gigabytes.
fn session(environment: &Environment, file: &Path, graphics: bool, keep: bool) -> Result<Session, String> {
    let mut builder = Session::builder(environment)
        .map_err(|err| err.to_string())?
        .with_intra_threads(threads())
        .map_err(|err| err.to_string())?
        // Between two actions it must not keep the processor busy.
        .with_intra_op_spinning(false)
        .map_err(|err| err.to_string())?
        .with_memory_pattern(keep)
        .map_err(|err| err.to_string())?
        .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(keep).build()])
        .map_err(|err| err.to_string())?;
    if graphics {
        // (This part takes exactly one device; which card that is, it decides itself.)
        let device = environment.devices().find(|device| device.hardware_device().ty() == DeviceType::GPU);
        let device = device.ok_or(NO_CARD)?;
        builder = builder.with_devices([device], None).map_err(|err| err.to_string())?;
    }
    builder.commit_from_file(file).map_err(|err| err.to_string())
}

/// All but one, so the rest of the system stays usable.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |all| all.get().saturating_sub(1).clamp(1, 16))
}

fn once(
    session: &mut Session,
    inputs: &[([usize; 4], &[f32])],
    names: &[&str],
    outputs: &mut [Vec<f32>],
) -> Result<Vec<usize>, String> {
    let mut given = Vec::new();
    for (shape, values) in inputs {
        let value = TensorRef::from_array_view((*shape, *values)).map_err(|err| err.to_string())?;
        given.push(ort::session::SessionInputValue::from(value));
    }
    let result = session.run(&given[..]).map_err(|err| err.to_string())?;
    let mut first = Vec::new();
    for (number, output) in outputs.iter_mut().enumerate() {
        let value = match names.get(number) {
            Some(name) => result.get(*name).ok_or_else(|| name.to_string())?,
            None => &result[number],
        };
        let (shape, values) = value.try_extract_tensor::<f32>().map_err(|err| err.to_string())?;
        output.clear();
        output.extend_from_slice(values);
        if number == 0 {
            first = shape.iter().map(|side| usize::try_from(*side).unwrap_or(0)).collect();
        }
    }
    Ok(first)
}

/// The messages of the engine are long: the end says what happened.
fn short(why: &str) -> String {
    let line = why.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("?");
    let from = line.char_indices().rev().nth(159).map_or(0, |(at, _)| at);
    if from == 0 {
        line.to_string()
    } else {
        format!("…{}", &line[from..])
    }
}
