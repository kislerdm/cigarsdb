//! Validation of the input graphs through the public API.

#![allow(clippy::unwrap_used)]

use adapter_repo_graph::{
    Edge, EdgeError, EdgeType, Graph, GraphError, Node, NodeError, NodeType, PropertyType,
    ValidationError, Value, validate,
};

fn fact() -> Node {
    Node::new(NodeType::Fact)
        .with("url", "https://example.com/cigars#1")
        .with("createdAt", 1_767_139_200_i64)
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
    for node_type in [
        "Cigar",
        "cigarName",
        "Fact ",
        "",
        // the data model defines no `Raw` counter-type for them
        "FactRaw",
        "FlavoredRaw",
        "CigarBrandFamilyRaw",
        "CigarBrandRawRaw",
        "Raw",
    ] {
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
        node_error(vitola().with("idf", "robusto")),
        NodeError::IdfProvided
    );
}

#[test]
fn rejects_missing_property() {
    assert_eq!(
        node_error(Node::new(NodeType::Vitola)),
        NodeError::MissingProperty { property: "v" }
    );
    for property in ["url", "createdAt"] {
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
    // the run and its version belong to the `Commit`
    for property in ["uuid", "gitSha", "runID"] {
        assert_eq!(
            node_error(fact().with(property, "019b7a2c-5d1e-7c3a-9f00-0123456789ab")),
            NodeError::UnknownProperty {
                property: property.to_owned()
            }
        );
    }
}

#[test]
fn rejects_property_of_the_wrong_type() {
    let cases: [(Node, &'static str, PropertyType, Value); 9] = [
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
fn rejects_url_that_the_parser_repairs() {
    // `idf` takes the url as is: every spelling would become another node
    for url in [
        " https://example.com/1",
        "https://example.com/1\n",
        "https://example.com/\t1",
        "https:example.com/1",
        "https:///example.com/1",
        "https:\\\\example.com\\1",
    ] {
        for node in [fact(), Node::new(NodeType::Image)] {
            assert_eq!(
                node_error(node.with("url", url)),
                NodeError::WrongPropertyType {
                    property: "url",
                    expected: PropertyType::Url,
                    value: url.into(),
                }
            );
        }
    }
    for url in [
        "https://example.com/my image.jpg?a=1|2#No. 2 – Díaz",
        "HTTP://Example.com",
    ] {
        assert_eq!(validate(&[graph_with(fact().with("url", url))]), Ok(()));
    }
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

/// A `Raw` node has the edges of its counter-type only.
#[test]
fn rejects_an_edge_of_a_raw_node_that_its_counter_type_does_not_have() {
    use NodeType::{CigarBrandRaw, CigarNameRaw, Fact, VitolaRaw};
    for (node_type, edge_type, from, to, start, end) in [
        (CigarBrandRaw, EdgeType::Shape, 0, 2, Fact, CigarBrandRaw),
        (VitolaRaw, EdgeType::Id, 0, 2, Fact, VitolaRaw),
        (VitolaRaw, EdgeType::Shape, 2, 0, VitolaRaw, Fact),
        (CigarNameRaw, EdgeType::Id, 2, 2, CigarNameRaw, CigarNameRaw),
    ] {
        let node = Node::new(node_type).with("v", "x");
        assert_eq!(
            edge_error(node, Edge::new(edge_type, from, to)),
            EdgeError::NotInDataModel {
                from: start,
                edge_type,
                to: end,
            }
        );
    }
}

/// `CigarBrandFamily-[:sub]->CigarBrand` has no other direction, and no other start or end.
#[test]
fn rejects_a_wrong_hierarchy_of_the_brands() {
    use NodeType::{CigarBrand, CigarBrandFamily, Fact};
    for (from, to) in [
        (CigarBrand, CigarBrandFamily),
        (CigarBrand, CigarBrand),
        (CigarBrandFamily, CigarBrandFamily),
        (Fact, CigarBrand),
        (Fact, CigarBrandFamily),
    ] {
        let mut graph = valid_graph();
        let [start, end] = [from, to].map(|node_type| {
            let node = match node_type {
                Fact => fact(),
                _ => Node::new(node_type).with("v", "Oliva"),
            };
            graph.add_node(node)
        });
        graph.add_edge(EdgeType::Sub, start, end);
        assert_eq!(
            validate(&[graph]),
            Err(ValidationError::Edge {
                graph: 0,
                edge: 1,
                edge_type: "sub".to_owned(),
                reason: EdgeError::NotInDataModel {
                    from,
                    edge_type: EdgeType::Sub,
                    to,
                },
            })
        );
    }
}

fn price() -> Node {
    Node::new(NodeType::Price)
        .with("v", 12.5)
        .with("originalCurrency", "EUR")
        .with("lastCheckedAt", 1_767_139_200_i64)
        .with("shopName", "Shop")
        .with("unit", 20)
}

/// The node of the `Raw` counter-type with the same properties.
fn raw(node: Node) -> Node {
    let node_type: NodeType = node.r#type.parse().unwrap();
    Node {
        r#type: node_type.raw().unwrap().into(),
        ..node
    }
}

fn description(v: &str) -> Node {
    Node::new(NodeType::Description).with("v", v)
}

fn review(v: &str) -> Node {
    Node::new(NodeType::Review).with("v", v)
}

#[test]
fn a_review_requires_its_text_only() {
    let with_end = |node| graph_with_end(EdgeType::TextInfo, node);
    let full = review("Great stick")
        .with("score", "95")
        .with("date", "02/2009")
        .with("source", "Magazine");
    for node in [review("Great stick"), full] {
        assert_eq!(validate(&[with_end(node)]), Ok(()));
    }
    assert_eq!(
        node_error(Node::new(NodeType::Review).with("source", "Magazine")),
        NodeError::MissingProperty { property: "v" }
    );
    assert!(matches!(
        node_error(review("Great stick").with("score", 95.0)),
        NodeError::WrongPropertyType {
            property: "score",
            ..
        }
    ));
}

#[test]
fn rejects_a_weight_out_of_the_data_model() {
    assert_eq!(
        edge_error(vitola(), Edge::new(EdgeType::Shape, 0, 2).with_weight(0.5)),
        EdgeError::UnexpectedWeight {
            from: NodeType::Fact,
            edge_type: EdgeType::Shape,
            to: NodeType::Vitola
        }
    );
    let flavor = Node::new(NodeType::Flavor).with("v", "nuts");
    let edge = Edge::new(EdgeType::Experience, 0, 2);
    assert_eq!(
        edge_error(flavor.clone(), edge.clone().with_weight(f64::NAN)),
        EdgeError::NotFiniteWeight
    );

    let mut graph = graph_with(flavor);
    graph.edges.push(edge.clone().with_weight(0.5));
    assert_eq!(validate(std::slice::from_ref(&graph)), Ok(()));
    graph.edges.push(edge.with_weight(0.25));
    assert_eq!(
        validate(&[graph]).unwrap_err().to_string(),
        "invalid edge `experience` (graph 0, edge 2): `weight` differs from the edge \
         (graph 0, edge 1) between the same nodes"
    );
}

#[test]
fn text_and_price_require_exactly_one_fact() {
    for (edge_type, node) in [
        (EdgeType::TextInfo, description("Great stick")),
        (EdgeType::TextInfo, review("Great stick")),
        (EdgeType::Price, price()),
        (EdgeType::Price, raw(price())),
    ] {
        let node_type = node.r#type.clone();
        assert_eq!(node_error(node.clone()), NodeError::NotOneFact { facts: 0 });

        let mut graph = graph_with(node);
        graph.add_edge(edge_type, 0, 2);
        assert_eq!(validate(std::slice::from_ref(&graph)), Ok(()));

        // the repeated edge is merged, it does not add a fact
        graph.add_edge(edge_type, 0, 2);
        assert_eq!(validate(std::slice::from_ref(&graph)), Ok(()));

        // neither does the edge from a copy of the fact
        let copy = graph.add_node(fact());
        graph.add_edge(edge_type, copy, 2);
        assert_eq!(validate(std::slice::from_ref(&graph)), Ok(()));

        let second = graph.add_node(fact().with("url", "https://example.com/cigars#2"));
        graph.add_edge(edge_type, second, 2);
        assert_eq!(
            validate(&[graph]),
            Err(ValidationError::Node {
                graph: 0,
                node: 2,
                node_type,
                reason: NodeError::NotOneFact { facts: 2 },
            })
        );
    }
}

#[test]
fn review_edge_does_not_count_as_a_fact() {
    let mut graph = graph_with(review("Great stick"));
    graph.add_edge(EdgeType::Reviews, 2, 1);
    assert!(matches!(
        validate(&[graph]),
        Err(ValidationError::Node {
            reason: NodeError::NotOneFact { facts: 0 },
            ..
        })
    ));
}

/// The valid graph with `end` at the index 2, connected to the `Fact`.
fn graph_with_end(edge_type: EdgeType, end: Node) -> Graph {
    let mut graph = graph_with(end);
    graph.add_edge(edge_type, 0, 2);
    graph
}

/// Two nodes with the same `idf`, and different properties.
fn conflicts() -> Vec<(EdgeType, Node, Node, &'static str, String)> {
    let mut cases = vec![];
    for node in [description, review] {
        cases.push((
            EdgeType::TextInfo,
            node("Great stick"),
            node("Bad stick"),
            "v",
            "https://example.com/cigars#1".to_owned(),
        ));
    }
    for node_type in [NodeType::Image, NodeType::Video] {
        let node = Node::new(node_type).with("url", "https://example.com/1");
        for (first, second) in [
            (node.clone().with("info", "front"), node.clone()),
            (node.clone(), node.clone().with("info", "front")),
            (
                node.clone().with("info", "front"),
                node.with("info", "back"),
            ),
        ] {
            cases.push((
                EdgeType::Media,
                first,
                second,
                "info",
                "https://example.com/1".to_owned(),
            ));
        }
    }
    for price in [price(), raw(price())] {
        cases.push((
            EdgeType::Price,
            price.clone(),
            price.with("lastCheckedAt", 1_767_225_600_i64),
            "lastCheckedAt",
            "https://example.com/cigars#1Shop12.5EUR20".to_owned(),
        ));
    }
    cases
}

#[test]
fn rejects_conflicting_nodes_across_graphs() {
    for (edge_type, first, second, property, idf) in conflicts() {
        let node_type = first.r#type.clone();
        let input = [
            valid_graph(),
            graph_with_end(edge_type, first.clone()),
            graph_with_end(edge_type, first),
            graph_with_end(edge_type, second),
        ];
        assert_eq!(validate(&input[..3]), Ok(()), "identical nodes are valid");
        assert_eq!(
            validate(&input),
            Err(ValidationError::Node {
                graph: 3,
                node: 2,
                node_type,
                reason: NodeError::Conflict {
                    property,
                    idf,
                    graph: 1,
                    node: 2,
                },
            })
        );
    }
}

#[test]
fn rejects_conflicting_nodes_in_one_graph() {
    for (edge_type, first, second, property, idf) in conflicts() {
        let node_type = first.r#type.clone();
        let mut graph = graph_with_end(edge_type, first.clone());
        let same = graph.add_node(first);
        graph.add_edge(edge_type, 0, same);
        assert_eq!(validate(std::slice::from_ref(&graph)), Ok(()));

        let other = graph.add_node(second);
        graph.add_edge(edge_type, 0, other);
        assert_eq!(
            validate(&[graph]),
            Err(ValidationError::Node {
                graph: 0,
                node: other,
                node_type,
                reason: NodeError::Conflict {
                    property,
                    idf,
                    graph: 0,
                    node: 2,
                },
            })
        );
    }
}

#[test]
fn different_texts_of_different_facts_are_valid() {
    let text = |url: &str, v: &str| {
        let text = Node::new(NodeType::Description).with("v", v);
        let mut graph = graph_with_end(EdgeType::TextInfo, text);
        graph.nodes[0] = fact().with("url", url);
        graph
    };
    let input = [
        text("https://example.com/cigars#1", "Great stick"),
        text("https://example.com/cigars#2", "Bad stick"),
    ];
    assert_eq!(validate(&input), Ok(()));
}

#[test]
fn rejects_conflicting_facts() {
    let other = fact().with("createdAt", 1_767_225_600_i64);
    let conflict = |graph, node| {
        Err(ValidationError::Node {
            graph,
            node,
            node_type: "Fact".to_owned(),
            reason: NodeError::Conflict {
                property: "createdAt",
                idf: "https://example.com/cigars#1".to_owned(),
                graph: 0,
                node: 0,
            },
        })
    };
    let mut second = valid_graph();
    second.nodes[0] = other.clone();
    assert_eq!(validate(&[valid_graph(), second]), conflict(1, 0));
    assert_eq!(validate(&[graph_with(other.clone())]), conflict(0, 2));
    assert_eq!(validate(&[graph_with(fact())]), Ok(()));

    // the copies with different properties are the reason, also if a price is connected to both
    let mut graph = graph_with(price());
    graph.add_edge(EdgeType::Price, 0, 2);
    let other = graph.add_node(other);
    graph.add_edge(EdgeType::Price, other, 2);
    assert!(matches!(
        validate(&[graph]),
        Err(ValidationError::Node {
            node: 3,
            reason: NodeError::Conflict {
                property: "createdAt",
                ..
            },
            ..
        })
    ));
}

#[test]
fn equal_idf_of_different_types_is_valid() {
    let named = |edge_type, node_type, v: &str| {
        graph_with_end(edge_type, Node::new(node_type).with("v", v))
    };
    let gauge = Node::new(NodeType::RingGauge).with("v", 50);
    let length = Node::new(NodeType::Length).with("mm", 50.0);
    for [first, second] in [
        [
            named(EdgeType::Id, NodeType::CigarName, "Toro"),
            named(EdgeType::Shape, NodeType::Vitola, "Toro"),
        ],
        [
            named(
                EdgeType::Wrapper,
                NodeType::CigarTobaccoLeafType,
                "Nicaragua",
            ),
            named(EdgeType::Id, NodeType::CigarBrand, "Nicaragua"),
        ],
        [gauge, length].map(|node| graph_with_end(EdgeType::Shape, node)),
        // different properties of a `Raw` node and its counterpart
        [raw(price()).with("lastCheckedAt", 1), price()]
            .map(|node| graph_with_end(EdgeType::Price, node)),
        [
            named(EdgeType::TextInfo, NodeType::Description, "Great stick"),
            graph_with_end(EdgeType::TextInfo, review("Bad stick")),
        ],
        [
            named(EdgeType::Experience, NodeType::Flavor, "Flavored"),
            graph_with_end(EdgeType::Manufacturing, Node::new(NodeType::Flavored)),
        ],
    ] {
        assert_eq!(validate(&[first.clone(), second.clone()]), Ok(()));
        assert_eq!(validate(&[second, first]), Ok(()));
    }
}

/// `Image` and `Video` have the same `url` and different `info`: only the nodes of the same type
/// are compared.
#[test]
fn conflict_is_found_within_a_type() {
    let media = |node_type, info: &str| {
        let node = Node::new(node_type).with("url", "https://example.com/1");
        node.with("info", info)
    };
    let graph = |image: &str, video: &str| {
        let mut graph = graph_with_end(EdgeType::Media, media(NodeType::Image, image));
        let video = graph.add_node(media(NodeType::Video, video));
        graph.add_edge(EdgeType::Media, 0, video);
        graph
    };
    let valid = graph("front", "smoking");
    assert_eq!(validate(&[valid.clone(), valid.clone()]), Ok(()));
    for (other, node_type, node) in [
        (graph("smoking", "smoking"), "Image", 2),
        (graph("front", "front"), "Video", 3),
    ] {
        assert_eq!(
            validate(&[valid.clone(), other]).unwrap_err().to_string(),
            format!(
                "invalid node `{node_type}` (graph 1, node {node}): property `info` differs from \
                 the node (graph 0, node {node}) with the same type and `idf` \
                 `https://example.com/1`"
            )
        );
    }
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
    let text = |v: &str| graph_with_end(EdgeType::TextInfo, review(v));
    assert_eq!(
        validate(&[text("Great stick"), text("Bad stick")])
            .unwrap_err()
            .to_string(),
        "invalid node `Review` (graph 1, node 2): property `v` differs from the node \
         (graph 0, node 2) with the same type and `idf` `https://example.com/cigars#1`"
    );
}
