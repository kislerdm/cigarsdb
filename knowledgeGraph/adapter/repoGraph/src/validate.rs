//! Validation of the input against the data model, and calculation of `idf`.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use url::{SyntaxViolation, Url};

use crate::error::{EdgeError, GraphError, NodeError, ValidationError};
use crate::graph::{Edge, Graph, Node, Value};
use crate::model::{
    EdgeType, IDF, NodeType, PropertyType, has_weight, is_edge_allowed, is_system_edge,
    is_system_node,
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
    pub(crate) edges: Vec<ValidEdge>,
}

#[derive(Debug)]
pub(crate) struct ValidNode<'a> {
    pub(crate) node_type: NodeType,
    /// `None` if the type alone identifies the node, see [`NodeType::has_idf`].
    pub(crate) idf: Option<String>,
    pub(crate) properties: &'a BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ValidEdge {
    pub(crate) edge_type: EdgeType,
    pub(crate) from: usize,
    pub(crate) to: usize,
    /// Finite.
    pub(crate) weight: Option<f64>,
}

/// Validates all graphs, and calculates `idf` of their nodes.
pub(crate) fn check(graphs: &[Graph]) -> Result<Vec<ValidGraph<'_>>, ValidationError> {
    let graphs = graphs
        .iter()
        .enumerate()
        .map(|(index, graph)| check_graph(index, graph))
        .collect::<Result<Vec<_>, _>>()?;
    check_conflicts(&graphs)?;
    check_weights(&graphs)?;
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

/// Verifies that the nodes with the same type and `idf` have the same properties.
///
/// Otherwise only one of the values could be stored, and the others would be lost silently.
fn check_conflicts(graphs: &[ValidGraph<'_>]) -> Result<(), ValidationError> {
    let mut first_nodes = HashMap::new();
    for (graph_index, graph) in graphs.iter().enumerate() {
        for (node_index, node) in graph.nodes.iter().enumerate() {
            // A node without `idf` has no properties that could differ.
            let Some(idf) = &node.idf else {
                continue;
            };
            let &mut (first_graph, first_node, first) = first_nodes
                .entry((node.node_type, idf.as_str()))
                .or_insert((graph_index, node_index, node.properties));
            let mut properties = node.node_type.properties().iter().map(|p| p.name);
            if let Some(property) =
                properties.find(|&name| node.properties.get(name) != first.get(name))
            {
                return Err(ValidationError::Node {
                    graph: graph_index,
                    node: node_index,
                    node_type: node.node_type.to_string(),
                    reason: NodeError::Conflict {
                        property,
                        idf: idf.clone(),
                        graph: first_graph,
                        node: first_node,
                    },
                });
            }
        }
    }
    Ok(())
}

/// Verifies that the edges of the same type between the same nodes have the same weight.
///
/// Otherwise both would be current values of the same attribute.
fn check_weights(graphs: &[ValidGraph<'_>]) -> Result<(), ValidationError> {
    let mut first_edges = HashMap::new();
    for (graph_index, graph) in graphs.iter().enumerate() {
        for (edge_index, edge) in graph.edges.iter().enumerate() {
            let (from, to) = (&graph.nodes[edge.from], &graph.nodes[edge.to]);
            if !has_weight(edge.edge_type) {
                continue;
            }
            let ends = [from, to].map(|node| (node.node_type, node.idf.as_deref()));
            let &mut (first_graph, first_edge, first) = first_edges
                .entry((edge.edge_type, ends))
                .or_insert((graph_index, edge_index, edge.weight));
            if edge.weight != first {
                return Err(ValidationError::Edge {
                    graph: graph_index,
                    edge: edge_index,
                    edge_type: edge.edge_type.to_string(),
                    reason: EdgeError::WeightConflict {
                        graph: first_graph,
                        edge: first_edge,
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
    if let Some(weight) = edge.weight {
        if !has_weight(edge_type) {
            return Err(EdgeError::UnexpectedWeight {
                from,
                edge_type,
                to,
            });
        }
        if !weight.is_finite() {
            return Err(EdgeError::NotFiniteWeight);
        }
    }
    Ok(ValidEdge {
        edge_type,
        from: edge.from,
        to: edge.to,
        weight: edge.weight,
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

/// Concatenates the key values as is, without the type: it is the other half of the identity.
/// A node without key values has no `idf`.
fn calculate_idf(
    graph: &Graph,
    node: &Node,
    node_type: NodeType,
    facts: Option<&BTreeSet<usize>>,
) -> Result<Option<String>, NodeError> {
    if !node_type.has_idf() {
        return Ok(None);
    }
    let key = node_type.key();
    let mut idf = String::new();
    if !key.fact.is_empty() {
        // The copies of a fact become one node: they are counted by their values, not by indices.
        let facts = facts
            .into_iter()
            .flatten()
            .map(|&fact| concatenate(&graph.nodes[fact], key.fact))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if facts.len() != 1 {
            return Err(NodeError::NotOneFact { facts: facts.len() });
        }
        idf.extend(facts);
    }
    idf.push_str(&concatenate(node, key.own)?);
    Ok(Some(idf))
}

fn concatenate(node: &Node, names: &[&'static str]) -> Result<String, NodeError> {
    names
        .iter()
        .map(|&property| match node.properties.get(property) {
            Some(value) => Ok(value.to_string()),
            None => Err(NodeError::MissingProperty { property }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::fixtures::{graph, variants};
    use crate::model::{EDGES, Key};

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

    /// The literal values: the node's type is never a part of them.
    #[test]
    fn idf_is_the_key_values_only() {
        const URL: &str = "https://example.com/cigars#1";
        const TEXT: &str = " Eladio Díaz";
        const NONE: &str = "no idf";
        let expected = [
            (NodeType::Fact, URL),
            (NodeType::CigarName, TEXT),
            (NodeType::CigarSeries, TEXT),
            (NodeType::CigarBrand, TEXT),
            (NodeType::CigarBrandGroup, TEXT),
            (NodeType::CigarBrandFamily, TEXT),
            (NodeType::CigarManufacturer, TEXT),
            (NodeType::CigarBlendMaster, TEXT),
            (NodeType::CigarTobaccoLeafType, TEXT),
            (NodeType::CigarTobaccoAge, TEXT),
            (NodeType::CigarTobaccoProperty, TEXT),
            (NodeType::Length, "152.4"),
            (NodeType::RingGauge, "50"),
            (NodeType::Vitola, TEXT),
            (NodeType::CigarStrength, TEXT),
            (NodeType::CigarBody, TEXT),
            (NodeType::Image, "https://example.com/1"),
            (NodeType::Country, TEXT),
            (NodeType::Price, "https://example.com/cigars#1Shop12.5EUR20"),
            (NodeType::Flavor, TEXT),
            (NodeType::CigarBoxpressed, NONE),
            (NodeType::CigarShortfiller, NONE),
            (NodeType::Discontinued, NONE),
            (NodeType::Flavored, NONE),
            (NodeType::Video, "https://example.com/1"),
            (NodeType::Description, URL),
            (NodeType::Review, URL),
            (NodeType::BeverageName, TEXT),
            (NodeType::BeverageBrand, TEXT),
            (NodeType::BeverageStrength, TEXT),
            (NodeType::BeverageBody, TEXT),
            (NodeType::FoodName, TEXT),
            (NodeType::FoodBrand, TEXT),
            (NodeType::FoodStrength, TEXT),
            (NodeType::FoodBody, TEXT),
            (NodeType::Place, TEXT),
            (NodeType::WeatherCondition, TEXT),
        ];
        let ends = EDGES
            .iter()
            .filter(|(from, ..)| *from == NodeType::Fact)
            .flat_map(|&(from, edge_type, ends)| {
                ends.iter().map(move |&to| graph(from, edge_type, to).0)
            });
        let input: Vec<_> = ends.collect();
        let mut got = BTreeMap::new();
        for graph in &check(&input).unwrap() {
            for node in &graph.nodes {
                got.insert(node.node_type, node.idf.clone());
            }
        }
        let expected = expected.map(|(node_type, idf)| {
            let idf = (idf != NONE).then(|| idf.to_owned());
            (node_type, idf)
        });
        assert_eq!(got, BTreeMap::from(expected));
        assert_eq!(got.len(), NodeType::ALL.len());
    }

    /// Only the key values count: a type can be renamed without changing any `idf`.
    #[test]
    fn idf_does_not_depend_on_the_type() {
        let mut idfs: BTreeMap<Vec<String>, BTreeMap<NodeType, Option<String>>> = BTreeMap::new();
        for &(from, edge_type, ends) in EDGES {
            for &to in ends {
                let (graph, _) = graph(from, edge_type, to);
                for node in &check(std::slice::from_ref(&graph)).unwrap()[0].nodes {
                    let Key { fact, own } = node.node_type.key();
                    let fact = fact.iter().map(|name| &graph.nodes[0].properties[*name]);
                    let own = own.iter().map(|name| &node.properties[*name]);
                    let values = fact.chain(own).map(ToString::to_string).collect();
                    let idfs = idfs.entry(values).or_default();
                    idfs.insert(node.node_type, node.idf.clone());
                }
            }
        }
        for idfs in idfs.values() {
            let distinct: BTreeSet<_> = idfs.values().collect();
            assert_eq!(distinct.len(), 1, "{idfs:?}");
        }
    }

    #[test]
    fn numbers_in_idf_have_the_shortest_form() {
        for (mm, idf) in [
            (152.0, "152"),
            (0.1, "0.1"),
            (1e21, "1000000000000000000000"),
        ] {
            let (mut graph, _) = graph(NodeType::Fact, EdgeType::Shape, NodeType::Length);
            graph.nodes[1] = Node::new(NodeType::Length).with("mm", mm);
            assert_eq!(
                check(&[graph]).unwrap()[0].nodes[1].idf.as_deref(),
                Some(idf)
            );
        }
    }

    /// Every property that does not identify the node, of every type, changed or missing.
    #[test]
    fn conflicting_nodes_are_rejected() {
        for &(from, edge_type, ends) in EDGES {
            for &to in ends {
                let (first, idfs) = graph(from, edge_type, to);
                for (index, node) in first.nodes.iter().enumerate() {
                    for (property, variant) in variants(node.r#type.parse().unwrap()) {
                        let mut second = first.clone();
                        second.nodes[index] = variant;
                        let conflict = ValidationError::Node {
                            graph: 1,
                            node: index,
                            node_type: node.r#type.clone(),
                            reason: NodeError::Conflict {
                                property,
                                idf: idfs[index].clone().unwrap(),
                                graph: 0,
                                node: index,
                            },
                        };
                        // The missing property is found on either side.
                        for input in [[&first, &second], [&second, &first]] {
                            let error = check(&input.map(Clone::clone)).unwrap_err();
                            assert_eq!(error, conflict);
                        }
                        assert!(check(&[first.clone(), first.clone()]).is_ok());
                        assert!(check(&[second.clone(), second]).is_ok());
                    }
                }
            }
        }
    }

    /// Equal weights are one edge, whatever the order of the nodes is.
    #[test]
    fn edges_with_different_weights_are_rejected() {
        let experiences = EDGES
            .iter()
            .filter(|(_, edge_type, _)| *edge_type == EdgeType::Experience)
            .flat_map(|&(from, _, ends)| ends.iter().map(move |&to| (from, to)));
        for (from, to) in experiences {
            for (first, second) in [
                (Some(0.5), Some(0.25)),
                (Some(0.5), None),
                (None, Some(0.5)),
            ] {
                assert_weight_conflict(from, to, first, second);
            }
        }
    }

    fn assert_weight_conflict(
        from: NodeType,
        to: NodeType,
        first: Option<f64>,
        second: Option<f64>,
    ) {
        let experience = |weight: Option<f64>| {
            let (mut graph, _) = graph(from, EdgeType::Experience, to);
            graph.edges[0].weight = weight;
            graph
        };
        let error = check(&[experience(first), experience(second)]).unwrap_err();
        assert_eq!(
            error,
            ValidationError::Edge {
                graph: 1,
                edge: 0,
                edge_type: "experience".to_owned(),
                reason: EdgeError::WeightConflict { graph: 0, edge: 0 },
            }
        );

        // in one graph, between copies of the nodes
        let mut graph = experience(first);
        let copies = experience(second);
        graph.nodes.extend(copies.nodes);
        graph.edges.push(Edge {
            from: 2,
            to: 3,
            ..copies.edges[0].clone()
        });
        assert!(matches!(
            check(&[graph]).unwrap_err(),
            ValidationError::Edge {
                graph: 0,
                edge: 1,
                reason: EdgeError::WeightConflict { graph: 0, edge: 0 },
                ..
            }
        ));
        assert!(check(&[experience(first), experience(first)]).is_ok());

        // another value
        let mut other = experience(second);
        other.nodes[1] = Node::new(to).with("v", "other");
        assert!(check(&[experience(first), other]).is_ok());
    }

    #[test]
    fn a_weight_is_finite_and_defined_by_the_data_model() {
        for &(from, edge_type, ends) in EDGES {
            for &to in ends {
                let edge = Edge::new(edge_type, 0, 1).with_weight(0.5);
                let error =
                    (edge_type != EdgeType::Experience).then_some(EdgeError::UnexpectedWeight {
                        from,
                        edge_type,
                        to,
                    });
                assert_eq!(check_edge(&edge, &[from, to]).err(), error);
            }
        }
        for weight in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let edge = Edge::new(EdgeType::Experience, 0, 1).with_weight(weight);
            assert_eq!(
                check_edge(&edge, &[NodeType::Fact, NodeType::Flavor]),
                Err(EdgeError::NotFiniteWeight)
            );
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
            let (mut price, _) = graph(NodeType::Fact, EdgeType::Price, NodeType::Price);
            let time = i64::try_from(v.len()).unwrap();
            price.nodes[1] = price.nodes[1].clone().with("lastCheckedAt", time);
            let input = [text, media, price];
            let valid = check(&input).unwrap();
            [0, 1, 2].map(|i| valid[i].nodes[1].idf.clone())
        };
        assert_eq!(idf("old", None), idf("newer", Some("front")));
    }
}
