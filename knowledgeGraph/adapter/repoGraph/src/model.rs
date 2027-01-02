//! The data model: the only place in the code that mirrors the "Data Model" section of the
//! project's `README.md`. A test compares the two.

use std::fmt;
use std::str::FromStr;

/// The type is not defined in the data model.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("type `{0}` is not defined in the data model")]
pub struct UnknownType(pub String);

/// Defines an enum with the mapping to and from the text used in the data model.
macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            /// All types, in the order of the data model.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The type as spelled in the data model.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl From<$name> for String {
            fn from(v: $name) -> Self {
                v.as_str().to_owned()
            }
        }

        impl FromStr for $name {
            type Err = UnknownType;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(UnknownType(s.to_owned())),
                }
            }
        }
    };
}

text_enum! {
    /// The node types a caller can write.
    ///
    /// The types with the suffix `Raw` have the values as the source spells them, see
    /// [`NodeType::raw`].
    NodeType {
        Fact => "Fact",
        CigarName => "CigarName",
        CigarSeries => "CigarSeries",
        CigarBrand => "CigarBrand",
        CigarBrandFamily => "CigarBrandFamily",
        CigarManufacturer => "CigarManufacturer",
        CigarBlendMaster => "CigarBlendMaster",
        CigarTobaccoLeafType => "CigarTobaccoLeafType",
        CigarTobaccoAge => "CigarTobaccoAge",
        CigarTobaccoProperty => "CigarTobaccoProperty",
        Length => "Length",
        RingGauge => "RingGauge",
        Vitola => "Vitola",
        CigarStrength => "CigarStrength",
        CigarBody => "CigarBody",
        Image => "Image",
        Country => "Country",
        Price => "Price",
        Flavor => "Flavor",
        CigarBoxpressed => "CigarBoxpressed",
        CigarShortfiller => "CigarShortfiller",
        Discontinued => "Discontinued",
        Flavored => "Flavored",
        Video => "Video",
        Description => "Description",
        Review => "Review",
        BeverageName => "BeverageName",
        BeverageBrand => "BeverageBrand",
        BeverageStrength => "BeverageStrength",
        BeverageBody => "BeverageBody",
        FoodName => "FoodName",
        FoodBrand => "FoodBrand",
        FoodStrength => "FoodStrength",
        FoodBody => "FoodBody",
        Place => "Place",
        WeatherCondition => "WeatherCondition",
        CigarNameRaw => "CigarNameRaw",
        CigarSeriesRaw => "CigarSeriesRaw",
        CigarBrandRaw => "CigarBrandRaw",
        CigarManufacturerRaw => "CigarManufacturerRaw",
        CigarBlendMasterRaw => "CigarBlendMasterRaw",
        CigarTobaccoLeafTypeRaw => "CigarTobaccoLeafTypeRaw",
        CigarTobaccoAgeRaw => "CigarTobaccoAgeRaw",
        CigarTobaccoPropertyRaw => "CigarTobaccoPropertyRaw",
        LengthRaw => "LengthRaw",
        RingGaugeRaw => "RingGaugeRaw",
        VitolaRaw => "VitolaRaw",
        CigarStrengthRaw => "CigarStrengthRaw",
        CigarBodyRaw => "CigarBodyRaw",
        CountryRaw => "CountryRaw",
        PriceRaw => "PriceRaw",
        FlavorRaw => "FlavorRaw",
        BeverageNameRaw => "BeverageNameRaw",
        BeverageBrandRaw => "BeverageBrandRaw",
        BeverageStrengthRaw => "BeverageStrengthRaw",
        BeverageBodyRaw => "BeverageBodyRaw",
        FoodNameRaw => "FoodNameRaw",
        FoodBrandRaw => "FoodBrandRaw",
        FoodStrengthRaw => "FoodStrengthRaw",
        FoodBodyRaw => "FoodBodyRaw",
        PlaceRaw => "PlaceRaw",
        WeatherConditionRaw => "WeatherConditionRaw",
    }
}

text_enum! {
    /// The edge types a caller can write.
    EdgeType {
        Id => "id",
        Manufacturing => "manufacturing",
        Wrapper => "wrapper",
        Binder => "binder",
        Filler => "filler",
        WithTobacco => "withTobacco",
        Shape => "shape",
        Experience => "experience",
        Price => "price",
        Media => "media",
        TextInfo => "textInfo",
        Reviews => "reviews",
        Sub => "sub",
    }
}

/// The type of a property's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyType {
    String,
    /// Text with an absolute URL that has a host.
    Url,
    Int,
    /// Neither NaN nor infinite.
    Float,
}

impl fmt::Display for PropertyType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::String => "a string",
            Self::Url => "an absolute URL",
            Self::Int => "an int64",
            Self::Float => "a finite float64",
        })
    }
}

/// The property that identifies a node together with its type, calculated by the client.
///
/// It does not depend on the name of the type: a type can be renamed without updating it.
pub(crate) const IDF: &str = "idf";

/// The system node of an execution that changed the graph.
pub(crate) const COMMIT: &str = "Commit";
const SYSTEM_EDGES: [&str; 5] = [
    "nodeCreated",
    "nodeDeleted",
    "nodeUpdated",
    "edgeCreated",
    "edgeDeleted",
];
/// Marks the type of an edge as deleted.
pub(crate) const DELETED_EDGE_PREFIX: &str = "had_";

pub(crate) fn is_system_node(node_type: &str) -> bool {
    node_type == COMMIT
}

pub(crate) fn is_system_edge(edge_type: &str) -> bool {
    SYSTEM_EDGES.contains(&edge_type) || edge_type.starts_with(DELETED_EDGE_PREFIX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Property {
    pub(crate) name: &'static str,
    pub(crate) value_type: PropertyType,
    pub(crate) optional: bool,
}

const fn required(name: &'static str, value_type: PropertyType) -> Property {
    Property {
        name,
        value_type,
        optional: false,
    }
}

const fn optional(name: &'static str, value_type: PropertyType) -> Property {
    Property {
        name,
        value_type,
        optional: true,
    }
}

/// The values that identify a node within its type, in the order of their concatenation in `idf`.
/// Without any value, the node has no `idf`, see [`NodeType::has_idf`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    /// The properties of the only `Fact` the node is connected to. Empty if it does not depend on
    /// a `Fact`.
    pub(crate) fact: &'static [&'static str],
    /// The node's own properties.
    pub(crate) own: &'static [&'static str],
}

const fn own(names: &'static [&'static str]) -> Key {
    Key {
        fact: &[],
        own: names,
    }
}

impl NodeType {
    /// The counter-type without the suffix `Raw`, e.g. `CigarBrand` of `CigarBrandRaw`, or the type
    /// itself if it is not a `Raw` one.
    ///
    /// A `Raw` type has the properties, the keys and the edges of its counter-type. This is the only
    /// place that relates them, everything else is derived from it.
    #[must_use]
    pub const fn without_raw(self) -> Self {
        match self {
            Self::CigarNameRaw => Self::CigarName,
            Self::CigarSeriesRaw => Self::CigarSeries,
            Self::CigarBrandRaw => Self::CigarBrand,
            Self::CigarManufacturerRaw => Self::CigarManufacturer,
            Self::CigarBlendMasterRaw => Self::CigarBlendMaster,
            Self::CigarTobaccoLeafTypeRaw => Self::CigarTobaccoLeafType,
            Self::CigarTobaccoAgeRaw => Self::CigarTobaccoAge,
            Self::CigarTobaccoPropertyRaw => Self::CigarTobaccoProperty,
            Self::LengthRaw => Self::Length,
            Self::RingGaugeRaw => Self::RingGauge,
            Self::VitolaRaw => Self::Vitola,
            Self::CigarStrengthRaw => Self::CigarStrength,
            Self::CigarBodyRaw => Self::CigarBody,
            Self::CountryRaw => Self::Country,
            Self::PriceRaw => Self::Price,
            Self::FlavorRaw => Self::Flavor,
            Self::BeverageNameRaw => Self::BeverageName,
            Self::BeverageBrandRaw => Self::BeverageBrand,
            Self::BeverageStrengthRaw => Self::BeverageStrength,
            Self::BeverageBodyRaw => Self::BeverageBody,
            Self::FoodNameRaw => Self::FoodName,
            Self::FoodBrandRaw => Self::FoodBrand,
            Self::FoodStrengthRaw => Self::FoodStrength,
            Self::FoodBodyRaw => Self::FoodBody,
            Self::PlaceRaw => Self::Place,
            Self::WeatherConditionRaw => Self::WeatherCondition,
            _ => self,
        }
    }

    /// The `Raw` counter-type, e.g. `CigarBrandRaw` of `CigarBrand`. `None` if the data model defines
    /// none, e.g. for `Fact`, and for the `Raw` types themselves.
    #[must_use]
    pub fn raw(self) -> Option<Self> {
        let mut types = Self::ALL.iter().copied();
        types.find(|&other| other != self && other.without_raw() == self)
    }

    /// The properties of the node, except `idf`.
    pub(crate) const fn properties(self) -> &'static [Property] {
        const FACT: &[Property] = &[
            required("url", PropertyType::Url),
            required("createdAt", PropertyType::Int),
        ];
        const LENGTH: &[Property] = &[required("mm", PropertyType::Float)];
        const RING_GAUGE: &[Property] = &[required("v", PropertyType::Int)];
        const MEDIA: &[Property] = &[
            required("url", PropertyType::Url),
            optional("info", PropertyType::String),
        ];
        const PRICE: &[Property] = &[
            required("v", PropertyType::Float),
            required("originalCurrency", PropertyType::String),
            required("lastCheckedAt", PropertyType::Int),
            required("shopName", PropertyType::String),
            required("unit", PropertyType::Int),
        ];
        const REVIEW: &[Property] = &[
            required("v", PropertyType::String),
            optional("score", PropertyType::String),
            optional("date", PropertyType::String),
            optional("source", PropertyType::String),
        ];
        const TEXT: &[Property] = &[required("v", PropertyType::String)];

        match self.without_raw() {
            Self::Fact => FACT,
            Self::Length => LENGTH,
            Self::RingGauge => RING_GAUGE,
            Self::Image | Self::Video => MEDIA,
            Self::Price => PRICE,
            Self::Review => REVIEW,
            Self::CigarBoxpressed
            | Self::CigarShortfiller
            | Self::Discontinued
            | Self::Flavored => &[],
            _ => TEXT,
        }
    }

    /// Whether the nodes are identified by their type and `idf`.
    ///
    /// The nodes of a type without key values have no `idf`: they are all the same, so the type
    /// alone identifies the only one. This is the only place that tells them apart.
    #[must_use]
    pub const fn has_idf(self) -> bool {
        let Key { fact, own } = self.key();
        !fact.is_empty() || !own.is_empty()
    }

    /// Whether the nodes are identified by the `Fact` they are connected to, e.g. a `Price`: equal
    /// nodes of two `Fact`s are different ones.
    #[must_use]
    pub const fn depends_on_fact(self) -> bool {
        !self.key().fact.is_empty()
    }

    pub(crate) const fn key(self) -> Key {
        match self.without_raw() {
            Self::Fact | Self::Image | Self::Video => own(&["url"]),
            Self::Description | Self::Review => Key {
                fact: &["url"],
                own: &[],
            },
            Self::Price => Key {
                fact: &["url"],
                own: &["shopName", "v", "originalCurrency", "unit"],
            },
            Self::Length => own(&["mm"]),
            Self::CigarBoxpressed
            | Self::CigarShortfiller
            | Self::Discontinued
            | Self::Flavored => own(&[]),
            _ => own(&["v"]),
        }
    }
}

/// The allowed combinations of the start node, the edge and the end nodes, without the `Raw` types:
/// they have the edges of their counter-types, see [`is_edge_allowed`].
const EDGES: &[(NodeType, EdgeType, &[NodeType])] = {
    use NodeType::{
        BeverageBody, BeverageBrand, BeverageName, BeverageStrength, CigarBlendMaster, CigarBody,
        CigarBoxpressed, CigarBrand, CigarBrandFamily, CigarManufacturer, CigarName, CigarSeries,
        CigarShortfiller, CigarStrength, CigarTobaccoAge, CigarTobaccoLeafType,
        CigarTobaccoProperty, Country, Description, Discontinued, Fact, Flavor, Flavored, FoodBody,
        FoodBrand, FoodName, FoodStrength, Image, Length, Place, Price, Review, RingGauge, Video,
        Vitola, WeatherCondition,
    };
    const LEAF: &[NodeType] = &[
        CigarTobaccoLeafType,
        CigarTobaccoProperty,
        CigarTobaccoAge,
        Country,
    ];
    &[
        (
            Fact,
            EdgeType::Id,
            &[
                CigarName,
                CigarSeries,
                CigarBrand,
                CigarBrandFamily,
                BeverageBrand,
                BeverageName,
                FoodBrand,
                FoodName,
            ],
        ),
        (
            Fact,
            EdgeType::Manufacturing,
            &[
                CigarManufacturer,
                CigarBlendMaster,
                Country,
                Discontinued,
                CigarShortfiller,
                Flavored,
            ],
        ),
        (Fact, EdgeType::Wrapper, LEAF),
        (Fact, EdgeType::Binder, LEAF),
        (Fact, EdgeType::Filler, LEAF),
        (
            Fact,
            EdgeType::WithTobacco,
            &[CigarTobaccoProperty, CigarTobaccoAge],
        ),
        (
            Fact,
            EdgeType::Shape,
            &[Length, RingGauge, Vitola, CigarBoxpressed],
        ),
        (
            Fact,
            EdgeType::Experience,
            &[
                Flavor,
                CigarStrength,
                CigarBody,
                Place,
                WeatherCondition,
                BeverageStrength,
                BeverageBody,
                FoodStrength,
                FoodBody,
            ],
        ),
        (Fact, EdgeType::Price, &[Price]),
        (Fact, EdgeType::Media, &[Image, Video]),
        (Fact, EdgeType::TextInfo, &[Description, Review]),
        (
            Review,
            EdgeType::Reviews,
            &[
                CigarName,
                CigarBrand,
                CigarSeries,
                BeverageName,
                BeverageBrand,
            ],
        ),
        (CigarBrandFamily, EdgeType::Sub, &[CigarBrand]),
    ]
};

/// Whether the data model defines the edge between the nodes of both types.
#[must_use]
pub fn is_edge_allowed(from: NodeType, edge_type: EdgeType, to: NodeType) -> bool {
    let (from, to) = (from.without_raw(), to.without_raw());
    EDGES
        .iter()
        .any(|(start, edge, ends)| *start == from && *edge == edge_type && ends.contains(&to))
}

/// Whether the data model defines edges that start at the nodes of the type.
pub(crate) fn has_outgoing_edges(node_type: NodeType) -> bool {
    let node_type = node_type.without_raw();
    EDGES.iter().any(|&(start, ..)| start == node_type)
}

/// Whether the data model defines the optional property `weight` for the edges of the type.
#[must_use]
pub const fn has_weight(edge_type: EdgeType) -> bool {
    matches!(edge_type, EdgeType::Experience)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::BTreeSet;

    use super::*;
    use crate::fixtures::edges;

    const README: &str = include_str!("../../../../README.md");

    /// The lines of the README data model between the lines `start` and `end`.
    fn readme_section(start: &str, end: &str) -> Vec<&'static str> {
        README
            .lines()
            .skip_while(|line| *line != start)
            .skip(1)
            .take_while(|line| *line != end)
            .filter(|line| !line.trim().is_empty() && !line.trim().starts_with('#'))
            .collect()
    }

    fn describe(property: &Property) -> (String, String) {
        let text = match property.value_type {
            PropertyType::String => "string",
            PropertyType::Url => "url",
            PropertyType::Int => "int",
            PropertyType::Float => "float64",
        };
        let suffix = if property.optional { ", optional" } else { "" };
        (property.name.to_owned(), format!("{text}{suffix}"))
    }

    fn describe_readme(line: &str) -> (String, String) {
        let (name, definition) = line.trim().split_once(": ").unwrap();
        let text = match definition {
            "string, url" => "url",
            "int" | "Unix epoch, int64" => "int",
            "float64" | "float64, optional" | "string" | "string, optional" => definition,
            _ => unreachable!("unexpected definition: {line}"),
        };
        (name.to_owned(), text.to_owned())
    }

    /// The types that the README defines no `Raw` counter-type for.
    fn types_without_raw() -> BTreeSet<&'static str> {
        README
            .lines()
            .skip_while(|line| *line != "- The nodes without `Raw` counter-types:")
            .skip(1)
            .map_while(|line| line.strip_prefix("  - `")?.strip_suffix('`'))
            .collect()
    }

    /// The name of the `Raw` counter-type, if the README defines one.
    fn readme_raw(node_type: &str) -> Option<String> {
        (!types_without_raw().contains(node_type)).then(|| format!("{node_type}Raw"))
    }

    /// The edge of the README, and the same one from and to the `Raw` counter-types of its nodes.
    fn with_raw(edge: &str) -> Vec<String> {
        let (from, rest) = edge.split_once("-[:").unwrap();
        let (edge_type, to) = rest.split_once("]->").unwrap();
        let types = |node_type: &str| [Some(node_type.to_owned()), readme_raw(node_type)];
        let mut edges = vec![];
        for from in types(from).iter().flatten() {
            let ends = types(to).into_iter().flatten();
            edges.extend(ends.map(|to| format!("{from}-[:{edge_type}]->{to}")));
        }
        edges
    }

    #[test]
    fn nodes_match_the_readme() {
        let mut expected: Vec<(String, Vec<(String, String)>)> = vec![];
        for line in readme_section("Nodes:", "Edges:") {
            if line.starts_with("    ") {
                expected.last_mut().unwrap().1.push(describe_readme(line));
            } else {
                expected.push((line.trim().trim_end_matches(':').to_owned(), vec![]));
            }
        }
        for name in types_without_raw() {
            assert!(expected.iter().any(|(t, _)| t == name), "{name} is unknown");
        }
        let raw: Vec<_> = expected
            .iter()
            .filter_map(|(name, properties)| Some((readme_raw(name)?, properties.clone())))
            .collect();
        expected.extend(raw);
        let got: Vec<_> = NodeType::ALL
            .iter()
            .map(|t| {
                (
                    t.to_string(),
                    t.properties().iter().map(describe).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(got, expected);
    }

    #[test]
    fn edges_match_the_readme() {
        // an edge ends with a colon if the lines of its properties follow
        let mut expected: BTreeSet<String> = BTreeSet::new();
        let mut edge = "";
        for line in readme_section("Edges:", "```") {
            if let Some(text) = line.trim().strip_prefix("- ") {
                edge = text.trim_end_matches(':');
                expected.extend(with_raw(edge));
            } else {
                let edges = with_raw(edge).into_iter();
                expected.extend(edges.map(|edge| format!("{edge} {}", line.trim())));
            }
        }
        let got: BTreeSet<String> = edges()
            .into_iter()
            .flat_map(|(from, edge, to)| {
                let text = format!("{from}-[:{edge}]->{to}");
                let weight = has_weight(edge).then(|| format!("{text} weight: float64, optional"));
                [Some(text), weight]
            })
            .flatten()
            .collect();
        assert_eq!(got, expected);
        for edge_type in EdgeType::ALL {
            assert!(
                EDGES.iter().any(|(_, edge, _)| edge == edge_type),
                "{edge_type} is unused"
            );
        }
    }

    #[test]
    fn a_raw_type_follows_its_counter_type() {
        for &node_type in NodeType::ALL {
            let name = node_type.as_str();
            let Some(counter_type) = name.strip_suffix("Raw") else {
                assert_eq!(node_type.raw().map(String::from), readme_raw(name));
                assert_eq!(node_type.without_raw(), node_type);
                continue;
            };
            assert_eq!(node_type.without_raw().as_str(), counter_type);
            assert_eq!(node_type.without_raw().raw(), Some(node_type));
            assert_eq!(node_type.raw(), None);
            assert_eq!(node_type.key(), node_type.without_raw().key());
        }
    }

    #[test]
    fn keys_are_required_properties() {
        for node_type in NodeType::ALL {
            let Key { fact, own } = node_type.key();
            for (owner, names) in [(NodeType::Fact, fact), (*node_type, own)] {
                for name in names {
                    let mut properties = owner.properties().iter();
                    assert!(
                        properties.any(|p| p.name == *name && !p.optional),
                        "{node_type}: {name}"
                    );
                }
            }
        }
    }

    /// Nothing tells two nodes without `idf` apart, so there is nothing that could differ.
    #[test]
    fn types_without_idf_have_no_properties() {
        let types: Vec<_> = NodeType::ALL.iter().filter(|t| !t.has_idf()).collect();
        assert_eq!(
            types,
            [
                &NodeType::CigarBoxpressed,
                &NodeType::CigarShortfiller,
                &NodeType::Discontinued,
                &NodeType::Flavored,
            ]
        );
        assert!(types.iter().all(|t| t.properties().is_empty()));
    }

    #[test]
    fn types_are_parsed_from_text() {
        for node_type in NodeType::ALL {
            assert_eq!(node_type.as_str().parse(), Ok(*node_type));
        }
        for edge_type in EdgeType::ALL {
            assert_eq!(edge_type.as_str().parse(), Ok(*edge_type));
        }
        assert_eq!(
            "Commit".parse::<NodeType>(),
            Err(UnknownType("Commit".to_owned()))
        );
        assert_eq!(
            "had_shape".parse::<EdgeType>(),
            Err(UnknownType("had_shape".to_owned()))
        );
    }
}
