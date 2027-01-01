//! The texts that stand for a missing value.

use crate::key;

/// The texts that stand for a missing value, without punctuation.
const PLACEHOLDERS: &[&str] = &[
    "",
    "assorted",
    "blend",
    "manufacturers secret",
    "na",
    "none",
    "not available",
    "not specified",
    "null",
    "other",
    "proprietary",
    "proprietary blend",
    "secret",
    "tbd",
    "undisclosed",
    "unknown",
    "varies",
    "various",
];

/// The German texts that stand for a missing value, without punctuation.
const GERMAN_PLACEHOLDERS: &[&str] = &[
    "geheim",
    "geheim proprietary",
    "nein",
    "ohne",
    "unbekannt",
    "unbekannt geheim",
];

/// Whether the text stands for a missing value, e.g. "N/A", or "Various".
#[must_use]
pub fn is_placeholder(text: &str) -> bool {
    is_one_of(text, PLACEHOLDERS)
}

/// Whether the German text stands for a missing value, e.g. "unbekannt / geheim", or "ohne".
///
/// Only for a source in German, in addition to [`is_placeholder`]: in any other one these words are
/// not known to be placeholders, and could be a name.
#[must_use]
pub fn is_german_placeholder(text: &str) -> bool {
    is_one_of(text, GERMAN_PLACEHOLDERS)
}

fn is_one_of(text: &str, placeholders: &[&str]) -> bool {
    let words: String = text
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    placeholders.contains(&key(&words).as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_every_placeholder_of_the_table() {
        for text in PLACEHOLDERS {
            assert!(is_placeholder(text), "{text}");
            assert!(is_placeholder(&text.to_uppercase()), "{text}");
        }
        for text in GERMAN_PLACEHOLDERS {
            assert!(is_german_placeholder(text), "{text}");
            assert!(is_german_placeholder(&text.to_uppercase()), "{text}");
        }
    }

    /// They are not placeholders of the other sources, where they could be a name.
    #[test]
    fn recognises_german_placeholders_apart_from_the_other_ones() {
        for text in [
            "unbekannt / geheim",
            "Geheim - Proprietary",
            "Unbekannt",
            "geheim",
            "ohne",
            "Nein",
        ] {
            assert!(is_german_placeholder(text), "{text}");
            assert!(!is_placeholder(text), "{text}");
        }
        for text in ["Ohne Filter", "Kuba", ""] {
            assert!(!is_german_placeholder(text), "{text}");
        }
    }

    #[test]
    fn recognises_placeholders() {
        for text in [
            "N/A",
            "-",
            " Various ",
            "Manufacturers Secret",
            "Manufacturer’s  Secret",
            "Manufacturer's secret.",
        ] {
            assert!(is_placeholder(text), "{text}");
        }
        for text in ["Sumatra", "0", "Natural"] {
            assert!(!is_placeholder(text), "{text}");
        }
    }
}
