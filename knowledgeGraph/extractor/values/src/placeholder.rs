//! The texts that stand for a missing value.

use crate::key;

/// The texts that stand for a missing value, without punctuation, in English and German.
const PLACEHOLDERS: &[&str] = &[
    "",
    "assorted",
    "blend",
    "geheim",
    "geheim proprietary",
    "manufacturers secret",
    "na",
    "nein",
    "none",
    "not available",
    "not specified",
    "null",
    "ohne",
    "other",
    "proprietary",
    "proprietary blend",
    "secret",
    "tbd",
    "unbekannt",
    "unbekannt geheim",
    "undisclosed",
    "unknown",
    "varies",
    "various",
];

/// Whether the text stands for a missing value, e.g. "N/A", or "Various".
#[must_use]
pub fn is_placeholder(text: &str) -> bool {
    let words: String = text
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    PLACEHOLDERS.contains(&key(&words).as_str())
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
    }

    #[test]
    fn recognises_german_placeholders() {
        for text in [
            "unbekannt / geheim",
            "Geheim - Proprietary",
            "Unbekannt",
            "geheim",
            "ohne",
            "nein",
        ] {
            assert!(is_placeholder(text), "{text}");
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
