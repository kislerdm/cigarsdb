//! Client to the graph database.
//!
//! The data are exchanged as [`Graph`] objects that follow the "Data Model" section of the
//! project's `README.md`. The callers name the types and the properties, and never see the query
//! text:
//!
//! ```
//! use adapter_repo_graph::{EdgeType, Graph, Node, NodeType, validate};
//!
//! let mut graph = Graph::default();
//! let fact = graph.add_node(
//!     Node::new(NodeType::Fact)
//!         .with("uuid", "019b7a2c-5d1e-7c3a-9f00-0123456789ab")
//!         .with("url", "https://example.com/cigars#no-2")
//!         .with("createdAt", 1_767_139_200_i64)
//!         .with("gitSha", "e19b6ce"),
//! );
//! let gauge = graph.add_node(Node::new(NodeType::RingGauge).with("v", 52));
//! let pressed = graph.add_node(Node::new(NodeType::CigarBoxpressed));
//! graph.add_edge(EdgeType::Shape, fact, gauge);
//! graph.add_edge(EdgeType::Shape, fact, pressed);
//!
//! validate(&[graph])?;
//! # Ok::<(), adapter_repo_graph::ValidationError>(())
//! ```

mod error;
mod graph;
mod model;
mod validate;

pub use error::{EdgeError, GraphError, NodeError, ValidationError};
pub use graph::{Edge, Graph, Node, Value};
pub use model::{EdgeType, NodeType, PropertyType, UnknownType};
pub use validate::validate;
