//! Spelling of the texts.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::canonical_combining_class;

/// The text to compare it with the keys of the tables: lower-case ASCII letters and digits, without
/// accents and apostrophes, in words separated by one space, e.g. "san andres" of "San-Andrés".
pub(crate) fn key(text: &str) -> String {
    let mut key = String::with_capacity(text.len());
    // a space is added before the next word only: none at the end
    let mut gap = false;
    for c in text.nfkd().filter(|&c| canonical_combining_class(c) == 0) {
        for c in c.to_lowercase() {
            let (separate, word) = match c {
                '\'' | '’' => continue,
                'a'..='z' | '0'..='9' => (false, None),
                'ß' => (false, Some("ss")),
                '&' => (true, Some("and")),
                _ => {
                    gap = true;
                    continue;
                }
            };
            if (gap || separate) && !key.is_empty() {
                key.push(' ');
            }
            match word {
                Some(word) => key.push_str(word),
                None => key.push(c),
            }
            gap = separate;
        }
    }
    key
}

/// The text with one space between its words, otherwise as is.
pub(crate) fn spacing(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}

/// The text with one space between its words, also instead of underscores. The words of a text
/// without upper-case letters are capitalised.
pub(crate) fn clean(text: &str) -> String {
    let text = spacing(&text.replace('_', " "));
    if text == text.to_lowercase() {
        capitalise(&text)
    } else {
        text
    }
}

/// The text with the first letter of every word in upper case.
pub(crate) fn capitalise(text: &str) -> String {
    let words = text.split(' ').map(|word| {
        let mut chars = word.chars();
        let first = chars.next().map(char::to_uppercase);
        first.into_iter().flatten().chain(chars).collect::<String>()
    });
    words.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_no_case_accents_and_punctuation() {
        for (text, expected) in [
            ("  Medium -\n Full ", "medium full"),
            ("San Andrés", "san andres"),
            ("San Andre\u{301}s", "san andres"),
            ("Süß", "suss"),
            ("STRASSE Straße", "strasse strasse"),
            ("Joya’s & D'Crossier", "joyas and dcrossier"),
            ("A&B", "a and b"),
            ("No.½", "no 1 2"),
            ("№ 9™", "no 9tm"),
            ("-&-", "and"),
            ("™®", "tm"),
            ("®", ""),
            ("", ""),
        ] {
            assert_eq!(key(text), expected, "{text}");
        }
    }

    #[test]
    fn cleans_the_spacing() {
        assert_eq!(spacing(" Full \u{a0}\n body "), "Full body");
        assert_eq!(clean("toro_grande  xl"), "Toro Grande Xl");
        assert_eq!(clean("élite"), "Élite");
        assert_eq!(clean(" El  toro "), "El toro");
        assert_eq!(clean(""), "");
    }
}
