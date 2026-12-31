//! Valid graphs for the unit tests.

use crate::graph::{Graph, Node};
use crate::model::{EdgeType, NodeType};

pub(crate) const URL: &str = "https://example.com/cigars#1";

/// A valid node of every type with all its properties, and its `idf`.
pub(crate) fn node(node_type: NodeType) -> (Node, String) {
    let node = Node::new(node_type);
    let (node, key) = match node_type {
        NodeType::Fact => (
            node.with("uuid", "019b7a2c-5d1e-7c3a-9f00-0123456789ab")
                .with("url", URL)
                .with("createdAt", 1_767_139_200_i64)
                .with("gitSha", "e19b6ce"),
            URL,
        ),
        NodeType::Image | NodeType::Video => (
            node.with("url", "https://example.com/1").with("info", "x"),
            "https://example.com/1",
        ),
        NodeType::Description | NodeType::Review => (node.with("v", "Great stick"), URL),
        NodeType::Price => (
            node.with("v", 12.5)
                .with("originalCurrency", "EUR")
                .with("createdAt", 1_767_139_200_i64)
                .with("shopName", "Shop")
                .with("unit", 20),
            "Shop12.5EUR201767139200",
        ),
        NodeType::Length => (node.with("mm", 152.4), "152.4"),
        NodeType::RingGauge => (node.with("v", 50), "50"),
        NodeType::CigarBoxpressed
        | NodeType::CigarShortfiller
        | NodeType::Discontinued
        | NodeType::Flavored => (node, ""),
        _ => (node.with("v", " Eladio Díaz"), " Eladio Díaz"),
    };
    (node, format!("{node_type}{key}"))
}

/// The smallest valid graph with the edge as the last one, and the expected `idf` values.
pub(crate) fn graph(from: NodeType, edge_type: EdgeType, to: NodeType) -> (Graph, Vec<String>) {
    let mut graph = Graph::default();
    let mut idfs = vec![];
    let mut add = |graph: &mut Graph, node_type| {
        let (node, idf) = node(node_type);
        idfs.push(idf);
        graph.add_node(node)
    };
    let fact = add(&mut graph, NodeType::Fact);
    let start = if from == NodeType::Fact {
        fact
    } else {
        let start = add(&mut graph, from);
        graph.add_edge(EdgeType::TextInfo, fact, start);
        start
    };
    let end = add(&mut graph, to);
    graph.add_edge(edge_type, start, end);
    (graph, idfs)
}
