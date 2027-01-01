//! The description of a tobacco, and the countries that it names.

use crate::{is_placeholder, key};

/// The values of the data model that the description of a tobacco gives. The default holds none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tobacco<'a> {
    /// `v` of the `CigarTobaccoLeafType`: the whole text, unless it names countries only, or is a
    /// placeholder.
    pub leaf_type: Option<&'a str>,
    /// `v` of each `Country`, spelled as in the text, in its order. A country that the text names
    /// twice is listed twice.
    pub countries: Vec<&'a str>,
}

/// Reads the description of a tobacco, e.g. of a wrapper. A placeholder gives nothing, see
/// [`is_placeholder`].
///
/// A text of nothing but countries, by name or adjective, separated by spaces, punctuation or
/// "and", gives the countries only, e.g. "Brazilian Dominican". Any other text is one leaf type,
/// and gives the countries that it names as whole words as well, e.g. "Ecuador" of
/// "Ecuador Habano". Adjectives are not names then, and a text with "seed" or "sandwich" gives no
/// country.
#[must_use]
pub fn tobacco(text: &str) -> Tobacco<'_> {
    if is_placeholder(text) {
        return Tobacco::default();
    }
    match countries(text) {
        Some(countries) => Tobacco {
            leaf_type: None,
            countries,
        },
        None => Tobacco {
            leaf_type: Some(text),
            countries: named_countries(text),
        },
    }
}

/// The names of the countries that grow tobacco, or make cigars, in all their spellings, in lower
/// case.
const COUNTRIES: &[&str] = &[
    "argentina",
    "brasil",
    "brasilien",
    "brazil",
    "cameroon",
    "colombia",
    "costa rica",
    "cuba",
    "deutschland",
    "dominican rep.",
    "dominican republic",
    "dominikanische republik",
    "ecuador",
    "haiti",
    "honduras",
    "indonesia",
    "indonesien",
    "iran",
    "italien",
    "italy",
    "jamaica",
    "kamerun",
    "kanarische inseln",
    "kolumbien",
    "kuba",
    "mexico",
    "mexiko",
    "mosambik",
    "nicaragua",
    "panama",
    "paraguay",
    "peru",
    "philippinen",
    "philippines",
    "simbabwe",
    "spanien",
    "türkei",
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

/// Splits the description of a tobacco that names countries only, by name or adjective, e.g.
/// "Brazilian Dominican", or "Honduras / Nicaragua". The countries are spelled as in the text, and
/// separated by spaces, punctuation, or "and".
fn countries(text: &str) -> Option<Vec<&str>> {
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
        // the words of the tables are in lower case, and not all of them are ASCII, e.g. "türkei"
        if start.to_lowercase() != word {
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
fn named_countries(text: &str) -> Vec<&str> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
            ("Costa\u{a0}Rica Corojo", vec!["Costa\u{a0}Rica"]),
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

    #[test]
    fn a_text_of_countries_only_gives_no_leaf_type() {
        for (text, expected) in [
            ("Nicaragua", vec!["Nicaragua"]),
            ("Dominican Republic", vec!["Dominican Republic"]),
            ("Ecuador Cameroon", vec!["Ecuador", "Cameroon"]),
        ] {
            let expected = Tobacco {
                leaf_type: None,
                countries: expected,
            };
            assert_eq!(tobacco(text), expected, "{text}");
        }
    }

    #[test]
    fn reads_the_german_names_of_the_countries() {
        for text in [
            "Brasilien",
            "Deutschland",
            "Dominikanische Republik",
            "Haiti",
            "Indonesien",
            "Iran",
            "Italien",
            "Kamerun",
            "Kanarische Inseln",
            "Kolumbien",
            "Kuba",
            "Mexiko",
            "Mosambik",
            "Philippinen",
            "Simbabwe",
            "Spanien",
            "Türkei",
            "TÜRKEI",
        ] {
            let expected = Tobacco {
                leaf_type: None,
                countries: vec![text],
            };
            assert_eq!(tobacco(text), expected, "{text}");
        }
        let leaf = "Yamasa (Dominikanische Republik)";
        let expected = Tobacco {
            leaf_type: Some(leaf),
            countries: vec!["Dominikanische Republik"],
        };
        assert_eq!(tobacco(leaf), expected);
    }

    #[test]
    fn a_placeholder_gives_nothing() {
        for text in ["", " ", "N/A", " Various ", "Manufacturer’s Secret"] {
            assert_eq!(tobacco(text), Tobacco::default(), "{text}");
        }
    }

    #[test]
    fn the_origin_of_a_seed_or_the_style_gives_no_country() {
        for text in [
            "Cuba Seed",
            "Nicaragua / Cuba-SEED",
            "Pennsylvania Seedleaf, Nicaragua",
            "Honduras SANDWICH",
            "Sandwich (Honduras)",
        ] {
            let expected = Tobacco {
                leaf_type: Some(text),
                countries: vec![],
            };
            assert_eq!(tobacco(text), expected, "{text}");
        }
    }

    #[test]
    fn reads_every_name_and_adjective_of_the_tables() {
        for name in COUNTRIES.iter().chain(COUNTRY_ADJECTIVES) {
            for text in [(*name).to_owned(), name.to_uppercase()] {
                assert_eq!(countries(&text), Some(vec![&*text]), "{text}");
            }
        }
    }

    #[test]
    fn any_other_text_is_one_leaf_type_with_the_named_countries() {
        for (text, expected) in [
            ("Habano, Ecuador", vec!["Ecuador"]),
            ("San Andres, Mexico", vec!["Mexico"]),
            (
                "Connecticut Broadleaf, United States of America",
                vec!["United States of America"],
            ),
            ("Colorado Oscuro (Honduras)", vec!["Honduras"]),
            ("Maduro", vec![]),
            (" Cuban Seed ", vec![]),
        ] {
            let expected = Tobacco {
                leaf_type: Some(text),
                countries: expected,
            };
            assert_eq!(tobacco(text), expected, "{text}");
        }
    }
}
