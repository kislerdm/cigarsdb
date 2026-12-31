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
    NodeType {
        Fact => "Fact",
        CigarName => "CigarName",
        CigarSeries => "CigarSeries",
        CigarBrand => "CigarBrand",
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
    }
}

/// The type of a property's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyType {
    String,
    /// Text with an absolute URL that has a host.
    Url,
    /// Text with a UUID of the version 7.
    UuidV7,
    Int,
    /// Neither NaN nor infinite.
    Float,
}

impl fmt::Display for PropertyType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::String => "a string",
            Self::Url => "an absolute URL",
            Self::UuidV7 => "a uuidV7",
            Self::Int => "an int64",
            Self::Float => "a finite float64",
        })
    }
}

/// The property that identifies a node, calculated by the client.
pub(crate) const IDF: &str = "idf";

/// The system node that every mutation is recorded against.
pub(crate) const COMMIT: &str = "Commit";
const SYSTEM_EDGES: [&str; 5] = [
    "nodeCreated",
    "nodeDeleted",
    "nodeUpdated",
    "edgeCreated",
    "edgeDeleted",
];
const DELETED_EDGE_PREFIX: &str = "had_";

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

/// The values that identify a node, in the order of their concatenation in `idf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    /// The node's own properties.
    Own(&'static [&'static str]),
    /// The properties of the only `Fact` the node is connected to.
    Fact(&'static [&'static str]),
}

impl NodeType {
    /// The properties of the node, except `idf`.
    pub(crate) const fn properties(self) -> &'static [Property] {
        const FACT: &[Property] = &[
            required("uuid", PropertyType::UuidV7),
            required("url", PropertyType::Url),
            required("createdAt", PropertyType::Int),
            required("gitSha", PropertyType::String),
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
            required("createdAt", PropertyType::Int),
            required("shopName", PropertyType::String),
            required("unit", PropertyType::Int),
        ];
        const TEXT: &[Property] = &[required("v", PropertyType::String)];

        match self {
            Self::Fact => FACT,
            Self::Length => LENGTH,
            Self::RingGauge => RING_GAUGE,
            Self::Image | Self::Video => MEDIA,
            Self::Price => PRICE,
            Self::CigarBoxpressed
            | Self::CigarShortfiller
            | Self::Discontinued
            | Self::Flavored => &[],
            Self::CigarName
            | Self::CigarSeries
            | Self::CigarBrand
            | Self::CigarManufacturer
            | Self::CigarBlendMaster
            | Self::CigarTobaccoLeafType
            | Self::CigarTobaccoAge
            | Self::CigarTobaccoProperty
            | Self::Vitola
            | Self::CigarStrength
            | Self::CigarBody
            | Self::Country
            | Self::Flavor
            | Self::Description
            | Self::Review
            | Self::BeverageName
            | Self::BeverageBrand
            | Self::BeverageStrength
            | Self::BeverageBody
            | Self::FoodName
            | Self::FoodBrand
            | Self::FoodStrength
            | Self::FoodBody
            | Self::Place
            | Self::WeatherCondition => TEXT,
        }
    }

    pub(crate) const fn key(self) -> Key {
        match self {
            Self::Fact | Self::Image | Self::Video => Key::Own(&["url"]),
            Self::Description | Self::Review => Key::Fact(&["url"]),
            Self::Price => Key::Own(&["shopName", "v", "originalCurrency", "unit", "createdAt"]),
            Self::Length => Key::Own(&["mm"]),
            Self::CigarBoxpressed
            | Self::CigarShortfiller
            | Self::Discontinued
            | Self::Flavored => Key::Own(&[]),
            _ => Key::Own(&["v"]),
        }
    }

    /// The property that is updated when the node is merged into the existing one. All other
    /// properties keep their original values.
    pub(crate) const fn updatable_property(self) -> Option<&'static str> {
        match self {
            Self::Description | Self::Review => Some("v"),
            Self::Image | Self::Video => Some("info"),
            _ => None,
        }
    }
}

/// The allowed combinations of the start node, the edge and the end nodes.
pub(crate) const EDGES: &[(NodeType, EdgeType, &[NodeType])] = {
    use NodeType::{
        BeverageBody, BeverageBrand, BeverageName, BeverageStrength, CigarBlendMaster, CigarBody,
        CigarBoxpressed, CigarBrand, CigarManufacturer, CigarName, CigarSeries, CigarShortfiller,
        CigarStrength, CigarTobaccoAge, CigarTobaccoLeafType, CigarTobaccoProperty, Country,
        Description, Discontinued, Fact, Flavor, Flavored, FoodBody, FoodBrand, FoodName,
        FoodStrength, Image, Length, Place, Price, Review, RingGauge, Video, Vitola,
        WeatherCondition,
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
    ]
};

pub(crate) fn is_edge_allowed(from: NodeType, edge_type: EdgeType, to: NodeType) -> bool {
    EDGES
        .iter()
        .any(|(start, edge, ends)| *start == from && *edge == edge_type && ends.contains(&to))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::BTreeSet;

    use super::*;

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
            PropertyType::UuidV7 => "uuidV7",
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
            "string, optional" => "string, optional",
            "int" | "Unix epoch, int64" => "int",
            "uuidV7" | "float64" | "string" => definition,
            _ if name == "gitSha" && definition.starts_with("string, ") => "string",
            _ => unreachable!("unexpected definition: {line}"),
        };
        (name.to_owned(), text.to_owned())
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
        let expected: BTreeSet<String> = readme_section("Edges:", "```")
            .iter()
            .map(|line| line.trim().trim_start_matches("- ").to_owned())
            .collect();
        let got: BTreeSet<String> = EDGES
            .iter()
            .flat_map(|(from, edge, ends)| ends.iter().map(move |to| (from, edge, to)))
            .map(|(from, edge, to)| format!("{from}-[:{edge}]->{to}"))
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
    fn keys_are_required_properties() {
        for node_type in NodeType::ALL {
            let (owner, names) = match node_type.key() {
                Key::Own(names) => (*node_type, names),
                Key::Fact(names) => (NodeType::Fact, names),
            };
            for name in names {
                assert!(
                    owner
                        .properties()
                        .iter()
                        .any(|p| p.name == *name && !p.optional),
                    "{node_type}: {name}"
                );
            }
        }
    }

    #[test]
    fn updatable_properties_do_not_identify_the_node() {
        for node_type in NodeType::ALL {
            let Some(name) = node_type.updatable_property() else {
                continue;
            };
            assert!(
                node_type.properties().iter().any(|p| p.name == name),
                "{node_type}: {name}"
            );
            if let Key::Own(names) = node_type.key() {
                assert!(!names.contains(&name), "{node_type}: {name}");
            }
        }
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
