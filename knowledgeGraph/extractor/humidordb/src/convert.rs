//! The conversion of a single [`Cigar`] to a graph of the data model.
//!
//! An attribute of the site is mapped as a whole to its node: nothing is split off, recognised, or
//! moved to another node. Only the wrapper follows the rule of all extractors for a tobacco, see
//! [`extractor_values::tobacco`], and the length is converted to millimetres.

use adapter_repo_graph::{EdgeType, Graph, Node, NodeType};
use extractor_values::{Tobacco, is_placeholder};

use crate::id::CigarId;
use crate::page::Cigar;

/// The index of the `Fact` in the graph.
const FACT: usize = 0;

/// The values of a `Fact` that are set by the run of the extractor.
#[derive(Debug, Clone)]
pub struct Stamp {
    /// Time of the creation, Unix epoch.
    pub created_at: i64,
}

/// The graph of a cigar.
#[derive(Debug, PartialEq)]
pub struct Conversion {
    /// The graph, with the `Fact` as the first node. It follows the data model.
    pub graph: Graph,
    /// The values that are left out of the graph, because they cannot be read.
    pub unread_values: Vec<UnreadValue>,
}

/// A value of a cigar that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadValue {
    /// Name of the attribute in the response, e.g. `lengthInches`.
    pub field: &'static str,
    /// The value, whole: it can be of any length.
    pub value: String,
}

/// Why a cigar gives no graph.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoGraph {
    /// The site hides the cigar.
    #[error("the cigar is hidden")]
    Hidden,
    /// None of the attributes can be stored.
    #[error("the cigar has no attribute to store")]
    NoAttributes {
        /// The values that cannot be read.
        unread_values: Vec<UnreadValue>,
    },
}

/// Converts a cigar to the graph of its `Fact`, whose `url` is the one of `id` in the API. The
/// caller has to check that `id` is the one of the cigar.
///
/// Texts are written exactly as sent. A missing attribute, or a placeholder such as "N/A", gives no
/// edge. The line, or else the family name, is the series. The cigar has no name.
///
/// # Errors
///
/// [`NoGraph`] tells why the cigar gives no graph.
pub fn to_graph(cigar: &Cigar, id: CigarId, stamp: &Stamp) -> Result<Conversion, NoGraph> {
    if cigar.hidden == Some(true) {
        return Err(NoGraph::Hidden);
    }

    let mut builder = Builder::default();
    builder.graph.add_node(
        Node::new(NodeType::Fact)
            .with("url", id.url())
            .with("createdAt", stamp.created_at),
    );
    builder.identity(cigar);
    builder.shape(cigar);
    builder.origin(cigar);
    builder.wrapper(cigar);
    builder.strength(cigar);

    let Builder {
        graph,
        unread_values,
    } = builder;
    if graph.edges.is_empty() {
        return Err(NoGraph::NoAttributes { unread_values });
    }
    Ok(Conversion {
        graph,
        unread_values,
    })
}

/// The value of an attribute, unless it is missing, or a placeholder.
fn stated(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !is_placeholder(value))
}

#[derive(Default)]
struct Builder {
    graph: Graph,
    unread_values: Vec<UnreadValue>,
}

impl Builder {
    /// Connects the node to the `Fact`. Equal nodes and edges are added once.
    fn add(&mut self, edge_type: EdgeType, node: Node) {
        let index = self
            .graph
            .nodes
            .iter()
            .position(|existing| *existing == node)
            .unwrap_or_else(|| self.graph.add_node(node));
        let is_added = self
            .graph
            .edges
            .iter()
            .any(|edge| edge.to == index && edge.r#type == edge_type.as_str());
        if !is_added {
            self.graph.add_edge(edge_type, FACT, index);
        }
    }

    fn add_value(&mut self, edge_type: EdgeType, node_type: NodeType, value: impl Into<String>) {
        self.add(edge_type, Node::new(node_type).with("v", value.into()));
    }

    /// Adds the value as sent.
    fn add_text(&mut self, edge_type: EdgeType, node_type: NodeType, value: Option<&str>) {
        if let Some(text) = stated(value) {
            self.add_value(edge_type, node_type, text);
        }
    }

    /// Reads the number of the attribute. A value that is stated, but cannot be read, is recorded.
    fn read<T>(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Option<T> {
        let value = stated(value)?;
        let parsed = parse(value);
        if parsed.is_none() {
            self.unread_values.push(UnreadValue {
                field,
                value: value.to_owned(),
            });
        }
        parsed
    }

    /// Brand, series and description.
    fn identity(&mut self, cigar: &Cigar) {
        self.add_text(EdgeType::Id, NodeType::CigarBrand, cigar.brand.as_deref());
        let series = stated(cigar.line.as_deref()).or(cigar.family_name.as_deref());
        self.add_text(EdgeType::Id, NodeType::CigarSeries, series);
        self.add_text(
            EdgeType::TextInfo,
            NodeType::Description,
            cigar.description.as_deref(),
        );
    }

    /// Ring gauge, length and vitola.
    fn shape(&mut self, cigar: &Cigar) {
        let ring = self.read(
            "ringGauge",
            cigar.ring_gauge.as_deref(),
            extractor_values::ring_gauge,
        );
        if let Some(ring) = ring {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::RingGauge).with("v", ring),
            );
        }

        let millimetres = self.read("lengthInches", cigar.length_inches.as_deref(), |length| {
            extractor_values::millimetres(length, extractor_values::INCH)
        });
        if let Some(millimetres) = millimetres {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::Length).with("mm", millimetres),
            );
        }

        self.add_text(EdgeType::Shape, NodeType::Vitola, cigar.vitola.as_deref());
    }

    /// The country where the cigar is made, and whether it still is.
    fn origin(&mut self, cigar: &Cigar) {
        self.add_text(
            EdgeType::Manufacturing,
            NodeType::Country,
            cigar.country.as_deref(),
        );
        if cigar.discontinued == Some(true) {
            self.add(EdgeType::Manufacturing, Node::new(NodeType::Discontinued));
        }
    }

    fn wrapper(&mut self, cigar: &Cigar) {
        let Tobacco {
            leaf_type,
            countries,
        } = extractor_values::tobacco(cigar.wrapper.as_deref().unwrap_or_default());
        if let Some(leaf_type) = leaf_type {
            self.add_value(EdgeType::Wrapper, NodeType::CigarTobaccoLeafType, leaf_type);
        }
        for country in countries {
            self.add_value(EdgeType::Wrapper, NodeType::Country, country);
        }
    }

    fn strength(&mut self, cigar: &Cigar) {
        self.add_text(
            EdgeType::Experience,
            NodeType::CigarStrength,
            cigar.strength.as_deref(),
        );
    }
}
