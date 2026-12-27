// The plugins that show documents page by page: programs with a [document] part (docs/plugins.md). One process per plugin
// serves all open files; everything outside this file sees only a `Document` (pdf.rs).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use image::RgbaImage;

use crate::filetypes::{kind_of, usual_ending, Kind};
use crate::messages::{note_if_strange, pack, unpack, DocumentNews, DocumentOrder};
use crate::pdf::{Document, PdfError, PdfInfo, Tile};
use crate::plugins::Plugin;
use crate::shared_memory::SharedMemory;

/// A plugin that is switched on.
#[derive(Debug, PartialEq)]
struct Source {
    id: String,
    program: PathBuf,
    folder: PathBuf,
    /// Endings of file names in lower case.
    types: Vec<String>,
}

static SOURCES: RwLock<Vec<Arc<Source>>> = RwLock::new(Vec::new());
static RUNNING: Mutex<BTreeMap<String, Arc<Process>>> = Mutex::new(BTreeMap::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The plugins that are switched on. True: other files can be shown than before.
pub fn use_plugins(plugins: &[Plugin]) -> bool {
    let new = plugins.iter().filter_map(|plugin| {
        let types = plugin.document.as_ref()?.types.iter().map(|ending| ending.to_lowercase()).collect();
        let (id, folder) = (plugin.id.clone(), plugin.folder.clone());
        Some(Arc::new(Source { id, program: plugin.path().ok()?, folder, types }))
    });
    use_sources(new.collect())
}

fn use_sources(new: Vec<Arc<Source>>) -> bool {
    // (A program without a viewer that talks to it ends.)
    lock(&RUNNING).retain(|id, _| new.iter().any(|source| source.id == *id));
    let mut sources = SOURCES.write().unwrap_or_else(PoisonError::into_inner);
    let other = *sources != new;
    *sources = new;
    other
}

fn source_of(ending: &str) -> Option<Arc<Source>> {
    let sources = SOURCES.read().unwrap_or_else(PoisonError::into_inner);
    sources.iter().find(|source| source.types.iter().any(|known| known == ending)).cloned()
}

/// A plugin shows files with this name.
pub fn can_be_shown(path: &Path) -> bool {
    usual_ending(path).is_some_and(|ending| source_of(&ending).is_some())
}

/// The endings of the files that can be shown now, with those that the user has added.
pub fn endings() -> Vec<String> {
    let mut endings = crate::filetypes::endings(&[Kind::Document]);
    endings.retain(|ending| can_be_shown(Path::new(&format!("a.{ending}"))));
    endings
}

/// Opens a file; waits for the plugin, so not on the UI thread.
pub fn open(path: &Path, password: &str) -> Result<Box<dyn Document>, PdfError> {
    // A PDF without the ending of one: known by its content (`pdf::is_document`).
    let ending = match kind_of(path) {
        Some(Kind::Document) => usual_ending(path).unwrap_or_default(),
        _ => "pdf".into(),
    };
    let source = source_of(&ending).ok_or(PdfError::NoPlugin)?;
    // The program may just have ended, because it had nothing to do.
    let mut result = Remote::open(&source, path, password);
    if matches!(result, Err(PdfError::Gone)) {
        result = Remote::open(&source, path, password);
    }
    result.map(|document| Box::new(document) as Box<dyn Document>)
}

// ---------------------------------------------------------------------------------------------------------------
// The program

type Answers = Arc<Mutex<HashMap<u64, Sender<DocumentNews>>>>;

struct Process {
    input: Mutex<ChildStdin>,
    child: Mutex<Child>,
    /// Who waits for what the program says about its file.
    waiting: Answers,
}

impl Process {
    fn start(source: &Source) -> std::io::Result<Process> {
        let mut command = crate::plugins::command(&source.program, &source.folder);
        let mut child = crate::plugins::spawn(command.stdin(Stdio::piped()).stdout(Stdio::piped()))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        };
        let waiting = Answers::default();
        let answers = Arc::clone(&waiting);
        std::thread::Builder::new().name("documents".into()).spawn(move || {
            let mut output = BufReader::new(output);
            let mut line = Vec::new();
            while output.read_until(b'\n', &mut line).is_ok_and(|count| count > 0) {
                match unpack::<DocumentNews>(&line) {
                    Some(news) => {
                        if let Some(to) = lock(&answers).get(&news.id()) {
                            let _ = to.send(news);
                        }
                    }
                    None => note_if_strange(&line),
                }
                line.clear();
            }
            // It has ended: nobody waits for ever.
            lock(&answers).clear();
        })?;
        Ok(Process { input: Mutex::new(input), child: Mutex::new(child), waiting })
    }

    fn has_ended(&self) -> bool {
        !matches!(lock(&self.child).try_wait(), Ok(None))
    }

    fn tell(&self, order: &DocumentOrder) -> bool {
        let mut input = lock(&self.input);
        input.write_all(&pack(order)).and_then(|()| input.flush()).is_ok()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let mut child = lock(&self.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// The running program of a plugin, started if there is none.
fn process_of(source: &Source) -> Result<Arc<Process>, PdfError> {
    let mut running = lock(&RUNNING);
    if let Some(process) = running.get(&source.id).filter(|process| !process.has_ended()) {
        return Ok(Arc::clone(process));
    }
    let process = Process::start(source).map_err(|err| PdfError::Io(err.to_string()))?;
    let process = Arc::new(process);
    running.insert(source.id.clone(), Arc::clone(&process));
    Ok(process)
}

/// Ends the program of this plugin and waits for it, so that its files can be replaced.
pub fn stop(id: &str) {
    if let Some(process) = lock(&RUNNING).remove(id) {
        let mut child = lock(&process.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// The end of this program.
pub fn end() {
    lock(&RUNNING).clear();
}

// ---------------------------------------------------------------------------------------------------------------
// A file

/// A file that is open in the program of a plugin.
struct Remote {
    process: Arc<Process>,
    id: u64,
    info: PdfInfo,
    answers: Receiver<DocumentNews>,
    /// Where the pieces are drawn, and how large that is.
    memory: RefCell<Option<(SharedMemory, usize)>>,
}

impl Remote {
    fn open(source: &Source, path: &Path, password: &str) -> Result<Remote, PdfError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let process = process_of(source)?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (sender, answers) = channel();
        lock(&process.waiting).insert(id, sender);
        let mut remote =
            Remote { process, id, info: PdfInfo::default(), answers, memory: RefCell::default() };
        let order = DocumentOrder::Open { id, file: path.into(), password: password.into() };
        if !remote.process.tell(&order) || remote.process.has_ended() {
            return Err(PdfError::Gone);
        }
        let (title, author, pages) = match remote.answers.recv().map_err(|_| PdfError::Gone)? {
            DocumentNews::Opened { title, author, pages, .. } => (title, author, pages),
            DocumentNews::Refused { reason, detail, .. } => {
                return Err(match reason.as_str() {
                    "password" => PdfError::Password,
                    "encryption" => PdfError::Encryption,
                    "too-large" => PdfError::TooLarge,
                    "io" => PdfError::Io(detail),
                    _ => PdfError::Damaged,
                });
            }
            _ => return Err(PdfError::Damaged),
        };
        if pages.is_empty() || !pages.iter().flatten().all(|side| side.is_finite() && *side > 0.0) {
            return Err(PdfError::Damaged);
        }
        remote.info = PdfInfo { pages: pages.into_iter().map(|[w, h]| (w, h)).collect(), title, author };
        Ok(remote)
    }

    /// The first answer that this takes; None: the program is gone.
    fn answer<T>(&self, take: impl Fn(DocumentNews) -> Option<T>) -> Option<T> {
        std::iter::from_fn(|| self.answers.recv().ok()).find_map(take)
    }

    fn piece(&self, tile: Tile) -> Option<RgbaImage> {
        let count = tile.w as usize * tile.h as usize * 4;
        let mut memory = self.memory.borrow_mut();
        if memory.as_ref().is_none_or(|(_, length)| *length < count) {
            *memory = Some((SharedMemory::create(count).ok()?, count));
        }
        let (memory, length) = memory.as_ref()?;
        let order = DocumentOrder::Draw {
            id: self.id,
            memory: memory.name().into(),
            length: *length,
            page: tile.page,
            page_width: tile.page_w,
            page_height: tile.page_h,
            x: tile.x,
            y: tile.y,
            width: tile.w,
            height: tile.h,
        };
        let drawn = |news| match news {
            DocumentNews::Drawn { done, .. } => Some(done),
            _ => None,
        };
        if !self.process.tell(&order) || !self.answer(drawn)? {
            return None;
        }
        // SAFETY: the program has finished this piece, and draws the next one only when it is told to.
        RgbaImage::from_raw(tile.w, tile.h, unsafe { memory.bytes(0, count) }.to_vec())
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        lock(&self.process.waiting).remove(&self.id);
        self.process.tell(&DocumentOrder::Close { id: self.id });
    }
}

impl Document for Remote {
    fn info(&self) -> &PdfInfo {
        &self.info
    }

    fn draw(&self, next: &mut dyn FnMut() -> Option<Tile>, done: &mut dyn FnMut(Tile, Option<RgbaImage>)) {
        while let Some(tile) = next() {
            done(tile, self.piece(tile));
        }
    }

    fn text(&self, page: usize) -> Option<String> {
        if !self.process.tell(&DocumentOrder::Text { id: self.id, page }) {
            return None;
        }
        self.answer(|news| match news {
            DocumentNews::Text { text, .. } => Some(text),
            _ => None,
        })?
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The plugin that was built with the tests (`cargo build --workspace --bins`).
    fn built(id: &str) -> Source {
        let name = format!("pdf-djvu{}", std::env::consts::EXE_SUFFIX);
        // (In a folder above the program of the tests.)
        let tests = std::env::current_exe().unwrap();
        let found = tests.ancestors().skip(1).map(|dir| dir.join(&name)).find(|file| file.is_file());
        let program = found.expect("first: cargo build --workspace --bins");
        let folder = program.parent().unwrap().to_path_buf();
        Source { id: id.into(), program, folder, types: ["pdf", "djvu", "djv"].map(String::from).to_vec() }
    }

    /// From now on it shows the documents of all tests.
    pub(crate) fn use_built_plugin() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            use_sources(vec![Arc::new(built("pdf-djvu"))]);
        });
    }

    #[test]
    fn several_files_are_open_at_once_and_the_program_comes_back() {
        // (A program of its own: it is killed here. The others first: whoever changes the plugins ends unknown ones.)
        use_built_plugin();
        let source = built("trial");
        let folder = crate::test_fixtures::temp_dir("documents");
        let files = [(100, 200), (300, 50)].map(|size| {
            let file = folder.join(format!("a {}.pdf", size.0));
            std::fs::write(&file, crate::pdf::tests::sample(&[size])).unwrap();
            file
        });
        let open = |file: &Path| Remote::open(&source, file, "").unwrap();
        let (one, two) = (open(&files[0]), open(&files[1]));
        assert_eq!((one.info().pages[0], two.info().pages[0]), ((100.0, 200.0), (300.0, 50.0)));
        assert!(Arc::ptr_eq(&one.process, &two.process));
        let tile = |page_w, page_h| Tile { page: 0, page_w, page_h, x: 0, y: 0, w: page_w, h: page_h };
        let drawn = |document: &Remote, tile: Tile| {
            let (mut wanted, mut got) = (Some(tile), None);
            document.draw(&mut || wanted.take(), &mut |_, picture| got = picture);
            got
        };
        assert_eq!(drawn(&two, tile(600, 100)).unwrap().get_pixel(5, 5).0, [0, 0, 0, 255]);
        assert_eq!(drawn(&one, tile(100, 200)).unwrap().get_pixel(50, 100).0, [255; 4]);
        assert_eq!(one.text(0), None);
        // The program is ended from outside: what was open gives nothing more, a new file starts it again.
        lock(&one.process.child).kill().unwrap();
        assert!(drawn(&one, tile(100, 200)).is_none());
        for _ in 0..100 {
            if one.process.has_ended() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(open(&files[0]).info().pages.len(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
