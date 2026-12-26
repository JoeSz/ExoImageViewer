// The buttons of the toolbar (round 4, task 43): which ones exist, which are shown in what order, and how many of them
// fit. Their icons and names are in ui/toolbar.slint, what they do is in ui/main.slint.

/// A line between two groups; it may be there several times.
pub const LINE: &str = "-";

/// Every button, in the order a hidden one is offered in: behind the one before it.
pub const ALL: [&str; 36] = [
    "open",
    "save",
    "save-as",
    "print",
    "edit",
    "undo",
    "redo",
    "previous",
    "next",
    "refresh",
    "zoom-in",
    "zoom-out",
    "fit-window",
    "fit-width",
    "actual-size",
    "full-screen",
    "magnifier",
    "rotate-left",
    "rotate-right",
    "rotate-fine",
    "flip-h",
    "flip-v",
    "crop",
    "select-shape",
    "resize",
    "draw",
    "picker",
    "compare",
    "screenshot",
    "batch",
    "settings",
    "only-picture",
    "menu-bar",
    "folders",
    "thumbnails",
    "properties",
];

/// The toolbar as it comes with the program.
const USUAL: [&str; 28] = [
    "open",
    "save",
    "edit",
    LINE,
    "previous",
    "next",
    "refresh",
    LINE,
    "zoom-in",
    "zoom-out",
    "fit-window",
    "fit-width",
    "actual-size",
    LINE,
    "rotate-left",
    "rotate-right",
    "crop",
    "draw",
    LINE,
    "picker",
    "screenshot",
    LINE,
    "settings",
    "only-picture",
    "menu-bar",
    "folders",
    "thumbnails",
    "properties",
];

const BUTTON: f32 = 30.0;
/// The arrow beside "edit" when there are several programs.
const ARROW: f32 = 15.0;
/// The button at the end with what did not fit.
const MORE: f32 = 20.0;
const GAP: f32 = 1.0;
/// Free on the left and on the right.
const EDGES: f32 = 6.0;

/// One line of the list in the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: String,
    pub shown: bool,
}

pub fn usual() -> Vec<String> {
    USUAL.iter().map(ToString::to_string).collect()
}

/// From the settings file: only buttons that exist, each once. `own`: those that the user has added.
pub fn known(saved: &[String], own: &[String]) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for key in saved {
        if key == LINE || ((ALL.contains(&key.as_str()) || own.contains(key)) && !list.contains(key)) {
            list.push(key.clone());
        }
    }
    list
}

/// The chosen buttons and lines; nothing saved means the usual toolbar.
pub fn chosen(saved: &[String], own: &[String]) -> Vec<String> {
    if saved.is_empty() {
        usual()
    } else {
        known(saved, own)
    }
}

/// For the settings: the chosen ones, and the hidden ones where they belong (behind the button before them in `ALL`; those
/// of the user at the end).
pub fn rows(chosen: &[String], own: &[String]) -> Vec<Row> {
    let mut rows: Vec<Row> = chosen.iter().map(|key| Row { key: key.clone(), shown: true }).collect();
    let mut place = 0;
    for key in ALL {
        match rows.iter().position(|row| row.key == key) {
            Some(found) => place = found + 1,
            None => {
                rows.insert(place, Row { key: key.to_string(), shown: false });
                place += 1;
            }
        }
    }
    let hidden = own.iter().filter(|key| !chosen.contains(key));
    rows.extend(hidden.map(|key| Row { key: key.clone(), shown: false }));
    rows
}

/// What is saved for these rows: nothing for the usual toolbar, so it can grow with a new version.
pub fn saved(rows: &[Row]) -> Vec<String> {
    let list: Vec<String> = rows.iter().filter(|row| row.shown).map(|row| row.key.clone()).collect();
    if list.is_empty() {
        // Every button is switched off (an empty list would bring the usual ones back).
        vec![LINE.to_string()]
    } else if list == usual() {
        Vec::new()
    } else {
        list
    }
}

/// Without lines at the ends and without two in a row (their group is hidden).
pub fn without_idle_lines(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in list {
        if key != LINE || out.last().is_some_and(|last| last != LINE) {
            out.push(key.clone());
        }
    }
    if out.last().is_some_and(|last| last == LINE) {
        out.pop();
    }
    out
}

fn width_of(key: &str, several_programs: bool) -> f32 {
    match key {
        LINE => 1.0 + GAP,
        "edit" if several_programs => BUTTON + GAP + ARROW,
        _ => BUTTON + GAP,
    }
}

/// In logical pixels.
pub fn width(list: &[String], several_programs: bool) -> f32 {
    EDGES + list.iter().map(|key| width_of(key, several_programs)).sum::<f32>()
}

/// The buttons that fit into this width, and the others (without lines) for the menu at the end.
pub fn split(list: &[String], room: f32, several_programs: bool) -> (Vec<String>, Vec<String>) {
    if width(list, several_programs) <= room + GAP {
        return (list.to_vec(), Vec::new());
    }
    let mut used = EDGES + MORE;
    let fitting = list
        .iter()
        .take_while(|key| {
            used += width_of(key, several_programs);
            used <= room
        })
        .count();
    let others = list[fitting..].iter().filter(|key| *key != LINE).cloned().collect();
    (list[..fitting].to_vec(), others)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn usual_toolbar() {
        assert!(USUAL.iter().all(|key| *key == LINE || ALL.contains(key)));
        assert_eq!(chosen(&[], &[]), usual());
        assert_eq!(without_idle_lines(&usual()), usual());
        // Opened and saved unchanged: nothing is written.
        assert_eq!(saved(&rows(&usual(), &[])), Vec::<String>::new());
    }

    #[test]
    fn from_the_file() {
        assert_eq!(chosen(&list("next - nonsense open next -"), &[]), list("next - open -"));
        // All switched off stays so.
        let mut none = rows(&usual(), &[]);
        none.retain(|row| row.key != LINE);
        none.iter_mut().for_each(|row| row.shown = false);
        assert_eq!(without_idle_lines(&chosen(&saved(&none), &[])), Vec::<String>::new());
    }

    #[test]
    fn hidden_ones_are_offered_where_they_belong() {
        let all = rows(&usual(), &[]);
        assert_eq!(all.iter().filter(|row| row.key != LINE).count(), ALL.len());
        let keys: Vec<&str> = all.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys[..8], ["open", "save", "save-as", "print", "edit", "undo", "redo", LINE]);
        assert!(all.iter().all(|row| row.shown == usual().contains(&row.key)));
        // The first button is hidden, the order is another one: the chosen order stays.
        let own = list("next - save");
        assert_eq!(rows(&own, &[])[0], Row { key: "open".into(), shown: false });
        assert_eq!(saved(&rows(&own, &[])), own);
    }

    #[test]
    fn those_of_the_user_lie_among_the_others() {
        let own = list("own-1 own-2");
        let mine = list("open own-2 - next");
        assert_eq!(chosen(&list("open own-2 own-7 - next"), &own), mine);
        let all = rows(&mine, &own);
        assert_eq!(all.last(), Some(&Row { key: "own-1".into(), shown: false }));
        assert_eq!(all.iter().filter(|row| row.key.starts_with("own")).count(), 2);
        assert_eq!(saved(&all), mine);
    }

    #[test]
    fn lines_of_hidden_groups() {
        assert_eq!(without_idle_lines(&list("- open - - next -")), list("open - next"));
        assert_eq!(without_idle_lines(&list("- -")), list(""));
    }

    #[test]
    fn what_fits() {
        let own = list("open edit - next print");
        assert_eq!(width(&own, false), 6.0 + 4.0 * 31.0 + 2.0);
        assert_eq!(split(&own, 131.0, false), (own.clone(), list("")));
        assert_eq!(split(&own, 100.0, false), (list("open edit -"), list("next print")));
        // The arrow beside "edit" needs room too.
        assert_eq!(split(&own, 100.0, true), (list("open"), list("edit next print")));
        assert_eq!(split(&own, 10.0, false), (list(""), list("open edit next print")));
    }
}
