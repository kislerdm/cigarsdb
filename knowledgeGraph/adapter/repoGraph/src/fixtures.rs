//! Valid graphs for the unit tests.

#![allow(clippy::unwrap_used)]

use crate::graph::{Edge, Graph, Node, Value};
use crate::model::{EdgeType, NodeType, PropertyType, has_weight, is_edge_allowed};

pub(crate) const URL: &str = "https://example.com/cigars#1";

/// Every edge of the data model with the types of its start and end nodes, also the `Raw` ones.
pub(crate) fn edges() -> Vec<(NodeType, EdgeType, NodeType)> {
    let mut edges = vec![];
    for &from in NodeType::ALL {
        for &edge_type in EdgeType::ALL {
            let ends = NodeType::ALL.iter().copied();
            let ends = ends.filter(|&to| is_edge_allowed(from, edge_type, to));
            edges.extend(ends.map(|to| (from, edge_type, to)));
        }
    }
    edges
}

/// A valid node of every type with all its properties, and its `idf`, if it has one. A `Raw` node
/// and its counterpart have the same ones.
pub(crate) fn node(node_type: NodeType) -> (Node, Option<String>) {
    let node = Node::new(node_type);
    let (node, idf) = match node_type.without_raw() {
        NodeType::CigarBoxpressed
        | NodeType::CigarShortfiller
        | NodeType::Discontinued
        | NodeType::Flavored => return (node, None),
        NodeType::Fact => (
            node.with("url", URL).with("createdAt", 1_767_139_200_i64),
            URL,
        ),
        NodeType::Image | NodeType::Video => (
            node.with("url", "https://example.com/1").with("info", "x"),
            "https://example.com/1",
        ),
        NodeType::Description => (node.with("v", "Great stick"), URL),
        NodeType::Review => (
            node.with("v", "Great stick")
                .with("score", "92.5")
                .with("date", "02/2009")
                .with("source", "Magazine"),
            URL,
        ),
        NodeType::Price => (
            node.with("v", 12.5)
                .with("originalCurrency", "EUR")
                .with("lastCheckedAt", 1_767_139_200_i64)
                .with("shopName", "Shop")
                .with("unit", 20),
            "https://example.com/cigars#1Shop12.5EUR20",
        ),
        NodeType::Length => (node.with("mm", 152.4), "152.4"),
        NodeType::RingGauge => (node.with("v", 50), "50"),
        _ => (node.with("v", " Eladio Díaz"), " Eladio Díaz"),
    };
    (node, Some(idf.to_owned()))
}

/// The nodes with the same `idf` as the one of [`node`], and another set of properties: every
/// property that does not identify the node is changed, and removed if it is optional.
pub(crate) fn variants(node_type: NodeType) -> Vec<(&'static str, Node)> {
    let (node, _) = node(node_type);
    let mut variants = vec![];
    for property in node_type.properties() {
        if node_type.key().own.contains(&property.name) {
            continue;
        }
        let other: Value = match property.value_type {
            PropertyType::String => "other".into(),
            PropertyType::Url => "https://example.com/other".into(),
            PropertyType::Int => 1.into(),
            PropertyType::Float => 0.5.into(),
        };
        variants.push((property.name, node.clone().with(property.name, other)));
        if property.optional {
            let mut without = node.clone();
            without.properties.remove(property.name);
            variants.push((property.name, without));
        }
    }
    variants
}

/// The smallest valid graph with the edge as the last one, and the expected `idf` values. The edge
/// has a weight if the data model defines one. A `Fact` is connected to the start node if it is not
/// the `Fact` itself.
pub(crate) fn graph(
    from: NodeType,
    edge_type: EdgeType,
    to: NodeType,
) -> (Graph, Vec<Option<String>>) {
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
        let (_, to_start, _) = edges()
            .into_iter()
            .find(|&(first, _, end)| first == NodeType::Fact && end == from)
            .unwrap();
        graph.add_edge(to_start, fact, start);
        start
    };
    let end = add(&mut graph, to);
    let mut edge = Edge::new(edge_type, start, end);
    edge.weight = has_weight(edge_type).then_some(0.25);
    graph.edges.push(edge);
    (graph, idfs)
}
