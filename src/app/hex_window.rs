// The window with the bytes of the file on the screen (round 4, task 48). It may stay open beside the main window and
// follows it to the next image. Reading and searching: src/hex.rs; changing the bytes: src/hex_edit.rs. A file is only
// written with "Save", and never while it is another one than the one that was changed here.

use super::*;
use crate::hex::{self, Content, Edits, HexFile, Part, PER_ROW};
use crate::{HexPart, HexRow, HexSpan, HexWindow};

/// More than this is not copied at once.
const MOST_COPIED: u64 = 4 << 20;
/// More than this is not set to 0 at once.
const MOST_ZEROS: u64 = 64 << 20;
/// The colour of changed bytes (HexColours in ui/hex_window.slint).
const CHANGED: i32 = 7;

/// The questions of the window (`question` in ui/hex_window.slint).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Question {
    None = 0,
    /// Overwrite the file, or make another one?
    Save = 1,
    /// Something is not saved.
    Unsaved = 2,
    /// The file was changed by somebody else; the changes here do not fit any more.
    Other = 3,
}

/// What comes after the question about unsaved changes.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum After {
    #[default]
    Nothing,
    /// Only looking again.
    Look,
    Close,
    Quit,
}

#[derive(Default)]
struct Shown {
    path: PathBuf,
    len: u64,
    parts: Vec<Part>,
    /// The first line that is to be seen.
    top: u64,
    /// The chosen bytes: where choosing began, and where it is now.
    chosen: (u64, u64),
    /// Some: the bytes can be changed.
    edits: Option<Edits>,
    /// Time and size of the file when that began.
    stamp: Option<(SystemTime, u64)>,
    /// Typed bytes push the others on instead of taking their places.
    insert: bool,
    /// Typing goes into the column of the text.
    in_text: bool,
    /// The first digit of the byte was typed.
    half: bool,
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let about = std::fs::metadata(path).ok()?;
    Some((about.modified().ok()?, about.len()))
}

impl Shown {
    fn range(&self) -> (u64, u64) {
        (self.chosen.0.min(self.chosen.1), self.chosen.0.max(self.chosen.1))
    }

    fn rows(&self) -> u64 {
        // While changing it there is a place behind the last byte.
        (self.len + u64::from(self.edits.is_some())).div_ceil(PER_ROW)
    }

    fn content(&self) -> Option<Content> {
        self.edits.as_ref().map(Edits::content)
    }

    fn open(&self) -> std::io::Result<HexFile> {
        HexFile::with(&self.path, self.content())
    }

    fn is_changed(&self) -> bool {
        self.edits.as_ref().is_some_and(Edits::is_changed)
    }

    /// How many bytes are chosen; 0 behind the last one.
    fn count(&self) -> u64 {
        let (first, last) = self.range();
        (last + 1).min(self.len).saturating_sub(first)
    }

    /// Other bytes in place of `count` from `at` on; then the place `next` is chosen.
    fn put(&mut self, at: u64, count: u64, bytes: &[u8], next: u64, join: bool, lines: u64) {
        let chosen = self.chosen;
        let Some(edits) = &mut self.edits else { return };
        edits.replace(at, count, bytes, chosen, join);
        self.len = edits.len();
        self.choose(next, next, lines);
    }

    /// Typed letters: digits in the column of the bytes, anything in that of the text.
    fn type_in(&mut self, text: &str, lines: u64) {
        let (at, count) = (self.range().0, self.count());
        if self.in_text {
            self.put_bytes(text.as_bytes(), lines);
            return;
        }
        let Some(digit) = text.chars().next().and_then(|c| c.to_digit(16)).map(|digit| digit as u8) else {
            return;
        };
        if self.half {
            let byte = self.byte(at) & 0xF0 | digit;
            self.put(at, 1, &[byte], at + 1, true, lines);
            return;
        }
        // The other digit of the byte stays until it is typed, too.
        let (old, count) = match (self.insert, count) {
            (false, 0) => return,
            (false, _) => (self.byte(at) & 0x0F, 1),
            (true, count) => (0, if count > 1 { count } else { 0 }),
        };
        self.put(at, count, &[digit << 4 | old], at, false, lines);
        self.half = true;
    }

    /// Pasted, or typed as text.
    fn put_bytes(&mut self, bytes: &[u8], lines: u64) {
        let (at, count) = (self.range().0, self.count());
        let (bytes, count) = if self.insert {
            (bytes, if count > 1 { count } else { 0 })
        } else {
            // The file keeps its size.
            let room = usize::try_from(self.len.saturating_sub(at)).unwrap_or(usize::MAX);
            let bytes = &bytes[..bytes.len().min(room)];
            (bytes, bytes.len() as u64)
        };
        if !bytes.is_empty() {
            self.put(at, count, bytes, at + bytes.len() as u64, false, lines);
        }
    }

    /// The Delete key, or Backspace (`back`). False: too much at once.
    fn delete(&mut self, back: bool, lines: u64) -> bool {
        let (mut at, mut count) = (self.range().0, self.count());
        if back && count <= 1 {
            if at == 0 {
                return true;
            }
            (at, count) = (at - 1, 1);
            if !self.insert {
                // The byte before keeps its value.
                self.choose(at, at, lines);
                return true;
            }
        }
        if self.insert {
            self.put(at, count, &[], at, false, lines);
        } else if count > MOST_ZEROS {
            return false;
        } else {
            self.put(at, count, &vec![0; count as usize], at, false, lines);
        }
        true
    }

    fn undo(&mut self, again: bool, lines: u64) {
        let chosen = self.chosen;
        let Some(edits) = &mut self.edits else { return };
        let then = if again { edits.redo(chosen) } else { edits.undo(chosen) };
        self.len = edits.len();
        if let Some((first, last)) = then {
            self.choose(first, last, lines);
        }
    }

    fn byte(&self, at: u64) -> u8 {
        let read = self.open().and_then(|mut file| file.read_at(at, 1));
        read.ok().and_then(|bytes| bytes.first().copied()).unwrap_or_default()
    }

    /// The last line may stand at the bottom, not higher.
    fn last_top(&self, lines: u64) -> u64 {
        self.rows().saturating_sub(lines)
    }

    /// Chooses the bytes and scrolls to them if they are not to be seen.
    fn choose(&mut self, first: u64, last: u64, lines: u64) {
        let most = if self.edits.is_some() { self.len } else { self.len.saturating_sub(1) };
        self.chosen = (first.min(most), last.min(most));
        self.half = false;
        let row = self.chosen.1 / PER_ROW;
        if row < self.top || row >= self.top + lines {
            // Some lines before it for the look around, but only after a jump.
            let near = row + 1 == self.top || row == self.top + lines;
            self.top = match near {
                true if row < self.top => row,
                true => row + 1 - lines,
                false => row.saturating_sub(lines / 4),
            };
        }
        self.top = self.top.min(self.last_top(lines));
    }
}

thread_local! {
    /// Created on first use, then hidden / shown.
    static HEX_WINDOW: RefCell<Option<HexWindow>> = const { RefCell::new(None) };
    static SHOWN: RefCell<Shown> = RefCell::default();
    static AFTER: std::cell::Cell<After> = const { std::cell::Cell::new(After::Nothing) };
    /// The parts of the file are looked for again a moment after a change.
    static LOOK_AGAIN: slint::Timer = slint::Timer::default();
}

/// Counts the searches and files: an older search stops.
static SEARCH: AtomicU64 = AtomicU64::new(0);

pub fn connect(ui: &MainWindow) {
    ui.on_open_hex(when_free(ui, open));
}

/// As if its close button had been pressed.
pub fn close_window() {
    tray::press_close(with_window(ComponentHandle::as_weak));
}

pub fn dress() {
    with_window(skins::dress);
}

fn with_window<R>(f: impl FnOnce(&HexWindow) -> R) -> Option<R> {
    HEX_WINDOW.with(|cell| cell.borrow().as_ref().map(f))
}

/// Also a file that cannot be shown as an image.
fn file_on_screen(st: &AppState) -> Option<PathBuf> {
    current_file(st).or_else(|| {
        let nothing = st.shown.is_none() && st.pdf.is_none() && st.video.is_none();
        st.folder.as_ref().filter(|_| nothing)?.current().map(Path::to_path_buf)
    })
}

fn open(ui: &MainWindow) {
    let Some(path) = with_state(|st| file_on_screen(st)) else {
        ui.set_info_text(tr(ui).invoke_no_image());
        return;
    };
    if with_window(|_| ()).is_none() {
        match create() {
            Ok(window) => HEX_WINDOW.with(|cell| *cell.borrow_mut() = Some(window)),
            Err(err) => {
                eprintln!("exoimageviewer: cannot open the window with the bytes: {err}");
                return;
            }
        }
    }
    with_window(|window| {
        load(window, path);
        dialogs::show_centred(ui, window, (960.0, 620.0));
    });
}

/// Another file is on the screen of the main window: this one shows it, too. (Later, when nothing is borrowed.)
pub fn follow() {
    if !with_window(|window| window.window().is_visible()).unwrap_or(false) {
        return;
    }
    slint::Timer::single_shot(Duration::ZERO, || {
        let Some(path) = with_state(|st| file_on_screen(st)) else { return };
        with_window(|window| load(window, path));
    });
}

fn create() -> Result<HexWindow, slint::PlatformError> {
    let window = HexWindow::new()?;
    crate::theme::name_window(window.window(), "hex");
    skins::dress(&window);
    window.set_letters(crate::fonts::mono_font().into());

    // Changes what is shown, then draws it anew.
    fn change(window: &HexWindow, f: impl FnOnce(&mut Shown, u64)) {
        let lines = window.get_lines().max(1) as u64;
        SHOWN.with(|cell| f(&mut cell.borrow_mut(), lines));
        draw(window);
    }
    macro_rules! on {
        ($connect:ident, |$window:ident $(, $arg:ident)*| $body:expr) => {{
            let weak = window.as_weak();
            window.$connect(move |$($arg),*| {
                if let Some($window) = weak.upgrade() {
                    let $window = &$window;
                    $body
                }
            });
        }};
    }
    on!(on_sized, |window| change(window, |shown, lines| shown.top = shown.top.min(shown.last_top(lines))));
    on!(on_scrolled, |window, by| change(window, |shown, lines| {
        shown.top = shown.top.saturating_add_signed(i64::from(by)).min(shown.last_top(lines));
    }));
    on!(on_wheel, |window, delta| {
        // Three lines for a notch.
        let steps = with_state(|st| st.wheel.add(delta, wheel_notch(delta), Instant::now()));
        if steps != 0 {
            window.invoke_scrolled(-3 * steps);
        }
    });
    on!(on_scroll_to, |window, place| change(window, |shown, lines| {
        shown.top = (shown.last_top(lines) as f64 * f64::from(place)).round() as u64;
    }));
    on!(on_jump, |window, end| change(window, |shown, lines| {
        let at = if end == 1 { u64::MAX } else { 0 };
        shown.choose(at, at, lines);
    }));
    on!(on_pressed, |window, row, letter, in_text, more| change(window, |shown, lines| {
        shown.in_text = in_text;
        let row = row.clamp(0, lines as i32 - 1) as u64;
        let at = (shown.top + row) * PER_ROW + byte_at(letter, in_text);
        let first = if more { shown.chosen.0 } else { at };
        shown.choose(first, at, lines);
    }));
    on!(on_moved, |window, by, more| change(window, |shown, lines| {
        let at = shown.chosen.1.saturating_add_signed(i64::from(by));
        let first = if more { shown.chosen.0 } else { at };
        shown.choose(first, at, lines);
    }));
    on!(on_part_chosen, |window, index, whole| change(window, |shown, lines| {
        if let Some((start, len)) = shown.parts.get(index as usize).map(|part| (part.start, part.len)) {
            shown.choose(start, if whole { start + len.max(1) - 1 } else { start }, lines);
            shown.top = (start / PER_ROW).min(shown.last_top(lines));
        }
    }));
    on!(on_go_to, |window, typed| match hex::parse_address(&typed) {
        Some(at) => change(window, |shown, lines| shown.choose(at, at, lines)),
        None => window.set_not_found(true),
    });
    on!(on_search, |window, typed, as_bytes, next| search(window, &typed, as_bytes, next));
    on!(on_copy, |window, as_text| copy(window, as_text));
    on!(on_editing_wanted, |window, on| {
        if on {
            start_editing(window);
        } else if !ask_unsaved(window, After::Look) {
            stop_editing(window);
        }
    });
    on!(on_insert_wanted, |window, on| change(window, |shown, _| {
        shown.insert = on;
        shown.half = false;
    }));
    on!(on_other_column, |window| change(window, |shown, _| {
        shown.in_text = !shown.in_text;
        shown.half = false;
    }));
    on!(on_typed, |window, text| edit(window, |shown, lines| shown.type_in(&text, lines)));
    on!(on_deleted, |window, back| {
        let mut fits = true;
        edit(window, |shown, lines| fits = shown.delete(back, lines));
        if !fits {
            window.set_message(window.invoke_too_much());
        }
    });
    on!(on_undone, |window, again| edit(window, |shown, lines| shown.undo(again, lines)));
    on!(on_pasted, |window, text| {
        let in_text = SHOWN.with_borrow(|shown| shown.in_text);
        match if in_text { Some(text.as_bytes().to_vec()) } else { hex::parse_bytes(&text) } {
            Some(bytes) => edit(window, |shown, lines| shown.put_bytes(&bytes, lines)),
            None => window.set_message(window.invoke_no_bytes()),
        }
    });
    on!(on_save_wanted, |window| {
        AFTER.set(After::Nothing);
        ask_save(window);
    });
    on!(on_answered, |window, answer| answered(window, answer));
    on!(on_closed, |window| {
        if !ask_unsaved(window, After::Close) {
            close(window);
        }
    });
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        if weak.upgrade().is_some_and(|window| ask_unsaved(&window, After::Close)) {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        if let Some(window) = weak.upgrade() {
            close(&window);
        }
        slint::CloseRequestResponse::HideWindow
    });
    Ok(window)
}

fn close(window: &HexWindow) {
    SEARCH.fetch_add(1, Ordering::Relaxed);
    stop_editing(window);
    let _ = window.hide();
}

fn ask(window: &HexWindow, question: Question) {
    window.set_question(question as i32);
}

fn start_editing(window: &HexWindow) {
    SHOWN.with_borrow_mut(|shown| {
        let Ok(file) = HexFile::open(&shown.path) else { return };
        shown.edits = Some(Edits::new(file.len));
        shown.stamp = stamp(&shown.path);
        shown.half = false;
    });
    draw(window);
}

/// What was not saved is gone.
fn stop_editing(window: &HexWindow) {
    let lines = window.get_lines().max(1) as u64;
    let changed = SHOWN.with_borrow_mut(|shown| {
        let changed = shown.is_changed();
        shown.edits = None;
        if let Ok(file) = shown.open() {
            shown.len = file.len;
        }
        let (first, last) = shown.chosen;
        shown.choose(first, last, lines);
        changed
    });
    draw(window);
    if changed {
        find_parts(window);
    }
}

/// Changes the bytes, then shows it.
fn edit(window: &HexWindow, f: impl FnOnce(&mut Shown, u64)) {
    let lines = window.get_lines().max(1) as u64;
    // Not under the question, and not while it is being written.
    if window.get_question() != 0 || window.get_saving() {
        return;
    }
    window.set_not_found(false);
    SHOWN.with_borrow_mut(|shown| {
        if shown.edits.is_some() {
            f(shown, lines);
        }
    });
    draw(window);
    let weak = window.as_weak();
    LOOK_AGAIN.with(|timer| {
        timer.start(slint::TimerMode::SingleShot, Duration::from_millis(400), move || {
            if let Some(window) = weak.upgrade() {
                find_parts(&window);
            }
        });
    });
}

/// True: something is not saved, and the window asks what shall happen to it.
fn ask_unsaved(window: &HexWindow, after: After) -> bool {
    if window.get_saving() {
        return true;
    }
    let changed = SHOWN.with_borrow(Shown::is_changed);
    if changed {
        AFTER.set(after);
        ask(window, Question::Unsaved);
    }
    changed
}

/// The program is to end. False: something is not saved here; this window comes to the front and asks.
pub fn may_quit(ui: &MainWindow) -> bool {
    let asks = with_window(|window| {
        let asks = window.window().is_visible() && ask_unsaved(window, After::Quit);
        if asks {
            dialogs::show_centred(ui, window, (960.0, 620.0));
        }
        asks
    });
    !asks.unwrap_or(false)
}

fn ask_save(window: &HexWindow) {
    let (changed, same) = SHOWN.with_borrow(|shown| (shown.is_changed(), stamp(&shown.path) == shown.stamp));
    if changed && !window.get_saving() {
        ask(window, if same { Question::Save } else { Question::Other });
    }
}

/// 0 back to the bytes, 1 the first button that does something, 2 the second one.
fn answered(window: &HexWindow, answer: i32) {
    let question = window.get_question();
    ask(window, Question::None);
    if answer == 0 {
        AFTER.set(After::Nothing);
        return;
    }
    let is = |other: Question| question == other as i32;
    if is(Question::Unsaved) && answer == 1 {
        // "Save…": which file is the next question.
        ask_save(window);
    } else if is(Question::Unsaved) || is(Question::Other) {
        stop_editing(window);
        go_on(window);
    } else if is(Question::Save) {
        let path = SHOWN.with_borrow(|shown| shown.path.clone());
        if answer == 2 {
            write(window, path);
        } else if let Some(target) = other_file(&path) {
            write(window, target);
        }
    }
}

fn go_on(window: &HexWindow) {
    match AFTER.take() {
        After::Nothing | After::Look => {}
        After::Close => close(window),
        After::Quit => {
            close(window);
            if let Some(ui) = editors::window() {
                guarded(&ui, AfterAsk::Close);
            }
        }
    }
}

/// The dialog of the system asks itself before it takes a file that is there.
fn other_file(path: &Path) -> Option<PathBuf> {
    let mut dialog = dialogs::file_dialog();
    if let Some(ui) = editors::window() {
        dialog = dialog.set_title(tr(&ui).invoke_save_as_title().as_str());
    }
    if let Some(folder) = path.parent() {
        dialog = dialog.set_directory(folder);
    }
    dialog.set_file_name(file_name(path)).save_file()
}

/// Writes the changed file on a thread of its own: it may be big.
fn write(window: &HexWindow, target: PathBuf) {
    let (path, content, began) =
        SHOWN.with_borrow(|shown| (shown.path.clone(), shown.content(), shown.stamp));
    window.set_saving(true);
    let weak = window.as_weak();
    let work = move || {
        // Once more: the dialog may have been open for long.
        let result = if stamp(&path) != began {
            Err(None)
        } else {
            HexFile::with(&path, content)
                .map_err(|err| err.to_string())
                .and_then(|file| {
                    crate::image_io::write_atomic_from(&target, file).map_err(|err| err.to_string())
                })
                .map_err(Some)
        };
        let _ = weak.upgrade_in_event_loop(move |window| written(&window, &path, &target, result));
    };
    if std::thread::Builder::new().name("hex-save".into()).spawn(work).is_err() {
        window.set_saving(false);
    }
}

fn written(window: &HexWindow, path: &Path, target: &Path, result: Result<(), Option<String>>) {
    window.set_saving(false);
    match result {
        Err(None) => return ask(window, Question::Other),
        Err(Some(why)) => {
            AFTER.set(After::Nothing);
            window.set_message(why.into());
            return;
        }
        Ok(()) => {}
    }
    SHOWN.with_borrow_mut(|shown| {
        shown.path = target.to_path_buf();
        shown.edits = Some(Edits::new(shown.len));
        shown.stamp = stamp(target);
    });
    window.set_file(file_name(target).into());
    draw(window);
    find_parts(window);
    window.set_message(window.invoke_saved(file_name(target).into()));
    if let Some(ui) = editors::window() {
        // The picture as it is now. (With changes of its own the main window asks, as for every change from outside.)
        let shown = with_state(|st| !st.is_dirty() && file_on_screen(st).as_deref() == Some(target));
        if shown && path == target {
            editors::load_again(&ui, target);
        }
        ui.set_info_note(tr(&ui).invoke_saved_note(file_name(target).into(), false));
    }
    go_on(window);
}

/// Which byte of a line is at a letter of its column.
fn byte_at(letter: f32, in_text: bool) -> u64 {
    let at = if in_text {
        letter
    } else {
        // The gap in the middle is one letter wide.
        (letter - if letter >= 24.0 { 0.5 } else { -0.5 }) / 3.0
    };
    at.clamp(0.0, PER_ROW as f32 - 1.0) as u64
}

/// The first letter of a byte in the column of the bytes.
fn letter_of(byte: u64) -> i32 {
    (byte * 3 + u64::from(byte >= PER_ROW / 2)) as i32
}

fn span(first: u64, last: u64, kind: i32) -> HexSpan {
    HexSpan {
        from: letter_of(first),
        width: letter_of(last) + 2 - letter_of(first),
        text_from: first as i32,
        text_width: (last + 1 - first) as i32,
        kind,
    }
}

/// Another file, or the same one again (it may have been saved meanwhile).
fn load(window: &HexWindow, path: PathBuf) {
    // With changes that are not saved this window stays with its file.
    if window.get_saving() || SHOWN.with_borrow(Shown::is_changed) {
        return;
    }
    SEARCH.fetch_add(1, Ordering::Relaxed);
    let same = SHOWN.with(|cell| cell.borrow().path == path);
    window.set_file(file_name(&path).into());
    window.set_searching(false);
    window.set_not_found(false);
    SHOWN.with(|cell| {
        let mut shown = cell.borrow_mut();
        if !same {
            *shown = Shown { path, insert: shown.insert, ..Default::default() };
        } else if let (true, Ok(file)) = (shown.edits.is_some(), HexFile::open(&path)) {
            shown.edits = Some(Edits::new(file.len));
            shown.stamp = stamp(&path);
        }
    });
    draw(window);
    find_parts(window);
}

/// Of a big photo all bytes are read for this, so it is done on a thread; the newest look counts.
fn find_parts(window: &HexWindow) {
    static LOOK: AtomicU64 = AtomicU64::new(0);
    let look = LOOK.fetch_add(1, Ordering::Relaxed) + 1;
    let (path, content) = SHOWN.with_borrow(|shown| (shown.path.clone(), shown.content()));
    let weak = window.as_weak();
    let _ = std::thread::Builder::new().name("hex".into()).spawn(move || {
        let parts = HexFile::with(&path, content).and_then(hex::parts).unwrap_or_default();
        let _ = weak.upgrade_in_event_loop(move |window| {
            if LOOK.load(Ordering::Relaxed) == look && SHOWN.with(|cell| cell.borrow().path == path) {
                list_parts(&window, &parts);
                SHOWN.with(|cell| cell.borrow_mut().parts = parts);
                draw(&window);
            }
        });
    });
}

fn list_parts(window: &HexWindow, parts: &[Part]) {
    let rows = parts.iter().map(|part| HexPart {
        name: if part.count > 1 { format!("{} × {}", part.name, part.count) } else { part.name.clone() }
            .into(),
        kind: part.kind as i32,
        place: format!("{:08X} · {}", part.start, human_size(part.len)).into(),
    });
    window.set_parts(ModelRc::new(VecModel::from_iter(rows)));
}

/// The lines that are to be seen. The file is opened for a moment only, so that it can be moved or deleted.
fn draw(window: &HexWindow) {
    let lines = window.get_lines().max(1) as usize;
    SHOWN.with(|cell| {
        let shown = &mut *cell.borrow_mut();
        let start = shown.top * PER_ROW;
        let read = shown.open().and_then(|mut file| {
            shown.len = file.len;
            // One line more: the lowest one is cut.
            file.read_at(start, (lines + 1) * PER_ROW as usize)
        });
        let data = match read {
            Ok(data) => {
                window.set_message(SharedString::default());
                data
            }
            Err(err) => {
                window.set_message(err.to_string().into());
                Vec::new()
            }
        };
        if data.is_empty() && shown.parts.is_empty() {
            window.set_parts(ModelRc::default());
        }
        let wide = if shown.len > 1 << 32 { 10 } else { 8 };
        window.set_address_width(wide);
        let chosen = shown.range();
        let editing = shown.edits.is_some();
        let end = start + data.len() as u64;
        let changed = shown.content().map(|content| content.changed(start, end)).unwrap_or_default();
        // The place behind the last byte may need a line of its own.
        let lonely =
            editing && end == shown.len && data.len() % PER_ROW as usize == 0 && data.len() / 16 <= lines;
        let empty = lonely.then_some(&[] as &[u8]);
        let rows = data.chunks(PER_ROW as usize).chain(empty).enumerate().map(|(index, bytes)| {
            let at = start + index as u64 * PER_ROW;
            let mut spans = spans(&shown.parts, &changed, at, bytes.len() as u64);
            // (While changing it also one behind the end.)
            let last = bytes.len() as u64 + u64::from(editing && at + bytes.len() as u64 == shown.len);
            spans.extend(chosen_span(chosen, at, last.min(PER_ROW)));
            let (left, right) = bytes.split_at(bytes.len().min(PER_ROW as usize / 2));
            HexRow {
                address: format!("{at:0wide$X}", wide = wide as usize).into(),
                bytes: format!("{}  {}", hex::hex_text(left), hex::hex_text(right)).trim_end().into(),
                text: hex::plain_text(bytes).into(),
                spans: ModelRc::new(VecModel::from(spans)),
            }
        });
        window.set_rows(ModelRc::new(VecModel::from_iter(rows)));
        let last_top = shown.last_top(lines as u64);
        window.set_scroll_share(if last_top == 0 { 1.0 } else { lines as f32 / shown.rows() as f32 });
        window.set_scroll_place(if last_top == 0 {
            0.0
        } else {
            (shown.top as f64 / last_top as f64) as f32
        });
        window.set_current_part(hex::part_at(&shown.parts, chosen.0).map_or(-1, |index| index as i32));
        let value = usize::try_from(chosen.0.wrapping_sub(start)).ok().and_then(|index| data.get(index));
        window.set_chosen(describe(chosen, value.copied(), shown.len).into());
        let edits = shown.edits.as_ref();
        window.set_editing(editing);
        window.set_inserting(shown.insert);
        window.set_changed(shown.is_changed());
        window.set_can_undo(edits.is_some_and(Edits::can_undo));
        window.set_can_redo(edits.is_some_and(Edits::can_redo));
        window.set_longer(edits.map_or(0, Edits::longer).clamp(i32::MIN.into(), i32::MAX.into()) as i32);
        window.set_typing_text(shown.in_text);
        window.set_half(shown.half);
    });
}

/// The coloured pieces of the line that begins at `at`: the parts of the file, and what was changed.
fn spans(parts: &[Part], changed: &[(u64, u64)], at: u64, count: u64) -> Vec<HexSpan> {
    let end = at + count;
    let first = parts.partition_point(|part| part.start + part.len <= at);
    let mut spans: Vec<HexSpan> = parts[first..]
        .iter()
        .take_while(|part| part.start < end)
        .map(|part| {
            let last = (part.start + part.len).min(end) - 1;
            span(part.start.max(at) - at, last - at, part.kind as i32)
        })
        .collect();
    let here = changed.iter().filter(|(first, last)| *first < end && *last >= at);
    spans.extend(here.map(|(first, last)| span(first.max(&at) - at, last.min(&(end - 1)) - at, CHANGED)));
    spans
}

fn chosen_span(chosen: (u64, u64), at: u64, count: u64) -> Option<HexSpan> {
    let end = at + count;
    (chosen.0 < end && chosen.1 >= at).then(|| span(chosen.0.max(at) - at, chosen.1.min(end - 1) - at, -1))
}

/// "0000001A (26) · 0xFF = 255 · 12.3 MB", or how many bytes are chosen.
fn describe((first, last): (u64, u64), value: Option<u8>, len: u64) -> String {
    let mut text = format!("{first:08X} ({first})");
    if last > first {
        text += &format!(" - {last:08X} ({last}) · {} B", last - first + 1);
    } else if let Some(value) = value {
        text += &format!(" · 0x{value:02X} = {value}");
    }
    format!("{text} · {}", human_size(len))
}

/// On a thread of its own: a film has gigabytes.
fn search(window: &HexWindow, typed: &str, as_bytes: bool, next: bool) {
    window.set_not_found(false);
    let wanted = if as_bytes { hex::parse_bytes(typed) } else { Some(typed.as_bytes().to_vec()) };
    let Some(wanted) = wanted.filter(|wanted| !wanted.is_empty()) else {
        window.set_not_found(!typed.is_empty());
        return;
    };
    let search = SEARCH.fetch_add(1, Ordering::Relaxed) + 1;
    let (path, content, from) = SHOWN.with(|cell| {
        let shown = cell.borrow();
        (shown.path.clone(), shown.content(), shown.range().0 + u64::from(next && shown.chosen != (0, 0)))
    });
    window.set_searching(true);
    let weak = window.as_weak();
    let started = std::thread::Builder::new().name("hex-search".into()).spawn(move || {
        let stop = || SEARCH.load(Ordering::Relaxed) != search;
        let found = HexFile::with(&path, content)
            .and_then(|mut file| hex::find(&mut file, from, &wanted, !as_bytes, &stop))
            .ok()
            .flatten();
        let _ = weak.upgrade_in_event_loop(move |window| {
            if SEARCH.load(Ordering::Relaxed) != search {
                return;
            }
            window.set_searching(false);
            window.set_not_found(found.is_none());
            if let Some(at) = found {
                let lines = window.get_lines().max(1) as u64;
                SHOWN.with(|cell| cell.borrow_mut().choose(at, at + wanted.len() as u64 - 1, lines));
                draw(&window);
            }
        });
    });
    if started.is_err() {
        window.set_searching(false);
    }
}

fn copy(window: &HexWindow, as_text: bool) {
    let data = SHOWN.with(|cell| {
        let shown = cell.borrow();
        let count = shown.count().min(MOST_COPIED) as usize;
        shown.open().and_then(|mut file| file.read_at(shown.range().0, count))
    });
    match data {
        Ok(data) if as_text => {
            window.invoke_copy_text(String::from_utf8_lossy(&data).replace('\0', "").into())
        }
        Ok(data) => window.invoke_copy_text(hex::hex_text(&data).into()),
        Err(err) => window.set_message(err.to_string().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hex::Kind;

    #[test]
    fn letters_and_bytes() {
        for byte in 0..16 {
            let letter = letter_of(byte) as f32;
            // Anywhere on its two letters.
            assert_eq!([0.1, 1.9].map(|x| byte_at(letter + x, false)), [byte, byte]);
            assert_eq!(byte_at(byte as f32 + 0.5, true), byte);
        }
        assert_eq!((byte_at(-3.0, false), byte_at(99.0, false)), (0, 15));
    }

    #[test]
    fn coloured_pieces_of_a_line() {
        let part = |kind, start, len| Part { name: String::new(), kind, start, len, count: 1 };
        let parts = [part(Kind::Structure, 0, 20), part(Kind::Exif, 20, 5), part(Kind::Picture, 25, 100)];
        let line = |at, count, chosen| -> Vec<_> {
            let mut spans = spans(&parts, &[(17, 18)], at, count);
            spans.extend(chosen_span(chosen, at, count));
            spans.iter().map(|s| (s.kind, s.text_from, s.text_width)).collect()
        };
        assert_eq!(line(0, 16, (90, 90)), [(0, 0, 16)]);
        assert_eq!(line(16, 16, (30, 40)), [(0, 0, 4), (1, 4, 5), (5, 9, 7), (CHANGED, 1, 2), (-1, 14, 2)]);
        assert_eq!(line(112, 5, (112, 112)), [(5, 0, 5), (-1, 0, 1)]);
        assert_eq!(line(128, 16, (0, 0)), []);
        assert_eq!((span(7, 8, 0).from, span(7, 8, 0).width), (21, 6));
    }

    #[test]
    fn choosing_scrolls() {
        let mut shown = Shown { len: 16 * 100, ..Default::default() };
        shown.choose(40, 40, 10);
        assert_eq!(shown.top, 0);
        // The next line below, and above again: by one line.
        shown.choose(160, 160, 10);
        assert_eq!(shown.top, 1);
        shown.choose(0, 0, 10);
        assert_eq!(shown.top, 0);
        shown.choose(16 * 50, 16 * 50, 10);
        assert_eq!(shown.top, 48);
        shown.choose(u64::MAX, u64::MAX, 10);
        assert_eq!((shown.top, shown.chosen), (90, (1599, 1599)));
        // An empty file.
        let mut empty = Shown::default();
        empty.choose(5, 5, 10);
        assert_eq!((empty.top, empty.chosen), (0, (0, 0)));
    }
    /// A file of its own that is being changed.
    fn editing(name: &str, data: &[u8]) -> (PathBuf, Shown) {
        let dir = crate::test_fixtures::temp_dir(name);
        let path = dir.join("a");
        std::fs::write(&path, data).unwrap();
        let len = data.len() as u64;
        (dir, Shown { path, len, edits: Some(Edits::new(len)), ..Default::default() })
    }

    fn bytes(shown: &Shown) -> Vec<u8> {
        shown.open().unwrap().read_at(0, 1000).unwrap()
    }

    #[test]
    fn typing_over_the_bytes() {
        let (dir, mut shown) = editing("hex-type", b"abcd");
        for digit in ["4", "1", "x", "4", "2"] {
            shown.type_in(digit, 10);
        }
        assert_eq!((bytes(&shown), shown.chosen), (b"ABcd".to_vec(), (2, 2)));
        // Half a byte: the other digit stays; moving away ends it.
        shown.type_in("7", 10);
        assert_eq!((bytes(&shown), shown.half), (b"ABsd".to_vec(), true));
        shown.choose(3, 3, 10);
        shown.type_in("5", 10);
        shown.type_in("a", 10);
        assert_eq!((bytes(&shown), shown.chosen), (b"ABsZ".to_vec(), (4, 4)));
        // Behind the last byte there is nothing to type over.
        shown.type_in("4", 10);
        shown.in_text = true;
        shown.type_in("!", 10);
        assert_eq!(bytes(&shown), b"ABsZ");
        shown.choose(2, 2, 10);
        shown.type_in("é", 10);
        assert_eq!(bytes(&shown), "ABé".as_bytes());
        // Delete: zeros; Backspace only goes back.
        shown.choose(1, 2, 10);
        assert!(shown.delete(false, 10));
        assert!(shown.delete(true, 10));
        assert_eq!((bytes(&shown), shown.chosen, shown.len), (vec![b'A', 0, 0, 0xA9], (0, 0), 4));
        shown.put_bytes(b"123456", 10);
        assert_eq!(bytes(&shown), b"1234");
        for _ in 0..20 {
            shown.undo(false, 10);
        }
        assert_eq!((bytes(&shown), shown.is_changed()), (b"abcd".to_vec(), false));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn putting_in_and_taking_out() {
        let (dir, mut shown) = editing("hex-insert", b"abcd");
        shown.insert = true;
        shown.choose(1, 1, 10);
        for digit in ["4", "1", "4", "2"] {
            shown.type_in(digit, 10);
        }
        assert_eq!((bytes(&shown), shown.chosen, shown.len), (b"aABbcd".to_vec(), (3, 3), 6));
        assert!(shown.delete(true, 10) && shown.delete(false, 10));
        assert_eq!((bytes(&shown), shown.chosen), (b"aAcd".to_vec(), (2, 2)));
        // More than one chosen byte is replaced, and at the end something can be added.
        shown.choose(3, 1, 10);
        shown.put_bytes(b"--", 10);
        shown.choose(u64::MAX, u64::MAX, 10);
        shown.in_text = true;
        shown.type_in("!", 10);
        assert_eq!((bytes(&shown), shown.count()), (b"a--!".to_vec(), 0));
        assert!(shown.delete(false, 10));
        shown.choose(0, 3, 10);
        assert!(shown.delete(true, 10) && shown.delete(true, 10));
        assert_eq!((bytes(&shown), shown.rows()), (Vec::new(), 1));
        shown.undo(false, 10);
        assert_eq!((bytes(&shown), shown.chosen), (b"a--!".to_vec(), (0, 3)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
