//! Typed errors.
//!
//! The failures of the database are reported as text: neither its types nor the query text are
//! exposed.

use crate::graph::Value;
use crate::model::{EdgeType, NodeType, PropertyType};

/// The first violation of the data model found in the input.
///
/// `graph` is the index in the input array, `node` and `edge` are the indices in that graph.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ValidationError {
    #[error("invalid graph {graph}: {reason}")]
    Graph { graph: usize, reason: GraphError },
    #[error("invalid node `{node_type}` (graph {graph}, node {node}): {reason}")]
    Node {
        graph: usize,
        node: usize,
        node_type: String,
        reason: NodeError,
    },
    #[error("invalid edge `{edge_type}` (graph {graph}, edge {edge}): {reason}")]
    Edge {
        graph: usize,
        edge: usize,
        edge_type: String,
        reason: EdgeError,
    },
}

/// Why a graph is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    #[error("`nodes` is empty")]
    NoNodes,
    #[error("`edges` is empty")]
    NoEdges,
}

/// Why a node is invalid.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum NodeError {
    #[error("the node type is not defined in the data model")]
    UnknownType,
    #[error("the system node is managed by the client")]
    SystemType,
    #[error("`idf` is calculated by the client, it cannot be provided")]
    IdfProvided,
    #[error("property `{property}` is not defined in the data model")]
    UnknownProperty { property: String },
    #[error("property `{property}` is missing")]
    MissingProperty { property: &'static str },
    #[error("property `{property}` must be {expected}, got {value:?}")]
    WrongPropertyType {
        property: &'static str,
        expected: PropertyType,
        value: Value,
    },
    /// Applies to `Description`, `Review` and `Price`, which are identified by their `Fact`.
    #[error("the node must be connected to exactly one `Fact` of its graph, got {facts}")]
    NotOneFact { facts: usize },
    /// Two nodes with the same type and `idf` have different values of the property, or only one
    /// of them has it. `graph` and `node` locate the first node with that type and `idf`.
    #[error(
        "property `{property}` differs from the node (graph {graph}, node {node}) \
         with the same type and `idf` `{idf}`"
    )]
    Conflict {
        property: &'static str,
        idf: String,
        graph: usize,
        node: usize,
    },
}

/// Why an edge is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EdgeError {
    #[error("the edge type is not defined in the data model")]
    UnknownType,
    #[error("the system and deleted edges are managed by the client")]
    SystemType,
    #[error("`from` is {from}, but the graph has {nodes} nodes")]
    FromOutOfRange { from: usize, nodes: usize },
    #[error("`to` is {to}, but the graph has {nodes} nodes")]
    ToOutOfRange { to: usize, nodes: usize },
    #[error("`{from}-[:{edge_type}]->{to}` is not defined in the data model")]
    NotInDataModel {
        from: NodeType,
        edge_type: EdgeType,
        to: NodeType,
    },
    #[error("`weight` of `{from}-[:{edge_type}]->{to}` is not defined in the data model")]
    UnexpectedWeight {
        from: NodeType,
        edge_type: EdgeType,
        to: NodeType,
    },
    #[error("`weight` must be a finite float64")]
    NotFiniteWeight,
    /// Two edges of the same type between the same nodes have different weights, or only one of
    /// them has one. `graph` and `edge` locate the first of them.
    #[error("`weight` differs from the edge (graph {graph}, edge {edge}) between the same nodes")]
    WeightConflict { graph: usize, edge: usize },
}

/// Why the database cannot be opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    #[error("the required argument `{argument}` is not provided")]
    MissingArgument { argument: &'static str },
    #[error("`{path}` is not a path to an `.rl` file")]
    NotRlFile { path: String },
    #[error("the database `{path}` is in use by another writer")]
    Locked { path: String },
    #[error("cannot open the database `{path}`: {reason}")]
    Storage { path: String, reason: String },
}

/// Why the graphs are not written. A part of the input is never stored.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum WriteError {
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// The database failed, and the stored graph is left intact.
    ///
    /// The exception is a file that cannot be written, e.g. on a full disk: the call may turn out
    /// to be stored as a whole, and the client rejects all further calls. Open the database again,
    /// and repeat the call.
    #[error("cannot {operation}: {reason}")]
    Storage {
        operation: &'static str,
        reason: String,
    },
}
