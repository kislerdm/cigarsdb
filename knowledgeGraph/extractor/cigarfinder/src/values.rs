//! Reading of the free text of sellers.
//!
//! Texts are never changed: they are only recognised, split, or read as a number. A text that
//! cannot be read with certainty gives `None`, it is never guessed.
//!
//! Nothing here is specific to cigarfinder.com: the module is meant to move to an adapter crate.

use std::ops::RangeInclusive;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Millimetres in an inch, the unit of a length that names none.
pub(crate) const INCH: f64 = 25.4;
/// The lengths of cigars, in millimetres. Any other length is given in another unit than told.
const LENGTHS: RangeInclusive<f64> = 50.0..=300.0;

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

/// The names of the countries that grow tobacco, or make cigars, in all their spellings, in lower
/// case.
const COUNTRIES: &[&str] = &[
    "argentina",
    "brasil",
    "brazil",
    "cameroon",
    "colombia",
    "costa rica",
    "cuba",
    "dominican rep.",
    "dominican republic",
    "ecuador",
    "honduras",
    "indonesia",
    "italy",
    "jamaica",
    "mexico",
    "nicaragua",
    "panama",
    "paraguay",
    "peru",
    "philippines",
    "u.s.",
    "u.s.a.",
    "united states",
    "united states of america",
    "us",
    "usa",
    "venezuela",
];

/// The adjectives of the countries, in lower case.
const COUNTRY_ADJECTIVES: &[&str] = &[
    "argentine",
    "brazilian",
    "cameroonian",
    "colombian",
    "costa rican",
    "cuban",
    "dominican",
    "ecuadorean",
    "ecuadorian",
    "filipino",
    "honduran",
    "indonesian",
    "italian",
    "jamaican",
    "mexican",
    "nicaraguan",
    "panamanian",
    "paraguayan",
    "peruvian",
    "philippine",
    "venezuelan",
];

/// The words of the text in lower case, separated by one space, to compare it.
fn key(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Whether the text stands for a missing value, e.g. "N/A", or "Various".
pub(crate) fn is_placeholder(text: &str) -> bool {
    let words: String = text
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    PLACEHOLDERS.contains(&key(&words).as_str())
}

/// Splits the description of a tobacco that names countries only, by name or adjective, e.g.
/// "Brazilian Dominican", or "Honduras / Nicaragua". The countries are spelled as in the text, and
/// separated by spaces, punctuation, or "and".
pub(crate) fn countries(text: &str) -> Option<Vec<&str>> {
    let mut countries = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(char::is_alphanumeric) {
        rest = &rest[start..];
        let name = if let Some(and) = leading_name(rest, &["and"]) {
            and
        } else {
            let country =
                leading_name(rest, COUNTRIES).or_else(|| leading_name(rest, COUNTRY_ADJECTIVES))?;
            countries.push(country);
            country
        };
        rest = &rest[name.len()..];
    }
    (!countries.is_empty()).then_some(countries)
}

/// The longest of the names that the text starts with, spelled as in the text.
fn leading_name<'a>(text: &'a str, names: &[&str]) -> Option<&'a str> {
    let ends = names.iter().filter_map(|name| name_end(text, name));
    ends.max().map(|end| &text[..end])
}

/// The end of the name that the text starts with, as whole words in any case and spacing.
fn name_end(text: &str, name: &str) -> Option<usize> {
    let mut rest = text;
    for (index, word) in name.split(' ').enumerate() {
        if index > 0 {
            rest = rest
                .strip_prefix(char::is_whitespace)
                .map(str::trim_start)?;
        }
        let (start, end) = rest.split_at_checked(word.len())?;
        if !start.eq_ignore_ascii_case(word) {
            return None;
        }
        rest = end;
    }
    (!rest.starts_with(char::is_alphanumeric)).then_some(text.len() - rest.len())
}

/// The countries that the text names as whole words, e.g. "Ecuador" of "Ecuador Habano", spelled
/// as in the text. Adjectives are not names.
///
/// A text that names the origin of the seed, or the style of the filling, gives none: the tobacco
/// of "Cuba Seed" does not grow in Cuba.
pub(crate) fn named_countries(text: &str) -> Vec<&str> {
    let lower = key(text);
    let mut words = lower.split(|c: char| !c.is_alphanumeric());
    if lower.contains("seed") || words.any(|word| word == "sandwich") {
        return Vec::new();
    }
    text.char_indices()
        .filter(|&(at, c)| c.is_alphanumeric() && !text[..at].ends_with(char::is_alphanumeric))
        .filter_map(|(at, _)| leading_name(&text[at..], COUNTRIES))
        .collect()
}

/// The number of millimetres in the unit of a length.
pub(crate) fn millimetres_per(unit: &str) -> Option<f64> {
    match key(unit).as_str() {
        "in" | "inch" | "inches" => Some(INCH),
        "cm" => Some(10.0),
        "mm" => Some(1.0),
        _ => None,
    }
}

/// Reads the length of a cigar as a decimal number, and converts it to millimetres. A length in
/// inches may be followed by `"`.
///
/// The result is rounded to 0.001 mm, so that equal lengths give equal numbers: `6 * 25.4` is not
/// `152.4`.
pub(crate) fn millimetres(text: &str, per_unit: f64) -> Option<f64> {
    let text = text.trim();
    #[allow(clippy::float_cmp)] // the constant itself
    let number = match text.strip_suffix('"') {
        Some(number) if per_unit == INCH => number.trim_end(),
        _ => text,
    };
    if !number.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let millimetres = (number.parse::<f64>().ok()? * per_unit * 1000.0).round() / 1000.0;
    LENGTHS.contains(&millimetres).then_some(millimetres)
}

/// Reads a positive integer written with digits only.
fn positive<T: std::str::FromStr + Default + PartialOrd>(text: &str) -> Option<T> {
    let text = text.trim();
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|number| *number > T::default())
}

/// Reads a ring gauge.
pub(crate) fn ring_gauge(text: &str) -> Option<i64> {
    positive(text)
}

/// Reads the number of cigars of a pack size, e.g. "Box of 20".
pub(crate) fn cigar_count(text: &str) -> Option<u32> {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    match words[..] {
        [count] | [count, "cigars" | "pack"] | ["box" | "pack", "of", count] => positive(count),
        [packs, "packs", "of", size, total, "total)"] => {
            let total: u32 = positive(total.strip_prefix('(')?)?;
            let product = positive::<u32>(packs)?.checked_mul(positive(size)?)?;
            (product == total).then_some(total)
        }
        _ => None,
    }
}

/// Reads an RFC 3339 time as Unix epoch.
pub(crate) fn unix_time(text: &str) -> Option<i64> {
    OffsetDateTime::parse(text.trim(), &Rfc3339)
        .ok()
        .map(OffsetDateTime::unix_timestamp)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn splits_countries_as_spelled() {
        for (text, expected) in [
            ("nicaragua", vec!["nicaragua"]),
            (
                "Dominican Dominican  Republic",
                vec!["Dominican", "Dominican  Republic"],
            ),
            (
                "Costa Rican and United States of America",
                vec!["Costa Rican", "United States of America"],
            ),
            ("Peru and Cameroon", vec!["Peru", "Cameroon"]),
            ("Ecuador Cameroon", vec!["Ecuador", "Cameroon"]),
            ("/ Peru,, Peru ", vec!["Peru", "Peru"]),
            ("Nicaragua (Honduran)", vec!["Nicaragua", "Honduran"]),
            ("Peru + Cuba | U.S.", vec!["Peru", "Cuba", "U.S."]),
            ("Dominican Rep. – Cuba.", vec!["Dominican Rep.", "Cuba"]),
        ] {
            assert_eq!(countries(text), Some(expected), "{text}");
        }
        for text in [
            "Costa",
            "Republic",
            "Perú",
            "Peru Ligero",
            "Peru or Cuba",
            "Peru 2000",
            "PeruCuba",
            "and",
            "/",
        ] {
            assert_eq!(countries(text), None, "{text}");
        }
    }

    #[test]
    fn names_countries_as_whole_words() {
        for (text, expected) in [
            ("Ecuador\u{a0}Habano", vec!["Ecuador"]),
            ("DOMINICAN REPUBLIC PILOTO", vec!["DOMINICAN REPUBLIC"]),
            ("Peru Ligero, peru Viso", vec!["Peru", "peru"]),
            (
                "Peru, Cuba & Honduras Ligero",
                vec!["Peru", "Cuba", "Honduras"],
            ),
            ("Maximus Ligero", vec![]),
            ("PreCuba Cuban Cuba98 Leaf", vec![]),
            ("Dominican Piloto", vec![]),
        ] {
            assert_eq!(named_countries(text), expected, "{text}");
        }
    }
}
