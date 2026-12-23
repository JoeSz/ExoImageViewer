// Alt + letter opens a menu of the menu bar. Every menu gets the first letter of its name that no earlier menu has, in
// every language, so there is nothing to translate.
//
// Windows: the menu bar is the one of the system, "&" in front of the letter is enough. Linux: the menu bar is drawn by
// Slint, which knows nothing like that: while Alt is held the letters are underlined, and the menu is opened by a click
// on its name that nobody made.

use slint::platform::{PointerEventButton, WindowEvent};
use slint::Model;

use super::*;

/// `menu-marks` in ui/main.slint.
const PLAIN: i32 = 0;
const SYSTEM: i32 = 2;

/// Number of the character in each name; None: all of its letters are taken.
fn letters(names: &[String]) -> Vec<Option<usize>> {
    let mut taken = Vec::new();
    let mut letter_of = |name: &String| {
        let (at, letter) = name
            .chars()
            .map(|c| c.to_ascii_lowercase())
            .enumerate()
            .find(|(_, c)| c.is_ascii_lowercase() && !taken.contains(c))?;
        taken.push(letter);
        Some(at)
    };
    names.iter().map(&mut letter_of).collect()
}

/// The name as the menu bar shows it.
fn marked(names: &[String], index: usize, marks: i32) -> String {
    let Some(name) = names.get(index) else { return String::new() };
    let Some(at) = letters(names)[index].filter(|_| marks != PLAIN) else { return name.clone() };
    let mut text = String::new();
    for (i, c) in name.chars().enumerate() {
        if i == at && marks == SYSTEM {
            text.push('&');
        }
        text.push(c);
        if i == at && marks != SYSTEM {
            // A line under the letter before it.
            text.push('\u{332}');
        }
    }
    text
}

/// The menu of a pressed letter.
fn menu_of(names: &[String], key: &str) -> Option<usize> {
    let mut chars = key.chars();
    let (key, None) = (chars.next()?.to_ascii_lowercase(), chars.next()) else { return None };
    let is_it = |(name, at): (&String, Option<usize>)| {
        at.and_then(|at| name.chars().nth(at)).is_some_and(|c| c.to_ascii_lowercase() == key)
    };
    names.iter().zip(letters(names)).position(is_it)
}

fn plain(names: &ModelRc<SharedString>) -> Vec<String> {
    names.iter().map(String::from).collect()
}

pub fn connect(ui: &MainWindow) {
    ui.on_menu_title(|names, index, marks| {
        marked(&plain(&names), usize::try_from(index).unwrap_or(0), marks).into()
    });
    ui.on_menu_of_key(|names, key| menu_of(&plain(&names), &key).map_or(-1, |index| index as i32));
    if cfg!(target_os = "windows") {
        ui.set_menu_marks(SYSTEM);
    }
    let weak = ui.as_weak();
    ui.on_open_menu_at(move |x, y| {
        let weak = weak.clone();
        // Not in the middle of the key that asked for it.
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(ui) = weak.upgrade() else { return };
            let position = slint::LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &str) -> Vec<String> {
        list.split(' ').map(String::from).collect()
    }

    #[test]
    fn every_menu_has_its_own_letter() {
        let hu = names("Fájl Szerkesztés Nézet Kép Eszközök Súgó");
        let all = |names: &[String], marks| {
            (0..names.len()).map(|i| marked(names, i, marks)).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(all(&hu, SYSTEM), "&Fájl &Szerkesztés &Nézet &Kép &Eszközök Sú&gó");
        assert_eq!(all(&hu, PLAIN), hu.join(" "));
        let de = names("Datei Bearbeiten Ansicht Bild Werkzeuge Hilfe");
        assert_eq!(all(&de, SYSTEM), "&Datei &Bearbeiten &Ansicht B&ild &Werkzeuge &Hilfe");
        assert_eq!(marked(&de, 3, 1), "Bi\u{332}ld");
        // Nothing left for the last one.
        assert_eq!(all(&names("A B ab"), SYSTEM), "&A &B ab");
        assert_eq!(marked(&de, 9, SYSTEM), "");
    }

    #[test]
    fn menu_of_a_letter() {
        let hu = names("Fájl Szerkesztés Nézet Kép Eszközök Súgó");
        assert_eq!(menu_of(&hu, "f"), Some(0));
        assert_eq!(menu_of(&hu, "G"), Some(5));
        assert_eq!(menu_of(&hu, "s"), Some(1));
        assert_eq!(menu_of(&hu, "x"), None);
        assert_eq!(menu_of(&hu, "1"), None);
        assert_eq!(menu_of(&hu, ""), None);
    }
}
