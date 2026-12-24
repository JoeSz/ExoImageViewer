// The window with the bytes of the file on the screen (round 4, task 48). It may stay open beside the main window and
// follows it to the next image. Reading and searching: src/hex.rs.

use super::*;
use crate::hex::{self, HexFile, Part, PER_ROW};
use crate::{HexPart, HexRow, HexSpan, HexWindow};

/// More than this is not copied at once.
const MOST_COPIED: u64 = 4 << 20;

#[derive(Default)]
struct Shown {
    path: PathBuf,
    len: u64,
    parts: Vec<Part>,
    /// The first line that is to be seen.
    top: u64,
    /// The chosen bytes: where choosing began, and where it is now.
    chosen: (u64, u64),
}

impl Shown {
    fn range(&self) -> (u64, u64) {
        (self.chosen.0.min(self.chosen.1), self.chosen.0.max(self.chosen.1))
    }

    fn rows(&self) -> u64 {
        self.len.div_ceil(PER_ROW)
    }

    /// The last line may stand at the bottom, not higher.
    fn last_top(&self, lines: u64) -> u64 {
        self.rows().saturating_sub(lines)
    }

    /// Chooses the bytes and scrolls to them if they are not to be seen.
    fn choose(&mut self, first: u64, last: u64, lines: u64) {
        let most = self.len.saturating_sub(1);
        self.chosen = (first.min(most), last.min(most));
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
}

/// Counts the searches and files: an older search stops.
static SEARCH: AtomicU64 = AtomicU64::new(0);

pub fn connect(ui: &MainWindow) {
    ui.on_open_hex(when_free(ui, open));
}

pub fn set_theme(index: i32) {
    with_window(|window| window.global::<Theme>().invoke_apply(index));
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
    theme_new_window(&window.global::<Theme>());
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
    on!(on_scroll_to, |window, place| change(window, |shown, lines| {
        shown.top = (shown.last_top(lines) as f64 * f64::from(place)).round() as u64;
    }));
    on!(on_jump, |window, end| change(window, |shown, lines| {
        let at = if end == 1 { u64::MAX } else { 0 };
        shown.choose(at, at, lines);
    }));
    on!(on_pressed, |window, row, letter, in_text, more| change(window, |shown, lines| {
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
    on!(on_part_chosen, |window, index| change(window, |shown, lines| {
        if let Some(start) = shown.parts.get(index as usize).map(|part| part.start) {
            shown.choose(start, start, lines);
            shown.top = (start / PER_ROW).min(shown.last_top(lines));
        }
    }));
    on!(on_go_to, |window, typed| match hex::parse_address(&typed) {
        Some(at) => change(window, |shown, lines| shown.choose(at, at, lines)),
        None => window.set_not_found(true),
    });
    on!(on_search, |window, typed, as_bytes, next| search(window, &typed, as_bytes, next));
    on!(on_copy, |window, as_text| copy(window, as_text));
    on!(on_closed, |window| {
        SEARCH.fetch_add(1, Ordering::Relaxed);
        let _ = window.hide();
    });
    window.window().on_close_requested(|| {
        SEARCH.fetch_add(1, Ordering::Relaxed);
        slint::CloseRequestResponse::HideWindow
    });
    Ok(window)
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
    let search = SEARCH.fetch_add(1, Ordering::Relaxed) + 1;
    let same = SHOWN.with(|cell| cell.borrow().path == path);
    window.set_file(file_name(&path).into());
    window.set_searching(false);
    window.set_not_found(false);
    SHOWN.with(|cell| {
        let mut shown = cell.borrow_mut();
        if !same {
            *shown = Shown { path: path.clone(), ..Default::default() };
        }
    });
    draw(window);
    // Of a big photo all bytes are read for this.
    let weak = window.as_weak();
    let _ = std::thread::Builder::new().name("hex".into()).spawn(move || {
        let parts = hex::parts(&path).unwrap_or_default();
        let _ = weak.upgrade_in_event_loop(move |window| {
            if SEARCH.load(Ordering::Relaxed) >= search && SHOWN.with(|cell| cell.borrow().path == path) {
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
        let read = HexFile::open(&shown.path).and_then(|mut file| {
            shown.len = file.len;
            // One line more: the lowest one is cut.
            file.read(start, (lines + 1) * PER_ROW as usize)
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
        let rows = data.chunks(PER_ROW as usize).enumerate().map(|(index, bytes)| {
            let at = start + index as u64 * PER_ROW;
            let (left, right) = bytes.split_at(bytes.len().min(PER_ROW as usize / 2));
            HexRow {
                address: format!("{at:0wide$X}", wide = wide as usize).into(),
                bytes: format!("{}  {}", hex::hex_text(left), hex::hex_text(right)).trim_end().into(),
                text: hex::plain_text(bytes).into(),
                spans: ModelRc::new(VecModel::from(spans(&shown.parts, chosen, at, bytes.len() as u64))),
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
    });
}

/// The coloured pieces of the line that begins at `at`.
fn spans(parts: &[Part], chosen: (u64, u64), at: u64, count: u64) -> Vec<HexSpan> {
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
    if chosen.0 < end && chosen.1 >= at {
        spans.push(span(chosen.0.max(at) - at, chosen.1.min(end - 1) - at, -1));
    }
    spans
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
    let (path, from) = SHOWN.with(|cell| {
        let shown = cell.borrow();
        (shown.path.clone(), shown.range().0 + u64::from(next && shown.chosen != (0, 0)))
    });
    window.set_searching(true);
    let weak = window.as_weak();
    let started = std::thread::Builder::new().name("hex-search".into()).spawn(move || {
        let stop = || SEARCH.load(Ordering::Relaxed) != search;
        let found = HexFile::open(&path)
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
        let (first, last) = shown.range();
        let count = (last - first + 1).min(MOST_COPIED) as usize;
        HexFile::open(&shown.path).and_then(|mut file| file.read(first, count))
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
            let spans = spans(&parts, chosen, at, count);
            spans.iter().map(|s| (s.kind, s.text_from, s.text_width)).collect()
        };
        assert_eq!(line(0, 16, (90, 90)), [(0, 0, 16)]);
        assert_eq!(line(16, 16, (30, 40)), [(0, 0, 4), (1, 4, 5), (5, 9, 7), (-1, 14, 2)]);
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
}
