// SPDX-License-Identifier: MPL-2.0

//! Text made alike for finding it: what is typed on a keyboard without
//! the letter finds the name or word that has it. "noel" finds "Noël",
//! "muller" and "mueller" find "Müller", "strasse" finds "Straße". Used
//! wherever something is found by typing (messages, rooms, people).

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Letters that do not come apart into a base letter and a mark.
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'ø' => "o",
        'ł' => "l",
        'đ' | 'ð' => "d",
        'þ' => "th",
        'ı' => "i",
        _ => return None,
    })
}

/// `text` in lower case with every letter as its base letter: no
/// accents, umlauts or other marks. What is typed is folded once, and
/// looked for with [`has`] and [`starts`].
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match plain(c) {
            Some(letters) => out.push_str(letters),
            None => out.extend(c.nfd().filter(|c| !is_combining_mark(*c))),
        }
    }
    out
}

/// The chars of [`fold`]`(text)`, each with the index (in chars of
/// `text`) of the char it comes from: where in `text` something found
/// in the folded text is.
fn folded_at(text: &str) -> Vec<(char, usize)> {
    let mut out = Vec::with_capacity(text.len());
    for (at, c) in text.chars().enumerate() {
        for lower in c.to_lowercase() {
            out.extend(
                fold(lower.encode_utf8(&mut [0; 4]))
                    .chars()
                    .map(|c| (c, at)),
            );
        }
    }
    out
}

/// As [`folded_at`], but with the German umlauts as they are written
/// without them: ä, ö, ü as ae, oe, ue, also where the umlaut is the
/// letter and a mark of its own (u and U+0308).
fn spelled_out_at(text: &str) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::with_capacity(text.len() + 2);
    for (at, c) in text.chars().enumerate() {
        for lower in c.to_lowercase() {
            let base = match lower {
                'ä' => Some('a'),
                'ö' => Some('o'),
                'ü' => Some('u'),
                _ => None,
            };
            if let Some(base) = base {
                out.extend([(base, at), ('e', at)]);
            } else if lower == DIAERESIS
                && out
                    .last()
                    .is_some_and(|(last, _)| matches!(last, 'a' | 'o' | 'u'))
            {
                out.push(('e', at));
            } else {
                out.extend(
                    fold(lower.encode_utf8(&mut [0; 4]))
                        .chars()
                        .map(|c| (c, at)),
                );
            }
        }
    }
    out
}

/// The mark that makes an umlaut of the letter before it.
const DIAERESIS: char = '\u{308}';

/// Whether `text` has `needle` in it (`needle` folded already): by its
/// base letters, or with its umlauts spelled out.
pub fn has(text: &str, needle: &str) -> bool {
    fold(text).contains(needle) || (umlauts(text) && spelled_out(text).contains(needle))
}

/// Whether `text` starts with `needle` (folded already), likewise.
pub fn starts(text: &str, needle: &str) -> bool {
    fold(text).starts_with(needle) || (umlauts(text) && spelled_out(text).starts_with(needle))
}

/// Where (in chars of `text`) the first `needle` (folded already) that
/// [`has`] finds begins, by its base letters or with its umlauts spelled
/// out.
pub fn find(text: &str, needle: &str) -> Option<usize> {
    let needle: Vec<char> = needle.chars().collect();
    let first = |folded: Vec<(char, usize)>| {
        let chars: Vec<char> = folded.iter().map(|(c, _)| *c).collect();
        let found = match needle.is_empty() {
            true => Some(0),
            false => chars
                .windows(needle.len())
                .position(|window| window == needle.as_slice()),
        };
        found.map(|at| folded.get(at).map_or(0, |(_, from)| *from))
    };
    let plain = first(folded_at(text));
    let spelled = umlauts(text).then(|| first(spelled_out_at(text))).flatten();
    plain.into_iter().chain(spelled).min()
}

fn spelled_out(text: &str) -> String {
    spelled_out_at(text).into_iter().map(|(c, _)| c).collect()
}

fn umlauts(text: &str) -> bool {
    text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', DIAERESIS])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_fold_to_their_base_letters_in_lower_case() {
        assert_eq!(fold("Noël"), "noel");
        assert_eq!(fold("MÜLLER Straße"), "muller strasse");
        assert_eq!(
            fold("Æsop, Łódź, Søren, Đorđe"),
            "aesop, lodz, soren, dorde"
        );
        // Written with a mark of its own (e and a combining diaeresis).
        assert_eq!(fold("Noe\u{308}l"), "noel");
        // What has no marks stays, other scripts too.
        assert_eq!(fold("lunch 12:30 🍲 Привет"), "lunch 12:30 🍲 привет");
    }

    #[test]
    fn what_is_typed_without_the_letter_finds_it() {
        assert!(has("Noël Dupont", &fold("noel")));
        assert!(has("Noël Dupont", &fold("Noël")));
        assert!(has("Noel", &fold("noël")));
        // An umlaut by its base letter and as it is spelled out.
        assert!(has("Jürgen Müller", &fold("muller")));
        assert!(has("Jürgen Müller", &fold("mueller")));
        assert!(starts("Jürgen Müller", &fold("juer")));
        assert!(starts("Österreich", &fold("os")) && starts("Österreich", &fold("oest")));
        assert!(!starts("Jürgen Müller", &fold("mull")));
        assert!(!has("Muller", &fold("mueller")));
        assert!(!has("Noël", &fold("nol")));
        // An umlaut written as its letter and a mark of its own.
        assert!(has("Mu\u{308}ller", &fold("mueller")));
        assert!(has("Mu\u{308}ller", &fold("muller")));
        assert!(starts("O\u{308}sterreich", &fold("oest")));
        assert!(!has("Mue\u{301}ller", &fold("mueeller")));
    }

    #[test]
    fn what_is_found_is_found_where_it_is_in_the_text() {
        let found = |text: &str, typed: &str| find(text, &fold(typed));
        assert_eq!(found("Die Straße hier", "strasse"), Some(4));
        assert_eq!(found("Herr Müller kommt", "mueller"), Some(5));
        assert_eq!(found("Herr Müller kommt", "kommt"), Some(12));
        assert_eq!(found("Herr Mu\u{308}ller kommt", "mueller"), Some(5));
        // Past a letter that folds to two and an umlaut spelled out.
        assert_eq!(found("Maß und Müh, Noël", "noel"), Some(13));
        assert_eq!(found("Noël", "nol"), None);
    }
}
