// Title, description, tags and rating of a photo: the card in the properties panel, and editing them there.

use super::*;
use crate::image_io::{
    clean_tag, is_ai_tag, shown_tag, write_notes, Notes, NotesEdit, Place, SaveError, Seen,
};
use crate::{NotesForm, TagChip};

struct Editing {
    path: PathBuf,
    /// As they are in the file.
    old: Notes,
    tags: Vec<String>,
}

thread_local! {
    static EDITING: RefCell<Option<Editing>> = const { RefCell::new(None) };
}

pub fn connect(ui: &MainWindow) {
    ui.on_notes_edit(when_free(ui, edit));
    ui.on_notes_save(action(ui, save));
    ui.on_notes_cancel(action(ui, end));
    let weak = ui.as_weak();
    ui.on_notes_add_tag(move |typed| {
        if let Some(ui) = weak.upgrade() {
            add_tags(&ui, &typed);
        }
    });
    let weak = ui.as_weak();
    ui.on_notes_remove_tag(move |index| {
        let tags = EDITING.with(|editing| {
            let mut editing = editing.borrow_mut();
            let tags = &mut editing.as_mut()?.tags;
            let index = usize::try_from(index).ok().filter(|index| *index < tags.len())?;
            tags.remove(index);
            Some(tags.clone())
        });
        if let (Some(ui), Some(tags)) = (weak.upgrade(), tags) {
            ui.set_notes_form_tags(chips(&tags));
        }
    });
}

/// The card shows the notes of this file; None: there is no picture file.
pub fn show(ui: &MainWindow, file: Option<(&Path, &Notes, &Seen)>) {
    let edited = EDITING.with(|editing| editing.borrow().as_ref().map(|editing| editing.path.clone()));
    if edited.is_some() && edited.as_deref() != file.map(|(path, ..)| path) {
        // Another picture without asking (the file is gone, another program sent one).
        end(ui);
    }
    let Some((path, notes, seen)) = file else {
        ui.set_notes_shown(false);
        return;
    };
    let place = crate::sealed::place(path);
    ui.set_notes(form(notes));
    ui.set_notes_tags(chips(&notes.tags));
    ui.set_notes_seen(described::rows(&crate::info::seen_lines(seen)));
    ui.set_notes_editable(place != Place::Nowhere);
    ui.set_notes_beside(place == Place::Beside);
    let empty = *notes == Notes::default() && *seen == Seen::default();
    ui.set_notes_shown(place != Place::Nowhere || !empty);
    // (The place of the shown picture is told after this.)
    let _ = slint::invoke_from_event_loop(|| editors::window().iter().for_each(assistant::show));
}

fn form(notes: &Notes) -> NotesForm {
    NotesForm {
        title: notes.title.as_str().into(),
        description: notes.description.as_str().into(),
        comment: notes.comment.as_str().into(),
        rating: i32::from(notes.rating),
        artist: notes.artist.as_str().into(),
        copyright: notes.copyright.as_str().into(),
        new_tag: SharedString::new(),
        other_title: SharedString::new(),
        other_description: SharedString::new(),
    }
}

fn chips(tags: &[String]) -> ModelRc<TagChip> {
    let chips = tags.iter().map(|tag| TagChip { text: shown_tag(tag).into(), ai: is_ai_tag(tag) });
    ModelRc::new(VecModel::from(chips.collect::<Vec<_>>()))
}

fn edit(ui: &MainWindow) {
    if details::keep_open(ui) {
        return;
    }
    let path = with_state(|st| st.info_path.clone().filter(|_| st.pdf.is_none()));
    let Some(path) = path else { return };
    // Read anew: another program may have changed them.
    let old = crate::sealed::read_notes(&path);
    ui.set_notes_form(form(&old));
    ui.set_notes_form_tags(chips(&old.tags));
    let tags = old.tags.clone();
    EDITING.with(|editing| *editing.borrow_mut() = Some(Editing { path, old, tags }));
    ui.set_notes_editing(true);
}

/// Opens the fields with what a model has written: in the empty ones, and beside what the user has written.
pub fn edit_with(ui: &MainWindow, written: &crate::assistant::Written) {
    edit(ui);
    let filled = EDITING.with(|editing| {
        let mut editing = editing.borrow_mut();
        let editing = editing.as_mut()?;
        let (new, other) = written.beside(&editing.old);
        editing.tags = new.tags.clone();
        Some((new, other))
    });
    if let Some((new, [title, description])) = filled {
        let mut fields = form(&new);
        (fields.other_title, fields.other_description) = (title.into(), description.into());
        ui.set_notes_form(fields);
        ui.set_notes_form_tags(chips(&new.tags));
    }
}

/// Opens the fields with one more paragraph in the description.
pub fn add_to_description(ui: &MainWindow, text: &str) {
    if !ui.get_notes_editing() {
        edit(ui);
    }
    if ui.get_notes_editing() {
        let mut fields = ui.get_notes_form();
        let old = fields.description.trim_end().to_string();
        fields.description = if old.is_empty() { text.into() } else { format!("{old}\n\n{text}").into() };
        ui.set_notes_form(fields);
    }
}

fn add_tags(ui: &MainWindow, typed: &str) {
    let tags = EDITING.with(|editing| {
        let mut editing = editing.borrow_mut();
        let tags = &mut editing.as_mut()?.tags;
        for tag in typed.split([',', ';']).map(clean_tag).filter(|tag| !tag.is_empty()) {
            let shown = tag.to_lowercase();
            if !tags.iter().any(|t| t.to_lowercase() == shown || shown_tag(t).to_lowercase() == shown) {
                tags.push(tag);
            }
        }
        Some(tags.clone())
    });
    if let Some(tags) = tags {
        ui.set_notes_form_tags(chips(&tags));
        let mut form = ui.get_notes_form();
        form.new_tag = SharedString::new();
        ui.set_notes_form(form);
    }
}

/// What the fields would change.
fn changes(ui: &MainWindow) -> Option<(PathBuf, NotesEdit)> {
    EDITING.with(|editing| {
        let editing = editing.borrow();
        let Editing { path, old, tags } = editing.as_ref()?;
        let form = ui.get_notes_form();
        let text = |text: &SharedString| text.trim().replace("\r\n", "\n");
        let new = Notes {
            title: text(&form.title),
            description: text(&form.description),
            comment: old.comment.clone(),
            tags: tags.clone(),
            rating: form.rating.clamp(0, 5) as u8,
            artist: text(&form.artist),
            copyright: text(&form.copyright),
        };
        Some((path.clone(), NotesEdit::between(old, &new)))
    })
}

fn save(ui: &MainWindow) {
    // A tag that was typed without Enter counts, too.
    add_tags(ui, &ui.get_notes_form().new_tag);
    let Some((path, edit)) = changes(ui) else { return };
    if edit.is_empty() {
        return end(ui);
    }
    let change = move |path: &Path| {
        crate::sealed::edit(path, |place| write_notes(place, &edit), SaveError::Encode)
            .map_err(|err| err.to_string())
    };
    sealed::on_file(ui, path, change, |ui, path, result| {
        let name: SharedString = file_name(path).into();
        if let Err(why) = result {
            // The fields stay open with what was typed.
            ui.set_info_text(tr(ui).invoke_notes_failed(name, why.into()));
            return;
        }
        ui.set_info_note(tr(ui).invoke_notes_saved(name));
        assistant::saved(path);
        // No change by another program; and coming back to it later must not find the old size.
        editors::saved(path);
        with_state(|st| {
            st.prefetch.forget(path);
            strip::changed(path);
            st.info_path = None;
        });
        end(ui);
        with_state(|st| {
            update_info_panel(ui, st);
            update_status(ui, st);
        });
    });
}

/// Closes the fields without writing anything.
fn end(ui: &MainWindow) {
    EDITING.with(|editing| editing.borrow_mut().take());
    ui.set_notes_editing(false);
    // The main window takes the keyboard back.
    let fields = ui.global::<crate::NumberEditing>();
    fields.set_left(fields.get_left() + 1);
}

/// Whether something typed would be lost by going to another picture or closing the program. Says so then.
pub fn keep_open(ui: &MainWindow) -> bool {
    let Some((_, edit)) = changes(ui) else { return false };
    if edit.is_empty() && ui.get_notes_form().new_tag.trim().is_empty() {
        end(ui);
        return false;
    }
    if !ui.get_show_sidebar() || ui.get_sidebar_tab() != 0 {
        ui.set_show_sidebar(true);
        ui.set_sidebar_tab(0);
        ui.invoke_sidebar_tab_chosen();
    }
    ui.set_info_note(tr(ui).invoke_notes_unsaved());
    true
}
