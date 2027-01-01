//! The objects exchanged with the callers.

use std::collections::BTreeMap;
use std::fmt;

/// Nodes, and the edges between them.
///
/// Both `nodes` and `edges` have to be non-empty to be written.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Graph {
    /// Adds the node, and returns its index to connect it with [`Graph::add_edge`].
    pub fn add_node(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// Adds the edge between the nodes with the indices `from` and `to`, without a weight.
    pub fn add_edge(&mut self, edge_type: impl Into<String>, from: usize, to: usize) {
        self.edges.push(Edge::new(edge_type, from, to));
    }
}

/// A node of the [`Graph`].
///
/// `type` and the names of the `properties` are text, as in the data model. They are checked by
/// [`validate`](crate::validate). Use [`NodeType`](crate::NodeType) to spell the type.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub r#type: String,
    pub properties: BTreeMap<String, Value>,
}

impl Node {
    /// Creates the node without properties.
    pub fn new(node_type: impl Into<String>) -> Self {
        Self {
            r#type: node_type.into(),
            properties: BTreeMap::new(),
        }
    }

    /// Sets the property. The last value wins if the property is set repeatedly.
    #[must_use]
    pub fn with(mut self, property: impl Into<String>, value: impl Into<Value>) -> Self {
        self.properties.insert(property.into(), value.into());
        self
    }
}

/// A directed edge between two nodes of the same [`Graph`].
///
/// `type` is text, as in the data model. It is checked by [`validate`](crate::validate). Use
/// [`EdgeType`](crate::EdgeType) to spell it.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub r#type: String,
    /// Index of the start node in [`Graph::nodes`].
    pub from: usize,
    /// Index of the end node in [`Graph::nodes`].
    pub to: usize,
    /// The property `weight`, which the data model defines for some edges only.
    pub weight: Option<f64>,
}

impl Edge {
    /// Creates the edge between the nodes with the indices `from` and `to`.
    pub fn new(edge_type: impl Into<String>, from: usize, to: usize) -> Self {
        Self {
            r#type: edge_type.into(),
            from,
            to,
            weight: None,
        }
    }

    /// Sets the weight.
    #[must_use]
    pub fn with_weight(mut self, weight: f64) -> Self {
        self.weight = Some(weight);
        self
    }
}

/// The value of a node's property.
///
/// Integers and floats are distinct: `50` is not a valid value of a float64 property, `50.0` is.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    String(String),
    Int(i64),
    Float(f64),
}

/// The value as is. A float has the shortest form that identifies it, without a trailing `.0`.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(v) => f.write_str(v),
            Self::Int(v) => v.fmt(f),
            Self::Float(v) => v.fmt(f),
        }
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::String(v.to_owned())
    }
}

impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Self::Int(v.into())
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}
