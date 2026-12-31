// Encrypted pictures: the question for the password, forgetting it, and changing their files. What opens them: src/sealed.rs.

use super::*;

thread_local! {
    /// A password was typed for the picture that is loaded now.
    static TYPED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The user did not want to enter one: it is not asked again with every picture.
    static DECLINED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn connect(ui: &MainWindow) {
    ui.on_password_declined(|| DECLINED.set(true));
    ui.on_password_forget(action(ui, forget));
    let weak = ui.as_weak();
    ui.on_password_browse(move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Some(file) = dialogs::file_dialog().pick_file() {
            ui.set_password_key_file(file.display().to_string().into());
        }
    });
}

/// No password fits to the picture that the user wants to see.
pub fn refused(ui: &MainWindow, path: &Path) {
    let name: SharedString = file_name(path).into();
    show_without_image(ui, tr(ui).invoke_sealed(name.clone()));
    let wrong = TYPED.take();
    if (DECLINED.get() && !wrong) || ui.get_dialog_open() {
        return;
    }
    ui.set_pdf_password_file(name);
    ui.set_pdf_password_wrong(wrong);
    ui.set_pdf_password(SharedString::new());
    ui.set_password_for_picture(true);
    ui.set_pdf_password_open(true);
}

/// "Open" in the question. False: it was asked for a document.
pub fn accepted(ui: &MainWindow, password: &str) -> bool {
    if !ui.get_password_for_picture() {
        return false;
    }
    ui.set_password_for_picture(false);
    let key_file = crate::settings::expand_home(ui.get_password_key_file().trim());
    if password.is_empty() && key_file.as_os_str().is_empty() {
        DECLINED.set(true);
        return true;
    }
    crate::sealed::try_password(password, &key_file);
    TYPED.set(true);
    DECLINED.set(false);
    if let Some(path) = with_state(|st| st.folder.as_ref()?.current().map(Path::to_path_buf)) {
        show_path(ui, path);
    }
    true
}

/// Another program has passwords for the picture that it wants to have opened here.
pub fn handed(ui: &MainWindow, passwords: &str) {
    if !crate::sealed::hand_over(passwords) {
        return;
    }
    DECLINED.set(false);
    if ui.get_pdf_password_open() && ui.get_password_for_picture() {
        // (It is asked again if none fits.)
        ui.set_pdf_password_open(false);
        ui.set_password_for_picture(false);
    }
    strip::unlock();
    with_state(|st| strip::follow(ui, st));
}

/// "Refresh": the user may want to be asked now.
pub fn ask_again() {
    DECLINED.set(false);
}

/// A picture has come, on the screen or loaded ahead.
pub fn arrived(ui: &MainWindow, path: &Path) {
    if !crate::sealed::is_sealed(path) {
        return;
    }
    // One more password is known: perhaps it opens others of the strip, too.
    if TYPED.take() {
        strip::unlock();
        with_state(|st| strip::follow(ui, st));
    }
    ui.set_password_known(crate::sealed::has_passwords());
    if let Some(prepared) = with_state(|st| st.prefetch.peek(path)) {
        strip::give(path, &prepared.loaded.seen());
    }
}

/// Changes the file of a picture. An encrypted one takes some seconds (its password is slow on purpose): then in the background, and
/// the window shows "Saving …" meanwhile. `then` gets the result.
pub fn on_file<E: Send + 'static>(
    ui: &MainWindow,
    path: PathBuf,
    change: impl FnOnce(&Path) -> Result<(), E> + Send + 'static,
    then: impl FnOnce(&MainWindow, &Path, Result<(), E>) + Send + 'static,
) {
    if !crate::sealed::is_sealed(&path) {
        let result = change(&path);
        return then(ui, &path, result);
    }
    ui.set_saving_name(file_name(&path).into());
    ui.set_saving_percent(-1);
    ui.set_saving(true);
    with_state(|st| st.saving = Some(RunningSave { _timer: slint::Timer::default() }));
    let work = move || {
        let result = change(&path);
        (path, result)
    };
    in_thread(ui, work, |ui, (path, result)| {
        with_state(|st| st.saving = None);
        ui.set_saving(false);
        then(ui, &path, result);
    });
}

/// The passwords, and every picture that was opened with them.
pub fn forget(ui: &MainWindow) {
    crate::sealed::forget();
    DECLINED.set(true);
    ui.set_password_known(false);
    ui.set_password_key_file(SharedString::new());
    let shown = with_state(|st| {
        st.prefetch.forget_all(crate::sealed::is_sealed);
        st.shown.as_ref().is_some_and(|shown| crate::sealed::is_sealed(&shown.loaded.path))
    });
    strip::forget_all();
    if shown {
        let name = with_state(|st| st.shown.as_ref().map(|shown| file_name(&shown.loaded.path)));
        show_without_image(ui, tr(ui).invoke_sealed(name.unwrap_or_default().into()));
    }
    with_state(|st| strip::follow(ui, st));
    ui.set_info_note(tr(ui).invoke_sealed_forgotten());
}
