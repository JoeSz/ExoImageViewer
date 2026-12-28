// Setting up ComfyUI with the model FLUX.2 klein, all of it after one question: "uv" (a small program that brings Python and
// its packages), the source of ComfyUI, PyTorch for the graphics card, and the three files of the model. Everything lies in one
// folder of its own; nothing of the system is changed. The window's part: app/image_editor.rs.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::models::{load_file, load_onward, ModelFile, STOPPED};

/// The version of ComfyUI that this was tried with, and the day of its packages: later ones are not taken.
const VERSION: &str = "0.50.0";
const PACKAGES_UNTIL: &str = "2026-12-28T00:00:00Z";
/// (Not newer: there have to be ready packages for it.)
const PYTHON: &str = "3.13";
/// The model in the folder of ComfyUI.
pub const MODEL: &str = "flux-2-klein-4b-fp8.safetensors";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Card {
    Nvidia,
    Amd,
    Apple,
    /// None that helps: it would draw for many minutes.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Program,
    /// Python, PyTorch and the other packages.
    Packages,
    Model,
}

/// What the graphics card needs: the place of PyTorch, its versions, and how much comes and stays (measured or known sizes).
struct Torch {
    index: &'static str,
    packages: [&'static str; 3],
    download: u64,
    installed: u64,
}

fn torch(card: Card) -> Torch {
    let of = |index, packages, download, installed| Torch { index, packages, download, installed };
    match card {
        Card::Nvidia => of(
            "https://download.pytorch.org/whl/cu130",
            ["torch==2.14.1+cu130", "torchvision==0.29.1+cu130", "torchaudio==2.11.0+cu130"],
            if cfg!(windows) { 2_800_000_000 } else { 3_600_000_000 },
            7_400_000_000,
        ),
        Card::Amd => of(
            "https://download.pytorch.org/whl/rocm7.2",
            ["torch==2.14.1+rocm7.2", "torchvision==0.29.1+rocm7.2", "torchaudio==2.11.0+rocm7.2"],
            7_000_000_000,
            20_000_000_000,
        ),
        Card::Apple => of(
            "https://pypi.org/simple",
            ["torch==2.14.1", "torchvision==0.29.1", "torchaudio==2.11.0"],
            900_000_000,
            2_500_000_000,
        ),
        Card::None => of(
            "https://download.pytorch.org/whl/cpu",
            ["torch==2.14.1+cpu", "torchvision==0.29.1+cpu", "torchaudio==2.11.0+cpu"],
            1_000_000_000,
            3_000_000_000,
        ),
    }
}

/// The graphics card of this computer, without starting anything that takes long.
pub fn card() -> Card {
    if cfg!(target_os = "macos") {
        return if cfg!(target_arch = "aarch64") { Card::Apple } else { Card::None };
    }
    let there = |path: &str| Path::new(path).exists();
    if cfg!(windows) {
        let system =
            std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        // (ComfyUI for AMD on Windows needs other packages: not yet.)
        return if system.join("System32/nvidia-smi.exe").is_file() { Card::Nvidia } else { Card::None };
    }
    if there("/proc/driver/nvidia/version") || there("/usr/lib/wsl/lib/nvidia-smi") {
        return Card::Nvidia;
    }
    let maker = |card: std::fs::DirEntry| std::fs::read_to_string(card.path().join("device/vendor")).ok();
    let cards = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().filter_map(maker);
    if there("/dev/kfd") && cards.into_iter().any(|maker| maker.trim() == "0x1002") {
        return Card::Amd;
    }
    Card::None
}

fn file(name: &str, address: &str, size: u64, sha256: &str) -> ModelFile {
    ModelFile {
        system: String::new(),
        name: name.into(),
        address: address.into(),
        size,
        sha256: sha256.into(),
        part: None,
    }
}

/// None: there is no "uv" for this system.
fn uv() -> Option<ModelFile> {
    let from = |name: &str, size, sum| {
        let address = format!("https://github.com/astral-sh/uv/releases/download/0.14.0/{name}");
        Some(file(name, &address, size, sum))
    };
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => from(
            "uv-x86_64-unknown-linux-gnu.tar.gz",
            17_300_110,
            "5ef099434875a9c9178db4c6d058b829f9b0619aaf9258ee38dec848acc216b9",
        ),
        ("windows", "x86_64") => from(
            "uv-x86_64-pc-windows-msvc.zip",
            15_809_813,
            "4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f",
        ),
        ("macos", "aarch64") => from(
            "uv-aarch64-apple-darwin.tar.gz",
            14_761_448,
            "9f29a3f22aff771cb5695eb5e3f77e359177e6d09ea0278b0aa3928ec6b63fb1",
        ),
        _ => None,
    }
}

fn source() -> ModelFile {
    file(
        "comfyui.tar.gz",
        &format!("https://github.com/Comfy-Org/ComfyUI/archive/refs/tags/v{VERSION}.tar.gz"),
        13_270_364,
        "c191c43fdf60f40005f546c9a7c4e140a576fc6e655269049ab58264eaba80cb",
    )
}

/// Always these states of the files, whatever their owners put there later. (Their places in a folder for models of ComfyUI.)
fn model() -> [ModelFile; 3] {
    let parts = "https://huggingface.co/Comfy-Org/Flux-2-Klein-4B/resolve/5b3abca5c0dc1ecd4eaf3340868d09063fc1c965/split_files";
    [
        file(
            &format!("diffusion_models/{MODEL}"),
            &format!("https://huggingface.co/black-forest-labs/FLUX.2-klein-4b-fp8/resolve/5b4408e59397a4a37ccb46afe426d8ed86379441/{MODEL}"),
            4_070_624_520,
            "97ed34fe0567e436200f2faee3939b88f2b5d99f8af2a4dc16532c4245c0ccb6",
        ),
        file(
            "text_encoders/qwen_3_4b_fp4_flux2.safetensors",
            &format!("{parts}/text_encoders/qwen_3_4b_fp4_flux2.safetensors"),
            3_848_213_998,
            "3eab03a77adb0ee5304a4e677d5c10ac22f9049c1d7c894adca4f8bb39206ca8",
        ),
        file(
            "vae/flux2-vae.safetensors",
            &format!("{parts}/vae/flux2-vae.safetensors"),
            336_211_292,
            "868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3",
        ),
    ]
}

/// Only what the question needs: how much is loaded down, and how much room it takes.
pub struct Sizes {
    pub download: u64,
    pub room: u64,
}

/// What is missing of the model in this folder, in bytes.
pub fn model_size(models: &Path) -> u64 {
    model().iter().filter(|file| !file.is_there(models)).map(|file| file.size).sum()
}

/// `models`: where the model goes; None: without one.
pub fn sizes(card: Card, models: Option<&Path>) -> Sizes {
    let model = models.map_or(0, model_size);
    let torch = torch(card);
    // (While it is set up the packages are there twice at most in part: they are linked, not copied.)
    Sizes { download: model + torch.download, room: model + torch.installed + 500_000_000 }
}

/// It can be set up on this system.
pub fn is_possible() -> bool {
    uv().is_some()
}

fn program(folder: &Path) -> PathBuf {
    folder.join("app")
}

/// The folder for its models if nothing else is said.
pub fn own_models(folder: &Path) -> PathBuf {
    program(folder).join("models")
}

/// The file that starts it.
pub fn starter(folder: &Path) -> PathBuf {
    program(folder).join("main.py")
}

/// What a file has on the disk. ("uv" gives its files their full length before anything is in them.)
fn written(about: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(about) * 512;
    #[cfg(not(unix))]
    about.len()
}

/// How much lies in a folder. (Files that are linked twice count once for each name: only good for a bar.)
fn size_of(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    let size = |entry: std::fs::DirEntry| match entry.file_type() {
        Ok(kind) if kind.is_dir() => size_of(&entry.path()),
        Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |about| written(&about)),
        _ => 0,
    };
    entries.flatten().map(size).sum()
}

/// The room that is left on the disk of this folder (or of the one in which it will be made).
pub fn free_room(folder: &Path) -> Option<u64> {
    let there = folder.ancestors().find(|folder| folder.is_dir())?;
    #[cfg(unix)]
    {
        let path = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(there.as_os_str())).ok()?;
        // SAFETY: a path that ends with 0, and room for the answer, which is only read if the call has filled it.
        let about = unsafe {
            let mut about = std::mem::zeroed::<libc::statvfs>();
            (libc::statvfs(path.as_ptr(), &mut about) == 0).then_some(about)?
        };
        #[allow(clippy::unnecessary_cast)]
        Some(about.f_bavail as u64 * about.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let path: Vec<u16> =
            std::os::windows::ffi::OsStrExt::encode_wide(there.as_os_str()).chain([0]).collect();
        let mut free = 0;
        // SAFETY: a path that ends with 0, and room for one number.
        let good = unsafe {
            GetDiskFreeSpaceExW(path.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
        };
        (good != 0).then_some(free)
    }
}

/// Written at the end of the packages: they are not loaded again if only the model was missing.
fn mark(folder: &Path) -> PathBuf {
    folder.join("set-up-by-exoimageviewer.txt")
}

fn about(card: Card) -> String {
    format!("ComfyUI {VERSION}, {}\n", torch(card).packages[0])
}

pub fn is_there(folder: &Path) -> bool {
    mark(folder).is_file() && starter(folder).is_file()
}

/// The file from which ComfyUI reads that there is another folder for models. (JSON texts are YAML, too.)
fn paths(models: &Path) -> String {
    let kinds =
        ["checkpoints", "diffusion_models", "text_encoders", "vae", "loras", "controlnet", "upscale_models"];
    let base = serde_json::Value::from(models.display().to_string());
    let list: String = kinds.iter().map(|kind| format!("    {kind}: {kind}/\n")).collect();
    format!("# Written by ExoImageViewer.\nexoimageviewer:\n    base_path: {base}\n{list}")
}

/// The three files of the model. What is there already is not loaded again. Waits: not on the UI thread.
pub fn load_model(models: &Path, report: &dyn Fn(Step, u64, u64), stop: &AtomicBool) -> Result<(), String> {
    let files = model();
    let all = files.iter().map(|file| file.size).sum();
    let mut before = 0;
    for file in &files {
        if !file.is_there(models) {
            load_onward(file, models, &|loaded| report(Step::Model, before + loaded, all), stop)?;
        }
        before += file.size;
    }
    Ok(())
}

/// All of it. What is there already stays; after an interruption it goes on. Waits: not on the UI thread.
/// `models`: the folder for models; `report`: the step, and how many bytes of how many.
pub fn run(
    folder: &Path,
    card: Card,
    models: &Path,
    with_model: bool,
    report: &dyn Fn(Step, u64, u64),
    stop: &AtomicBool,
) -> Result<(), String> {
    let app = program(folder);
    let ready = std::fs::read_to_string(mark(folder)).is_ok_and(|text| text == about(card));
    if !(ready && is_there(folder)) {
        let work = folder.join("setup");
        let make = |folder: &Path| {
            std::fs::create_dir_all(folder).map_err(|err| format!("{}: {err}", folder.display()))
        };
        make(&work)?;
        let tool = uv().ok_or("not for this system")?;
        let source = source();
        let all = tool.size + source.size;
        load_file(&tool, &work, &|loaded| report(Step::Program, loaded, all), stop)?;
        load_file(&source, &work, &|loaded| report(Step::Program, tool.size + loaded, all), stop)?;
        let program = unpack_tool(&work.join(&tool.name), &work)?;
        // (An older source is replaced; models, pictures and additions of the user lie beside it and stay.)
        unpack(&work.join(&source.name), &app)?;
        packages(&program, &work, &app, card, report, stop)?;
        std::fs::write(mark(folder), about(card)).map_err(|err| err.to_string())?;
        // Everything in it was only for this.
        let _ = std::fs::remove_dir_all(&work);
    }
    if *models != own_models(folder) {
        std::fs::create_dir_all(models).map_err(|err| format!("{}: {err}", models.display()))?;
        std::fs::write(app.join("extra_model_paths.yaml"), paths(models)).map_err(|err| err.to_string())?;
    }
    if with_model {
        load_model(models, report, stop)?;
    }
    Ok(())
}

/// The files of a .tar.gz without its outermost folder. Only plain files and folders, and only inside of `to`.
fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    let said = |err: std::io::Error| err.to_string();
    let file = std::io::BufReader::new(std::fs::File::open(archive).map_err(said)?);
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in archive.entries().map_err(said)? {
        let mut entry = entry.map_err(said)?;
        let inside: PathBuf = entry.path().map_err(said)?.components().skip(1).collect();
        let plain = inside.components().all(|part| matches!(part, std::path::Component::Normal(_)));
        let kind = entry.header().entry_type();
        if inside.as_os_str().is_empty() || !plain || !(kind.is_file() || kind.is_dir()) {
            continue;
        }
        let place = to.join(inside);
        if kind.is_dir() {
            std::fs::create_dir_all(&place).map_err(said)?;
            continue;
        }
        if let Some(folder) = place.parent() {
            std::fs::create_dir_all(folder).map_err(said)?;
        }
        entry.unpack(&place).map_err(said)?;
    }
    Ok(())
}

fn unpack_tool(archive: &Path, work: &Path) -> Result<PathBuf, String> {
    let to = work.join("uv");
    if archive.extension().is_some_and(|ending| ending == "zip") {
        std::fs::create_dir_all(&to).map_err(|err| err.to_string())?;
        let file = std::fs::File::open(archive).map_err(|err| err.to_string())?;
        crate::update::unzip(file, &to)?;
    } else {
        unpack(archive, &to)?;
    }
    let program = to.join(if cfg!(windows) { "uv.exe" } else { "uv" });
    if program.is_file() {
        Ok(program)
    } else {
        Err(program.display().to_string())
    }
}

/// Python and everything that ComfyUI needs, into its own folder.
fn packages(
    uv: &Path,
    work: &Path,
    app: &Path,
    card: Card,
    report: &dyn Fn(Step, u64, u64),
    stop: &AtomicBool,
) -> Result<(), String> {
    let (own, cache) = (app.join("venv"), work.join("cache"));
    let python = own.join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
    let torch = torch(card);
    let watch = || report(Step::Packages, size_of(&cache).min(torch.installed), torch.installed);
    let run = |arguments: &[&std::ffi::OsStr]| {
        let mut command = Command::new(uv);
        command.args(arguments);
        // Nothing of the user's own settings, and nothing outside of this folder.
        for name in [
            "UV_INDEX_URL",
            "UV_EXTRA_INDEX_URL",
            "UV_DEFAULT_INDEX",
            "UV_INDEX",
            "VIRTUAL_ENV",
            "PYTHONHOME",
            "PYTHONPATH",
        ] {
            command.env_remove(name);
        }
        command
            .env("UV_NO_CONFIG", "1")
            .env("UV_NO_PROGRESS", "1")
            .env("UV_CACHE_DIR", &cache)
            .env("UV_PYTHON_INSTALL_DIR", app.join("python"))
            .env("UV_PYTHON_PREFERENCE", "only-managed")
            .env("UV_HTTP_TIMEOUT", "120");
        // (Large packages do not belong into the memory, where /tmp often is.)
        for name in ["TMPDIR", "TMP", "TEMP"] {
            command.env(name, work);
        }
        attend(command, &watch, stop)
    };
    let text = |text: &'static str| std::ffi::OsStr::new(text);
    if !python.is_file() {
        run(&[text("venv"), text("--python"), text(PYTHON), own.as_os_str()])?;
    }
    let install = [
        text("pip"),
        text("install"),
        text("--python"),
        python.as_os_str(),
        text("--only-binary"),
        text(":all:"),
    ];
    let mut graphics = install.to_vec();
    graphics.extend([text("--index-url"), text(torch.index)]);
    graphics.extend(torch.packages.map(text));
    run(&graphics)?;
    let list = app.join("requirements.txt");
    let mut others = install.to_vec();
    others.extend([text("--exclude-newer"), text(PACKAGES_UNTIL), text("-r"), list.as_os_str()]);
    run(&others)
}

/// Runs a program to its end, or ends it when the user stops. Its last line says why it has failed.
fn attend(mut command: Command, watch: &dyn Fn(), stop: &AtomicBool) -> Result<(), String> {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let mut child = command.spawn().map_err(|err| err.to_string())?;
    let last = Arc::new(Mutex::new(String::new()));
    let reader = child.stderr.take().map(|errors| {
        let last = Arc::clone(&last);
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(errors).lines().map_while(Result::ok) {
                let line = line.trim().chars().take(300).collect::<String>();
                if let (false, Ok(mut last)) = (line.is_empty(), last.lock()) {
                    *last = line;
                }
            }
        })
    });
    let status = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(STOPPED.into());
        }
        if let Some(status) = child.try_wait().map_err(|err| err.to_string())? {
            break status;
        }
        watch();
        std::thread::sleep(Duration::from_millis(700));
    };
    let _ = reader.map(std::thread::JoinHandle::join);
    if status.success() {
        return Ok(());
    }
    let last = last.lock().map(|last| last.clone()).unwrap_or_default();
    Err(if last.is_empty() { status.to_string() } else { last })
}

/// All of it goes, also what the user has put there. Only a folder that was made here.
pub fn remove(folder: &Path) -> std::io::Result<()> {
    if !mark(folder).is_file() {
        return Err(std::io::Error::other(folder.display().to_string()));
    }
    std::fs::remove_dir_all(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::temp_dir;

    #[test]
    fn the_source_is_unpacked_without_its_outer_folder() {
        let folder = temp_dir("comfy-unpack");
        let mut pack =
            tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut add = |name: &str, content: &[u8]| {
            let mut head = tar::Header::new_gnu();
            // (Written directly: the crate refuses to make a bad one.)
            head.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            head.set_size(content.len() as u64);
            head.set_mode(0o644);
            head.set_cksum();
            pack.append(&head, content).unwrap();
        };
        add("ComfyUI-1/main.py", b"print()");
        add("ComfyUI-1/comfy/a.py", b"a");
        add("ComfyUI-1/../../outside.py", b"bad");
        let archive = folder.join("a.tar.gz");
        std::fs::write(&archive, pack.into_inner().unwrap().finish().unwrap()).unwrap();
        let app = folder.join("in/app");
        unpack(&archive, &app).unwrap();
        assert_eq!(std::fs::read(app.join("main.py")).unwrap(), b"print()");
        assert_eq!(std::fs::read(app.join("comfy/a.py")).unwrap(), b"a");
        assert!(!folder.join("outside.py").exists() && !folder.join("in/outside.py").exists());
    }

    #[test]
    fn another_folder_for_models() {
        let text = paths(Path::new("/home/a \"b\"/ai/comfyui"));
        assert!(text.contains("exoimageviewer:\n    base_path: \"/home/a \\\"b\\\"/ai/comfyui\"\n    checkpoints: checkpoints/\n"));
        assert!(text.contains("    text_encoders: text_encoders/\n"));
    }

    #[test]
    fn only_its_own_folder_is_removed() {
        let folder = temp_dir("comfy-remove");
        std::fs::write(folder.join("a"), "x").unwrap();
        assert!(remove(&folder).is_err() && folder.join("a").is_file());
        std::fs::write(mark(&folder), about(Card::None)).unwrap();
        remove(&folder).unwrap();
        assert!(!folder.exists());
    }

    #[test]
    fn sizes_and_room() {
        let folder = temp_dir("comfy-sizes");
        let sizes = sizes(Card::Nvidia, Some(&folder));
        assert!(sizes.download > 11_000_000_000 && sizes.room > sizes.download);
        assert!(free_room(&folder.join("not/there/yet")).is_some_and(|free| free > 0));
        for file in model().into_iter().chain([source()]).chain(uv()) {
            assert!(file.address.starts_with("https://") && file.sha256.len() == 64, "{}", file.name);
        }
    }

    /// The real thing, by hand: EXOIMAGEVIEWER_SETUP = an empty folder.
    #[test]
    #[ignore = "loads many gigabytes"]
    fn everything_is_set_up() {
        let folder = PathBuf::from(std::env::var_os("EXOIMAGEVIEWER_SETUP").unwrap());
        let last = std::cell::Cell::new((Step::Program, -1));
        let began = std::time::Instant::now();
        let report = |step, loaded: u64, all: u64| {
            let now = (step, (loaded * 20 / all.max(1)) as i32);
            if last.replace(now) != now {
                eprintln!("{:4} s  {step:?} {} %", began.elapsed().as_secs(), now.1 * 5);
            }
        };
        let models = std::env::var_os("EXOIMAGEVIEWER_SETUP_MODELS")
            .map_or_else(|| own_models(&folder), PathBuf::from);
        run(&folder, card(), &models, true, &report, &AtomicBool::new(false)).unwrap();
        assert!(is_there(&folder) && starter(&folder).is_file() && !folder.join("setup").exists());
        assert_eq!(sizes(card(), Some(&models)).download, torch(card()).download);
        eprintln!("{} bytes in all", size_of(&folder));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_attended() {
        let shell = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            command
        };
        let (stop, go) = (AtomicBool::new(true), AtomicBool::new(false));
        assert_eq!(attend(shell("exit 0"), &|| (), &go), Ok(()));
        assert_eq!(
            attend(shell("echo one >&2; echo no room >&2; exit 2"), &|| (), &go),
            Err("no room".into())
        );
        assert_eq!(attend(shell("exec sleep 60"), &|| (), &stop), Err(STOPPED.into()));
    }
}
