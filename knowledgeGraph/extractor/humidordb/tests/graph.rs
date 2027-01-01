//! The conversion of a single cigar of the humidordb.com API to a graph of the data model.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;
use std::fs;

use adapter_repo_graph::{Client, Graph, GraphRepository, Node, Value, validate};
use extractor_humidordb::{
    Cigar, CigarId, CigarKind, Conversion, NoGraph, Stamp, UnreadValue, parse_cigar, to_graph,
};

const CIGAR_4374: &[u8] = include_bytes!("fixtures/cigar-4374.json");
const CIGAR_4935: &[u8] = include_bytes!("fixtures/cigar-4935.json");
const CIGAR_5033: &[u8] = include_bytes!("fixtures/cigar-5033.json");
const CIGAR_45085: &[u8] = include_bytes!("fixtures/cigar-45085.json");
const FIXTURES: [&[u8]; 4] = [CIGAR_4374, CIGAR_4935, CIGAR_5033, CIGAR_45085];

/// The texts that the extractors take for a missing value, and a blank one.
const MISSING: [Option<&str>; 5] = [None, Some(""), Some("  "), Some("N/A"), Some("Unknown")];

fn stamp() -> Stamp {
    Stamp {
        created_at: 1_798_700_000,
    }
}

fn record(bytes: &[u8]) -> Cigar {
    parse_cigar(bytes).unwrap()
}

fn added(number: u64) -> CigarId {
    CigarId {
        kind: CigarKind::Added,
        number,
    }
}

/// The conversion of the cigar. Its graph follows the data model.
fn convert(cigar: &Cigar) -> Conversion {
    let conversion = to_graph(cigar, added(cigar.id), &stamp()).unwrap();
    validate(std::slice::from_ref(&conversion.graph)).unwrap();
    conversion
}

fn refused(cigar: &Cigar) -> NoGraph {
    to_graph(cigar, added(cigar.id), &stamp()).unwrap_err()
}

#[allow(clippy::unnecessary_wraps)] // shortens the records
fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

fn owned(value: Option<&str>) -> Option<String> {
    value.map(str::to_owned)
}

/// A cigar with a brand only, to be changed by the test.
fn cigar() -> Cigar {
    Cigar {
        id: 1,
        brand: text("Tatuaje"),
        ..Cigar::default()
    }
}

/// Every edge as `<edge type> <end node>`, sorted. All edges start at the `Fact`, the first node,
/// and every other node is the end of an edge. The text of a `Description` is left out.
fn edges(graph: &Graph) -> Vec<String> {
    assert_eq!(graph.nodes[0].r#type, "Fact");
    for index in 1..graph.nodes.len() {
        assert!(
            graph.edges.iter().any(|edge| edge.to == index),
            "node {index} is not connected"
        );
    }
    let mut edges: Vec<String> = graph
        .edges
        .iter()
        .map(|edge| {
            assert_eq!(edge.from, 0);
            let node = &graph.nodes[edge.to];
            let mut text = format!("{} {}", edge.r#type, node.r#type);
            if node.r#type != "Description" {
                for (name, value) in &node.properties {
                    write!(text, " {name}={value}").unwrap();
                }
            }
            text
        })
        .collect();
    edges.sort();
    edges
}

fn sorted(edges: &[&str]) -> Vec<String> {
    let mut edges: Vec<String> = edges.iter().map(|&edge| edge.to_owned()).collect();
    edges.sort();
    edges
}

/// The edges to the given type of node.
fn ends(cigar: &Cigar, node_type: &str) -> Vec<String> {
    edges(&convert(cigar).graph)
        .into_iter()
        .filter(|edge| edge.split(' ').nth(1) == Some(node_type))
        .collect()
}

fn description(graph: &Graph) -> String {
    let node = graph
        .nodes
        .iter()
        .find(|node| node.r#type == "Description")
        .unwrap();
    match &node.properties["v"] {
        Value::String(text) => text.clone(),
        value => panic!("not a text: {value:?}"),
    }
}

fn unread(field: &'static str, value: &str) -> UnreadValue {
    UnreadValue {
        field,
        value: value.to_owned(),
    }
}

/// The whole graph of a fixture, and nothing is reported.
fn assert_graph(response: &[u8], expected: &[&str]) {
    let cigar = record(response);
    let Conversion {
        graph,
        unread_values,
    } = convert(&cigar);

    assert_eq!(edges(&graph), sorted(expected));
    assert_eq!(
        graph.nodes[0],
        Node::new("Fact")
            .with(
                "url",
                format!(
                    "https://humidordb.com/api/user-submitted-cigars/{}",
                    cigar.id
                )
            )
            .with("createdAt", 1_798_700_000_i64)
    );
    assert_eq!(description(&graph), cigar.description.unwrap());
    assert_eq!(unread_values, []);
}

#[test]
fn converts_the_cigar_4374_node_by_node() {
    assert_graph(
        CIGAR_4374,
        &[
            "experience CigarStrength v=Full",
            "id CigarBrand v=Cigar Luxury",
            "id CigarSeries v=Super Premium SP2 Full",
            "manufacturing Country v=Nicaragua",
            "shape Length mm=127",
            "shape RingGauge v=50",
            "shape Vitola v=Robusto Connecticut (Cellophane)",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Connecticut",
        ],
    );
}

#[test]
fn converts_the_cigar_45085_node_by_node() {
    assert_graph(
        CIGAR_45085,
        &[
            "experience CigarStrength v=Medium",
            "id CigarBrand v=La Gloria Cubana",
            "id CigarSeries v=Classic Maduro",
            "manufacturing Country v=Dominican Republic",
            "shape Length mm=184.15",
            "shape RingGauge v=54",
            "shape Vitola v=Charlemagne",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Connecticut Broadleaf, United States of America",
            "wrapper Country v=United States of America",
        ],
    );
}

#[test]
fn converts_the_cigar_4935_node_by_node() {
    assert_graph(
        CIGAR_4935,
        &[
            "experience CigarStrength v=Medium-Full",
            "id CigarBrand v=Tatuaje",
            "id CigarSeries v=Tattoo",
            "manufacturing Country v=Nicaragua",
            "shape Length mm=127",
            "shape RingGauge v=50",
            "shape Vitola v=Caballero",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Habano, Ecuador",
            "wrapper Country v=Ecuador",
        ],
    );
}

#[test]
fn converts_the_cigar_5033_node_by_node() {
    assert_graph(
        CIGAR_5033,
        &[
            "id CigarBrand v=Yaxel Ortiz",
            "id CigarSeries v=El Glorioso",
            "manufacturing Country v=Nicaragua",
            "shape Length mm=127",
            "shape RingGauge v=52",
            "shape Vitola v=Robusto",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Habano",
        ],
    );
}

#[test]
fn takes_the_url_of_the_fact_from_the_id() {
    let id = CigarId {
        kind: CigarKind::Community,
        number: 7,
    };

    let graph = to_graph(&cigar(), id, &stamp()).unwrap().graph;

    assert_eq!(
        graph.nodes[0].properties["url"],
        Value::String("https://humidordb.com/api/community-cigars/7".to_owned())
    );
}

#[test]
fn maps_the_vitola_as_a_whole() {
    let cigar = Cigar {
        vitola: text("Robusto Connecticut (Cellophane)"),
        ..cigar()
    };

    assert_eq!(
        edges(&convert(&cigar).graph),
        sorted(&[
            "id CigarBrand v=Tatuaje",
            "shape Vitola v=Robusto Connecticut (Cellophane)",
        ])
    );
}

#[test]
fn keeps_every_text_as_sent() {
    let cigar = Cigar {
        brand: text(" Tatuaje  Cigars "),
        line: text("Tattoo Box-Pressed 5x50"),
        vitola: text(" Nicaraguan  Maduro "),
        wrapper: text(" Habano,  Ecuador "),
        strength: text("medium - FULL"),
        country: text("Nicaragua, Honduras"),
        description: text("Flavored.\nMade in Cuba. "),
        ..cigar()
    };

    let graph = convert(&cigar).graph;

    assert_eq!(
        edges(&graph),
        sorted(&[
            "experience CigarStrength v=medium - FULL",
            "id CigarBrand v= Tatuaje  Cigars ",
            "id CigarSeries v=Tattoo Box-Pressed 5x50",
            "manufacturing Country v=Nicaragua, Honduras",
            "shape Vitola v= Nicaraguan  Maduro ",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v= Habano,  Ecuador ",
            "wrapper Country v=Ecuador",
        ])
    );
    assert_eq!(description(&graph), "Flavored.\nMade in Cuba. ");
}

#[test]
fn takes_the_vitola_from_the_vitola_only() {
    let cigar = record(
        br#"{"cigar": {"id": 1, "brand": "Tatuaje", "shape": "Torpedo", "cigarType": "Tube"}}"#,
    );

    let conversion = convert(&cigar);

    assert_eq!(edges(&conversion.graph), ["id CigarBrand v=Tatuaje"]);
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn takes_the_family_name_if_there_is_no_line() {
    for line in MISSING {
        let cigar = Cigar {
            line: owned(line),
            family_name: text(" Tattoo  Series"),
            ..cigar()
        };

        assert_eq!(
            ends(&cigar, "CigarSeries"),
            ["id CigarSeries v= Tattoo  Series"],
            "{line:?}"
        );
        assert_eq!(convert(&cigar).unread_values, [], "{line:?}");
    }
}

#[test]
fn prefers_the_line_to_the_family_name() {
    let cigar = Cigar {
        line: text("Tattoo"),
        family_name: text("Tattoo Series"),
        ..cigar()
    };

    assert_eq!(ends(&cigar, "CigarSeries"), ["id CigarSeries v=Tattoo"]);
    assert_eq!(convert(&cigar).unread_values, []);
}

#[test]
fn gives_no_series_without_a_line_and_a_family_name() {
    for missing in MISSING {
        let cigar = Cigar {
            line: owned(missing),
            family_name: owned(missing),
            ..cigar()
        };

        assert_eq!(ends(&cigar, "CigarSeries"), [""; 0], "{missing:?}");
        assert_eq!(convert(&cigar).unread_values, [], "{missing:?}");
    }
}

/// The rule of all extractors for a tobacco: countries only, or the whole text as the leaf type
/// next to the countries that it names.
#[test]
fn converts_the_wrapper_by_the_rule_of_the_tobaccos() {
    let wrapper = |wrapper: &str| {
        let cigar = Cigar {
            wrapper: text(wrapper),
            ..cigar()
        };
        let mut edges = edges(&convert(&cigar).graph);
        edges.retain(|edge| edge.starts_with("wrapper "));
        edges
    };

    assert_eq!(wrapper("Ecuador"), ["wrapper Country v=Ecuador"]);
    assert_eq!(
        wrapper("Ecuadorian and Cameroon"),
        ["wrapper Country v=Cameroon", "wrapper Country v=Ecuadorian"]
    );
    assert_eq!(
        wrapper("Ecuadorian Habano"),
        ["wrapper CigarTobaccoLeafType v=Ecuadorian Habano"]
    );
    assert_eq!(wrapper("N/A"), [""; 0]);
}

#[test]
fn keeps_one_node_of_equal_ones_and_one_edge_of_each_type() {
    let cigar = Cigar {
        country: text("Nicaragua"),
        wrapper: text("Nicaragua / Nicaragua"),
        ..cigar()
    };

    let graph = convert(&cigar).graph;

    assert_eq!(graph.nodes.len(), 3); // Fact, CigarBrand, Country
    assert_eq!(
        edges(&graph),
        sorted(&[
            "id CigarBrand v=Tatuaje",
            "manufacturing Country v=Nicaragua",
            "wrapper Country v=Nicaragua",
        ])
    );
}

#[test]
fn stores_no_hidden_cigar() {
    let hidden = Cigar {
        hidden: Some(true),
        ..record(CIGAR_4935)
    };

    assert_eq!(refused(&hidden), NoGraph::Hidden);
    // also a hidden cigar without attributes is counted as hidden
    let bare = Cigar {
        hidden: Some(true),
        ..Cigar::default()
    };
    assert_eq!(refused(&bare), NoGraph::Hidden);
    for shown in [None, Some(false)] {
        let cigar = Cigar {
            hidden: shown,
            ..cigar()
        };
        assert_eq!(convert(&cigar).graph.nodes.len(), 2);
    }
}

#[test]
fn marks_a_discontinued_cigar() {
    let discontinued = |discontinued| {
        let cigar = Cigar {
            discontinued,
            ..cigar()
        };
        ends(&cigar, "Discontinued")
    };

    assert_eq!(discontinued(Some(true)), ["manufacturing Discontinued"]);
    assert_eq!(discontinued(Some(false)), [""; 0]);
    assert_eq!(discontinued(None), [""; 0]);
}

#[test]
fn gives_no_edge_for_a_missing_value() {
    for missing in MISSING {
        let value = || owned(missing);
        let cigar = Cigar {
            line: value(),
            family_name: value(),
            vitola: value(),
            wrapper: value(),
            country: value(),
            strength: value(),
            length_inches: value(),
            ring_gauge: value(),
            description: value(),
            ..cigar()
        };

        let conversion = convert(&cigar);

        assert_eq!(
            edges(&conversion.graph),
            ["id CigarBrand v=Tatuaje"],
            "{missing:?}"
        );
        assert_eq!(conversion.unread_values, [], "{missing:?}");
    }
}

#[test]
fn reads_the_length_in_inches_and_the_ring_gauge() {
    let cigar = Cigar {
        length_inches: text("6"),
        ring_gauge: text(" 48 "),
        ..cigar()
    };

    let graph = convert(&cigar).graph;

    let value = |node_type: &str, name: &str| {
        let mut nodes = graph.nodes.iter();
        nodes
            .find(|node| node.r#type == node_type)
            .map(|node| node.properties[name].clone())
    };
    assert_eq!(value("Length", "mm"), Some(Value::Float(152.4)));
    assert_eq!(value("RingGauge", "v"), Some(Value::Int(48)));
}

#[test]
fn reports_a_length_and_a_ring_gauge_that_cannot_be_read() {
    for (length, ring) in [
        ("5 1/2", "52.5"),
        ("0.00", "0"),
        ("127", "50-52"),
        ("-5.00", "-50"),
        ("1e+300", "18446744073709551615"),
    ] {
        let cigar = Cigar {
            length_inches: text(length),
            ring_gauge: text(ring),
            ..cigar()
        };

        let conversion = convert(&cigar);

        assert_eq!(edges(&conversion.graph), ["id CigarBrand v=Tatuaje"]);
        assert_eq!(
            conversion.unread_values,
            [unread("ringGauge", ring), unread("lengthInches", length)]
        );
    }
}

#[test]
fn gives_no_graph_without_attributes() {
    let bare = Cigar {
        id: 1,
        discontinued: Some(false),
        hidden: Some(false),
        ..Cigar::default()
    };

    assert_eq!(
        refused(&bare),
        NoGraph::NoAttributes {
            unread_values: vec![]
        }
    );

    // what cannot be read is told also then
    let unreadable = Cigar {
        length_inches: text("long"),
        ..bare
    };

    assert_eq!(
        refused(&unreadable),
        NoGraph::NoAttributes {
            unread_values: vec![unread("lengthInches", "long")]
        }
    );
}

fn graphs() -> Vec<Graph> {
    FIXTURES
        .iter()
        .map(|fixture| convert(&record(fixture)).graph)
        .collect()
}

#[test]
fn the_same_input_gives_the_same_graph() {
    assert_eq!(graphs(), graphs());
}

#[test]
fn writes_the_graphs_twice_to_a_database_in_memory() {
    let database = Client::open(":memory:", "run-1", "e19b57c").unwrap();
    let graphs = graphs();
    validate(&graphs).unwrap();

    database.write(&graphs).unwrap();
    database.write(&graphs).unwrap();
}

/// A database in memory cannot be read yet, hence the file of one shows whether a write changed it.
#[test]
fn the_second_write_of_the_graphs_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("humidordb.rl");
    let database = Client::open(path.to_str().unwrap(), "run-1", "e19b57c").unwrap();
    let mut graphs = graphs();

    database.write(&graphs).unwrap();
    let first = fs::read(&path).unwrap();
    database.write(&graphs).unwrap();

    assert_eq!(fs::read(&path).unwrap(), first);

    // a change is seen in the file
    graphs[0].nodes[0] = graphs[0].nodes[0].clone().with("createdAt", 1_i64);
    database.write(&graphs).unwrap();

    assert_ne!(fs::read(&path).unwrap(), first);
}
