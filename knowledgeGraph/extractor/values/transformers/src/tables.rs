//! The tables of the normalized values, embedded at compile time.
//!
//! A row maps a `key` to a value. The keys are compared as [`key`] returns them, so the
//! spelling of a key in the file does not matter.

use std::collections::{HashMap, HashSet};

use adapter_repo_graph::{Node, NodeType, UnknownType};

use crate::text::key;

/// The contents of the csv files.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Files {
    pub(crate) country: &'static str,
    pub(crate) strength: &'static str,
    pub(crate) tobacco: &'static str,
    pub(crate) vitola: &'static str,
    pub(crate) flavor: &'static str,
    /// The file in the root of the repository that the user edits.
    pub(crate) brands: &'static str,
}

pub(crate) const EMBEDDED: Files = Files {
    country: include_str!("../tables/country.csv"),
    strength: include_str!("../tables/strength.csv"),
    tobacco: include_str!("../tables/tobacco.csv"),
    vitola: include_str!("../tables/vitola.csv"),
    flavor: include_str!("../tables/flavor.csv"),
    brands: include_str!("../../../../../cigarBrandGroups.csv"),
};

/// Separates several values in one row, e.g. "Honey; Berry".
const SEPARATOR: char = ';';

/// An invalid table. They are embedded, so it is a mistake in the file of the repository.
#[derive(Debug, thiserror::Error)]
pub enum TableError {
    #[error("cannot read the table `{table}`: {source}")]
    Unreadable {
        table: &'static str,
        source: csv::Error,
    },
    #[error("the table `{table}` has no column `{column}`")]
    MissingColumn {
        table: &'static str,
        column: &'static str,
    },
    #[error("the key `{key}` in the row {row} of the table `{table}` has no letters and digits")]
    EmptyKey {
        table: &'static str,
        /// Number of the row, without the header, from 1.
        row: usize,
        key: String,
    },
    #[error("the key `{key}` is repeated in the table `{table}`")]
    DuplicateKey { table: &'static str, key: String },
    #[error("the key `{key}` of the table `{table}` has an unknown type: {source}")]
    UnknownType {
        table: &'static str,
        key: String,
        source: UnknownType,
    },
    #[error(
        "the key `{key}` of the table `{table}` has an empty value, or one that `{node_type}` cannot have"
    )]
    WrongValue {
        table: &'static str,
        key: String,
        node_type: NodeType,
    },
}

/// A normalized node with a text, or without any property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) node_type: NodeType,
    /// `None` for the types without properties, e.g. `Flavored`.
    pub(crate) v: Option<String>,
}

impl Target {
    pub(crate) fn new(node_type: NodeType, v: impl Into<String>) -> Self {
        Self {
            node_type,
            v: Some(v.into()),
        }
    }

    pub(crate) fn flag(node_type: NodeType) -> Self {
        Self { node_type, v: None }
    }
}

impl From<Target> for Node {
    fn from(target: Target) -> Self {
        let node = Self::new(target.node_type);
        match target.v {
            Some(v) => node.with("v", v),
            None => node,
        }
    }
}

/// The normalized nodes by the [`key`] of the raw value.
#[derive(Debug, Default)]
pub(crate) struct Table {
    entries: HashMap<String, Vec<Target>>,
    /// The number of words of the longest key.
    longest: usize,
}

impl Table {
    /// The nodes of the key. Empty if the table excludes the value.
    pub(crate) fn get(&self, key: &str) -> Option<&[Target]> {
        self.entries.get(key).map(Vec::as_slice)
    }

    fn insert(&mut self, key: String, targets: Vec<Target>) {
        self.longest = self.longest.max(key.split(' ').count());
        self.entries.insert(key, targets);
    }

    /// A table with the columns `key` and `column`, whose values all have the same type.
    fn of_type(
        table: &'static str,
        csv: &str,
        column: &'static str,
        node_type: NodeType,
    ) -> Result<Self, TableError> {
        Self::build(table, rows(table, csv, ["key", column])?, |key, [v]| {
            targets(table, key, node_type, &v)
        })
    }

    /// A table with the columns `key`, `type` and `v`.
    fn of_types(table: &'static str, csv: &str) -> Result<Self, TableError> {
        let rows = rows(table, csv, ["key", "type", "v"])?;
        Self::build(table, rows, |key, [node_type, v]| {
            let node_type = node_type
                .parse()
                .map_err(|source| TableError::UnknownType {
                    table,
                    key: key.to_owned(),
                    source,
                })?;
            targets(table, key, node_type, &v)
        })
    }

    fn build<const N: usize>(
        table: &'static str,
        rows: Vec<(String, [String; N])>,
        targets: impl Fn(&str, [String; N]) -> Result<Vec<Target>, TableError>,
    ) -> Result<Self, TableError> {
        let mut built = Self::default();
        for (raw, values) in rows {
            let key = key(&raw);
            if built.entries.contains_key(&key) {
                return Err(TableError::DuplicateKey { table, key });
            }
            let targets = targets(&key, values)?;
            built.insert(key, targets);
        }
        Ok(built)
    }

    /// The brands. Several spellings of a brand can have the same [`key`], but not different brands.
    /// An empty value marks what is no brand.
    fn of_brands(table: &'static str, csv: &str) -> Result<Self, TableError> {
        let mut built = Self::default();
        let mut raws = HashSet::new();
        for (raw, [v]) in rows(table, csv, ["CigarBrand.v", "CigarBrandGroup.v"])? {
            let targets = match v.as_str() {
                "" => vec![],
                v => vec![Target::new(NodeType::CigarBrand, v)],
            };
            let key = key(&raw);
            let differs = built.get(&key).is_some_and(|known| known != targets);
            if differs || !raws.insert(raw.clone()) {
                return Err(TableError::DuplicateKey { table, key: raw });
            }
            built.insert(key, targets);
        }
        Ok(built)
    }
}

/// The nodes of the value of a row.
fn targets(
    table: &'static str,
    key: &str,
    node_type: NodeType,
    v: &str,
) -> Result<Vec<Target>, TableError> {
    let wrong_value = || TableError::WrongValue {
        table,
        key: key.to_owned(),
        node_type,
    };
    if !node_type.has_idf() {
        return match v {
            "" => Ok(vec![Target::flag(node_type)]),
            _ => Err(wrong_value()),
        };
    }
    v.split(SEPARATOR)
        .map(|v| match v.trim() {
            "" => Err(wrong_value()),
            v => Ok(Target::new(node_type, v)),
        })
        .collect()
}

/// The raw key, and the other columns of every row. The values are trimmed, the key is as is.
fn rows<const N: usize, const M: usize>(
    table: &'static str,
    csv: &str,
    columns: [&'static str; M],
) -> Result<Vec<(String, [String; N])>, TableError> {
    const { assert!(M == N + 1, "the key, and the other columns") };
    let unreadable = |source| TableError::Unreadable { table, source };
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    let header = reader.headers().map_err(unreadable)?.clone();
    let mut indices = [0; M];
    for (index, column) in indices.iter_mut().zip(columns) {
        *index = header
            .iter()
            .position(|name| name == column)
            .ok_or(TableError::MissingColumn { table, column })?;
    }
    let mut rows = vec![];
    for (i, record) in reader.records().enumerate() {
        let record = record.map_err(unreadable)?;
        // the reader rejects the records with another number of fields than the header
        let field = |column: usize| record.get(indices[column]).unwrap_or_default();
        let raw = field(0).to_owned();
        if key(&raw).is_empty() {
            return Err(TableError::EmptyKey {
                table,
                row: i + 1,
                key: raw,
            });
        }
        rows.push((raw, std::array::from_fn(|n| field(n + 1).trim().to_owned())));
    }
    Ok(rows)
}

/// What the words of a text mean.
pub(crate) struct Scan<'a> {
    /// The keys found in the text, with their nodes, in the order of the text.
    pub(crate) found: Vec<(String, &'a [Target])>,
    /// Whether some words are in no key.
    pub(crate) rest: bool,
}

/// Finds the keys of the tables in the text, which is a [`key`] itself. The longest key wins, e.g.
/// "petit corona" over "corona", and the first table, if two have the same key.
pub(crate) fn scan<'a>(text: &str, tables: &[&'a Table]) -> Scan<'a> {
    let longest = tables.iter().map(|table| table.longest).max().unwrap_or(0);
    let words: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
    let mut scan = Scan {
        found: vec![],
        rest: false,
    };
    let mut start = 0;
    while start < words.len() {
        let lengths = (1..=longest.min(words.len() - start)).rev();
        let found = lengths.into_iter().find_map(|length| {
            let phrase = words[start..start + length].join(" ");
            let targets = tables.iter().find_map(|table| table.get(&phrase))?;
            Some((length, phrase, targets))
        });
        if let Some((length, phrase, targets)) = found {
            scan.found.push((phrase, targets));
            start += length;
        } else {
            scan.rest = true;
            start += 1;
        }
    }
    scan
}

/// All tables.
#[derive(Debug)]
pub(crate) struct Tables {
    pub(crate) country: Table,
    pub(crate) strength: Table,
    pub(crate) tobacco: Table,
    pub(crate) vitola: Table,
    pub(crate) flavor: Table,
    pub(crate) brand: Table,
}

impl Tables {
    pub(crate) fn new(files: &Files) -> Result<Self, TableError> {
        Ok(Self {
            country: Table::of_type("country", files.country, "Country.v", NodeType::Country)?,
            strength: Table::of_type(
                "strength",
                files.strength,
                "CigarStrength.v",
                NodeType::CigarStrength,
            )?,
            tobacco: Table::of_types("tobacco", files.tobacco)?,
            vitola: Table::of_type("vitola", files.vitola, "Vitola.v", NodeType::Vitola)?,
            flavor: Table::of_types("flavor", files.flavor)?,
            brand: Table::of_brands("cigarBrandGroups", files.brands)?,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use adapter_repo_graph::{EdgeType, Graph, is_edge_allowed, validate};

    use super::*;
    use crate::fixtures::FILES;
    use crate::rules::{Known, Rules};
    use crate::text::spacing;

    /// Fails on a duplicate key, an unknown type, an empty key, and a wrong value in any table.
    #[test]
    fn the_embedded_tables_are_valid() {
        let tables = Tables::new(&EMBEDDED).unwrap();
        for (table, types) in [
            (&tables.country, &[NodeType::Country][..]),
            (&tables.strength, &[NodeType::CigarStrength]),
            (
                &tables.tobacco,
                &[
                    NodeType::CigarTobaccoLeafType,
                    NodeType::CigarTobaccoProperty,
                    NodeType::CigarTobaccoAge,
                    NodeType::CigarShortfiller,
                    NodeType::Country,
                ],
            ),
            (&tables.vitola, &[NodeType::Vitola]),
            (&tables.flavor, &[NodeType::Flavor, NodeType::Flavored]),
            (&tables.brand, &[NodeType::CigarBrand]),
        ] {
            assert!(!table.entries.is_empty());
            for target in table.entries.values().flatten() {
                assert!(types.contains(&target.node_type), "{target:?}");
                assert!(target.v.as_ref().is_none_or(|v| *v == spacing(v)));
                let mut graph = Graph::default();
                let fact = graph.add_node(
                    Node::new(NodeType::Fact)
                        .with("url", "https://example.com/1")
                        .with("createdAt", 1),
                );
                let node = graph.add_node(target.clone().into());
                let mut edges = EdgeType::ALL.iter();
                let edge = edges
                    .find(|&&edge| is_edge_allowed(NodeType::Fact, edge, target.node_type))
                    .unwrap();
                graph.add_edge(*edge, fact, node);
                validate(&[graph]).unwrap();
            }
        }
    }

    /// The raw values of the rows that do not give the nodes of their row, e.g. of a key that is a
    /// placeholder, or that another rule changes before it is compared.
    fn rows_without_effect(files: &Files) -> Vec<String> {
        let rules = Rules::new(files).unwrap();
        let tables = Tables::new(files).unwrap();
        let mut without_effect = vec![];
        for (raw_type, table, csv, column) in [
            (NodeType::CountryRaw, &tables.country, files.country, "key"),
            (
                NodeType::CigarStrengthRaw,
                &tables.strength,
                files.strength,
                "key",
            ),
            (
                NodeType::CigarTobaccoLeafTypeRaw,
                &tables.tobacco,
                files.tobacco,
                "key",
            ),
            (NodeType::VitolaRaw, &tables.vitola, files.vitola, "key"),
            (NodeType::FlavorRaw, &tables.flavor, files.flavor, "key"),
            (
                NodeType::CigarBrandRaw,
                &tables.brand,
                files.brands,
                "CigarBrand.v",
            ),
        ] {
            for (raw, []) in rows("t", csv, [column]).unwrap() {
                let reading = rules.read(raw_type, &Node::new(raw_type).with("v", raw.as_str()));
                let targets = table.get(&key(&raw)).unwrap().iter().cloned();
                let targets: Vec<Node> = targets.map(Node::from).collect();
                // another rule can add nodes, e.g. a `CigarBoxpressed`
                let same = reading.nodes.starts_with(&targets);
                let excluded = targets.is_empty() && !reading.nodes.is_empty();
                if reading.known == Known::No || !same || excluded {
                    without_effect.push(raw);
                }
            }
        }
        without_effect
    }

    #[test]
    fn every_row_of_the_embedded_tables_has_an_effect() {
        assert_eq!(rows_without_effect(&EMBEDDED), Vec::<String>::new());
    }

    #[test]
    fn finds_the_rows_without_an_effect() {
        let files = Files {
            strength: "key,CigarStrength.v\nrich,strong\nbold+,strong\n",
            tobacco: "key,type,v\nspanish cedar,CigarTobaccoProperty,Cedar\n",
            vitola: "key,Vitola.v\n6 x 50,Toro\ntoro,Toro\n",
            flavor: "key,type,v\nother,Flavor,Spice\n",
            ..FILES
        };
        assert_eq!(
            rows_without_effect(&files),
            ["bold+", "spanish cedar", "6 x 50", "other"]
        );
    }

    /// Another spelling of the same value would stay a node of its own.
    #[test]
    fn the_values_of_a_table_have_one_spelling() {
        let tables = Tables::new(&EMBEDDED).unwrap();
        for table in [
            &tables.country,
            &tables.strength,
            &tables.tobacco,
            &tables.vitola,
            &tables.flavor,
        ] {
            let mut spellings = HashMap::new();
            for target in table.entries.values().flatten() {
                let Some(v) = &target.v else { continue };
                let first = spellings.entry((target.node_type, key(v))).or_insert(v);
                assert_eq!(*first, v);
            }
        }
    }

    #[test]
    fn rejects_an_invalid_table() {
        let of_types = |rows: &str| Table::of_types("t", &format!("key,type,v\n{rows}"));
        assert!(of_types("a,Flavor,A\nb,Flavored,\nc,Flavor,A; B\n").is_ok());
        assert!(matches!(
            of_types("San Andrés,Flavor,A\nsan-andres,Flavor,A\n").unwrap_err(),
            TableError::DuplicateKey { key, .. } if key == "san andres"
        ));
        assert!(matches!(
            of_types("a,Flavour,A\n").unwrap_err(),
            TableError::UnknownType { key, .. } if key == "a"
        ));
        for key in ["", " ", "-"] {
            assert!(matches!(
                of_types(&format!("a,Flavor,A\n{key},Flavor,A\n")).unwrap_err(),
                TableError::EmptyKey { row: 2, .. }
            ));
        }
        for row in ["a,Flavor,", "a,Flavor,A;", "a,Flavored,A"] {
            assert!(matches!(
                of_types(row).unwrap_err(),
                TableError::WrongValue { .. }
            ));
        }
        assert!(matches!(
            of_types("a,Flavor\n").unwrap_err(),
            TableError::Unreadable { .. }
        ));
        assert!(matches!(
            Table::of_types("t", "key,type\na,Flavor\n").unwrap_err(),
            TableError::MissingColumn { column: "v", .. }
        ));
    }

    #[test]
    fn rejects_contradicting_brands() {
        let of_brands = |rows: &str| {
            Table::of_brands("t", &format!("CigarBrand.v,n,CigarBrandGroup.v\n{rows}"))
        };
        let brands = of_brands("1502 Cigars,9,1502\n1502 cigars,1,1502\nSamplers,2,\n").unwrap();
        assert_eq!(
            brands.get("1502 cigars").unwrap(),
            [Target::new(NodeType::CigarBrand, "1502")]
        );
        assert_eq!(brands.get("samplers").unwrap(), []);
        assert!(brands.get("1502").is_none());
        for rows in ["A,1,A\nA,1,A\n", "A,1,A\na,1,B\n", "A,1,A\na,1,\n"] {
            assert!(matches!(
                of_brands(rows).unwrap_err(),
                TableError::DuplicateKey { .. }
            ));
        }
        assert!(matches!(
            of_brands(" ,1,A\n").unwrap_err(),
            TableError::EmptyKey { row: 1, .. }
        ));
    }

    #[test]
    fn the_longest_key_wins() {
        let tables = Tables::new(&FILES).unwrap();
        let found = |text: &str| {
            let scan = scan(text, &[&tables.vitola]);
            let phrases: Vec<_> = scan.found.into_iter().map(|(phrase, _)| phrase).collect();
            (phrases, scan.rest)
        };
        assert_eq!(
            found("petite corona"),
            (vec!["petite corona".into()], false)
        );
        assert_eq!(
            found("corona no 1 toro"),
            (vec!["corona".into(), "toro".into()], true)
        );
        assert_eq!(found(""), (vec![], false));
    }
}
