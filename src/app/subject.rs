// "Select the subject": the plugin with the AI tools finds what the picture shows, and its outline becomes the selection. Then
// everything that works with a selection works with it: selective focus, other effects, cropping, copying.

use super::*;
use crate::plugins::Answer;

/// (Only offered if the model is there.)
pub fn select(ui: &MainWindow) {
    if !ui.get_is_picture() || ui.get_redeye_open() || with_state(|st| st.waiting.is_some()) {
        return;
    }
    let Some((plugin, place)) = plugins::subject_finder() else { return };
    let Some(image) = with_state(|st| plugins::shown_image(st)) else { return };
    // A rectangle or an ellipse says where to look; an outline (most likely from the last time) does not.
    let before = with_state(|st| {
        let outline = matches!(st.shape, Shape::Freehand(_)).then_some(st.selection).flatten();
        outline.inspect(|_| st.selection = None)
    });
    let part = with_state(|st| st.selection);
    let seen = Arc::clone(&image);
    let started = plugins::start(ui, &plugin, place, Some(image), move |ui, title, result| {
        let same = with_state(|st| {
            let now = plugins::shown_image(st).filter(|_| st.waiting.is_none());
            now.is_some_and(|now| Arc::ptr_eq(&now, &seen))
        });
        if !same {
            // It is another image now.
            return;
        }
        let found = match result {
            Ok((Answer::Data(answer), _)) => {
                let corner = part.map_or((0.0, 0.0), |part| (f64::from(part.x), f64::from(part.y)));
                let size = (seen.width(), seen.height());
                let found = crate::view::around_all(&lines(&answer, corner, size));
                ui.set_info_note(tr(ui).invoke_subject_selected(found.is_some()));
                found
            }
            Ok(_) => None,
            Err(problem) => {
                plugins::tell(ui, title, problem);
                None
            }
        };
        with_state(|st| match found {
            Some((selection, shape)) => {
                st.selection = Some(selection);
                st.shape = shape;
                selection_changed(ui, st);
            }
            None => put_back(ui, st, before),
        });
    });
    if !started {
        with_state(|st| put_back(ui, st, before));
    }
}

/// Nothing was found: the selection that was there stays, unless the user has made another one meanwhile.
fn put_back(ui: &MainWindow, st: &mut AppState, before: Option<Selection>) {
    if before.is_some() && st.selection.is_none() {
        st.selection = before;
        selection_changed(ui, st);
    }
}

/// The lines in the answer of the plugin, each a list of x, y, x, y ...; `corner`: where the part began that it has seen.
fn lines(answer: &serde_json::Value, corner: (f64, f64), size: (u32, u32)) -> Vec<Vec<(f64, f64)>> {
    let line = |line: &serde_json::Value| -> Option<Vec<(f64, f64)>> {
        let numbers: Option<Vec<f64>> = line.as_array()?.iter().map(serde_json::Value::as_f64).collect();
        let inside = |[x, y]: &[f64; 2]| {
            ((x + corner.0).clamp(0.0, f64::from(size.0)), (y + corner.1).clamp(0.0, f64::from(size.1)))
        };
        Some(numbers?.as_chunks::<2>().0.iter().map(inside).collect())
    };
    let all = answer["lines"].as_array();
    all.map(|all| all.iter().filter_map(line).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_read() {
        let answer = serde_json::json!({ "lines": [[1, 2, 30.5, 2, 30.5, 400], ["x"], 5] });
        let found = lines(&answer, (10.0, 20.0), (100, 200));
        assert_eq!(found, [[(11.0, 22.0), (40.5, 22.0), (40.5, 200.0)]]);
        assert!(lines(&serde_json::json!({}), (0.0, 0.0), (9, 9)).is_empty());
    }
}
