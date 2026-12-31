//! Validation of the input graphs through the public API.

#![allow(clippy::unwrap_used)]

use adapter_repo_graph::{
    Edge, EdgeError, EdgeType, Graph, GraphError, Node, NodeError, NodeType, PropertyType,
    ValidationError, Value, validate,
};

const UUID_V7: &str = "019b7a2c-5d1e-7c3a-9f00-0123456789ab";
const UUID_V4: &str = "3f2b8c1e-4d5a-4b6c-8d7e-0123456789ab";

fn fact() -> Node {
    Node::new(NodeType::Fact)
        .with("uuid", UUID_V7)
        .with("url", "https://example.com/cigars#1")
        .with("createdAt", 1_767_139_200_i64)
        .with("gitSha", "e19b6ce")
}

/// `Fact-[:id]->CigarName`, a valid graph to break in the tests.
fn valid_graph() -> Graph {
    let mut graph = Graph::default();
    let fact = graph.add_node(fact());
    let name = graph.add_node(Node::new(NodeType::CigarName).with("v", "No. 2"));
    graph.add_edge(EdgeType::Id, fact, name);
    graph
}

/// The valid graph with `node` added at the index 2, not connected.
fn graph_with(node: Node) -> Graph {
    let mut graph = valid_graph();
    graph.add_node(node);
    graph
}

fn node_error(node: Node) -> NodeError {
    let expected = node.r#type.clone();
    match validate(&[valid_graph(), graph_with(node)]).unwrap_err() {
        ValidationError::Node {
            graph: 1,
            node: 2,
            node_type,
            reason,
        } => {
            assert_eq!(node_type, expected);
            reason
        }
        other => unreachable!("wrong location: {other:?}"),
    }
}

/// The error for `edge` added at the index 1 to the valid graph with `node` at the index 2.
fn edge_error(node: Node, edge: Edge) -> EdgeError {
    let mut graph = graph_with(node);
    let expected = edge.r#type.clone();
    graph.edges.push(edge);
    match validate(&[valid_graph(), graph]).unwrap_err() {
        ValidationError::Edge {
            graph: 1,
            edge: 1,
            edge_type,
            reason,
        } => {
            assert_eq!(edge_type, expected);
            reason
        }
        other => unreachable!("wrong location: {other:?}"),
    }
}

fn vitola() -> Node {
    Node::new(NodeType::Vitola).with("v", "robusto")
}

#[test]
fn accepts_valid_input() {
    assert_eq!(validate(&[]), Ok(()));
    assert_eq!(validate(&[valid_graph(), valid_graph()]), Ok(()));
}

#[test]
fn types_given_as_text_are_equal_to_the_enums() {
    let mut graph = Graph::default();
    let fact = graph.add_node(fact());
    let name = graph.add_node(Node::new("CigarName").with("v", "No. 2"));
    graph.add_edge("id", fact, name);
    assert_eq!(graph, valid_graph());
}

#[test]
fn optional_property_can_be_omitted() {
    for node_type in [NodeType::Image, NodeType::Video] {
        let node = Node::new(node_type).with("url", "https://example.com/1");
        assert_eq!(validate(&[graph_with(node.clone())]), Ok(()));
        assert_eq!(
            validate(&[graph_with(node.clone().with("info", "front"))]),
            Ok(())
        );
        assert_eq!(
            node_error(node.with("info", 1)),
            NodeError::WrongPropertyType {
                property: "info",
                expected: PropertyType::String,
                value: Value::Int(1),
            }
        );
    }
}

#[test]
fn rejects_graph_without_nodes_or_edges() {
    let without_edges = Graph {
        edges: vec![],
        ..valid_graph()
    };
    let without_nodes = Graph {
        nodes: vec![],
        ..valid_graph()
    };
    for (graph, reason) in [
        (Graph::default(), GraphError::NoNodes),
        (without_nodes, GraphError::NoNodes),
        (without_edges, GraphError::NoEdges),
    ] {
        assert_eq!(
            validate(&[valid_graph(), graph]),
            Err(ValidationError::Graph { graph: 1, reason })
        );
    }
}

#[test]
fn rejects_unknown_node_type() {
    for node_type in ["Cigar", "cigarName", "Fact ", ""] {
        assert_eq!(
            node_error(Node::new(node_type).with("v", "x")),
            NodeError::UnknownType
        );
    }
}

#[test]
fn rejects_system_node() {
    let commit = Node::new("Commit").with("idf", "run").with("createdAt", 1);
    assert_eq!(node_error(commit), NodeError::SystemType);
}

#[test]
fn rejects_idf_provided_by_the_caller() {
    assert_eq!(
        node_error(vitola().with("idf", "Vitolarobusto")),
        NodeError::IdfProvided
    );
}

#[test]
fn rejects_missing_property() {
    assert_eq!(
        node_error(Node::new(NodeType::Vitola)),
        NodeError::MissingProperty { property: "v" }
    );
    for property in ["uuid", "url", "createdAt", "gitSha"] {
        let mut node = fact();
        node.properties.remove(property);
        assert_eq!(node_error(node), NodeError::MissingProperty { property });
    }
}

#[test]
fn rejects_property_not_in_the_data_model() {
    assert_eq!(
        node_error(vitola().with("mm", 124.0)),
        NodeError::UnknownProperty {
            property: "mm".to_owned()
        }
    );
    assert_eq!(
        node_error(Node::new(NodeType::CigarBoxpressed).with("v", "yes")),
        NodeError::UnknownProperty {
            property: "v".to_owned()
        }
    );
}

#[test]
fn rejects_property_of_the_wrong_type() {
    let cases: [(Node, &'static str, PropertyType, Value); 11] = [
        (vitola(), "v", PropertyType::String, 1.into()),
        (
            Node::new(NodeType::Length),
            "mm",
            PropertyType::Float,
            124.into(),
        ),
        (
            Node::new(NodeType::Length),
            "mm",
            PropertyType::Float,
            "124".into(),
        ),
        (
            Node::new(NodeType::Length),
            "mm",
            PropertyType::Float,
            f64::INFINITY.into(),
        ),
        (
            Node::new(NodeType::RingGauge),
            "v",
            PropertyType::Int,
            50.0.into(),
        ),
        (
            Node::new(NodeType::RingGauge),
            "v",
            PropertyType::Int,
            "50".into(),
        ),
        (fact(), "createdAt", PropertyType::Int, "2026-12-31".into()),
        (fact(), "url", PropertyType::Url, "/cigars/1".into()),
        (
            fact(),
            "url",
            PropertyType::Url,
            "mailto:info@example.com".into(),
        ),
        (fact(), "uuid", PropertyType::UuidV7, UUID_V4.into()),
        (fact(), "uuid", PropertyType::UuidV7, "1".into()),
    ];
    for (node, property, expected, value) in cases {
        assert_eq!(
            node_error(node.with(property, value.clone())),
            NodeError::WrongPropertyType {
                property,
                expected,
                value
            }
        );
    }
}

#[test]
fn rejects_float_that_is_not_a_number() {
    // NaN is not equal to itself, the error cannot be compared
    assert!(matches!(
        node_error(Node::new(NodeType::Length).with("mm", f64::NAN)),
        NodeError::WrongPropertyType { property: "mm", .. }
    ));
}

#[test]
fn rejects_unknown_edge_type() {
    for edge_type in ["made", "Shape", ""] {
        assert_eq!(
            edge_error(vitola(), Edge::new(edge_type, 0, 2)),
            EdgeError::UnknownType
        );
    }
}

#[test]
fn rejects_system_and_deleted_edges() {
    for edge_type in [
        "nodeCreated",
        "nodeDeleted",
        "nodeUpdated",
        "edgeCreated",
        "edgeDeleted",
        "had_shape",
        "had_unknown",
    ] {
        assert_eq!(
            edge_error(vitola(), Edge::new(edge_type, 0, 2)),
            EdgeError::SystemType
        );
    }
}

#[test]
fn rejects_edge_out_of_range() {
    assert_eq!(
        edge_error(vitola(), Edge::new(EdgeType::Shape, 3, 2)),
        EdgeError::FromOutOfRange { from: 3, nodes: 3 }
    );
    assert_eq!(
        edge_error(vitola(), Edge::new(EdgeType::Shape, 0, usize::MAX)),
        EdgeError::ToOutOfRange {
            to: usize::MAX,
            nodes: 3
        }
    );
}

#[test]
fn rejects_combination_not_in_the_data_model() {
    assert_eq!(
        edge_error(vitola(), Edge::new(EdgeType::Shape, 2, 0)),
        EdgeError::NotInDataModel {
            from: NodeType::Vitola,
            edge_type: EdgeType::Shape,
            to: NodeType::Fact
        }
    );
    assert_eq!(
        edge_error(vitola(), Edge::new(EdgeType::Id, 0, 2)),
        EdgeError::NotInDataModel {
            from: NodeType::Fact,
            edge_type: EdgeType::Id,
            to: NodeType::Vitola
        }
    );
}

#[test]
fn text_requires_exactly_one_fact() {
    for node_type in [NodeType::Description, NodeType::Review] {
        let text = Node::new(node_type).with("v", "Great stick");

        assert_eq!(node_error(text.clone()), NodeError::NotOneFact { facts: 0 });

        let mut graph = graph_with(text);
        graph.add_edge(EdgeType::TextInfo, 0, 2);
        assert_eq!(validate(std::slice::from_ref(&graph)), Ok(()));

        // the repeated edge is merged, it does not add a fact
        graph.add_edge(EdgeType::TextInfo, 0, 2);
        assert_eq!(validate(std::slice::from_ref(&graph)), Ok(()));

        let second = graph.add_node(fact().with("url", "https://example.com/cigars#2"));
        graph.add_edge(EdgeType::TextInfo, second, 2);
        assert_eq!(
            validate(&[graph]),
            Err(ValidationError::Node {
                graph: 0,
                node: 2,
                node_type: node_type.to_string(),
                reason: NodeError::NotOneFact { facts: 2 },
            })
        );
    }
}

#[test]
fn review_edge_does_not_count_as_a_fact() {
    let mut graph = graph_with(Node::new(NodeType::Review).with("v", "Great stick"));
    graph.add_edge(EdgeType::Reviews, 2, 1);
    assert!(matches!(
        validate(&[graph]),
        Err(ValidationError::Node {
            reason: NodeError::NotOneFact { facts: 0 },
            ..
        })
    ));
}

#[test]
fn error_message_identifies_the_input() {
    let node = Node::new(NodeType::Length).with("mm", 124);
    assert_eq!(
        validate(&[graph_with(node)]).unwrap_err().to_string(),
        "invalid node `Length` (graph 0, node 2): \
         property `mm` must be a finite float64, got Int(124)"
    );
    let mut graph = valid_graph();
    graph.add_edge(EdgeType::Id, 1, 0);
    assert_eq!(
        validate(&[graph]).unwrap_err().to_string(),
        "invalid edge `id` (graph 0, edge 1): \
         `CigarName-[:id]->Fact` is not defined in the data model"
    );
}
