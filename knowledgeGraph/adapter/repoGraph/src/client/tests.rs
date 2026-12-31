//! The tests query the database of the client directly: the stored data are not readable through
//! the public API yet.

#![allow(clippy::unwrap_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use relate::PlanNode;

use super::*;
use crate::error::ValidationError;
use crate::fixtures::{URL, graph, node, variants};
use crate::graph::{Edge, Node};
use crate::model::EDGES;
use crate::validate::validate;

const RUN: &str = "run-1";
const GIT_SHA: &str = "e19b6ce";
const NOW: Duration = Duration::from_millis(1_767_139_200_123);
const IMAGE_URL: &str = "https://example.com/1";

fn open(path: &str, run_id: &str) -> Client {
    Client::open_with_clock(path, run_id, GIT_SHA, Box::new(|| UNIX_EPOCH + NOW)).unwrap()
}

fn client() -> Client {
    open(IN_MEMORY, RUN)
}

/// Continues with the same database in another run.
fn next_run(mut client: Client, run_id: &str) -> Client {
    client.run_id = run_id.to_owned();
    client
}

fn rows(client: &Client, query: &str) -> Vec<Vec<DbValue>> {
    let mut store = client.store.lock().unwrap_or_else(PoisonError::into_inner);
    store.connection.query(query).unwrap().rows
}

/// The rows of texts.
fn texts(client: &Client, query: &str) -> Vec<Vec<String>> {
    rows(client, query)
        .iter()
        .map(|row| row.iter().map(|v| v.as_string().unwrap().into()).collect())
        .collect()
}

fn count(client: &Client, pattern: &str) -> i64 {
    let rows = rows(client, &format!("MATCH {pattern} RETURN count(*)"));
    let DbValue::Int(count) = rows[0][0] else {
        unreachable!("not a count: {rows:?}")
    };
    count
}

/// Everything that is stored.
fn dump(client: &Client) -> Vec<String> {
    let nodes = "MATCH (n) RETURN labels(n), properties(n)";
    let edges = "MATCH (a)-[r]->(b) RETURN labels(a), a.idf, type(r), properties(r), \
                 labels(b), b.idf";
    let mut dump: Vec<_> = [nodes, edges]
        .iter()
        .flat_map(|query| rows(client, query))
        .map(|row| format!("{row:?}"))
        .collect();
    dump.sort();
    dump
}

/// The data without what differs between two clients: the commits and the identifiers.
fn data(client: &Client) -> Vec<String> {
    let nodes = "MATCH (n) WHERE NOT n:Commit RETURN labels(n), properties(n)";
    let edges = "MATCH (a)-[r]->(b) WHERE NOT a:Commit RETURN a.idf, type(r), b.idf";
    let mut data: Vec<_> = [nodes, edges]
        .iter()
        .flat_map(|query| rows(client, query))
        .map(|row| format!("{row:?}"))
        .collect();
    data.sort();
    data
}

/// The first column of the rows.
fn column(client: &Client, query: &str) -> Vec<DbValue> {
    let rows = rows(client, query).into_iter();
    rows.map(|mut row| row.remove(0)).collect()
}

fn stored(client: &Client, node_type: NodeType) -> Vec<DbValue> {
    column(
        client,
        &format!("MATCH (n:{node_type}) RETURN properties(n) ORDER BY n.idf"),
    )
}

fn stored_commits(client: &Client) -> Vec<DbValue> {
    column(
        client,
        "MATCH (c:Commit) RETURN properties(c) ORDER BY c.idf",
    )
}

/// The properties of the node as they have to be stored.
fn expected(node: &Node, idf: &str) -> DbValue {
    let properties = node.properties.iter();
    map(properties
        .map(|(name, value)| (name.as_str(), db_value(value)))
        .chain([(IDF, text(idf))]))
}

fn fact(url: &str) -> Node {
    node(NodeType::Fact).0.with("url", url)
}

/// `Fact` connected to the nodes.
fn fact_with(url: &str, ends: impl IntoIterator<Item = (EdgeType, Node)>) -> Graph {
    let mut graph = Graph::default();
    let fact = graph.add_node(fact(url));
    for (edge_type, node) in ends {
        let end = graph.add_node(node);
        graph.add_edge(edge_type, fact, end);
    }
    graph
}

fn name(v: &str) -> (EdgeType, Node) {
    (EdgeType::Id, Node::new(NodeType::CigarName).with("v", v))
}

fn price(v: f64, last_checked_at: i64) -> (EdgeType, Node) {
    let (price, _) = node(NodeType::Price);
    let price = price.with("v", v).with("lastCheckedAt", last_checked_at);
    (EdgeType::Price, price)
}

/// The amounts of the stored prices with the time of their last check.
fn stored_prices(client: &Client) -> Vec<Vec<DbValue>> {
    rows(
        client,
        "MATCH (:Fact)-[:price]->(n:Price) RETURN n.v, n.lastCheckedAt ORDER BY n.v",
    )
}

fn price_row(v: f64, last_checked_at: i64) -> Vec<DbValue> {
    vec![DbValue::Float(v), DbValue::Int(last_checked_at)]
}

fn image(info: Option<&str>) -> Node {
    let node = Node::new(NodeType::Image).with("url", IMAGE_URL);
    match info {
        Some(info) => node.with("info", info),
        None => node,
    }
}

/// A graph for every edge of the data model. They share the nodes.
fn full_input() -> Vec<Graph> {
    EDGES
        .iter()
        .flat_map(|&(from, edge_type, ends)| {
            ends.iter().map(move |&to| graph(from, edge_type, to).0)
        })
        .collect()
}

/// The same graph with its nodes and edges in the reverse order.
fn reversed(graph: &Graph) -> Graph {
    let last = graph.nodes.len() - 1;
    let edges = graph.edges.iter().rev();
    Graph {
        nodes: graph.nodes.iter().rev().cloned().collect(),
        edges: edges
            .map(|e| Edge::new(e.r#type.clone(), last - e.from, last - e.to))
            .collect(),
    }
}

/// All nodes and edges in a single graph. The nodes are repeated.
fn joined(graphs: &[Graph]) -> Graph {
    let mut joined = Graph::default();
    for graph in graphs {
        let first = joined.nodes.len();
        joined.nodes.extend(graph.nodes.iter().cloned());
        for edge in &graph.edges {
            joined.add_edge(edge.r#type.clone(), first + edge.from, first + edge.to);
        }
    }
    joined
}

#[test]
fn requires_the_arguments() {
    for (path, run_id, git_sha, argument) in [
        ("", RUN, GIT_SHA, "path"),
        (" ", RUN, GIT_SHA, "path"),
        (IN_MEMORY, "", GIT_SHA, "runID"),
        (IN_MEMORY, " \t", GIT_SHA, "runID"),
        (IN_MEMORY, RUN, "", "gitSha"),
        (IN_MEMORY, RUN, " \t", "gitSha"),
    ] {
        assert_eq!(
            Client::open(path, run_id, git_sha).unwrap_err(),
            OpenError::MissingArgument { argument }
        );
    }
}

#[test]
fn rejects_inaccessible_path() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "text").unwrap();

    let below_a_file = file.join("db.rl");
    let error = Client::open(below_a_file.to_str().unwrap(), RUN, GIT_SHA).unwrap_err();
    assert!(matches!(error, OpenError::Storage { .. }), "{error:?}");

    let not_a_database = dir.path().join("text.rl");
    std::fs::copy(&file, &not_a_database).unwrap();
    let error = Client::open(not_a_database.to_str().unwrap(), RUN, GIT_SHA).unwrap_err();
    assert!(matches!(error, OpenError::Storage { .. }), "{error:?}");
    assert_eq!(std::fs::read_to_string(&not_a_database).unwrap(), "text");

    let directory = dir.path().join("db");
    let path = directory.to_str().unwrap().to_owned();
    assert_eq!(
        Client::open(&path, RUN, GIT_SHA).unwrap_err(),
        OpenError::NotRlFile { path }
    );
    assert!(!directory.exists());
}

#[test]
fn creates_the_database_and_preserves_the_existing_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.rl");
    let path = path.to_str().unwrap();

    let first = open(path, RUN);
    assert!(Path::new(path).is_file());
    first.write(&full_input()).unwrap();
    let before = dump(&first);

    assert_eq!(
        Client::open(path, RUN, GIT_SHA).unwrap_err(),
        OpenError::Locked { path: path.into() }
    );
    drop(first);

    let second = open(path, "run-2");
    assert_eq!(dump(&second), before);
    second.write(&full_input()).unwrap();
    assert_eq!(dump(&second), before);
    second
        .write(&[fact_with("https://x.com/2", [name("No. 2")])])
        .unwrap();
    assert_eq!(count(&second, "(:Fact)"), 2);
}

#[test]
fn values_and_previous_states_survive_reopening() {
    let texts = [
        "",
        " ",
        "null",
        "1",
        "1.0",
        "\0\n\"\\",
        "e\u{301}",
        "\u{1f6ac}",
    ];
    let floats = [50.0, 0.1 + 0.2, 1e300, 5e-324, -1.5];
    let ints = [50, i64::MIN, i64::MAX];
    let length = |v| (EdgeType::Shape, Node::new(NodeType::Length).with("mm", v));
    let gauge = |v| (EdgeType::Shape, Node::new(NodeType::RingGauge).with("v", v));
    let input = |info: Option<&str>, text: &str| {
        let ends = texts.map(name).into_iter();
        let text = Node::new(NodeType::Description).with("v", text);
        let changed = [(EdgeType::Media, image(info)), (EdgeType::TextInfo, text)];
        let numbers = floats.map(length).into_iter().chain(ints.map(gauge));
        [fact_with(URL, ends.chain(numbers).chain(changed))]
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.rl");
    let path = path.to_str().unwrap();

    let client = open(path, RUN);
    client.write(&input(None, "first")).unwrap();
    client.write(&input(Some("front"), "second")).unwrap();
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 2);
    let before = dump(&client);
    drop(client);

    // The codec is chosen once, when the database is created: JSON takes several times more space.
    let file = std::fs::read(path).unwrap();
    assert!(
        file.windows(4).any(|v| v == b"PAR1"),
        "not stored as Parquet"
    );

    let client = open(path, "run-2");
    assert_eq!(dump(&client), before);
    client.write(&input(Some("front"), "second")).unwrap();
    assert_eq!(dump(&client), before);
}

#[test]
fn writes_every_edge_with_its_nodes() {
    for &(from, edge_type, ends) in EDGES {
        for &to in ends {
            let (graph, idfs) = graph(from, edge_type, to);
            let client = client();
            client.write(std::slice::from_ref(&graph)).unwrap();

            for (node, idf) in graph.nodes.iter().zip(&idfs) {
                let node_type = node.r#type.parse().unwrap();
                assert_eq!(stored(&client, node_type), [expected(node, idf)]);
            }
            assert_eq!(
                count(&client, "()-[r]->() WHERE type(r) <> 'nodeCreated'"),
                i64::try_from(graph.edges.len()).unwrap()
            );
            assert_eq!(
                count(&client, &format!("(:{from})-[:{edge_type}]->(:{to})")),
                1
            );
            // The `Commit` is the only other node.
            assert_eq!(
                count(&client, "(n)"),
                i64::try_from(graph.nodes.len() + 1).unwrap()
            );
        }
    }
}

#[test]
fn writes_media_without_info() {
    for node_type in [NodeType::Image, NodeType::Video] {
        let node = Node::new(node_type).with("url", IMAGE_URL);
        let client = client();
        client
            .write(&[fact_with(URL, [(EdgeType::Media, node.clone())])])
            .unwrap();
        assert_eq!(
            stored(&client, node_type),
            [expected(&node, &format!("{node_type}{IMAGE_URL}"))]
        );
    }
}

#[test]
fn invalid_input_leaves_the_graph_intact() {
    let valid = || fact_with(URL, [name("No. 2")]);
    let with_node = |node| {
        let mut graph = valid();
        graph.add_node(node);
        graph
    };
    let with_edge = |edge| {
        let mut graph = with_node(Node::new(NodeType::Vitola).with("v", "robusto"));
        graph.edges.push(edge);
        graph
    };
    let review = |v| (EdgeType::TextInfo, Node::new(NodeType::Review).with("v", v));
    let invalid = [
        Graph {
            nodes: vec![],
            ..valid()
        },
        Graph {
            edges: vec![],
            ..valid()
        },
        with_node(Node::new("Cigar")),
        with_node(Node::new(COMMIT)),
        with_node(Node::new(NodeType::Vitola)),
        with_node(Node::new(NodeType::Vitola).with("v", 1)),
        with_node(Node::new(NodeType::Vitola).with("v", "x").with("w", "x")),
        with_node(Node::new(NodeType::Vitola).with("v", "x").with(IDF, "x")),
        with_node(Node::new(NodeType::Review).with("v", "not connected")),
        with_edge(Edge::new("form", 0, 2)),
        with_edge(Edge::new("nodeCreated", 0, 2)),
        with_edge(Edge::new("had_shape", 0, 2)),
        with_edge(Edge::new(EdgeType::Shape, 3, 2)),
        with_edge(Edge::new(EdgeType::Shape, 0, 3)),
        with_edge(Edge::new(EdgeType::Shape, 2, 0)),
        fact_with(URL, [review("a"), review("b")]),
        with_node(node(NodeType::Price).0),
        with_node(fact(URL).with("createdAt", 1)),
        fact_with(URL, [price(1.0, 1), price(1.0, 2)]),
        fact_with(
            URL,
            [image(Some("front")), image(None)].map(|v| (EdgeType::Media, v)),
        ),
    ];

    let client = client();
    client
        .write(&[fact_with("https://x.com/1", [name("No. 1")])])
        .unwrap();
    let before = dump(&client);
    for graph in invalid {
        let input = [valid(), graph];
        let expected: ValidationError = validate(&input).unwrap_err();
        assert_eq!(client.write(&input), Err(WriteError::Invalid(expected)));
        assert_eq!(dump(&client), before);
    }
}

#[test]
fn conflicting_nodes_across_graphs_are_not_stored() {
    let client = client();
    for &(from, edge_type, ends) in EDGES {
        for &to in ends {
            let (first, _) = graph(from, edge_type, to);
            for (index, node) in first.nodes.iter().enumerate() {
                for (property, variant) in variants(node.r#type.parse().unwrap()) {
                    let mut second = first.clone();
                    second.nodes[index] = variant;
                    let input = [first.clone(), second];
                    let error = client.write(&input).unwrap_err();
                    assert_eq!(error, validate(&input).unwrap_err().into(), "{property}");
                    assert_eq!(dump(&client), Vec::<String>::new());
                }
            }
        }
    }
}

#[test]
fn equal_nodes_of_one_call_are_merged() {
    let client = client();
    let mut graph = fact_with(URL, [name("No. 1"), name("No. 1"), price(1.0, 1)]);
    // The price is connected to both copies of its fact.
    let copy = graph.add_node(fact(URL));
    graph.add_edge(EdgeType::Price, copy, 3);
    client
        .write(&[graph.clone(), graph, fact_with(URL, [name("No. 2")])])
        .unwrap();
    assert_eq!(
        stored(&client, NodeType::Fact),
        [expected(&fact(URL), &format!("Fact{URL}"))]
    );
    assert_eq!(count(&client, "(:Fact)-[:id]->(:CigarName)"), 2);
    assert_eq!(count(&client, "(:Fact)-[:price]->(:Price)"), 1);
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);
}

/// The type is a part of the identity, also if it is a prefix of another type.
#[test]
fn same_idf_of_different_types_is_not_merged() {
    let flavor = Node::new(NodeType::Flavor).with("v", "ed");
    let ends = [
        (EdgeType::Experience, flavor.clone()),
        (EdgeType::Manufacturing, Node::new(NodeType::Flavored)),
    ];
    let client = client();
    client.write(&[fact_with(URL, ends)]).unwrap();
    assert_eq!(
        stored(&client, NodeType::Flavor),
        [expected(&flavor, "Flavored")]
    );
    assert_eq!(
        stored(&client, NodeType::Flavored),
        [map([(IDF, text("Flavored"))])]
    );
}

/// Every property that does not identify the node, of every type, is set to the one of the input.
#[test]
fn stored_node_gets_the_properties_of_the_input() {
    let mut covered = BTreeSet::new();
    for &(from, edge_type, ends) in EDGES {
        for &to in ends {
            let (first, idfs) = graph(from, edge_type, to);
            for (index, node) in first.nodes.iter().enumerate() {
                let node_type: NodeType = node.r#type.parse().unwrap();
                for (property, variant) in variants(node_type) {
                    if covered.contains(&(node_type, property, variant.properties.len())) {
                        continue;
                    }
                    let mut second = first.clone();
                    second.nodes[index] = variant.clone();
                    let mut client = client();
                    client.write(std::slice::from_ref(&first)).unwrap();
                    let nodes = count(&client, "(n)");
                    // Two updates in one run, both are recorded.
                    client = next_run(client, "run-2");
                    for (input, stored_node) in [(&second, &variant), (&first, node)] {
                        client.write(std::slice::from_ref(input)).unwrap();
                        client.write(std::slice::from_ref(input)).unwrap();
                        assert_eq!(
                            stored(&client, node_type),
                            [expected(stored_node, &idfs[index])],
                            "{node_type}.{property}"
                        );
                    }

                    let updates = rows(
                        &client,
                        "MATCH (c:Commit)-[r:nodeUpdated]->(n)
                         RETURN c.idf, n.idf, r.identifier, properties(r) ORDER BY r.identifier",
                    );
                    assert_eq!(updates.len(), 2, "{updates:?}");
                    for (row, previous) in updates.iter().zip([node, &variant]) {
                        let identifier = row[2].as_string().unwrap();
                        assert_eq!(row[..2], [text("run-2"), text(&idfs[index])]);
                        let previous = previous.clone().with("identifier", identifier);
                        assert_eq!(row[3], expected(&previous, &idfs[index]));
                    }
                    // Only the second `Commit` is new.
                    assert_eq!(count(&client, "(n)"), nodes + 1);
                    covered.insert((node_type, property, variant.properties.len()));
                }
            }
        }
    }
    // With the number of the properties: `info` is optional.
    let expected = [
        (NodeType::Fact, "createdAt", 2),
        (NodeType::Image, "info", 1),
        (NodeType::Image, "info", 2),
        (NodeType::Price, "lastCheckedAt", 5),
        (NodeType::Video, "info", 1),
        (NodeType::Video, "info", 2),
        (NodeType::Description, "v", 1),
        (NodeType::Review, "v", 1),
    ];
    assert_eq!(covered, BTreeSet::from(expected));
}

#[test]
fn unchanged_price_updates_the_time_of_its_check() {
    let client = client();
    client.write(&[fact_with(URL, [price(9.5, 1)])]).unwrap();
    let client = next_run(client, "run-2");
    client.write(&[fact_with(URL, [price(9.5, 2)])]).unwrap();

    assert_eq!(stored_prices(&client), [price_row(9.5, 2)]);
    assert_eq!(
        rows(
            &client,
            "MATCH (c:Commit)-[r:nodeUpdated]->(:Price) RETURN c.idf, r.v, r.lastCheckedAt"
        ),
        [vec![text("run-2"), DbValue::Float(9.5), DbValue::Int(1)]]
    );
}

#[test]
fn changed_price_is_a_new_node() {
    let client = client();
    client.write(&[fact_with(URL, [price(9.5, 1)])]).unwrap();
    client.write(&[fact_with(URL, [price(10.5, 2)])]).unwrap();
    assert_eq!(
        stored_prices(&client),
        [price_row(9.5, 1), price_row(10.5, 2)]
    );
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);

    // The price returns to the first value: its node is the current one again.
    client.write(&[fact_with(URL, [price(9.5, 3)])]).unwrap();
    assert_eq!(
        stored_prices(&client),
        [price_row(9.5, 3), price_row(10.5, 2)]
    );
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 1);
}

#[test]
fn equal_prices_of_different_facts_are_different_nodes() {
    let input =
        |time| ["https://x.com/1", "https://x.com/2"].map(|url| fact_with(url, [price(9.5, time)]));
    let client = client();
    client.write(&input(1)).unwrap();
    client.write(&input(2)[..1]).unwrap();
    assert_eq!(
        texts(&client, "MATCH (n:Price) RETURN n.idf ORDER BY n.idf"),
        [1, 2].map(|i| [format!("Pricehttps://x.com/{i}Shop9.5EUR20")])
    );
    assert_eq!(count(&client, "(:Price {lastCheckedAt: 1})"), 1);
    assert_eq!(count(&client, "(:Price {lastCheckedAt: 2})"), 1);
}

#[test]
fn every_node_updated_in_one_call_keeps_its_own_previous_state() {
    let input = |version: &str, others: &[&str]| {
        let text = |v: &str| Node::new(NodeType::Description).with("v", v);
        let graph = |id: &str, v: &str| {
            let url = format!("https://x.com/{id}");
            fact_with(&url, [(EdgeType::TextInfo, text(v))])
        };
        let changed = ["a", "b", "c"].map(|id| graph(id, &format!("{id} {version}")));
        let others = others.iter().map(|id| graph(id, "same"));
        changed.into_iter().chain(others).collect::<Vec<_>>()
    };
    let client = client();
    client.write(&input("old", &["d", "e"])).unwrap();
    // One node does not change, one is not written, and one is new.
    client.write(&input("new", &["d", "f"])).unwrap();
    assert_eq!(
        texts(
            &client,
            "MATCH (:Commit)-[r:nodeUpdated]->(n) RETURN r.idf, r.v, n.v ORDER BY n.idf"
        ),
        ["a", "b", "c"].map(|v| [
            format!("Descriptionhttps://x.com/{v}"),
            format!("{v} old"),
            format!("{v} new"),
        ])
    );
    assert_eq!(count(&client, "(:Description {v: 'same'})"), 3);
}

#[test]
fn missing_property_is_removed() {
    let input = |info| [fact_with(URL, [(EdgeType::Media, image(info))])];
    let idf = format!("Image{IMAGE_URL}");
    let client = client();

    client.write(&input(Some("front"))).unwrap();
    client.write(&input(None)).unwrap();
    assert_eq!(
        stored(&client, NodeType::Image),
        [expected(&image(None), &idf)]
    );
    let previous = "()-[r:nodeUpdated {info: 'front'}]->(:Image) WHERE r.url IS NOT NULL";
    assert_eq!(count(&client, previous), 1);

    let before = dump(&client);
    client.write(&input(None)).unwrap();
    assert_eq!(dump(&client), before);

    // It is added again: the previous properties have no `info`.
    client.write(&input(Some("back"))).unwrap();
    assert_eq!(
        stored(&client, NodeType::Image),
        [expected(&image(Some("back")), &idf)]
    );
    let previous = "()-[r:nodeUpdated]->(:Image) WHERE r.info IS NULL AND r.url IS NOT NULL";
    assert_eq!(count(&client, previous), 1);
}

#[test]
fn created_nodes_are_linked_to_the_commit() {
    let ends =
        "MATCH (c:Commit)-[r]->(n) RETURN c.idf, type(r), n.idf ORDER BY c.idf, type(r), n.idf";
    let link = |run: &str, edge: &str, idf: &str| [run, edge, idf].map(str::to_owned).to_vec();
    let fact = format!("Fact{URL}");

    let client = client();
    client
        .write(&[fact_with(URL, [name("1"), name("2")])])
        .unwrap();
    let first = [
        link(RUN, "nodeCreated", "CigarName1"),
        link(RUN, "nodeCreated", "CigarName2"),
        link(RUN, "nodeCreated", &fact),
    ];
    assert_eq!(texts(&client, ends), first);
    assert_eq!(
        stored_commits(&client),
        [map([
            (IDF, text(RUN)),
            ("createdAt", DbValue::Int(1_767_139_200)),
            ("gitSha", text(GIT_SHA)),
        ])]
    );

    // The next run adds a node and an edge, and its own commit.
    let client = next_run(client, "run-2");
    client
        .write(&[fact_with(URL, [name("1"), name("3")])])
        .unwrap();
    let second = [link("run-2", "nodeCreated", "CigarName3")];
    assert_eq!(texts(&client, ends), [&first[..], &second[..]].concat());
    assert_eq!(stored_commits(&client).len(), 2);
}

/// `idf` of the `Commit` is the ID of its run.
#[test]
fn every_run_records_its_changes_against_a_commit_with_its_version() {
    let versions = [("run-1", "e19b6ce"), ("run-2", "450f8b3")];
    let mut client = client();
    for ((run_id, git_sha), time) in versions.into_iter().zip([1, 2]) {
        client = next_run(client, run_id);
        git_sha.clone_into(&mut client.git_sha);
        let ends = [name("No. 2"), name(run_id), price(9.5, time)];
        client.write(&[fact_with(URL, ends)]).unwrap();
        // another call of the run
        client
            .write(&[fact_with(URL, [name("No. 2"), name("No. 3")])])
            .unwrap();
    }

    assert_eq!(
        stored_commits(&client),
        versions.map(|(run_id, git_sha)| map([
            (IDF, text(run_id)),
            ("createdAt", DbValue::Int(1_767_139_200)),
            ("gitSha", text(git_sha)),
        ]))
    );
    let price = format!("Price{URL}Shop9.5EUR20");
    let fact = format!("Fact{URL}");
    assert_eq!(
        texts(
            &client,
            "MATCH (c:Commit)-[r]->(n)
             RETURN c.gitSha, type(r), n.idf ORDER BY c.idf, type(r), n.idf"
        ),
        [
            ["e19b6ce", "nodeCreated", "CigarNameNo. 2"],
            ["e19b6ce", "nodeCreated", "CigarNameNo. 3"],
            ["e19b6ce", "nodeCreated", "CigarNamerun-1"],
            ["e19b6ce", "nodeCreated", &fact],
            ["e19b6ce", "nodeCreated", &price],
            ["450f8b3", "nodeCreated", "CigarNamerun-2"],
            ["450f8b3", "nodeUpdated", &price],
        ]
    );
}

/// Only the times differ between the runs.
#[test]
fn a_run_on_unchanged_data_creates_no_node_except_the_commit() {
    let input = |time: i64| {
        let mut graph = fact_with(URL, [name("No. 2"), price(9.5, time)]);
        graph.nodes[0] = fact(URL).with("createdAt", time);
        [graph]
    };
    let client = client();
    client.write(&input(1)).unwrap();
    let edges = "(a)-[]->() WHERE NOT a:Commit";
    let (nodes, edges_before) = (count(&client, "(n)"), count(&client, edges));

    let client = next_run(client, "run-2");
    client.write(&input(2)).unwrap();

    assert_eq!(count(&client, "(n)"), nodes + 1);
    assert_eq!(count(&client, edges), edges_before);
    assert_eq!(count(&client, "(:Commit {idf: 'run-2'})"), 1);
    assert_eq!(
        count(&client, "(:Commit {idf: 'run-2'})-[:nodeCreated]->()"),
        0
    );
    let [idf, price] = [format!("Fact{URL}"), format!("Price{URL}Shop9.5EUR20")];
    assert_eq!(
        rows(
            &client,
            "MATCH (:Commit {idf: 'run-2'})-[r:nodeUpdated]->(n)
             RETURN n.idf, r.createdAt, r.lastCheckedAt ORDER BY n.idf"
        ),
        [
            vec![text(&idf), DbValue::Int(1), DbValue::Null],
            vec![text(&price), DbValue::Null, DbValue::Int(1)],
        ]
    );
    let stored_fact = fact(URL).with("createdAt", 2);
    assert_eq!(
        stored(&client, NodeType::Fact),
        [expected(&stored_fact, &idf)]
    );
}

#[test]
fn new_edges_between_stored_nodes_create_the_commit_only() {
    const OTHER_URL: &str = "https://x.com/2";
    let client = client();
    client
        .write(&[
            fact_with(URL, [name("1")]),
            fact_with(OTHER_URL, [name("2")]),
        ])
        .unwrap();
    let nodes = count(&client, "(n)");

    let client = next_run(client, "run-2");
    client.write(&[fact_with(URL, [name("2")])]).unwrap();
    assert_eq!(
        texts(
            &client,
            "MATCH (a:Fact)-[r:id]->(b:CigarName) RETURN a.idf, b.idf ORDER BY a.idf, b.idf"
        ),
        [(URL, "1"), (URL, "2"), (OTHER_URL, "2")]
            .map(|(url, v)| [format!("Fact{url}"), format!("CigarName{v}")])
    );
    // The run is visible, and nothing is recorded against it.
    assert_eq!(count(&client, "(n)"), nodes + 1);
    assert_eq!(count(&client, "(:Commit {idf: 'run-2'})"), 1);
    assert_eq!(count(&client, "(:Commit {idf: 'run-2'})-[]->()"), 0);
}

#[test]
fn created_edges_are_not_recorded() {
    let client = client();
    client.write(&full_input()).unwrap();
    assert_eq!(count(&client, "()-[:edgeCreated]->()"), 0);
}

#[test]
fn calls_of_one_run_share_the_commit() {
    let client = client();
    client.write(&[fact_with(URL, [name("1")])]).unwrap();
    client.write(&[fact_with(URL, [name("2")])]).unwrap();
    assert_eq!(stored_commits(&client).len(), 1);
    assert_eq!(count(&client, "(:Commit)-[:nodeCreated]->()"), 3);
}

#[test]
fn every_edge_has_an_ordered_uuid_v7() {
    let client = client();
    client.write(&full_input()).unwrap();
    let identifiers: Vec<_> = texts(&client, "MATCH ()-[r]->() RETURN r.identifier")
        .concat()
        .iter()
        .map(|v| Uuid::parse_str(v).unwrap())
        .collect();
    let edges = usize::try_from(count(&client, "()-[]->()")).unwrap();
    assert_eq!(identifiers.iter().collect::<BTreeSet<_>>().len(), edges);
    for identifier in identifiers {
        assert_eq!(identifier.get_version_num(), 7);
        let (seconds, nanos) = identifier.get_timestamp().unwrap().to_unix();
        assert_eq!(Duration::new(seconds, nanos), NOW);
    }
}

#[test]
fn repeated_write_changes_nothing() {
    let mut client = client();
    client.write(&full_input()).unwrap();
    let before = dump(&client);
    for run_id in [RUN, "run-2"] {
        client = next_run(client, run_id);
        client.write(&full_input()).unwrap();
        assert_eq!(dump(&client), before);
    }
}

#[test]
fn order_and_split_of_the_input_do_not_matter() {
    let input = full_input();
    let backwards: Vec<_> = input.iter().rev().map(reversed).collect();
    let joined = [joined(&input)];

    let mut first = client();
    first.write(&input).unwrap();
    let before = dump(&first);
    for run_id in [RUN, "run-2"] {
        first = next_run(first, run_id);
        first.write(&backwards).unwrap();
        first.write(&joined).unwrap();
        for graph in &backwards {
            first.write(std::slice::from_ref(graph)).unwrap();
        }
        assert_eq!(dump(&first), before);
    }

    // They create the same data as well.
    for calls in [
        vec![&backwards[..]],
        vec![&joined[..]],
        backwards.chunks(1).collect(),
    ] {
        let other = client();
        for graphs in calls {
            other.write(graphs).unwrap();
        }
        assert_eq!(data(&other), data(&first));
        let created = "(:Commit)-[:nodeCreated]->()";
        assert_eq!(count(&other, created), count(&first, created));
    }
}

#[test]
fn repeated_queries_change_nothing() {
    let client = client();
    client
        .write(&[fact_with(
            URL,
            [name("1"), (EdgeType::Media, image(Some("front")))],
        )])
        .unwrap();
    let before = dump(&client);

    // The queries do not rely on the client to skip the stored nodes: `CREATE_NODES` keeps their
    // values, and `UPDATE_NODES` skips the equal ones.
    let mut graph = fact_with(URL, [name("1"), (EdgeType::Media, image(Some("back")))]);
    graph.nodes[0] = fact(URL).with("createdAt", 1);
    let input = [graph];
    let graphs = check(&input).unwrap();
    let input = Input::new(&graphs);
    let mut store = client.store.lock().unwrap();
    // the `Commit` keeps the version that created it
    store.merge_commit(RUN, "other").unwrap();
    for (&label, nodes) in &input.nodes {
        let nodes: Vec<_> = nodes.values().copied().collect();
        store.create_nodes(RUN, label, &nodes).unwrap();
    }
    let same = [fact_with(
        URL,
        [name("1"), (EdgeType::Media, image(Some("front")))],
    )];
    for node in &check(&same).unwrap()[0].nodes {
        store.update_nodes(RUN, node.node_type, &[node]).unwrap();
    }
    let edges: BTreeMap<_, Vec<_>> = input
        .edges
        .iter()
        .map(|(&kind, edges)| (kind, edges.iter().copied().collect()))
        .collect();
    for (&kind, edges) in &edges {
        store.create_edges(kind, edges).unwrap();
    }
    drop(store);
    assert_eq!(dump(&client), before);
}

#[test]
fn empty_input_writes_nothing() {
    let client = client();
    client.write(&[]).unwrap();
    assert_eq!(dump(&client), Vec::<String>::new());
}

/// The graphs stored before a failure, and the ones that fail: they create nodes, update one, and
/// connect the new and the stored ones.
fn failing_input() -> (Vec<Graph>, Vec<Graph>) {
    let image = |id: u8, info: &str| {
        let url = format!("https://example.com/{id}");
        let node = Node::new(NodeType::Image).with("url", url);
        (EdgeType::Media, node.with("info", info))
    };
    let gauge = (
        EdgeType::Shape,
        Node::new(NodeType::RingGauge).with("v", 52),
    );
    (
        vec![fact_with(
            URL,
            [price(1.0, 1), image(1, "a"), image(2, "b")],
        )],
        vec![
            fact_with("https://x.com/2", [name("No. 3")]),
            fact_with(URL, [price(2.0, 1), image(2, "a"), gauge]),
        ],
    )
}

#[test]
fn failure_of_any_operation_leaves_the_graph_intact() {
    let (stored, input) = failing_input();
    let client = client();
    client.write(&stored).unwrap();
    let client = next_run(client, "run-2");
    let before = dump(&client);

    // Every constraint is violated by another operation of the same transaction.
    for (constraint, expected) in [
        (
            "(n:Commit) REQUIRE n.createdAt IS UNIQUE",
            "write the commit",
        ),
        ("(n:Price) REQUIRE n.shopName IS UNIQUE", "write the nodes"),
        ("(n:Image) REQUIRE n.info IS UNIQUE", "update the nodes"),
        (
            "()-[r:shape]-() REQUIRE r.identifier IS :: INTEGER",
            "write the edges",
        ),
        (
            "()-[r:shape]-() REQUIRE r.missing IS NOT NULL",
            "commit the transaction",
        ),
    ] {
        rows(&client, &format!("CREATE CONSTRAINT test FOR {constraint}"));
        let error = client.write(&input).unwrap_err();
        let WriteError::Storage { operation, reason } = &error else {
            unreachable!("wrong error: {error:?}")
        };
        assert_eq!(*operation, expected, "{reason}");
        assert!(!reason.is_empty() && !reason.contains("MERGE"), "{reason}");
        assert_eq!(dump(&client), before, "{operation}");
        rows(&client, "DROP CONSTRAINT test");
    }

    // The client is usable after the failures.
    client.write(&input).unwrap();
    assert_eq!(count(&client, "(:Price)"), 2);
    assert_eq!(count(&client, "()-[:nodeUpdated]->(:Image)"), 1);
}

/// The panic leaves the transaction open and the lock poisoned.
#[test]
fn panic_at_any_point_leaves_the_graph_intact() {
    let (stored, input) = failing_input();
    let left = Arc::new(AtomicUsize::new(usize::MAX));
    let calls = Arc::clone(&left);
    let clock = move || {
        let left = calls.fetch_sub(1, Ordering::Relaxed);
        assert!(left > 0, "the clock fails");
        UNIX_EPOCH + NOW
    };
    let client = Client::open_with_clock(IN_MEMORY, RUN, GIT_SHA, Box::new(clock)).unwrap();
    client.write(&stored).unwrap();
    let client = next_run(client, "run-2");
    let before = dump(&client);

    // The time is read for the `Commit`, 4 created nodes, 1 updated node and 3 created edges.
    for calls in 0..9 {
        left.store(calls, Ordering::Relaxed);
        let result = catch_unwind(AssertUnwindSafe(|| client.write(&input)));
        assert!(result.is_err(), "{calls}: {result:?}");
        assert!(client.store.is_poisoned());

        left.store(usize::MAX, Ordering::Relaxed);
        client.write(&stored).unwrap();
        assert_eq!(dump(&client), before, "{calls}");
    }
    left.store(9, Ordering::Relaxed);
    client.write(&input).unwrap();
    assert_eq!(count(&client, "(:Price)"), 2);
}

#[test]
fn recovers_from_an_abandoned_transaction() {
    let client = client();
    {
        let mut store = client.store.lock().unwrap();
        store.connection.begin().unwrap();
        store.connection.query("CREATE (:Fact {idf: 'x'})").unwrap();
    }
    client.write(&[fact_with(URL, [name("1")])]).unwrap();
    assert_eq!(count(&client, "(:Fact)"), 1);
}

#[test]
fn query_text_is_not_exposed() {
    let client = client();
    let mut store = client.store.lock().unwrap();
    let error = store
        .run("test", "MATCH (n:Secret RETURN n", [])
        .unwrap_err();
    assert!(!error.to_string().contains("Secret"), "{error}");
}

#[test]
fn is_shared_between_threads() {
    let client = Arc::new(client());
    let threads: Vec<_> = (0..4)
        .map(|i| {
            let repository: Arc<dyn GraphRepository> = client.clone();
            let own = fact_with(&format!("https://x.com/{i}"), [name("shared")]);
            let input = [full_input(), vec![own]].concat();
            std::thread::spawn(move || repository.write(&input))
        })
        .collect();
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    assert_eq!(count(&client, "(:Fact)"), 5);
    assert_eq!(
        count(&client, "(:Fact)-[:id]->(:CigarName {v: 'shared'})"),
        4
    );
    assert_eq!(count(&client, "(:Commit)"), 1);
    // Every node is created once.
    assert_eq!(
        count(&client, "(:Commit)-[:nodeCreated]->()"),
        count(&client, "(n) WHERE NOT n:Commit")
    );
}

#[test]
fn the_store_rejects_a_repeated_idf() {
    let client = client();
    let mut store = client.store.lock().unwrap();
    for label in NodeType::ALL.iter().map(|v| v.as_str()).chain([COMMIT]) {
        let create = format!("CREATE (:{label} {{idf: 'x'}})");
        store.connection.query(&create).unwrap();
        assert!(store.connection.query(&create).is_err(), "{label}");
    }
}

/// The operators of the query plan.
fn operators(client: &Client, query: &str) -> Vec<String> {
    fn collect(plan: &PlanNode, operators: &mut Vec<String>) {
        operators.push(format!("{} {}", plan.operator, plan.details));
        for child in &plan.children {
            collect(child, operators);
        }
    }
    let mut operators = vec![];
    let mut store = client.store.lock().unwrap();
    collect(
        &store.connection.explain_plan(query).unwrap(),
        &mut operators,
    );
    operators
}

#[test]
fn queries_do_not_scan_the_store() {
    let client = client();
    client.write(&full_input()).unwrap();
    let nodes = NodeType::ALL.iter().flat_map(|label| {
        [FIND_NODES, CREATE_NODES, UPDATE_NODES]
            .map(|template| template.replace("{label}", label.as_str()))
    });
    let edges = EDGES.iter().flat_map(|&(from, edge_type, ends)| {
        ends.iter().flat_map(move |&to| {
            [FIND_EDGES, CREATE_EDGES].map(|template| edge_query(template, (from, edge_type, to)))
        })
    });
    for query in nodes.chain(edges).chain([MERGE_COMMIT.to_owned()]) {
        let operators = operators(&client, &query);
        assert!(
            operators.iter().all(|v| !v.contains("Scan")),
            "{query}: {operators:#?}"
        );
    }
    // The check recognises a scan.
    let scan = operators(&client, "MATCH (n:Image) WHERE n.info = 'x' RETURN n");
    assert!(scan.iter().any(|v| v.contains("Scan")), "{scan:#?}");
}
