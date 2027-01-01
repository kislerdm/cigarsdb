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
    /// The values that are stated, and left out of the graph.
    pub unread_values: Vec<UnreadValue>,
}

/// A value of a cigar that is left out of its graph.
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
        /// The values that are stated nevertheless.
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

/// An attribute of a cigar, with its name.
type Field<'a> = (&'static str, &'a Option<String>);

/// The value of the attribute, unless it is missing, or a placeholder.
fn stated<'a>(&(name, value): &Field<'a>) -> Option<(&'static str, &'a str)> {
    let value = value.as_deref()?;
    (!is_placeholder(value)).then_some((name, value))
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

    fn leave_out(&mut self, field: &'static str, value: impl Into<String>) {
        self.unread_values.push(UnreadValue {
            field,
            value: value.into(),
        });
    }

    /// Reads the first of the attributes that states a value, they are given in the order of their
    /// precedence. The values that cannot be read, or differ from the first one, are recorded.
    fn read<'a, T: PartialEq>(
        &mut self,
        fields: &[Field<'a>],
        parse: impl Fn(&'a str) -> Option<T>,
    ) -> Option<T> {
        let stated: Vec<_> = fields.iter().filter_map(stated).collect();
        let (_, first) = stated.first()?;
        let parsed = parse(first);
        for (field, value) in stated {
            if parsed.is_none() || parse(value) != parsed {
                self.leave_out(field, value);
            }
        }
        parsed
    }

    /// Adds the text of the attributes as sent.
    fn add_text(&mut self, edge_type: EdgeType, node_type: NodeType, fields: &[Field]) {
        if let Some(text) = self.read(fields, Some) {
            self.add_value(edge_type, node_type, text);
        }
    }

    /// Brand, series and description.
    fn identity(&mut self, cigar: &Cigar) {
        self.add_text(
            EdgeType::Id,
            NodeType::CigarBrand,
            &[("brand", &cigar.brand)],
        );
        self.add_text(
            EdgeType::Id,
            NodeType::CigarSeries,
            &[("line", &cigar.line), ("familyName", &cigar.family_name)],
        );
        self.add_text(
            EdgeType::TextInfo,
            NodeType::Description,
            &[("description", &cigar.description)],
        );
    }

    /// Ring gauge, length and vitola.
    fn shape(&mut self, cigar: &Cigar) {
        let ring = self.read(
            &[("ringGauge", &cigar.ring_gauge)],
            extractor_values::ring_gauge,
        );
        if let Some(ring) = ring {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::RingGauge).with("v", ring),
            );
        }

        let millimetres = self.read(&[("lengthInches", &cigar.length_inches)], |length| {
            extractor_values::millimetres(length, extractor_values::INCH)
        });
        if let Some(millimetres) = millimetres {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::Length).with("mm", millimetres),
            );
        }

        self.add_text(
            EdgeType::Shape,
            NodeType::Vitola,
            &[("vitola", &cigar.vitola)],
        );
    }

    /// The country where the cigar is made, and whether it still is.
    fn origin(&mut self, cigar: &Cigar) {
        self.add_text(
            EdgeType::Manufacturing,
            NodeType::Country,
            &[("country", &cigar.country)],
        );
        if cigar.discontinued == Some(true) {
            self.add(EdgeType::Manufacturing, Node::new(NodeType::Discontinued));
        }
    }

    fn wrapper(&mut self, cigar: &Cigar) {
        let Some(text) = self.read(&[("wrapper", &cigar.wrapper)], Some) else {
            return;
        };
        let Tobacco {
            leaf_type,
            countries,
        } = extractor_values::tobacco(text);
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
            &[("strength", &cigar.strength)],
        );
    }
}
