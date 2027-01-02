//! Transformation of whole graphs.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use adapter_repo_graph::{Client, GraphRepository, NodeError};

use super::*;
use crate::fixtures::FILES;

fn transformer() -> Transformer {
    Transformer {
        rules: Rules::new(&FILES).unwrap(),
    }
}

fn fact(id: u8) -> Node {
    Node::new(NodeType::Fact)
        .with("url", format!("https://example.com/{id}"))
        .with("createdAt", 1_767_139_200_i64)
}

fn text(node_type: NodeType, v: &str) -> Node {
    Node::new(node_type).with("v", v)
}

fn price(node_type: NodeType) -> Node {
    Node::new(node_type)
        .with("v", 12.5)
        .with("originalCurrency", "EUR")
        .with("lastCheckedAt", 1_767_139_200_i64)
        .with("shopName", "shop")
        .with("unit", 20)
}

/// A graph of one `Fact` with the edges to the nodes.
fn graph(nodes: impl IntoIterator<Item = (EdgeType, Node, Option<f64>)>) -> Graph {
    let mut graph = Graph::default();
    let fact = graph.add_node(fact(1));
    for (edge_type, node, weight) in nodes {
        let to = graph.add_node(node);
        let mut edge = Edge::new(edge_type, fact, to);
        edge.weight = weight;
        graph.edges.push(edge);
    }
    graph
}

/// The edges as text, e.g. "Fact-[:shape]->Vitola: Toro".
fn edges(graph: &Graph) -> Vec<String> {
    let describe = |index: usize| {
        let node = &graph.nodes[index];
        let v = node.properties.get("v").map(|v| format!(": {v}"));
        format!("{}{}", node.r#type, v.unwrap_or_default())
    };
    let edges = graph.edges.iter().map(|edge| {
        let weight = edge.weight.map(|weight| format!(" {weight}"));
        let from = &graph.nodes[edge.from].r#type;
        let weight = weight.unwrap_or_default();
        format!("{from}-[:{}]->{}{weight}", edge.r#type, describe(edge.to))
    });
    edges.collect()
}

/// Transforms the graph in both ways, and verifies what always applies. Returns the edges for the
/// vault, and the report.
fn transform(input: &Graph) -> (Vec<String>, Report) {
    let transformer = transformer();
    let extended = transformer.extend(input).unwrap();
    validate(std::slice::from_ref(&extended.graph)).unwrap();
    // the input is a part of the result
    assert!(extended.graph.nodes.starts_with(&input.nodes));
    assert!(extended.graph.edges.starts_with(&input.edges));
    // the added nodes are complete
    assert_eq!(transformer.extend(&extended.graph).unwrap(), extended);

    let normalized = transformer.normalize(input).unwrap();
    assert_eq!(normalized.report, extended.report);
    let again = transformer.normalize(&extended.graph).unwrap();
    assert_eq!(normalized, again);
    let Some(vault) = normalized.graph else {
        return (vec![], normalized.report);
    };
    validate(std::slice::from_ref(&vault)).unwrap();
    assert!(vault.nodes.iter().all(|node| !node.r#type.ends_with("Raw")));
    // both ways give the same nodes and edges
    let raw = |edge: &String| edge.contains("Raw");
    let without_raw: BTreeSet<_> = edges(&extended.graph)
        .into_iter()
        .filter(|edge| !raw(edge))
        .collect();
    let edges = edges(&vault);
    assert_eq!(edges.iter().cloned().collect::<BTreeSet<_>>(), without_raw);
    (edges, normalized.report)
}

fn values(values: &[(NodeType, &str)]) -> BTreeSet<RawValue> {
    let values = values.iter().map(|&(node_type, v)| RawValue {
        node_type,
        v: v.to_owned(),
    });
    values.collect()
}

/// A valid `Raw` node, which has a normalized one of its counter-type.
fn raw_node(raw_type: NodeType) -> Node {
    match raw_type {
        NodeType::PriceRaw => price(raw_type),
        NodeType::LengthRaw => Node::new(raw_type).with("mm", 152.4),
        NodeType::RingGaugeRaw => Node::new(raw_type).with("v", 52),
        NodeType::CigarStrengthRaw => text(raw_type, "Full"),
        NodeType::CountryRaw => text(raw_type, "Cuba"),
        NodeType::CigarTobaccoLeafTypeRaw => text(raw_type, "Habano"),
        NodeType::CigarTobaccoPropertyRaw => text(raw_type, "Maduro"),
        _ => text(raw_type, "Something"),
    }
}

/// All 26 `Raw` types, with every edge that the data model defines for them.
#[test]
fn every_raw_type_gives_its_counter_type_with_the_same_edges() {
    let mut raw_types = BTreeSet::new();
    for &raw_type in NodeType::ALL {
        let node_type = raw_type.without_raw();
        if raw_type == node_type {
            continue;
        }
        for &from in NodeType::ALL {
            let edge_types = EdgeType::ALL.iter();
            for &edge_type in edge_types.filter(|&&edge| is_edge_allowed(from, edge, raw_type)) {
                raw_types.insert(raw_type);
                let mut input = graph([(EdgeType::Id, text(NodeType::CigarSeries, "x"), None)]);
                let start = match from {
                    NodeType::Fact => 0,
                    NodeType::Review => {
                        let review = input.add_node(text(from, "Good"));
                        input.add_edge(EdgeType::TextInfo, 0, review);
                        review
                    }
                    _ => input.add_node(text(from, "Owner")),
                };
                let raw = input.add_node(raw_node(raw_type));
                let mut edge = Edge::new(edge_type, start, raw);
                edge.weight = has_weight(edge_type).then_some(0.25);
                input.edges.push(edge.clone());

                let (edges, report) = transform(&input);
                let weight = if has_weight(edge_type) { " 0.25" } else { "" };
                let edge = format!("{from}-[:{edge_type}]->{node_type}");
                assert!(
                    edges
                        .iter()
                        .any(|got| got.starts_with(&edge) && got.ends_with(weight)),
                    "{edge}: {edges:?}"
                );
                assert!(report.left_out.is_empty() && report.without_edge.is_empty());
            }
        }
    }
    assert_eq!(raw_types.len(), 26);
}

#[test]
fn the_numbers_and_prices_are_copied() {
    let input = graph([
        (EdgeType::Shape, raw_node(NodeType::LengthRaw), None),
        (EdgeType::Shape, raw_node(NodeType::RingGaugeRaw), None),
        (
            EdgeType::Shape,
            Node::new(NodeType::RingGaugeRaw).with("v", 152),
            None,
        ),
        (EdgeType::Price, price(NodeType::PriceRaw), None),
    ]);
    let normalized = transformer().normalize(&input).unwrap();
    assert_eq!(
        normalized.graph.unwrap(),
        graph([
            (
                EdgeType::Shape,
                Node::new(NodeType::Length).with("mm", 152.4),
                None
            ),
            (
                EdgeType::Shape,
                Node::new(NodeType::RingGauge).with("v", 52),
                None
            ),
            (EdgeType::Price, price(NodeType::Price), None),
        ])
    );
    assert_eq!(
        normalized.report.left_out,
        values(&[(NodeType::RingGaugeRaw, "152")])
    );
}

#[test]
fn a_raw_value_gives_several_nodes() {
    let (edges, report) = transform(&graph([
        (
            EdgeType::Wrapper,
            text(
                NodeType::CigarTobaccoLeafTypeRaw,
                "Natural Connecticut Shade (Ecuadorian), 5-year",
            ),
            None,
        ),
        // the extractor adds the country of the text as well
        (
            EdgeType::Wrapper,
            text(NodeType::CountryRaw, "Ecuador"),
            None,
        ),
        (
            EdgeType::Binder,
            text(NodeType::CountryRaw, "ecuadorian"),
            None,
        ),
    ]));
    assert_eq!(
        edges,
        [
            "Fact-[:wrapper]->CigarTobaccoProperty: Natural",
            "Fact-[:wrapper]->CigarTobaccoLeafType: Connecticut Shade",
            "Fact-[:wrapper]->Country: Ecuador",
            "Fact-[:wrapper]->CigarTobaccoAge: 5 years",
            "Fact-[:binder]->Country: Ecuador",
        ]
    );
    let text = "Natural Connecticut Shade (Ecuadorian), 5-year";
    assert_eq!(
        report,
        Report {
            partly_known: values(&[(NodeType::CigarTobaccoLeafTypeRaw, text)]),
            ..Report::default()
        }
    );
}

/// The data model defines another edge than the one of the raw value for these types.
#[test]
fn a_node_of_another_type_gets_the_edge_of_the_data_model() {
    let (edges, report) = transform(&graph([
        (
            EdgeType::Filler,
            text(NodeType::CigarTobaccoLeafTypeRaw, "Short Filler"),
            None,
        ),
        (
            EdgeType::Experience,
            text(NodeType::FlavorRaw, "Infused"),
            Some(0.5),
        ),
        (
            EdgeType::Shape,
            text(NodeType::VitolaRaw, "Toro Box-Pressed"),
            None,
        ),
        (
            EdgeType::WithTobacco,
            text(NodeType::CigarTobaccoPropertyRaw, "Maduro, 5 years"),
            None,
        ),
    ]));
    assert_eq!(
        edges,
        [
            "Fact-[:manufacturing]->CigarShortfiller",
            "Fact-[:manufacturing]->Flavored",
            "Fact-[:shape]->Vitola: Toro",
            "Fact-[:shape]->CigarBoxpressed",
            "Fact-[:withTobacco]->CigarTobaccoProperty: Maduro",
            "Fact-[:withTobacco]->CigarTobaccoAge: 5 years",
        ]
    );
    assert!(report.without_edge.is_empty());
}

/// A leaf type can have three edges, `wrapper`, `binder` and `filler`: none of them is guessed.
#[test]
fn a_node_without_an_edge_is_left_out_and_reported() {
    let (edges, report) = transform(&graph([(
        EdgeType::WithTobacco,
        text(
            NodeType::CigarTobaccoPropertyRaw,
            "Maduro Habano Nicaragua Short Filler",
        ),
        None,
    )]));
    assert_eq!(
        edges,
        [
            "Fact-[:withTobacco]->CigarTobaccoProperty: Maduro",
            "Fact-[:manufacturing]->CigarShortfiller",
        ]
    );
    assert_eq!(
        report.without_edge,
        values(&[
            (NodeType::CigarTobaccoLeafType, "Habano"),
            (NodeType::Country, "Nicaragua"),
        ])
    );
    assert!(report.left_out.is_empty());
}

#[test]
fn equal_nodes_and_edges_are_merged() {
    let flavour = |v, weight| (EdgeType::Experience, text(NodeType::FlavorRaw, v), weight);
    let (edges, _) = transform(&graph([
        // another source of the same value, and the flag that the extractor writes itself
        (EdgeType::Manufacturing, Node::new(NodeType::Flavored), None),
        flavour("Infused", None),
        flavour("Earth", Some(0.25)),
        flavour("Earthy", Some(0.25)),
        flavour("Woody", Some(0.125)),
        flavour("Wood", Some(0.25)),
        flavour("Holz", None),
        flavour("Kaffee", None),
        flavour("Coffee", Some(0.125)),
    ]));
    // of different weights the highest one
    assert_eq!(
        edges,
        [
            "Fact-[:manufacturing]->Flavored",
            "Fact-[:experience]->Flavor: Earth 0.25",
            "Fact-[:experience]->Flavor: Wood 0.25",
            "Fact-[:experience]->Flavor: Coffee 0.125",
        ]
    );
}

#[test]
fn an_edge_of_the_input_keeps_its_weight() {
    let (edges, _) = transform(&graph([
        (
            EdgeType::Experience,
            text(NodeType::FlavorRaw, "Earthy"),
            Some(0.5),
        ),
        (
            EdgeType::Experience,
            text(NodeType::Flavor, "Earth"),
            Some(0.25),
        ),
    ]));
    assert_eq!(edges, ["Fact-[:experience]->Flavor: Earth 0.25"]);
}

/// Equal prices and reviews of two facts are different nodes, the copies of a fact are one.
#[test]
fn the_nodes_of_a_fact_stay_apart() {
    let mut input = Graph::default();
    for id in [1, 2, 1] {
        let fact = input.add_node(fact(id));
        let price = input.add_node(price(NodeType::PriceRaw));
        let review = input.add_node(text(NodeType::Review, "Good"));
        let brand = input.add_node(text(NodeType::CigarBrandRaw, "1502 Cigars"));
        input.add_edge(EdgeType::Price, fact, price);
        input.add_edge(EdgeType::TextInfo, fact, review);
        input.add_edge(EdgeType::Id, fact, brand);
        input.add_edge(EdgeType::Reviews, review, brand);
    }
    transform(&input);
    let normalized = transformer().normalize(&input).unwrap();
    let vault = normalized.graph.unwrap();
    let count = |node_type: NodeType| {
        let nodes = vault.nodes.iter();
        nodes.filter(|n| n.r#type == node_type.as_str()).count()
    };
    assert_eq!(count(NodeType::Fact), 2);
    assert_eq!(count(NodeType::Price), 2);
    assert_eq!(count(NodeType::Review), 2);
    assert_eq!(count(NodeType::CigarBrand), 1);
    assert_eq!(vault.edges.len(), 8);
}

/// Two facts are connected to the same nodes, and a third one has nothing but a placeholder.
#[test]
fn facts_share_their_nodes() {
    let mut input = Graph::default();
    let facts = [1, 2, 3].map(|id| input.add_node(fact(id)));
    let earth = input.add_node(text(NodeType::FlavorRaw, "Earth"));
    let earthy = input.add_node(text(NodeType::FlavorRaw, "Earthy"));
    let none = input.add_node(text(NodeType::FlavorRaw, "N/A"));
    for (from, to, weight) in [
        (facts[0], earth, 0.25),
        (facts[0], earthy, 0.5),
        (facts[1], earth, 0.75),
        (facts[2], none, 1.0),
    ] {
        let edge = Edge::new(EdgeType::Experience, from, to);
        input.edges.push(edge.with_weight(weight));
    }
    let (_, report) = transform(&input);
    assert_eq!(report.left_out, values(&[(NodeType::FlavorRaw, "N/A")]));

    let vault = transformer().normalize(&input).unwrap().graph.unwrap();
    let mut expected = Graph::default();
    let facts = [1, 2, 3].map(|id| expected.add_node(fact(id)));
    let earth = expected.add_node(text(NodeType::Flavor, "Earth"));
    for (from, weight) in [(facts[0], 0.5), (facts[1], 0.75)] {
        let edge = Edge::new(EdgeType::Experience, from, earth);
        expected.edges.push(edge.with_weight(weight));
    }
    assert_eq!(vault, expected);
}

/// The edges of a `Raw` node are taken over where it ends them: none starts at one.
#[test]
fn no_edge_of_the_data_model_starts_at_a_raw_node() {
    for &from in NodeType::ALL.iter().filter(|&&node_type| is_raw(node_type)) {
        for &edge_type in EdgeType::ALL {
            for &to in NodeType::ALL {
                assert!(!is_edge_allowed(from, edge_type, to), "{from} {edge_type}");
            }
        }
    }
}

/// Both would be the same node with different properties.
#[test]
fn rejects_a_node_that_contradicts_the_normalized_one() {
    let current = price(NodeType::Price).with("lastCheckedAt", 1_767_139_201_i64);
    let input = graph([
        (EdgeType::Price, current, None),
        (EdgeType::Price, price(NodeType::PriceRaw), None),
    ]);
    validate(std::slice::from_ref(&input)).unwrap();
    let error = transformer().extend(&input).unwrap_err();
    assert!(matches!(
        &error,
        ValidationError::Node {
            node: 3,
            reason: NodeError::Conflict {
                property: "lastCheckedAt",
                node: 1,
                ..
            },
            ..
        }
    ));
    assert_eq!(transformer().normalize(&input).unwrap_err(), error);
}

#[test]
fn reports_what_is_left_out_and_unknown() {
    let id = |node_type, v| (EdgeType::Id, text(node_type, v), None);
    let (edges, report) = transform(&graph([
        id(NodeType::CigarBrandRaw, "Cigar Samplers"),
        id(NodeType::CigarBrandRaw, "brand of nobody"),
        id(NodeType::CigarSeriesRaw, "N/A"),
        (
            EdgeType::Experience,
            text(NodeType::CigarStrengthRaw, "Rich"),
            None,
        ),
        (
            EdgeType::Manufacturing,
            text(NodeType::CountryRaw, "United States (Miami)"),
            None,
        ),
    ]));
    assert_eq!(
        edges,
        [
            "Fact-[:id]->CigarBrand: Brand Of Nobody",
            "Fact-[:manufacturing]->Country: United States",
        ]
    );
    assert_eq!(
        report,
        Report {
            left_out: values(&[
                (NodeType::CigarBrandRaw, "Cigar Samplers"),
                (NodeType::CigarSeriesRaw, "N/A"),
                (NodeType::CigarStrengthRaw, "Rich"),
            ]),
            unknown: values(&[
                (NodeType::CigarBrandRaw, "brand of nobody"),
                (NodeType::CigarStrengthRaw, "Rich"),
            ]),
            partly_known: values(&[(NodeType::CountryRaw, "United States (Miami)")]),
            without_edge: BTreeSet::new(),
        }
    );
}

#[test]
fn a_graph_without_any_normalized_edge_gives_no_graph_for_the_vault() {
    let input = graph([(EdgeType::Id, text(NodeType::CigarBrandRaw, "N/A"), None)]);
    let (edges, report) = transform(&input);
    assert_eq!(edges, Vec::<String>::new());
    assert_eq!(report.left_out, values(&[(NodeType::CigarBrandRaw, "N/A")]));
    let transformer = transformer();
    assert_eq!(transformer.normalize(&input).unwrap().graph, None);
    assert_eq!(transformer.extend(&input).unwrap().graph, input);
}

#[test]
fn a_graph_without_raw_nodes_stays_as_it_is() {
    let input = graph([
        (EdgeType::Id, text(NodeType::CigarBrand, "brand  x"), None),
        (EdgeType::TextInfo, text(NodeType::Description, "y"), None),
    ]);
    let transformer = transformer();
    assert_eq!(transformer.normalize(&input).unwrap().graph.unwrap(), input);
    assert_eq!(transformer.extend(&input).unwrap().graph, input);
}

#[test]
fn rejects_an_invalid_graph() {
    let mut input = graph([(EdgeType::Id, text(NodeType::CigarBrandRaw, "x"), None)]);
    input.add_edge(EdgeType::Id, 0, 7);
    let transformer = transformer();
    let error = transformer.extend(&input).unwrap_err();
    assert!(matches!(error, ValidationError::Edge { edge: 1, .. }));
    assert_eq!(transformer.normalize(&input).unwrap_err(), error);
}

/// `write` takes all edges of a `Fact` in one call: the raw and the normalized ones are stored
/// together, and repeating the transformation and the call is valid.
#[test]
fn the_extended_graph_can_be_written() {
    let input = graph([
        (
            EdgeType::Id,
            text(NodeType::CigarBrandRaw, "1502 Cigars"),
            None,
        ),
        (EdgeType::Price, price(NodeType::PriceRaw), None),
    ]);
    let transformer = transformer();
    let client = Client::open(":memory:", "run-1", "e19b6ce").unwrap();
    for _ in 0..2 {
        let extended = transformer.extend(&input).unwrap().graph;
        assert_eq!(extended.edges.len(), 4);
        client.write(&[extended]).unwrap();
    }
}
