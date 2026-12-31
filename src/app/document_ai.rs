// The window "Document (AI)": reads the text of the document page by page and gives it to the language model of the plugin
// "ai-assistant" (src/app/assistant.rs), which makes a summary, answers a question or takes out facts as a table.

use super::*;
use crate::plugins::Problem;
use crate::{DocumentWindow, FactRow};

const TASKS: [&str; 3] = ["summary", "question", "table"];
const TABLE: i32 = 2;

/// Number (from 1) and text of a page.
type Page = (usize, String);

#[derive(Default)]
struct Data {
    file: PathBuf,
    /// What was read already, and of which page (0: of all); another question does not need it again.
    read: Option<(usize, Vec<Page>, i32)>,
    answer: String,
}

thread_local! {
    static WINDOW: RefCell<Option<DocumentWindow>> = const { RefCell::new(None) };
    static DATA: RefCell<Data> = RefCell::default();
}

fn with_window<R>(f: impl FnOnce(&DocumentWindow) -> R) -> Option<R> {
    let window = WINDOW.with_borrow(|window| window.as_ref().map(DocumentWindow::clone_strong));
    window.as_ref().map(f)
}

/// As if its close button had been pressed.
pub fn close_window() {
    tray::press_close(with_window(ComponentHandle::as_weak));
}

pub fn dress() {
    with_window(skins::dress);
}

/// For the document that is open.
pub fn open(ui: &MainWindow) {
    let Some((file, page, pages)) = with_state(|st| pdf::open_document(st)) else { return };
    if with_window(|_| ()).is_none() {
        match create() {
            Ok(window) => WINDOW.set(Some(window)),
            Err(err) => return eprintln!("exoimageviewer: cannot open the window for documents: {err}"),
        }
    }
    with_window(|window| {
        if !window.get_working() {
            if DATA.with_borrow(|data| data.file != file) {
                clear(window);
                DATA.set(Data { file: file.clone(), ..Data::default() });
            }
            window.set_file(file_name(&file).into());
            window.set_page(page as i32 + 1);
            window.set_pages(pages as i32);
            window.set_place(with_state(|st| st.settings.assistant.place.as_str().into()));
        }
        dialogs::show_centred(ui, window, (700.0, 560.0));
    });
}

fn clear(window: &DocumentWindow) {
    put_answer(window, "", false);
    window.set_state(SharedString::new());
    window.set_failed(false);
}

fn create() -> Result<DocumentWindow, slint::PlatformError> {
    let window = DocumentWindow::new()?;
    crate::theme::name_window(window.window(), "document");
    skins::dress(&window);
    window.on_begin(|| {
        with_window(begin);
    });
    window.on_stop(stop);
    window.on_task_changed(|| {
        with_window(clear);
    });
    window.on_copy(|| {
        let answer = DATA.with_borrow(|data| data.answer.clone());
        let _ = with_state(|st| st.clipboard.copy_text(&answer));
    });
    window.on_save(save);
    window.on_settings(|| {
        if let Some(ui) = editors::window() {
            options::open_plugin(&ui, crate::plugins::ASSISTANT);
        }
    });
    window.on_closed(|| {
        close();
        with_window(|window| {
            let _ = window.hide();
        });
    });
    window.window().on_close_requested(|| {
        close();
        slint::CloseRequestResponse::HideWindow
    });
    Ok(window)
}

/// The text of the document is not kept longer than its window.
fn close() {
    if with_window(DocumentWindow::get_working) == Some(true) {
        stop();
    }
    DATA.set(Data::default());
    with_window(clear);
}

fn stop() {
    plugins::cancel();
    assistant::stop_document();
}

fn begin(window: &DocumentWindow) {
    let Some(ui) = editors::window().filter(|_| !window.get_working()) else { return };
    let only = if window.get_scope() == 1 { window.get_page() as usize } else { 0 };
    clear(window);
    if DATA.with_borrow(|data| data.read.as_ref().is_some_and(|(what, ..)| *what == only)) {
        return ask(&ui, window);
    }
    let file = DATA.with_borrow(|data| data.file.clone());
    let wanted = file.clone();
    window.set_working(true);
    let started = pdf::read_pages(
        &ui,
        &file,
        only,
        |page, pages| {
            with_window(|window| window.set_state(window.invoke_read_text(page as i32, pages as i32)));
        },
        move |ui, result| {
            with_window(|window| {
                window.set_working(false);
                match result {
                    Ok((pages, _)) if pages.is_empty() => failed(window, window.invoke_no_text()),
                    Ok((pages, empty)) => {
                        // (Another document may be in the window by now.)
                        let same = DATA.with_borrow_mut(|data| {
                            let same = data.file == wanted;
                            if same {
                                data.read = Some((only, pages, empty));
                            }
                            same
                        });
                        if same {
                            ask(ui, window);
                        }
                    }
                    Err(Problem::Cancelled) => window.set_state(tr(ui).invoke_assistant_stopped()),
                    Err(problem) => {
                        failed(window, tr(ui).invoke_assistant_failed(format!("{problem:?}").into()))
                    }
                }
            });
        },
    );
    if !started {
        window.set_working(false);
    }
}

fn failed(window: &DocumentWindow, why: SharedString) {
    window.set_state(why);
    window.set_failed(true);
}

fn ask(ui: &MainWindow, window: &DocumentWindow) {
    let task = window.get_task().clamp(0, TABLE);
    let pages = DATA.with_borrow(|data| {
        let pages = data.read.iter().flat_map(|(_, pages, _)| pages);
        let pages: Vec<_> =
            pages.map(|(page, text)| serde_json::json!({ "page": page, "text": text })).collect();
        serde_json::Value::from(pages).to_string()
    });
    let words = if task == TABLE { window.get_facts() } else { window.get_question() };
    let more = vec![
        ("task", TASKS[task as usize].to_string()),
        ("question", words.trim().to_string()),
        ("pages", pages),
    ];
    window.set_working(assistant::read_document(ui, more));
}

/// How far the model is (src/app/assistant.rs). `part`: which one it reads, of how many; (0, 0): it writes the answer.
pub fn show_state(line: SharedString, (part, parts): (usize, usize), text: &str, place: &str) {
    with_window(|window| {
        window.set_place(place.into());
        window.set_state(if parts > 0 { window.invoke_part_text(part as i32, parts as i32) } else { line });
        if parts == 0 && !text.is_empty() {
            window.set_answer(text.into());
        }
    });
}

/// The answer, or why there is none ("": the user has stopped it).
pub fn done(ui: &MainWindow, result: Result<String, SharedString>) {
    with_window(|window| {
        window.set_working(false);
        match result {
            Ok(answer) => {
                put_answer(window, &answer, window.get_task() == TABLE);
                let empty = DATA.with_borrow(|data| data.read.as_ref().map_or(0, |(.., empty)| *empty));
                window.set_state(if empty > 0 {
                    window.invoke_empty_pages(empty)
                } else {
                    SharedString::new()
                });
            }
            Err(why) if why.is_empty() => {
                clear(window);
                window.set_state(tr(ui).invoke_assistant_stopped());
            }
            Err(why) => {
                clear(window);
                failed(window, why);
            }
        }
    });
}

/// The plugin has counted the parts, and they are too many.
pub fn too_long(parts: &str) -> Option<SharedString> {
    let parts = parts.parse().ok()?;
    with_window(|window| window.invoke_too_long(parts))
}

fn put_answer(window: &DocumentWindow, answer: &str, table: bool) {
    let rows = if table { rows_of(answer) } else { Vec::new() };
    // (One column is no table.)
    let columns = rows.iter().map(Vec::len).max().filter(|columns| *columns > 1).unwrap_or(0);
    let row = |cells: Vec<String>| {
        let cells = (0..columns).map(|at| SharedString::from(cells.get(at).map_or("", String::as_str)));
        FactRow { cells: ModelRc::new(VecModel::from(cells.collect::<Vec<_>>())) }
    };
    window.set_rows(ModelRc::new(VecModel::from(rows.into_iter().map(row).collect::<Vec<_>>())));
    window.set_columns(columns as i32);
    window.set_answer(answer.into());
    DATA.with_borrow_mut(|data| data.answer = answer.to_string());
}

fn rows_of(table: &str) -> Vec<Vec<String>> {
    let lines = table.lines().filter(|line| !line.trim().is_empty());
    lines.map(|line| line.split('\t').map(|cell| cell.trim().to_string()).collect()).collect()
}

/// As the programs for tables read it in Hungary and Germany: semicolons, and a mark at the start that it is UTF-8.
fn csv_of(rows: &[Vec<String>]) -> String {
    let cell = |cell: &String| {
        // (A cell that begins like a formula would be calculated.)
        let formula =
            cell.starts_with(['=', '@']) || cell.starts_with(['+', '-']) && cell.parse::<f64>().is_err();
        let cell = if formula { format!("'{cell}") } else { cell.clone() };
        if cell.contains([';', '"', '\n']) {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell
        }
    };
    let row = |row: &Vec<String>| row.iter().map(cell).collect::<Vec<_>>().join(";");
    format!("\u{feff}{}\r\n", rows.iter().map(row).collect::<Vec<_>>().join("\r\n"))
}

fn save() {
    let Some(ui) = editors::window() else { return };
    let (file, answer) = DATA.with_borrow(|data| (data.file.clone(), data.answer.clone()));
    let table = with_window(DocumentWindow::get_columns).unwrap_or(0) > 0;
    let (name, ending) = if table { ("CSV", "csv") } else { ("TXT", "txt") };
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut dialog = dialogs::file_dialog()
        .set_title(tr(&ui).invoke_save_as_title().as_str())
        .add_filter(name, &[ending])
        .set_file_name(format!("{stem}-AI.{ending}"));
    if let Some(folder) = file.parent() {
        dialog = dialog.set_directory(folder);
    }
    let Some(mut target) = dialog.save_file() else { return };
    if target.extension().is_none() {
        target.set_extension(ending);
    }
    let text = if table { csv_of(&rows_of(&answer)) } else { answer };
    let shown: SharedString = file_name(&target).into();
    match crate::image_io::write_atomic(&target, text.as_bytes()) {
        Ok(()) => ui.set_info_note(tr(&ui).invoke_saved_note(shown, false)),
        Err(err) => ui.set_info_text(tr(&ui).invoke_save_failed(shown, err.to_string().into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_as_a_file() {
        let rows = rows_of("Dátum\tÖsszeg\n\n2026-12-01\t12,50 €\nA \"B\"; C\t=1+1\n-5\t-x\n");
        assert_eq!(rows.len(), 4);
        let right = "\u{feff}Dátum;Összeg\r\n2026-12-01;12,50 €\r\n\"A \"\"B\"\"; C\";'=1+1\r\n-5;'-x\r\n";
        assert_eq!(csv_of(&rows), right);
    }
}
