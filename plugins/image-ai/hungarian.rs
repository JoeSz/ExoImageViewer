// Hungarian has ö and ő, ü and ű, and in small print they look alike: the reading model takes one for the other. A list of word
// stems decides which one it is, and a few rules for endings do so where the stem is over.
//
// hungarian.words: the stems with such letters from "Magyar Ispell" 1.9 (c) László Németh and Ferenc Godó, MPL 2.0 or LGPL 3
// or later (https://github.com/LibreOffice/dictionaries). Sorted; a line starts with a letter that says how many characters
// it has in common with the line before (a: 0, b: 1 …).

use std::collections::HashSet;

const WORDS: &str = include_str!("hungarian.words");
/// Letters that are taken for each other.
const LOOK_ALIKE: [&str; 2] = ["öőó", "üűú"];
/// Before a stem there may be one of these.
const BEFORE: [&str; 21] = [
    "meg", "el", "ki", "be", "le", "fel", "föl", "rá", "át", "vissza", "össze", "szét", "hozzá", "oda",
    "ide", "túl", "újra", "végig", "bele", "elő", "leg",
];
/// More letters in one word that could be another one are left alone.
const MOST: usize = 6;

pub struct Hungarian {
    stems: HashSet<String>,
}

impl Hungarian {
    /// None: no paragraph of the text is Hungarian.
    pub fn for_text(text: &str) -> Option<Hungarian> {
        let is_hungarian = |part: &str| {
            let all = part.chars().filter(|c| c.is_alphabetic()).count();
            let (own, foreign) = signs(part);
            own * 40 > all && own > 5 * foreign
        };
        text.split("\n\n").any(is_hungarian).then(Hungarian::new)
    }

    /// Paragraph by paragraph: on a page in two languages the other one is left alone.
    pub fn correct_page(&self, text: &str) -> String {
        let one = |part: &str| {
            let (own, foreign) = signs(part);
            if foreign > 0 && own <= 5 * foreign {
                part.to_string()
            } else {
                self.correct(part)
            }
        };
        text.split("\n\n").map(one).collect::<Vec<_>>().join("\n\n")
    }

    fn new() -> Hungarian {
        let (mut stems, mut before) = (HashSet::new(), Vec::new());
        for line in WORDS.lines() {
            let mut letters = line.chars();
            let common = letters.next().map_or(0, |c| (c as usize).saturating_sub('a' as usize));
            before.truncate(common);
            before.extend(letters);
            stems.insert(before.iter().collect());
        }
        Hungarian { stems }
    }

    fn correct(&self, text: &str) -> String {
        let (mut result, mut word) = (String::new(), String::new());
        for c in text.chars().chain(['\n']) {
            if c.is_alphabetic() {
                word.push(c);
            } else {
                result.push_str(&self.word(&word));
                word.clear();
                result.push(c);
            }
        }
        result.pop();
        result
    }

    fn word(&self, word: &str) -> String {
        let small: Vec<char> = word.to_lowercase().chars().collect();
        let doubtful: Vec<usize> = (0..small.len()).filter(|at| group(small[*at]).is_some()).collect();
        // (A letter that has two characters in lower case would shift the places.)
        if doubtful.is_empty()
            || doubtful.len() > MOST
            || small.len() != word.chars().count()
            || small.len() < 2
        {
            return word.to_string();
        }
        // Every way to read it: the one with the longest known stem, and of those the one with the fewest changes.
        let mut best = (self.known(&small), 0, small.clone());
        let ways = 3_usize.pow(doubtful.len() as u32);
        for way in 1..ways {
            let (mut other, mut rest, mut changes) = (small.clone(), way, 0);
            for at in &doubtful {
                let group: Vec<char> = group(small[*at]).unwrap_or_default().chars().collect();
                let own = group.iter().position(|c| *c == small[*at]).unwrap_or(0);
                other[*at] = group[(own + rest % 3) % 3];
                changes += usize::from(rest % 3 > 0);
                rest /= 3;
            }
            // Never to a single stroke: that one is read correctly, and "für" must not become "fúr".
            if doubtful.iter().any(|at| "óú".contains(other[*at]) && other[*at] != small[*at]) {
                continue;
            }
            let known = self.known(&other);
            if known > best.0 || known == best.0 && known > 0 && changes < best.1 {
                best = (known, changes, other);
            }
        }
        // Behind the stem nothing was looked up: there the letters stay as they were read, but for the rules.
        let (known, _, mut letters) = best;
        letters[known..].copy_from_slice(&small[known..]);
        endings(&mut letters, known);
        let same_case = |(old, new): (char, char)| {
            if old.is_uppercase() {
                new.to_uppercase().next().unwrap_or(new)
            } else {
                new
            }
        };
        word.chars().zip(letters).map(same_case).collect()
    }

    /// How many letters from the start on belong to a known stem (and what may stand before it).
    fn known(&self, letters: &[char]) -> usize {
        let from = |start: usize| {
            let text = |end: usize| letters[start..end].iter().collect::<String>();
            // (Two letters alone say little: only if they are the whole word.)
            (start + 2..=letters.len())
                .rev()
                .find(|end| (*end > start + 2 || *end == letters.len()) && self.stems.contains(&text(*end)))
        };
        let word: String = letters.iter().collect();
        let prefixes =
            BEFORE.iter().filter(|before| word.starts_with(**before)).map(|before| before.chars().count());
        std::iter::once(0).chain(prefixes).filter_map(from).max().unwrap_or(0)
    }
}

/// How many letters speak for Hungarian, and how many for another language.
fn signs(text: &str) -> (usize, usize) {
    let count = |letters: &str| text.to_lowercase().chars().filter(|c| letters.contains(*c)).count();
    (count("áéíóúőű"), count("äßàèçñøåæœ"))
}

fn group(letter: char) -> Option<&'static str> {
    LOOK_ALIKE.into_iter().find(|group| group.contains(letter))
}

/// What is always so in the endings of Hungarian words, from the letter `from` on.
fn endings(letters: &mut [char], from: usize) {
    let length = letters.len();
    // "-ből", "-ről", "-től"
    if length >= from + 3
        && letters[length - 1] == 'l'
        && "brt".contains(letters[length - 3])
        && letters[length - 2] == 'ö'
    {
        letters[length - 2] = 'ő';
    }
    // No word ends with ö.
    if length > from && letters[length - 1] == 'ö' {
        letters[length - 1] = 'ő';
    }
    // "-ő" and an ending that never has a short ö before it.
    const AFTER: [&str; 18] = [
        "vel", "nek", "ben", "be", "ből", "re", "ről", "höz", "től", "ig", "ért", "ként", "nél", "ség",
        "sége", "je", "i", "jük",
    ];
    // "-ődik" with everything that can follow: "töltődnek", "kezdődött".
    const REFLEXIVE: [&str; 8] = ["dik", "dnek", "döt", "dés", "dni", "dve", "dő", "dne"];
    for at in from..length {
        let rest: String = letters[at + 1..].iter().collect();
        let reflexive = REFLEXIVE.iter().any(|start| rest.starts_with(start));
        if letters[at] == 'ö' && (reflexive || AFTER.contains(&rest.as_str())) {
            letters[at] = 'ő';
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_and_short_letters_find_their_place() {
        let words = Hungarian::new();
        for (read, right) in [
            ("Az erdöböl kiérve egy szúk ösvény", "Az erdőből kiérve egy szűk ösvény"),
            ("húvös, ködös reggel", "hűvös, ködös reggel"),
            ("Bövítmények töltödnek le az internetröl", "Bővítmények töltődnek le az internetről"),
            ("HÜVÖS ERDÖ, Közlekedö", "HŰVÖS ERDŐ, Közlekedő"),
            ("Kisbetüs, föld, több, földön, közösen", "Kisbetűs, föld, több, földön, közösen"),
            ("a menühöz, a képhez, tőle, öt ló", "a menühöz, a képhez, tőle, öt ló"),
            ("jó, szó, túra, fúró, úton, tó", "jó, szó, túra, fúró, úton, tó"),
            ("info@example.org 12.5", "info@example.org 12.5"),
        ] {
            assert_eq!(words.correct(read), right);
        }
    }

    #[test]
    fn other_languages_are_left_alone() {
        assert!(Hungarian::for_text("Größe und Öffnungszeiten für täglich 9 Uhr").is_none());
        assert!(Hungarian::for_text("Open the settings").is_none());
        let page = "Az erdöböl kiérve egy szúk ösvény vezet a tóhoz.\n\nGröße: für Mitglieder täglich 15 % Ermäßigung.";
        let hungarian = Hungarian::for_text(page).unwrap();
        let right = "Az erdőből kiérve egy szűk ösvény vezet a tóhoz.\n\nGröße: für Mitglieder täglich 15 % Ermäßigung.";
        assert_eq!(hungarian.correct_page(page), right);
        assert_eq!(hungarian.correct("Größe für Übung"), "Größe für Übung");
        assert!(Hungarian::for_text("Az erdöböl kiérve egy szúk ösvény vezet a tóhoz").is_some());
    }
}
