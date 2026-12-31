//! Normalisation of the free text of sellers.
//!
//! Nothing here is specific to cigarfinder.com: the module is meant to move to an adapter crate,
//! so that all extractors spell the values the same way.
//!
//! A text that cannot be read with certainty gives `None`, it is never guessed.

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Millimetres in an inch, the unit of a length that names none.
pub(crate) const INCH: f64 = 25.4;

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
    "unknown",
    "varies",
    "various",
];

/// The countries that grow tobacco, or make cigars, and their spellings.
const COUNTRIES: &[(&str, &[&str])] = &[
    ("Argentina", &["argentina", "argentine"]),
    ("Brazil", &["brazil", "brasil", "brazilian"]),
    ("Cameroon", &["cameroon", "cameroonian"]),
    ("Colombia", &["colombia", "colombian"]),
    ("Costa Rica", &["costa rica", "costa rican"]),
    ("Cuba", &["cuba", "cuban"]),
    (
        "Dominican Republic",
        &["dominican republic", "dominican rep", "dominican"],
    ),
    ("Ecuador", &["ecuador", "ecuadorian", "ecuadorean"]),
    ("Honduras", &["honduras", "honduran"]),
    ("Indonesia", &["indonesia", "indonesian"]),
    ("Italy", &["italy", "italian"]),
    ("Jamaica", &["jamaica", "jamaican"]),
    ("Mexico", &["mexico", "mexican"]),
    ("Nicaragua", &["nicaragua", "nicaraguan"]),
    ("Panama", &["panama", "panamanian"]),
    ("Paraguay", &["paraguay", "paraguayan"]),
    ("Peru", &["peru", "peruvian"]),
    ("Philippines", &["philippines", "philippine", "filipino"]),
    ("United States", &["united states", "usa", "u.s.a", "u.s"]),
    ("Venezuela", &["venezuela", "venezuelan"]),
];

/// A part of the description of a tobacco.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Tobacco {
    /// Where the tobacco grew.
    Country(&'static str),
    /// Everything else, e.g. "Sumatra".
    LeafType(String),
}

/// Trims the text, and replaces every run of whitespace by one space.
pub(crate) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the text stands for a missing value, e.g. "N/A", or "Various".
pub(crate) fn is_placeholder(text: &str) -> bool {
    let words: String = text
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    PLACEHOLDERS.contains(&collapse(&words).as_str())
}

/// Capitalises the words of a text that has no capital letter, so that "san andres" and
/// "San Andres" are one value. Other texts are kept.
pub(crate) fn capitalize(text: &str) -> String {
    if text.chars().any(char::is_uppercase) {
        return text.to_owned();
    }
    text.split(' ')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Splits the description of a tobacco into the countries, and the leaf types.
pub(crate) fn tobaccos(text: &str) -> Vec<Tobacco> {
    let mut tobaccos = Vec::new();
    for part in text.split(['/', ',', ';', '(', ')', '&', '+']) {
        let words: Vec<&str> = part.split_whitespace().collect();
        for words in words.split(|word| word.eq_ignore_ascii_case("and")) {
            split_countries(words, &mut tobaccos);
        }
    }
    tobaccos
}

fn split_countries(words: &[&str], tobaccos: &mut Vec<Tobacco>) {
    let keys: Vec<String> = words
        .iter()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    // e.g. "Cuban Seed" is not grown in Cuba, and a "Cuban sandwich" is a way to fill a cigar
    let is_of_origin = !keys
        .iter()
        .any(|key| key.contains("seed") || key == "sandwich");

    let mut rest = Vec::new();
    let mut at = 0;
    while at < words.len() {
        if let Some((country, length)) = country_at(&keys[at..]).filter(|_| is_of_origin) {
            tobaccos.push(Tobacco::Country(country));
            at += length;
        } else {
            if !keys[at].is_empty() {
                rest.push(words[at]);
            }
            at += 1;
        }
    }
    let rest = rest.join(" ");
    if !is_placeholder(&rest) {
        tobaccos.push(Tobacco::LeafType(rest));
    }
}

/// The country that the words start with, and the number of the words of its name.
fn country_at(words: &[String]) -> Option<(&'static str, usize)> {
    COUNTRIES
        .iter()
        .flat_map(|&(country, spellings)| spellings.iter().map(move |&s| (country, s)))
        .filter_map(|(country, spelling)| {
            let length = spelling.split(' ').count();
            let start = words.get(..length)?;
            (start.join(" ") == spelling).then_some((country, length))
        })
        .max_by_key(|&(_, length)| length)
}

/// Reads a text that names countries only.
pub(crate) fn countries(text: &str) -> Option<Vec<&'static str>> {
    let countries = tobaccos(text)
        .into_iter()
        .map(|part| match part {
            Tobacco::Country(country) => Some(country),
            Tobacco::LeafType(_) => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!countries.is_empty()).then_some(countries)
}

/// Reads the strength as one of the values of the data model. The sellers call "strong" `Full`,
/// and "mild" `Mellow`.
pub(crate) fn strength(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|word| !word.is_empty() && *word != "to")
        .collect();
    match words.join(" ").as_str() {
        "mild" | "mellow" => Some("mild"),
        "mild medium" | "mellow medium" => Some("mild-to-medium"),
        "medium" => Some("medium"),
        "medium full" | "medium strong" => Some("medium-to-strong"),
        "full" | "strong" => Some("strong"),
        "very full" | "very strong" => Some("very strong"),
        _ => None,
    }
}

/// The number of millimetres in the unit of a length.
pub(crate) fn millimetres_per(unit: &str) -> Option<f64> {
    match unit.to_lowercase().as_str() {
        "in" | "inch" | "inches" => Some(INCH),
        "cm" => Some(10.0),
        "mm" => Some(1.0),
        _ => None,
    }
}

/// Reads a length as a decimal number, and converts it to millimetres. A length in inches may be
/// followed by `"`.
///
/// The result is rounded to 0.001 mm, so that equal lengths give equal numbers: `6 * 25.4` is not
/// `152.4`.
pub(crate) fn millimetres(text: &str, per_unit: f64) -> Option<f64> {
    #[allow(clippy::float_cmp)] // the constant itself
    let number = match text.strip_suffix('"') {
        Some(number) if per_unit == INCH => number.trim_end(),
        _ => text,
    };
    if !number.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let millimetres = (number.parse::<f64>().ok()? * per_unit * 1000.0).round() / 1000.0;
    (millimetres.is_finite() && millimetres > 0.0).then_some(millimetres)
}

/// Reads a positive integer written with digits only.
fn positive<T: std::str::FromStr + Default + PartialOrd>(text: &str) -> Option<T> {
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
    OffsetDateTime::parse(text, &Rfc3339)
        .ok()
        .map(OffsetDateTime::unix_timestamp)
}

#[cfg(test)]
mod tests {
    use super::Tobacco::{Country, LeafType};
    use super::*;

    fn leaf(text: &str) -> Tobacco {
        LeafType(text.to_owned())
    }

    #[test]
    fn recognises_placeholders() {
        for text in [
            "N/A",
            "-",
            "Various",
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
    fn capitalises_only_texts_without_capitals() {
        assert_eq!(capitalize("san andres maduro"), "San Andres Maduro");
        assert_eq!(capitalize("Corojo de la"), "Corojo de la");
    }

    #[test]
    fn splits_tobaccos() {
        for (text, expected) in [
            ("San Andrés", vec![leaf("San Andrés")]),
            (
                "Dark Natural Habano (Nicaraguan)",
                vec![leaf("Dark Natural Habano"), Country("Nicaragua")],
            ),
            (
                "Ecuadorian Sumatra",
                vec![Country("Ecuador"), leaf("Sumatra")],
            ),
            (
                "Nicaraguan and Honduran Ligero",
                vec![Country("Nicaragua"), Country("Honduras"), leaf("Ligero")],
            ),
            (
                "Costa Rican, Dominican Republic",
                vec![Country("Costa Rica"), Country("Dominican Republic")],
            ),
            ("Cuban-Seed Dominican", vec![leaf("Cuban-Seed Dominican")]),
            ("Cuban Sandwich", vec![leaf("Cuban Sandwich")]),
            ("Central American", vec![leaf("Central American")]),
            ("Various", vec![]),
            ("Nicaragua - Various", vec![Country("Nicaragua")]),
        ] {
            assert_eq!(tobaccos(text), expected, "{text}");
        }
    }

    #[test]
    fn reads_countries_only() {
        assert_eq!(countries("nicaragua"), Some(vec!["Nicaragua"]));
        assert_eq!(countries("Estelí, Nicaragua"), None);
        assert_eq!(countries("Caribbean"), None);
    }

    #[test]
    fn reads_the_strength_of_the_data_model() {
        for (text, expected) in [
            ("Mellow", Some("mild")),
            ("Mild to Medium", Some("mild-to-medium")),
            ("medium", Some("medium")),
            ("Medium-Full", Some("medium-to-strong")),
            ("Full", Some("strong")),
            ("Very Full", Some("very strong")),
            ("Mild - Full", None),
        ] {
            assert_eq!(strength(text), expected, "{text}");
        }
    }
}
