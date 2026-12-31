//! Validation of the input against the data model, and calculation of `idf`.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use url::{SyntaxViolation, Url};
use uuid::{Uuid, Variant, Version};

use crate::error::{EdgeError, GraphError, NodeError, ValidationError};
use crate::graph::{Edge, Graph, Node, Value};
use crate::model::{
    EdgeType, IDF, Key, NodeType, PropertyType, is_edge_allowed, is_system_edge, is_system_node,
};

/// Verifies that all graphs follow the data model.
///
/// # Errors
///
/// Returns the first violation found, with the location of the invalid graph, node or edge.
pub fn validate(graphs: &[Graph]) -> Result<(), ValidationError> {
    check(graphs).map(drop)
}

/// A graph that follows the data model.
#[derive(Debug)]
pub(crate) struct ValidGraph<'a> {
    pub(crate) nodes: Vec<ValidNode<'a>>,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "read by the client, which is the next step")
    )]
    pub(crate) edges: Vec<ValidEdge>,
}

#[derive(Debug)]
pub(crate) struct ValidNode<'a> {
    pub(crate) node_type: NodeType,
    pub(crate) idf: String,
    pub(crate) properties: &'a BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ValidEdge {
    pub(crate) edge_type: EdgeType,
    pub(crate) from: usize,
    pub(crate) to: usize,
}

/// Validates all graphs, and calculates `idf` of their nodes.
pub(crate) fn check(graphs: &[Graph]) -> Result<Vec<ValidGraph<'_>>, ValidationError> {
    let graphs = graphs
        .iter()
        .enumerate()
        .map(|(index, graph)| check_graph(index, graph))
        .collect::<Result<Vec<_>, _>>()?;
    check_conflicts(&graphs)?;
    Ok(graphs)
}

fn check_graph(index: usize, graph: &Graph) -> Result<ValidGraph<'_>, ValidationError> {
    let graph_error = |reason| ValidationError::Graph {
        graph: index,
        reason,
    };
    if graph.nodes.is_empty() {
        return Err(graph_error(GraphError::NoNodes));
    }
    if graph.edges.is_empty() {
        return Err(graph_error(GraphError::NoEdges));
    }

    let node_error = |node: usize, reason| ValidationError::Node {
        graph: index,
        node,
        node_type: graph.nodes[node].r#type.clone(),
        reason,
    };
    let node_types = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| check_node(node).map_err(|reason| node_error(i, reason)))
        .collect::<Result<Vec<_>, _>>()?;

    let edges = graph
        .edges
        .iter()
        .enumerate()
        .map(|(i, edge)| {
            check_edge(edge, &node_types).map_err(|reason| ValidationError::Edge {
                graph: index,
                edge: i,
                edge_type: edge.r#type.clone(),
                reason,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let facts = connected_facts(&node_types, &edges);
    let nodes = graph
        .nodes
        .iter()
        .zip(&node_types)
        .enumerate()
        .map(|(i, (node, &node_type))| {
            let idf = calculate_idf(graph, node, node_type, facts.get(&i))
                .map_err(|reason| node_error(i, reason))?;
            Ok(ValidNode {
                node_type,
                idf,
                properties: &node.properties,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(ValidGraph { nodes, edges })
}

fn check_node(node: &Node) -> Result<NodeType, NodeError> {
    if is_system_node(&node.r#type) {
        return Err(NodeError::SystemType);
    }
    let node_type: NodeType = node.r#type.parse().map_err(|_| NodeError::UnknownType)?;

    if node.properties.contains_key(IDF) {
        return Err(NodeError::IdfProvided);
    }
    let properties = node_type.properties();
    if let Some(name) = node
        .properties
        .keys()
        .find(|name| properties.iter().all(|p| p.name != **name))
    {
        return Err(NodeError::UnknownProperty {
            property: name.clone(),
        });
    }
    for property in properties {
        match node.properties.get(property.name) {
            None if property.optional => {}
            None => {
                return Err(NodeError::MissingProperty {
                    property: property.name,
                });
            }
            Some(value) if has_type(value, property.value_type) => {}
            Some(value) => {
                return Err(NodeError::WrongPropertyType {
                    property: property.name,
                    expected: property.value_type,
                    value: value.clone(),
                });
            }
        }
    }
    Ok(node_type)
}

/// Verifies that the nodes with the same `idf` agree on the property that is updated on merge.
///
/// Otherwise they would update each other every time the same input is written.
fn check_conflicts(graphs: &[ValidGraph<'_>]) -> Result<(), ValidationError> {
    let mut first_nodes = HashMap::new();
    for (graph_index, graph) in graphs.iter().enumerate() {
        for (node_index, node) in graph.nodes.iter().enumerate() {
            let Some(property) = node.node_type.updatable_property() else {
                continue;
            };
            let value = node.properties.get(property);
            let &mut (first_graph, first_node, first_value) = first_nodes
                .entry(node.idf.as_str())
                .or_insert((graph_index, node_index, value));
            if value != first_value {
                return Err(ValidationError::Node {
                    graph: graph_index,
                    node: node_index,
                    node_type: node.node_type.to_string(),
                    reason: NodeError::Conflict {
                        property,
                        idf: node.idf.clone(),
                        graph: first_graph,
                        node: first_node,
                    },
                });
            }
        }
    }
    Ok(())
}

fn has_type(value: &Value, value_type: PropertyType) -> bool {
    match (value_type, value) {
        (PropertyType::String, Value::String(_)) | (PropertyType::Int, Value::Int(_)) => true,
        (PropertyType::Float, Value::Float(v)) => v.is_finite(),
        (PropertyType::Url, Value::String(v)) => is_url(v),
        (PropertyType::UuidV7, Value::String(v)) => Uuid::parse_str(v).is_ok_and(|uuid| {
            uuid.get_version() == Some(Version::SortRand) && uuid.get_variant() == Variant::RFC4122
        }),
        _ => false,
    }
}

/// Whether the text is an absolute URL with a host as is.
///
/// The parser repairs some invalid texts, e.g. it ignores the surrounding spaces. They are
/// rejected, because the text is stored and used in `idf` without the repair.
fn is_url(text: &str) -> bool {
    let repaired = Cell::new(false);
    let on_violation = |violation| {
        if matches!(
            violation,
            SyntaxViolation::Backslash
                | SyntaxViolation::C0SpaceIgnored
                | SyntaxViolation::ExpectedDoubleSlash
                | SyntaxViolation::TabOrNewlineIgnored
        ) {
            repaired.set(true);
        }
    };
    Url::options()
        .syntax_violation_callback(Some(&on_violation))
        .parse(text)
        .is_ok_and(|url| url.has_host())
        && !repaired.get()
}

fn check_edge(edge: &Edge, node_types: &[NodeType]) -> Result<ValidEdge, EdgeError> {
    if is_system_edge(&edge.r#type) {
        return Err(EdgeError::SystemType);
    }
    let edge_type: EdgeType = edge.r#type.parse().map_err(|_| EdgeError::UnknownType)?;

    let nodes = node_types.len();
    let &from = node_types.get(edge.from).ok_or(EdgeError::FromOutOfRange {
        from: edge.from,
        nodes,
    })?;
    let &to = node_types
        .get(edge.to)
        .ok_or(EdgeError::ToOutOfRange { to: edge.to, nodes })?;
    if !is_edge_allowed(from, edge_type, to) {
        return Err(EdgeError::NotInDataModel {
            from,
            edge_type,
            to,
        });
    }
    Ok(ValidEdge {
        edge_type,
        from: edge.from,
        to: edge.to,
    })
}

/// The indices of the facts connected to every end node. A repeated edge counts once.
fn connected_facts(
    node_types: &[NodeType],
    edges: &[ValidEdge],
) -> BTreeMap<usize, BTreeSet<usize>> {
    let mut facts: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for edge in edges
        .iter()
        .filter(|edge| node_types[edge.from] == NodeType::Fact)
    {
        facts.entry(edge.to).or_default().insert(edge.from);
    }
    facts
}

/// Concatenates the node's type and its key values as is.
fn calculate_idf(
    graph: &Graph,
    node: &Node,
    node_type: NodeType,
    facts: Option<&BTreeSet<usize>>,
) -> Result<String, NodeError> {
    let (owner, names) = match node_type.key() {
        Key::Own(names) => (node, names),
        Key::Fact(names) => {
            let mut facts = facts.into_iter().flatten();
            match (facts.next(), facts.count()) {
                (Some(&fact), 0) => (&graph.nodes[fact], names),
                (first, rest) => {
                    return Err(NodeError::NotOneFact {
                        facts: usize::from(first.is_some()) + rest,
                    });
                }
            }
        }
    };
    let mut idf = node_type.to_string();
    for &property in names {
        let value = owner
            .properties
            .get(property)
            .ok_or(NodeError::MissingProperty { property })?;
        idf.push_str(&value.to_string());
    }
    Ok(idf)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::model::EDGES;

    const URL: &str = "https://example.com/cigars#1";

    /// A valid node of every type, and its `idf`.
    fn node(node_type: NodeType) -> (Node, String) {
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
    fn graph(from: NodeType, edge_type: EdgeType, to: NodeType) -> (Graph, Vec<String>) {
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

    #[test]
    fn every_edge_of_the_data_model_is_valid() {
        let mut seen = BTreeSet::from([NodeType::Fact]);
        for &(from, edge_type, ends) in EDGES {
            for &to in ends {
                let (graph, idfs) = graph(from, edge_type, to);
                let input = [graph];
                let valid = check(&input).unwrap();

                let edge = valid[0].edges.last().unwrap();
                assert_eq!(edge.edge_type, edge_type);
                assert_eq!(valid[0].nodes[edge.from].node_type, from);
                assert_eq!(valid[0].nodes[edge.to].node_type, to);
                assert_eq!(
                    valid[0].nodes[edge.to].properties,
                    &input[0].nodes[edge.to].properties
                );
                let got: Vec<_> = valid[0].nodes.iter().map(|n| n.idf.clone()).collect();
                assert_eq!(got, idfs);
                seen.insert(to);
            }
        }
        assert!(
            NodeType::ALL.iter().all(|t| seen.contains(t)),
            "a node type is not covered"
        );
    }

    #[test]
    fn combinations_out_of_the_data_model_are_rejected() {
        for &from in NodeType::ALL {
            for &edge_type in EdgeType::ALL {
                for &to in NodeType::ALL {
                    let allowed = EDGES
                        .iter()
                        .any(|&(f, e, ends)| f == from && e == edge_type && ends.contains(&to));
                    let edge = check_edge(&Edge::new(edge_type, 0, 1), &[from, to]);
                    assert_eq!(edge.is_ok(), allowed, "{from}-[:{edge_type}]->{to}");
                }
            }
        }
    }

    #[test]
    fn numbers_in_idf_have_the_shortest_form() {
        for (mm, idf) in [
            (152.0, "Length152"),
            (0.1, "Length0.1"),
            (1e21, "Length1000000000000000000000"),
        ] {
            let (mut graph, _) = graph(NodeType::Fact, EdgeType::Shape, NodeType::Length);
            graph.nodes[1] = Node::new(NodeType::Length).with("mm", mm);
            assert_eq!(check(&[graph]).unwrap()[0].nodes[1].idf, idf);
        }
    }

    #[test]
    fn idf_does_not_depend_on_the_other_properties() {
        let idf = |v: &str, info: Option<&str>| {
            let (mut text, _) = graph(NodeType::Fact, EdgeType::TextInfo, NodeType::Description);
            text.nodes[1] = Node::new(NodeType::Description).with("v", v);
            let (mut media, _) = graph(NodeType::Fact, EdgeType::Media, NodeType::Image);
            media.nodes[1] = Node::new(NodeType::Image).with("url", "https://example.com/1");
            if let Some(info) = info {
                media.nodes[1] = media.nodes[1].clone().with("info", info);
            }
            let input = [text, media];
            let valid = check(&input).unwrap();
            [valid[0].nodes[1].idf.clone(), valid[1].nodes[1].idf.clone()]
        };
        assert_eq!(idf("old", None), idf("new", Some("front")));
    }
}
