// The order in which a person would read the pieces of text on a page: rows from top to bottom, columns one after the other,
// the cells of a table with a tab between them.

/// A piece of text and where it is (upright).
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub text: String,
}

impl Piece {
    fn height(&self) -> f32 {
        self.bottom - self.top
    }

    fn middle(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

fn median(values: impl Iterator<Item = f32>) -> f32 {
    let mut values: Vec<f32> = values.collect();
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

pub fn read(pieces: Vec<Piece>) -> String {
    let mut text = String::new();
    blocks(pieces, &mut text);
    text.trim_end().to_string()
}

/// Splits the page into columns and paragraphs until nothing is left to split.
fn blocks(mut pieces: Vec<Piece>, text: &mut String) {
    let height = median(pieces.iter().map(Piece::height));
    if let Some(columns) = columns(&mut pieces, height) {
        for column in columns {
            blocks(column, text);
            gap(text);
        }
        return;
    }
    // The widest empty band across the page.
    pieces.sort_by(|a, b| a.top.total_cmp(&b.top));
    let (mut lowest, mut widest) = (f32::MIN, (0, 0.0));
    for (place, piece) in pieces.iter().enumerate() {
        let band = piece.top - lowest;
        if place > 0 && band > widest.1 {
            widest = (place, band);
        }
        lowest = lowest.max(piece.bottom);
    }
    if widest.0 > 0 && widest.1 > 0.1 * height {
        let below = pieces.split_off(widest.0);
        blocks(pieces, text);
        if widest.1 > 0.9 * height {
            gap(text);
        }
        blocks(below, text);
        return;
    }
    for row in rows(pieces) {
        for (place, piece) in row.iter().enumerate() {
            if place > 0 {
                let wide = piece.left - row[place - 1].right > 1.5 * height;
                text.push(if wide { '\t' } else { ' ' });
            }
            text.push_str(&piece.text);
        }
        text.push('\n');
    }
}

/// An empty line, but never two.
fn gap(text: &mut String) {
    if !text.is_empty() && !text.ends_with("\n\n") {
        text.push('\n');
    }
}

/// Texts beside each other with an empty strip between them. Only with several long lines on each side: short ones are the
/// cells of a table, and those belong together from left to right.
fn columns(pieces: &mut [Piece], height: f32) -> Option<Vec<Vec<Piece>>> {
    pieces.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut found: Vec<Vec<Piece>> = Vec::new();
    let mut end = f32::MIN;
    for piece in pieces.iter() {
        if found.is_empty() || piece.left - end > height {
            found.push(Vec::new());
        }
        end = end.max(piece.right);
        found.last_mut()?.push(piece.clone());
    }
    let long = |column: &Vec<Piece>| {
        rows(column.clone()).len() > 1
            && median(column.iter().map(|piece| piece.right - piece.left)) > 8.0 * height
    };
    (found.len() > 1 && found.iter().all(long)).then_some(found)
}

fn rows(mut pieces: Vec<Piece>) -> Vec<Vec<Piece>> {
    pieces.sort_by(|a, b| a.middle().total_cmp(&b.middle()));
    let mut rows: Vec<Vec<Piece>> = Vec::new();
    for piece in pieces {
        let near = |row: &Vec<Piece>| {
            let middle = row.iter().map(Piece::middle).sum::<f32>() / row.len() as f32;
            let height = row.iter().map(Piece::height).fold(piece.height(), f32::min);
            (piece.middle() - middle).abs() < 0.5 * height
        };
        match rows.last_mut().filter(|row| near(row)) {
            Some(row) => row.push(piece),
            None => rows.push(vec![piece]),
        }
    }
    rows.iter_mut().for_each(|row| row.sort_by(|a, b| a.left.total_cmp(&b.left)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(left: f32, top: f32, width: f32, text: &str) -> Piece {
        Piece { left, top, right: left + width, bottom: top + 20.0, text: text.into() }
    }

    #[test]
    fn columns_are_read_one_after_the_other() {
        let page = vec![
            piece(400.0, 62.0, 300.0, "right one"),
            piece(10.0, 60.0, 300.0, "left one"),
            piece(10.0, 90.0, 280.0, "left two"),
            piece(10.0, 0.0, 690.0, "Heading"),
            piece(400.0, 91.0, 290.0, "right two"),
            piece(10.0, 160.0, 500.0, "end"),
        ];
        assert_eq!(read(page), "Heading\n\nleft one\nleft two\n\nright one\nright two\n\nend");
    }

    #[test]
    fn a_table_is_read_in_rows() {
        let page = vec![
            piece(300.0, 1.0, 50.0, "5 MB"),
            piece(10.0, 0.0, 90.0, "Fast"),
            piece(10.0, 30.0, 120.0, "Detailed"),
            piece(300.0, 29.0, 60.0, "67 MB"),
            piece(108.0, 0.0, 40.0, "one"),
        ];
        assert_eq!(read(page), "Fast one\t5 MB\nDetailed\t67 MB");
        assert_eq!(read(Vec::new()), "");
    }
}
