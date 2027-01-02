//! Transformers of the `Raw` nodes of a data source into the normalized nodes of the vault.
//!
//! The values of the `Raw` nodes, e.g. `CigarStrengthRaw` "Medium - Full", are mapped to the ones of
//! the vault, e.g. `CigarStrength` "medium-to-strong", with the tables in `tables/` and with
//! `cigarBrandGroups.csv`. The normalized nodes take over the edges of their `Raw` nodes:
//!
//! ```
//! use adapter_repo_graph::{EdgeType, Graph, Node, NodeType};
//! use extractor_transformers::Transformer;
//!
//! let mut graph = Graph::default();
//! let fact = graph.add_node(
//!     Node::new(NodeType::Fact)
//!         .with("url", "https://example.com/cigars#no-2")
//!         .with("createdAt", 1_767_139_200_i64),
//! );
//! let wrapper = graph.add_node(
//!     Node::new(NodeType::CigarTobaccoLeafTypeRaw).with("v", "Ecuadorian Habano Maduro"),
//! );
//! graph.add_edge(EdgeType::Wrapper, fact, wrapper);
//!
//! let transformer = Transformer::new()?;
//! // the `Fact`, and its wrapper: the country, the leaf type and the property
//! let vault = transformer.normalize(&graph)?.graph.ok_or("no edges")?;
//! assert_eq!(vault.nodes.len(), 4);
//! // the same, next to the `Raw` node
//! assert_eq!(transformer.extend(&graph)?.graph.nodes.len(), 5);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod report;
mod rules;
mod tables;
mod text;
mod transformer;

pub use report::{RawValue, Report};
pub use rules::RulesError;
pub use tables::TableError;
pub use transformer::{Extended, Normalized, Transformer};
