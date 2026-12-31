//! Client to the graph database.
//!
//! The data are exchanged as [`Graph`] objects that follow the "Data Model" section of the
//! project's `README.md`. The callers name the types and the properties, and never see the query
//! text:
//!
//! ```
//! use adapter_repo_graph::{Client, EdgeType, Graph, GraphRepository, Node, NodeType};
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
//! let client = Client::open(":memory:", "run-1")?;
//! client.write(&[graph])?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The client is synchronous and blocks the thread: async callers share it as `Arc<Client>` and
//! call it in `tokio::task::spawn_blocking`.

mod client;
mod error;
#[cfg(test)]
mod fixtures;
mod graph;
mod model;
mod validate;

pub use client::{Client, GraphRepository};
pub use error::{EdgeError, GraphError, NodeError, OpenError, ValidationError, WriteError};
pub use graph::{Edge, Graph, Node, Value};
pub use model::{EdgeType, NodeType, PropertyType, UnknownType};
pub use validate::validate;
