//! The rules per type: the value of a `Raw` node → the normalized nodes.

use adapter_repo_graph::{Node, NodeType, Value};
use extractor_values::is_placeholder;
use regex::Regex;

use crate::tables::{Files, TableError, Tables, Target, scan};
use crate::text::{capitalise, clean, key, spacing};

/// Larger ring gauges are mistakes, e.g. a length.
const LARGEST_RING_GAUGE: i64 = 100;
/// A tobacco text with more words is a sentence, e.g. of a description.
const LONGEST_TOBACCO: usize = 12;
/// The packagings that are cut off a name. More of them are no name of a cigar.
const MOST_PACKAGINGS: usize = 10;
/// What is left at the end of a name after its packaging was cut off.
const NAME_SEPARATORS: [char; 7] = [' ', '|', ',', '/', '–', '-', '('];

/// The transformer cannot be created. Its rules are embedded, so it is a mistake in the repository.
#[derive(Debug, thiserror::Error)]
pub enum RulesError {
    #[error(transparent)]
    Table(#[from] TableError),
    #[error("invalid pattern: {0}")]
    Pattern(#[from] regex::Error),
}

/// Whether the words of a value are in the tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Known {
    /// Also if the type has no table.
    Yes,
    /// Some words are not in the tables, or they are, but a rule leaves them out.
    Partly,
    No,
}

/// What a raw value means.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Reading {
    /// Without duplicates. Empty if the value is left out.
    pub(crate) nodes: Vec<Node>,
    pub(crate) known: Known,
}

impl Reading {
    fn new(targets: impl IntoIterator<Item = Target>, known: Known) -> Self {
        let mut nodes: Vec<Node> = vec![];
        for node in targets.into_iter().map(Node::from) {
            if !nodes.contains(&node) {
                nodes.push(node);
            }
        }
        Self { nodes, known }
    }

    fn left_out() -> Self {
        Self::new([], Known::Yes)
    }

    /// The nodes of the table, or the one of a value that is not in the table.
    fn of_entry(entry: Option<&[Target]>, otherwise: impl FnOnce() -> Option<Target>) -> Self {
        match entry {
            Some(targets) => Self::new(targets.iter().cloned(), Known::Yes),
            None => Self::new(otherwise(), Known::No),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Rules {
    tables: Tables,
    /// "U.S." and "U.S.A." in a key.
    usa: Regex,
    /// An age, e.g. "5-year", "2.5 years", or "3-6 years".
    age: Regex,
    /// A length and a ring gauge, e.g. `6" x 50`.
    dimensions: Regex,
    /// "Box-pressed" in a key.
    box_pressed: Regex,
    /// "Box-pressed", and the tube that a cigar is sold in.
    vitola_additions: Regex,
    /// How many cigars are sold together, at the end of a name.
    packaging: Regex,
}

impl Rules {
    pub(crate) fn new(files: &Files) -> Result<Self, RulesError> {
        // the order matters: the first alternative that matches wins
        let packaging = [
            r"(single|box|pack|bundle|tin|case|sleeve|cabinet|jar|carton|bag|sampler|display)s? of [0-9]+( total)?( cigars)?",
            r"[0-9]+[ -]?(pack|pk|ct|count|box|cigars|total cigars)s?",
            r"\([0-9]+( (total|cigars|ct|count))?\)",
            r"(5|10|20|25)/[0-9]+",
            r"single( cigar)?s?",
        ]
        .join("|");
        Ok(Self {
            tables: Tables::new(files)?,
            usa: Regex::new(r"\bu s( a)?\b")?,
            age: Regex::new(
                r"(?i)\b(?:([0-9]{1,2}(?:[.,][0-9])?)\s*(?:-|–|to)\s*)?([0-9]{1,2}(?:[.,][0-9])?)[\s-]*years?\b",
            )?,
            dimensions: Regex::new(r#"[0-9]+(\.[0-9]+)?\s*["”]?\s*[xX×]\s*[0-9]+(\.[0-9]+)?"#)?,
            box_pressed: Regex::new(r"\b(box press(ed)?|bp|boxpressed)\b")?,
            vitola_additions: Regex::new(
                r"(?i)[,(\s]*\b(box[- ]?press(ed)?|bp|(en |in )?(tubos?|tubes?))\b\)?",
            )?,
            // a separator, or any other character than a letter or a digit, precedes the packaging
            packaging: Regex::new(&format!(
                r"(?i)(?:[\s|,/–-]+|(?P<before>^|[^A-Za-z0-9]))(?:{packaging})[\s)|.]*$"
            ))?,
        })
    }

    /// The normalized nodes of the `Raw` node, which follows the data model.
    pub(crate) fn read(&self, raw_type: NodeType, node: &Node) -> Reading {
        let text = match node.properties.get("v") {
            Some(Value::String(text)) => text.as_str(),
            Some(Value::Int(v)) if raw_type == NodeType::RingGaugeRaw => {
                return if *v > LARGEST_RING_GAUGE {
                    Reading::left_out()
                } else {
                    copy(raw_type, node)
                };
            }
            // `Length` and `Price`
            _ => return copy(raw_type, node),
        };
        if is_placeholder(text) {
            return Reading::left_out();
        }
        match raw_type {
            NodeType::CigarNameRaw => Reading::new(
                [Target::new(NodeType::CigarName, self.name(text))],
                Known::Yes,
            ),
            NodeType::CigarBrandRaw => Reading::of_entry(self.tables.brand.get(&key(text)), || {
                Some(Target::new(NodeType::CigarBrand, clean(text)))
            }),
            NodeType::CigarTobaccoLeafTypeRaw | NodeType::CigarTobaccoPropertyRaw => {
                self.tobacco(text)
            }
            NodeType::VitolaRaw => self.vitola(text),
            NodeType::CigarStrengthRaw => self.strength(text),
            NodeType::CountryRaw => self.country(text),
            NodeType::FlavorRaw => self.flavor(text),
            // the types without rules yet
            _ => Reading::new(
                [Target::new(raw_type.without_raw(), spacing(text))],
                Known::Yes,
            ),
        }
    }

    /// The name without the packaging at its end, e.g. "No. 2" of "No. 2 - Box of 25".
    fn name(&self, text: &str) -> String {
        let mut name = spacing(text);
        for _ in 0..MOST_PACKAGINGS {
            let cut = self.packaging.replace(&name, "$before");
            let cut = cut.trim_end_matches(NAME_SEPARATORS).to_owned();
            let letters = |pair: &[u8]| pair.iter().all(u8::is_ascii_alphabetic);
            // a name of nothing but the packaging stays
            if cut == name || !cut.as_bytes().windows(2).any(letters) {
                break;
            }
            name = cut;
        }
        name
    }

    fn strength(&self, text: &str) -> Reading {
        let mut lines: Vec<String> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| key(&line.replace('+', " plus")))
            .collect();
        lines.dedup();
        // a source repeats the value in several lines: different ones contradict each other
        let entry = match &lines[..] {
            [line] => self.tables.strength.get(line),
            _ => None,
        };
        Reading::of_entry(entry, || None)
    }

    fn country(&self, text: &str) -> Reading {
        let text = key(text);
        let scan = scan(&self.usa.replace_all(&text, "usa"), &[&self.tables.country]);
        let known = known(scan.found.is_empty(), scan.rest);
        let targets = scan.found.into_iter().flat_map(|(_, targets)| targets);
        Reading::new(targets.cloned(), known)
    }

    /// The leaf types, properties, ages and countries of a tobacco.
    fn tobacco(&self, text: &str) -> Reading {
        // the year of a seed, e.g. "Criollo'98"
        let spaced = text.replace(['\'', '’', '‘'], "'").replace("'9", " 9");
        // the wood is not from Spain
        let words = key(&spaced).replace("spanish cedar", "cedar");
        let has = |word: &str| words.split(' ').any(|w| w == word);
        let prose = words.split(' ').count() > LONGEST_TOBACCO;
        // the origin of the seed, or the style, and not of the tobacco
        let no_country = has("seed") || has("sandwich");

        let words = self.usa.replace_all(&words, "usa");
        let scan = scan(&words, &[&self.tables.tobacco, &self.tables.country]);
        let mut targets = vec![];
        let mut left_out = false;
        for (phrase, found) in &scan.found {
            for target in *found {
                let country = target.node_type == NodeType::Country;
                let leaf_type = target.node_type == NodeType::CigarTobaccoLeafType;
                // common words have another meaning in a sentence, e.g. "us", "natural", and "long"
                let ambiguous =
                    prose && (!(country || leaf_type) || ["us", "american"].contains(&&**phrase));
                if ambiguous || (country && no_country) {
                    left_out = true;
                } else {
                    targets.push(target.clone());
                }
            }
        }
        targets.extend(self.ages(text));
        let known = known(targets.is_empty(), scan.rest || left_out);
        Reading::new(targets, known)
    }

    fn ages(&self, text: &str) -> impl Iterator<Item = Target> {
        self.age.captures_iter(text).map(|age| {
            let years = |group| -> Option<f64> {
                let years = age.get(group)?.as_str().replace(',', ".");
                years.parse().ok()
            };
            let to = years(2).unwrap_or_default();
            let v = match years(1) {
                Some(from) if from < to => format!("{from}-{to} years"),
                _ if (to - 1.0).abs() < f64::EPSILON => "1 year".to_owned(),
                _ => format!("{to} years"),
            };
            Target::new(NodeType::CigarTobaccoAge, v)
        })
    }

    /// The vitola, and whether it is box-pressed.
    fn vitola(&self, text: &str) -> Reading {
        let without_size = text.replace('_', " ");
        let without_size = self.dimensions.replace_all(&without_size, " ");
        let words = key(&without_size);
        let box_pressed = self
            .box_pressed
            .is_match(&words)
            .then(|| Target::flag(NodeType::CigarBoxpressed));

        // the most specific one, and the first of equally specific ones
        let length = |targets: &[Target]| {
            let v = targets.first().and_then(|target| target.v.as_deref());
            v.map_or(0, str::len)
        };
        let tables = [&self.tables.vitola];
        let found = scan(&words, &tables).found;
        let mut vitolas = found.iter().map(|&(_, targets)| targets);
        if let Some(vitola) = vitolas.clone().rev().max_by_key(|targets| length(targets)) {
            let others = vitolas.any(|other| other != vitola);
            let name = key(&self.vitola_additions.replace_all(&without_size, " "));
            let known = known(false, others || scan(&name, &tables).rest);
            return Reading::new(vitola.iter().cloned().chain(box_pressed), known);
        }

        let vitola = self.unknown_vitola(text);
        if is_placeholder(&vitola) {
            return Reading::new(box_pressed, Known::Yes);
        }
        let number = vitola.trim_start_matches('#').trim_start();
        let named = vitola.contains(|c: char| c.is_ascii_alphabetic())
            || (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
            || is_numbered_format(&vitola);
        let target = named.then(|| Target::new(NodeType::Vitola, vitola));
        Reading::new(target.into_iter().chain(box_pressed), Known::No)
    }

    /// The text without what does not name a vitola.
    fn unknown_vitola(&self, text: &str) -> String {
        let name = self.vitola_additions.replace_all(text, "");
        let name = name.trim_end_matches(|c: char| {
            c.is_whitespace() || [',', '(', '|', '/', '-'].contains(&c)
        });
        clean(name.trim_matches([' ', ',', '-', '|']))
    }

    fn flavor(&self, text: &str) -> Reading {
        let key = key(text);
        Reading::of_entry(self.tables.flavor.get(&key), || {
            (!key.is_empty()).then(|| Target::new(NodeType::Flavor, capitalise(&key)))
        })
    }
}

/// The counterpart with the same properties.
fn copy(raw_type: NodeType, node: &Node) -> Reading {
    let mut copy = Node::new(raw_type.without_raw());
    copy.properties.clone_from(&node.properties);
    Reading {
        nodes: vec![copy],
        known: Known::Yes,
    }
}

fn known(nothing_found: bool, rest: bool) -> Known {
    match (nothing_found, rest) {
        (true, _) => Known::No,
        (false, true) => Known::Partly,
        (false, false) => Known::Yes,
    }
}

/// Whether the text is a vitola like "8-9-8", named after the layers of its box.
fn is_numbered_format(text: &str) -> bool {
    matches!(text.as_bytes(), [a, b'-', b, b'-', c] if [a, b, c].iter().all(|d| d.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::fixtures::FILES;
    use crate::tables::EMBEDDED;

    /// The nodes of a raw value as "type: value", or "type" without a value, and how known it is.
    fn read(rules: &Rules, raw_type: NodeType, v: &str) -> (Vec<String>, Known) {
        let reading = rules.read(raw_type, &Node::new(raw_type).with("v", v));
        let nodes = reading.nodes.iter().map(|node| {
            assert!(
                node.r#type.parse::<NodeType>().unwrap().raw().is_some()
                    || node.properties.is_empty()
            );
            let v = node.properties.get("v").map(|v| format!(": {v}"));
            format!("{}{}", node.r#type, v.unwrap_or_default())
        });
        (nodes.collect(), reading.known)
    }

    fn check(raw_type: NodeType, cases: &[(&str, &[&str], Known)]) {
        check_with(&FILES, raw_type, cases);
    }

    fn check_with(files: &Files, raw_type: NodeType, cases: &[(&str, &[&str], Known)]) {
        let rules = Rules::new(files).unwrap();
        for (v, nodes, known) in cases {
            let (got, got_known) = read(&rules, raw_type, v);
            assert_eq!(got, *nodes, "{raw_type} {v}");
            assert_eq!(got_known, *known, "{raw_type} {v}");
        }
    }

    #[test]
    fn strengths() {
        check(
            NodeType::CigarStrengthRaw,
            &[
                (
                    "Medium - Full",
                    &["CigarStrength: medium-to-strong"],
                    Known::Yes,
                ),
                ("MELLOW", &["CigarStrength: mild"], Known::Yes),
                ("Medium+", &["CigarStrength: medium-to-strong"], Known::Yes),
                (
                    "Meidum\n      \n  Meidum",
                    &["CigarStrength: medium"],
                    Known::Yes,
                ),
                ("kräftig", &["CigarStrength: strong"], Known::Yes),
                ("Medium\nFull", &[], Known::No),
                ("Rich", &[], Known::No),
                ("N/A", &[], Known::Yes),
            ],
        );
    }

    #[test]
    fn countries() {
        check(
            NodeType::CountryRaw,
            &[
                ("dominican", &["Country: Dominican Republic"], Known::Yes),
                ("U.S.", &["Country: United States"], Known::Yes),
                ("U.S.A.", &["Country: United States"], Known::Yes),
                (
                    "Sri Lanka; Honduras",
                    &["Country: Sri Lanka", "Country: Honduras"],
                    Known::Yes,
                ),
                ("Honduras, honduran", &["Country: Honduras"], Known::Yes),
                (
                    "United States (Miami)",
                    &["Country: United States"],
                    Known::Partly,
                ),
                ("Europe", &[], Known::No),
                ("unbekannt", &[], Known::Yes),
            ],
        );
    }

    #[test]
    fn tobaccos() {
        check(
            NodeType::CigarTobaccoLeafTypeRaw,
            &[
                (
                    "Natural Connecticut Shade (Ecuadorian)",
                    &[
                        "CigarTobaccoProperty: Natural",
                        "CigarTobaccoLeafType: Connecticut Shade",
                        "Country: Ecuador",
                    ],
                    Known::Yes,
                ),
                (
                    "Corojo ’99",
                    &["CigarTobaccoLeafType: Corojo 99"],
                    Known::Yes,
                ),
                (
                    "Criollo'98",
                    &["CigarTobaccoLeafType: Criollo 98"],
                    Known::Yes,
                ),
                // the origin of the seed is no origin of the tobacco: both countries are left out
                (
                    "Nicaraguan Cuban-Seed",
                    &["CigarTobaccoLeafType: Cuban Seed"],
                    Known::Partly,
                ),
                ("Short Filler", &["CigarShortfiller"], Known::Yes),
                ("Spanish Cedar", &[], Known::No),
                (
                    "6-Year Aged Nicaraguan",
                    &["Country: Nicaragua", "CigarTobaccoAge: 6 years"],
                    Known::Partly,
                ),
                (
                    "aged 3-6 years",
                    &["CigarTobaccoAge: 3-6 years"],
                    Known::Partly,
                ),
                (
                    "aged 3 to 6 years",
                    &["CigarTobaccoAge: 3-6 years"],
                    Known::Partly,
                ),
                ("1 year", &["CigarTobaccoAge: 1 year"], Known::Partly),
                (
                    "2.5 years, 3,5-10 years",
                    &[
                        "CigarTobaccoAge: 2.5 years",
                        "CigarTobaccoAge: 3.5-10 years",
                    ],
                    Known::Partly,
                ),
                (
                    "Habano 99, 5 years",
                    &["CigarTobaccoLeafType: Habano", "CigarTobaccoAge: 5 years"],
                    Known::Partly,
                ),
                // a sentence: no properties, and "us" is no country
                (
                    "the natural wrapper gives us a long and smooth smoke with Habano from Ecuador",
                    &["CigarTobaccoLeafType: Habano", "Country: Ecuador"],
                    Known::Partly,
                ),
                // a sentence of known words only: the property is left out
                (
                    "Habano Ecuador Habano Cuba Habano Honduras Habano Nicaragua Corojo Corojo Connecticut Shade Ligero",
                    &[
                        "CigarTobaccoLeafType: Habano",
                        "Country: Ecuador",
                        "Country: Cuba",
                        "Country: Honduras",
                        "Country: Nicaragua",
                        "CigarTobaccoLeafType: Corojo",
                        "CigarTobaccoLeafType: Connecticut Shade",
                    ],
                    Known::Partly,
                ),
                ("red pepper", &[], Known::No),
                ("Undisclosed", &[], Known::Yes),
            ],
        );
        check(
            NodeType::CigarTobaccoPropertyRaw,
            &[
                ("EMS", &["CigarTobaccoProperty: EMS"], Known::Yes),
                ("Habano", &["CigarTobaccoLeafType: Habano"], Known::Yes),
            ],
        );
    }

    #[test]
    fn vitolas() {
        check(
            NodeType::VitolaRaw,
            &[
                ("Petite Corona", &["Vitola: Petit Corona"], Known::Yes),
                (
                    "Toro 6\" x 52 Box-Pressed",
                    &["Vitola: Toro", "CigarBoxpressed"],
                    Known::Yes,
                ),
                // the most specific one, and the first of equally specific ones
                ("Toro / Churchill", &["Vitola: Churchill"], Known::Partly),
                (
                    "Robusto Belicoso Perfecto",
                    &["Vitola: Belicoso"],
                    Known::Partly,
                ),
                ("Torito", &["Vitola: Torito"], Known::No),
                ("el_toro_grande", &["Vitola: Toro Grande"], Known::Partly),
                // the size, and how it is pressed and sold, are no part of the vitola
                ("toros_toro", &["Vitola: Toro"], Known::Partly),
                ("Toro, toro", &["Vitola: Toro"], Known::Yes),
                ("Toro (en Tubo) 6 x 52", &["Vitola: Toro"], Known::Yes),
                ("wide_load", &["Vitola: Wide Load"], Known::No),
                ("Wide Load (Tubos)", &["Vitola: Wide Load"], Known::No),
                (
                    "Wide Load, BP",
                    &["Vitola: Wide Load", "CigarBoxpressed"],
                    Known::No,
                ),
                ("#3", &["Vitola: #3"], Known::No),
                ("60", &["Vitola: 60"], Known::No),
                ("8-9-8", &["Vitola: 8-9-8"], Known::No),
                ("60 5", &[], Known::No),
                ("Box Pressed", &["CigarBoxpressed"], Known::Yes),
                ("Other", &[], Known::Yes),
            ],
        );
    }

    #[test]
    fn flavours() {
        check(
            NodeType::FlavorRaw,
            &[
                ("and earth.", &["Flavor: Earth"], Known::Yes),
                ("Süß", &["Flavor: Sweet"], Known::Yes),
                (
                    "Creamy Spices",
                    &["Flavor: Cream", "Flavor: Spice"],
                    Known::Yes,
                ),
                ("Sweet-tip", &["Flavored"], Known::Yes),
                ("passion  fruit", &["Flavor: Passion Fruit"], Known::No),
                ("None", &[], Known::Yes),
            ],
        );
    }

    /// The user's decision: these stay flavours of their own. It is verified for the embedded table.
    #[test]
    fn variations_of_coffee_and_chocolate_stay_separate() {
        for (flavor, raws) in [
            ("Coffee", &["Coffee", "Kaffee"][..]),
            ("Black Coffee", &["black coffee", "Dark coffee"]),
            ("Espresso", &["Espresso", "dark espresso"]),
            ("Cappuccino", &["Cappuccino"]),
            (
                "Coffee Beans",
                &[
                    "Roasted coffee",
                    "Roasted Coffee Beans",
                    "coffee bean",
                    "Kaffeebohnen",
                ],
            ),
            ("Chocolate", &["Chocolate", "Schokolade"]),
            ("Dark Chocolate", &["Dark Chocolate", "dunkle Schokolade"]),
            ("Milk Chocolate", &["milk chocolate", "Milchschokolade"]),
            (
                "Very Dark Chocolate",
                &["Very dark chocolate", "Extra Dark Chocolate"],
            ),
        ] {
            let node = format!("Flavor: {flavor}");
            for raw in raws {
                let case = (*raw, &[node.as_str()][..], Known::Yes);
                check_with(&EMBEDDED, NodeType::FlavorRaw, &[case]);
            }
        }
    }

    #[test]
    fn brands() {
        check(
            NodeType::CigarBrandRaw,
            &[
                ("Cachitos by 1502", &["CigarBrand: 1502"], Known::Yes),
                ("La Hoja Cigar Co. ", &["CigarBrand: La Hoja"], Known::Yes),
                ("Cigar Samplers", &[], Known::Yes),
                (
                    "brand of nobody",
                    &["CigarBrand: Brand Of Nobody"],
                    Known::No,
                ),
                (
                    "Brand  of Nobody",
                    &["CigarBrand: Brand of Nobody"],
                    Known::No,
                ),
                ("n/a", &[], Known::Yes),
            ],
        );
    }

    #[test]
    fn names() {
        check(
            NodeType::CigarNameRaw,
            &[
                ("No. 2  Box of 25", &["CigarName: No. 2"], Known::Yes),
                (
                    "ADVentura The Explorer | Gordo | Box of 20",
                    &["CigarName: ADVentura The Explorer | Gordo"],
                    Known::Yes,
                ),
                (
                    "Excalibur - Toro (Box of 10)",
                    &["CigarName: Excalibur - Toro"],
                    Known::Yes,
                ),
                (
                    "Toro - Bundle - 24 Total Cigars",
                    &["CigarName: Toro - Bundle"],
                    Known::Yes,
                ),
                (
                    "Toro - Pack of 5 - Single",
                    &["CigarName: Toro"],
                    Known::Yes,
                ),
                ("Toro (20)", &["CigarName: Toro"], Known::Yes),
                ("Robusto 10/20", &["CigarName: Robusto"], Known::Yes),
                // not at the end, a part of a word, and nothing but the packaging
                ("Box of 20 Toro", &["CigarName: Box of 20 Toro"], Known::Yes),
                ("Toro(20)", &["CigarName: Toro(20)"], Known::Yes),
                ("Box of 20", &["CigarName: Box of 20"], Known::Yes),
                ("N/A", &[], Known::Yes),
            ],
        );
    }

    /// The time to read a name stays proportional to its length.
    #[test]
    fn a_name_loses_a_limited_number_of_packagings() {
        let name = format!("Toro{}", " Single".repeat(MOST_PACKAGINGS + 2));
        check(
            NodeType::CigarNameRaw,
            &[(&name, &["CigarName: Toro Single Single"], Known::Yes)],
        );
    }

    #[test]
    fn numbers_are_copied() {
        let rules = Rules::new(&FILES).unwrap();
        let gauge = |v: i32| {
            let node = Node::new(NodeType::RingGaugeRaw).with("v", v);
            rules.read(NodeType::RingGaugeRaw, &node)
        };
        assert_eq!(
            gauge(100).nodes,
            [Node::new(NodeType::RingGauge).with("v", 100)]
        );
        assert_eq!(gauge(101), Reading::left_out());

        let length = Node::new(NodeType::LengthRaw).with("mm", 152.4);
        assert_eq!(
            rules.read(NodeType::LengthRaw, &length).nodes,
            [Node::new(NodeType::Length).with("mm", 152.4)]
        );
    }

    #[test]
    fn the_types_without_rules_keep_their_texts() {
        let rules = Rules::new(&FILES).unwrap();
        let types = [
            NodeType::CigarSeriesRaw,
            NodeType::CigarManufacturerRaw,
            NodeType::CigarBlendMasterRaw,
            NodeType::CigarTobaccoAgeRaw,
            NodeType::CigarBodyRaw,
            NodeType::BeverageNameRaw,
            NodeType::BeverageBrandRaw,
            NodeType::BeverageStrengthRaw,
            NodeType::BeverageBodyRaw,
            NodeType::FoodNameRaw,
            NodeType::FoodBrandRaw,
            NodeType::FoodStrengthRaw,
            NodeType::FoodBodyRaw,
            NodeType::PlaceRaw,
            NodeType::WeatherConditionRaw,
        ];
        for raw_type in types {
            let (nodes, known) = read(&rules, raw_type, " medium \n full_body ");
            assert_eq!(
                nodes,
                [format!("{}: medium full_body", raw_type.without_raw())]
            );
            assert_eq!(known, Known::Yes);
            assert_eq!(read(&rules, raw_type, "unknown").0, Vec::<String>::new());
        }
    }
}
