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
use crate::fixtures::{URL, edges as model_edges, graph, node, variants};
use crate::graph::{Edge, Node};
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

/// The client to the same database without any data, in the first run. Opening another one takes
/// longer than most tests, as it creates the constraints of all types.
fn emptied(client: Client) -> Client {
    rows(&client, "MATCH (n) DETACH DELETE n");
    assert_eq!(dump(&client), Vec::<String>::new());
    next_run(client, RUN)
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
    let edges = "MATCH (a)-[r]->(b) WHERE NOT a:Commit RETURN labels(a), a.idf, type(r), \
                 r.weight, labels(b), b.idf";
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
fn expected<'a>(node: &Node, idf: impl Into<Option<&'a str>>) -> DbValue {
    let properties = node.properties.iter();
    map(properties
        .map(|(name, value)| (name.as_str(), db_value(value)))
        .chain(idf.into().map(|idf| (IDF, text(idf)))))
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

/// The price history: the amounts of all prices with the time of their last check.
fn stored_prices(client: &Client) -> Vec<Vec<DbValue>> {
    rows(
        client,
        "MATCH (:Fact)-[:price|had_price]->(n:Price) RETURN n.v, n.lastCheckedAt ORDER BY n.v",
    )
}

/// The amounts of the current prices.
fn current_prices(client: &Client) -> Vec<DbValue> {
    column(
        client,
        "MATCH (:Fact)-[:price]->(n:Price) RETURN n.v ORDER BY n.v",
    )
}

fn price_row(v: f64, last_checked_at: i64) -> Vec<DbValue> {
    vec![DbValue::Float(v), DbValue::Int(last_checked_at)]
}

fn strength(v: &str) -> (EdgeType, Node) {
    let node = Node::new(NodeType::CigarStrength).with("v", v);
    (EdgeType::Experience, node)
}

fn flavor(v: &str) -> (EdgeType, Node) {
    (
        EdgeType::Experience,
        Node::new(NodeType::Flavor).with("v", v),
    )
}

/// The `Fact` with a flavour for each weight, or without one.
fn flavor_graph(flavors: &[(&str, Option<f64>)]) -> Graph {
    let mut graph = fact_with(URL, flavors.iter().map(|(v, _)| flavor(v)));
    for (edge, (_, weight)) in graph.edges.iter_mut().zip(flavors) {
        edge.weight = *weight;
    }
    graph
}

/// The type, the flavour and the weight of the edges to the flavours, in the order of their
/// creation.
fn flavor_edges(client: &Client) -> Vec<Vec<DbValue>> {
    rows(
        client,
        "MATCH (:Fact)-[r]->(n:Flavor) RETURN type(r), n.v, r.weight ORDER BY r.identifier",
    )
}

fn flavor_edge(edge_type: &str, v: &str, weight: impl Into<Option<f64>>) -> Vec<DbValue> {
    let weight = weight.into().map_or(DbValue::Null, DbValue::Float);
    vec![text(edge_type), text(v), weight]
}

/// The node as the queries below return it: `idf` is unique within a type only.
fn typed<'a>(node_type: impl fmt::Display, idf: impl Into<Option<&'a str>>) -> String {
    match idf.into() {
        Some(idf) => format!("{node_type} {idf}"),
        None => node_type.to_string(),
    }
}

/// The start node, the type and the end node of the stored edges, without the ones of the commits.
/// No edge is stored as an active and a deleted one.
fn edges(client: &Client) -> Vec<[String; 3]> {
    let edges: Vec<[String; 3]> = texts(
        client,
        "MATCH (a)-[r]->(b) WHERE NOT a:Commit
         WITH labels(a)[0] + coalesce(' ' + a.idf, '') AS start, type(r) AS type, labels(b)[0] + coalesce(' ' + b.idf, '') AS end
         RETURN start, type, end ORDER BY start, end, type",
    )
    .into_iter()
    .map(|row| row.try_into().unwrap())
    .collect();
    let distinct: BTreeSet<_> = edges
        .iter()
        .map(|[from, edge_type, to]| (from, edge_type.trim_start_matches("had_"), to))
        .collect();
    assert_eq!(distinct.len(), edges.len(), "{edges:?}");
    edges
}

fn edge(url: &str, edge_type: &str, to: &str) -> [String; 3] {
    [typed(NodeType::Fact, url), edge_type.into(), to.into()]
}

/// The properties of the edges by their start and end nodes, whatever their types are.
fn edge_properties(client: &Client) -> Vec<Vec<DbValue>> {
    rows(
        client,
        "MATCH (a)-[r]->(b) WHERE NOT a:Commit
         RETURN labels(a)[0] + coalesce(' ' + a.idf, ''), labels(b)[0] + coalesce(' ' + b.idf, ''), properties(r)
         ORDER BY r.identifier",
    )
}

/// The commits with the nodes that have lost an edge.
fn deletions(client: &Client) -> Vec<Vec<String>> {
    texts(
        client,
        "MATCH (c:Commit)-[r:edgeDeleted]->(n)
         WITH c.idf AS run, labels(n)[0] + coalesce(' ' + n.idf, '') AS node
         RETURN run, node ORDER BY run, node",
    )
}

fn deletion(run_id: &str, node: &str) -> Vec<String> {
    vec![run_id.to_owned(), node.to_owned()]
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
    model_edges()
        .into_iter()
        .map(|(from, edge_type, to)| graph(from, edge_type, to).0)
        .collect()
}

/// The same graph with its nodes and edges in the reverse order.
fn reversed(graph: &Graph) -> Graph {
    let last = graph.nodes.len() - 1;
    let edges = graph.edges.iter().rev();
    Graph {
        nodes: graph.nodes.iter().rev().cloned().collect(),
        edges: edges
            .map(|e| Edge {
                from: last - e.from,
                to: last - e.to,
                ..e.clone()
            })
            .collect(),
    }
}

/// All nodes and edges in a single graph. The nodes are repeated.
fn joined(graphs: &[Graph]) -> Graph {
    let mut joined = Graph::default();
    for graph in graphs {
        let first = joined.nodes.len();
        joined.nodes.extend(graph.nodes.iter().cloned());
        joined.edges.extend(graph.edges.iter().map(|edge| Edge {
            from: first + edge.from,
            to: first + edge.to,
            ..edge.clone()
        }));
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

/// The types that got their constraint when the database was opened.
fn constrained_types(client: &Client) -> BTreeSet<String> {
    let constraints = rows(
        client,
        "SHOW CONSTRAINTS YIELD labelsOrTypes RETURN labelsOrTypes[0]",
    );
    let types = constraints.iter().map(|row| row[0].as_string().unwrap());
    types.map(Into::into).collect()
}

/// Such a database has the data, and no constraints for the types that were added later.
#[test]
fn opens_a_database_that_was_created_before_the_raw_types() {
    let raw_types: Vec<_> = NodeType::ALL.iter().filter_map(|v| v.raw()).collect();
    let mut old_edges = model_edges();
    old_edges.retain(|(.., to)| !raw_types.contains(to));
    let old_edges = old_edges.into_iter();
    let old_input: Vec<_> = old_edges
        .map(|(from, edge_type, to)| graph(from, edge_type, to).0)
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.rl");
    let path = path.to_str().unwrap();

    let old = open(path, RUN);
    let all_types = constrained_types(&old);
    for raw in &raw_types {
        rows(&old, &format!("DROP CONSTRAINT {raw}_idf"));
    }
    let old_types = constrained_types(&old);
    assert_eq!(old_types.len(), all_types.len() - raw_types.len());
    old.write(&old_input).unwrap();
    let before = dump(&old);
    drop(old);

    let client = open(path, "run-2");
    assert_eq!(constrained_types(&client), all_types);
    assert_eq!(dump(&client), before);
    drop(client);

    // Nothing is missing anymore: the file stays as it is.
    let file = std::fs::read(path).unwrap();
    drop(open(path, "run-3"));
    assert!(std::fs::read(path).unwrap() == file, "the file has changed");

    let client = open(path, "run-4");
    client.write(&full_input()).unwrap();
    for &node_type in NodeType::ALL {
        let (node, idf) = node(node_type);
        assert_eq!(
            stored(&client, node_type),
            [expected(&node, idf.as_deref())]
        );
    }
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
        let deleted = [strength(info.unwrap_or("none"))];
        let ends = ends.chain(numbers).chain(changed).chain(deleted);
        [fact_with(URL, ends)]
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.rl");
    let path = path.to_str().unwrap();

    let client = open(path, RUN);
    client.write(&input(None, "first")).unwrap();
    client.write(&input(Some("front"), "second")).unwrap();
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 2);
    assert_eq!(count(&client, "()-[:had_experience]->()"), 1);
    assert_eq!(deletions(&client).len(), 2);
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
    let mut client = client();
    for (from, edge_type, to) in model_edges() {
        let (graph, idfs) = graph(from, edge_type, to);
        client = emptied(client);
        client.write(std::slice::from_ref(&graph)).unwrap();

        for (node, idf) in graph.nodes.iter().zip(&idfs) {
            let node_type = node.r#type.parse().unwrap();
            assert_eq!(stored(&client, node_type), [expected(node, idf.as_deref())]);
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

#[test]
fn writes_media_without_info() {
    for node_type in [NodeType::Image, NodeType::Video] {
        let node = Node::new(node_type).with("url", IMAGE_URL);
        let client = client();
        client
            .write(&[fact_with(URL, [(EdgeType::Media, node.clone())])])
            .unwrap();
        assert_eq!(stored(&client, node_type), [expected(&node, IMAGE_URL)]);
    }
}

#[test]
fn writes_a_review_without_its_optional_properties() {
    let all = node(NodeType::Review).0;
    for missing in [
        &["score"][..],
        &["date"],
        &["source"],
        &["score", "date", "source"],
    ] {
        let mut review = all.clone();
        review
            .properties
            .retain(|name, _| !missing.contains(&name.as_str()));
        let client = client();
        client
            .write(&[fact_with(URL, [(EdgeType::TextInfo, review.clone())])])
            .unwrap();
        assert_eq!(stored(&client, NodeType::Review), [expected(&review, URL)]);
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
    let review = |v| (EdgeType::TextInfo, node(NodeType::Review).0.with("v", v));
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
        with_node(node(NodeType::Review).0),
        with_edge(Edge::new(EdgeType::Shape, 0, 2).with_weight(0.5)),
        flavor_graph(&[("nuts", Some(f64::NAN))]),
        flavor_graph(&[("nuts", Some(0.5)), ("nuts", Some(0.25))]),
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
    for (from, edge_type, to) in model_edges() {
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
    assert_eq!(stored(&client, NodeType::Fact), [expected(&fact(URL), URL)]);
    assert_eq!(count(&client, "(:Fact)-[:id]->(:CigarName)"), 2);
    assert_eq!(count(&client, "(:Fact)-[:price]->(:Price)"), 1);
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);
}

/// The ends of a `Fact` with the types of their edges.
type FactEnds = Vec<(EdgeType, Node)>;

/// Ends of a `Fact` with different types and the same `idf`, which is the last value, or none.
fn ends_with_the_same_idf() -> Vec<(FactEnds, Option<&'static str>)> {
    let end = |edge_type, node_type, v: &str| (edge_type, Node::new(node_type).with("v", v));
    let leaf = || {
        end(
            EdgeType::Wrapper,
            NodeType::CigarTobaccoLeafType,
            "Nicaragua",
        )
    };
    let media = |node_type| (EdgeType::Media, Node::new(node_type).with("url", IMAGE_URL));
    let gauge = Node::new(NodeType::RingGauge).with("v", 50);
    let length = Node::new(NodeType::Length).with("mm", 50.0);
    let flag = |node_type| (EdgeType::Manufacturing, Node::new(node_type));
    vec![
        (
            vec![
                end(EdgeType::Id, NodeType::CigarName, "Toro"),
                end(EdgeType::Shape, NodeType::Vitola, "Toro"),
            ],
            Some("Toro"),
        ),
        // `Country` has an edge of the same type: only the type of the end node differs.
        (
            vec![
                end(EdgeType::Id, NodeType::CigarBrand, "Nicaragua"),
                leaf(),
                end(EdgeType::Wrapper, NodeType::Country, "Nicaragua"),
            ],
            Some("Nicaragua"),
        ),
        // The levels of the brands' hierarchy.
        (
            vec![
                end(EdgeType::Id, NodeType::CigarBrand, "Oliva"),
                end(EdgeType::Id, NodeType::CigarBrandFamily, "Oliva"),
            ],
            Some("Oliva"),
        ),
        (
            vec![(EdgeType::Shape, gauge), (EdgeType::Shape, length)],
            Some("50"),
        ),
        (
            vec![media(NodeType::Image), media(NodeType::Video)],
            Some(IMAGE_URL),
        ),
        // The `Fact` has the same `idf` too.
        (
            vec![
                end(EdgeType::TextInfo, NodeType::Description, "a"),
                (EdgeType::TextInfo, node(NodeType::Review).0),
            ],
            Some(URL),
        ),
        // All types without `idf`: only the label identifies them.
        (
            vec![
                (EdgeType::Shape, Node::new(NodeType::CigarBoxpressed)),
                flag(NodeType::CigarShortfiller),
                flag(NodeType::Discontinued),
                flag(NodeType::Flavored),
            ],
            None,
        ),
    ]
}

/// The type is a part of the identity of the nodes, and of the ends of the edges.
#[test]
fn nodes_of_different_types_with_the_same_idf_are_independent() {
    let mut client = client();
    for (ends, idf) in ends_with_the_same_idf() {
        let all = fact_with(URL, ends.clone());
        let one = |index: usize| fact_with(URL, [ends[index].clone()]);
        // The edges if the one to the end with the index `lost` is deleted.
        let edges_without = |lost: Option<usize>| {
            let edges = ends.iter().enumerate().map(|(i, (edge_type, node))| {
                let prefix = if lost == Some(i) { "had_" } else { "" };
                edge(
                    URL,
                    &format!("{prefix}{edge_type}"),
                    &typed(&node.r#type, idf),
                )
            });
            let mut edges: Vec<_> = edges.collect();
            edges.sort_by(|a, b| a[2].cmp(&b[2]));
            edges
        };

        for calls in [
            vec![vec![all.clone()]],
            vec![(0..ends.len()).map(one).collect()],
            vec![vec![one(0)], vec![all.clone()]],
            vec![vec![one(ends.len() - 1)], vec![all.clone()]],
        ] {
            client = emptied(client);
            for graphs in calls {
                client.write(&graphs).unwrap();
            }
            for (_, node) in &ends {
                let node_type = node.r#type.parse().unwrap();
                assert_eq!(stored(&client, node_type), [expected(node, idf)]);
            }
            assert_eq!(edges(&client), edges_without(None));
            let nodes = i64::try_from(all.nodes.len()).unwrap();
            assert_eq!(count(&client, "(:Commit)-[:nodeCreated]->()"), nodes);
            assert_eq!(count(&client, "(:Commit)-[]->()"), nodes);

            // Each of them loses its edge, and gets it back.
            let properties = edge_properties(&client);
            let mut deleted = vec![];
            for (lost, (_, node)) in ends.iter().enumerate() {
                let run_id = format!("run-{}", lost + 2);
                client = next_run(client, &run_id);
                let mut kept = ends.clone();
                kept.remove(lost);
                client.write(&[fact_with(URL, kept)]).unwrap();
                assert_eq!(edges(&client), edges_without(Some(lost)));
                let mut records = [typed(NodeType::Fact, URL), typed(&node.r#type, idf)]
                    .map(|v| deletion(&run_id, &v));
                records.sort();
                deleted.extend(records);
                assert_eq!(deletions(&client), deleted);

                client.write(std::slice::from_ref(&all)).unwrap();
                assert_eq!(edges(&client), edges_without(None));
                assert_eq!(edge_properties(&client), properties);
                assert_eq!(deletions(&client), deleted);
            }
            assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);
        }
    }
}

/// The values are the same here, hence `idf` as well: only the label tells the nodes apart.
#[test]
fn a_raw_node_and_its_counterpart_are_different_nodes() {
    let is_raw = |node_type: NodeType| node_type.without_raw() != node_type;
    let mut ends = model_edges();
    ends.retain(|&(from, _, to)| from == NodeType::Fact && (is_raw(to) || to.raw().is_some()));
    let input = |keep: &dyn Fn(NodeType) -> bool| {
        let ends = ends.iter().filter(|(_, _, to)| keep(*to));
        [fact_with(
            URL,
            ends.map(|&(_, edge_type, to)| (edge_type, node(to).0)),
        )]
    };
    let edges_without = |lost: Option<bool>| -> BTreeSet<_> {
        let edges = ends.iter().map(|&(_, edge_type, to)| {
            let prefix = if lost == Some(is_raw(to)) { "had_" } else { "" };
            let to = typed(to, node(to).1.as_deref());
            edge(URL, &format!("{prefix}{edge_type}"), &to)
        });
        edges.collect()
    };
    let stored_edges = |client: &Client| edges(client).into_iter().collect::<BTreeSet<_>>();

    let mut client = client();
    client.write(&input(&|_| true)).unwrap();
    for &(_, _, to) in &ends {
        let (node, idf) = node(to);
        assert_eq!(stored(&client, to), [expected(&node, idf.as_deref())]);
    }
    assert_eq!(stored_edges(&client), edges_without(None));
    let properties = edge_properties(&client);

    for (run_id, lost) in [("run-2", true), ("run-3", false)] {
        client = next_run(client, run_id);
        client.write(&input(&|to| is_raw(to) != lost)).unwrap();
        assert_eq!(stored_edges(&client), edges_without(Some(lost)));
        let lost_nodes = ends.iter().filter(|&&(_, _, to)| is_raw(to) == lost);
        let records: BTreeSet<_> = lost_nodes
            .map(|&(_, _, to)| typed(to, node(to).1.as_deref()))
            .chain([typed(NodeType::Fact, URL)])
            .map(|v| deletion(run_id, &v))
            .collect();
        let mut deleted = deletions(&client);
        deleted.retain(|row| row[0] == run_id);
        assert_eq!(deleted.into_iter().collect::<BTreeSet<_>>(), records);

        client.write(&input(&|_| true)).unwrap();
        assert_eq!(stored_edges(&client), edges_without(None));
        assert_eq!(edge_properties(&client), properties);
    }
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);
}

/// The types without `idf`.
fn flags() -> [(EdgeType, Node); 4] {
    [
        (EdgeType::Shape, NodeType::CigarBoxpressed),
        (EdgeType::Manufacturing, NodeType::CigarShortfiller),
        (EdgeType::Manufacturing, NodeType::Discontinued),
        (EdgeType::Manufacturing, NodeType::Flavored),
    ]
    .map(|(edge_type, node_type)| (edge_type, Node::new(node_type)))
}

/// A node without `idf` is the only one of its type, and has no properties.
#[test]
fn a_type_without_idf_has_one_node() {
    let url = |id: usize| format!("https://x.com/{id}");
    let facts = |ids: std::ops::Range<usize>| -> Vec<_> {
        // the flags are repeated within the graph as well
        ids.map(|id| fact_with(&url(id), flags().into_iter().chain(flags())))
            .collect()
    };
    let mut client = client();
    for (run_id, ids) in [(RUN, 0..3), (RUN, 3..5), ("run-2", 2..7)] {
        client = next_run(client, run_id);
        client.write(&facts(ids.clone())).unwrap();
        let before = dump(&client);
        client.write(&facts(ids)).unwrap();
        assert_eq!(dump(&client), before);
    }
    for (edge_type, node) in flags() {
        let label = node.r#type;
        assert_eq!(
            stored(&client, label.parse().unwrap()),
            [map([])],
            "{label}"
        );
        assert_eq!(
            count(&client, &format!("(:Fact)-[:{edge_type}]->(:{label})")),
            7
        );
        let created = format!("(:Commit {{idf: '{RUN}'}})-[:nodeCreated]->(:{label})");
        assert_eq!(count(&client, &created), 1);
        assert_eq!(count(&client, &format!("(:Commit)-[]->(:{label})")), 1);
    }
}

/// The flag of one `Fact` is removed, and returns. The other `Fact` keeps it.
#[test]
fn a_node_without_idf_is_removed_from_one_fact_and_returns() {
    const URLS: [&str; 2] = ["https://x.com/1", "https://x.com/2"];
    for (edge_type, flag) in flags() {
        let label = flag.r#type.clone();
        let with = |url| fact_with(url, [name("No. 2"), (edge_type, flag.clone())]);
        let without = |url| fact_with(url, [name("No. 2")]);
        let flag_edges = |client: &Client| {
            let mut edges = edges(client);
            edges.retain(|[_, _, to]| *to == label);
            edges
        };
        let active = edge_type.as_str();
        let deleted = format!("had_{edge_type}");

        let client = client();
        client.write(&URLS.map(with)).unwrap();
        let (before, properties) = (flag_edges(&client), edge_properties(&client));
        assert_eq!(before, URLS.map(|url| edge(url, active, &label)));

        let client = next_run(client, "run-2");
        for _ in 0..2 {
            client.write(&[without(URLS[0]), with(URLS[1])]).unwrap();
            assert_eq!(
                flag_edges(&client),
                [
                    edge(URLS[0], &deleted, &label),
                    edge(URLS[1], active, &label)
                ]
            );
            let mut records = [typed(NodeType::Fact, URLS[0]), label.clone()];
            records.sort();
            assert_eq!(deletions(&client), records.map(|v| deletion("run-2", &v)));
        }

        let client = next_run(client, "run-3");
        for _ in 0..2 {
            client.write(&[with(URLS[0])]).unwrap();
            assert_eq!(flag_edges(&client), before);
            assert_eq!(edge_properties(&client), properties);
            assert_eq!(deletions(&client).len(), 2);
        }
        assert_eq!(stored(&client, label.parse().unwrap()), [map([])]);
    }
}

/// Another value replaces one of the nodes, the other one with the same `idf` stays connected.
#[test]
fn changed_value_keeps_the_node_of_another_type_with_the_same_idf() {
    let wrapper = |node_type, v: &str| (EdgeType::Wrapper, Node::new(node_type).with("v", v));
    let input = |country: &str, leaf: &str| {
        let country = wrapper(NodeType::Country, country);
        let leaf = wrapper(NodeType::CigarTobaccoLeafType, leaf);
        [fact_with(URL, [country, leaf])]
    };
    let client = client();
    client.write(&input("Nicaragua", "Nicaragua")).unwrap();
    let client = next_run(client, "run-2");
    client.write(&input("Nicaragua", "Habano")).unwrap();
    assert_eq!(
        edges(&client),
        [
            edge(URL, "wrapper", "CigarTobaccoLeafType Habano"),
            edge(URL, "had_wrapper", "CigarTobaccoLeafType Nicaragua"),
            edge(URL, "wrapper", "Country Nicaragua"),
        ]
    );
    let fact = typed(NodeType::Fact, URL);
    assert_eq!(
        deletions(&client),
        ["CigarTobaccoLeafType Nicaragua", &fact].map(|v| deletion("run-2", v))
    );

    // Both are deleted, and only one of them returns.
    for (country, leaf, active, deleted) in [
        ("Nicaragua", "Habano", "Country", "CigarTobaccoLeafType"),
        ("Cuba", "Nicaragua", "CigarTobaccoLeafType", "Country"),
    ] {
        client.write(&input("Cuba", "Habano")).unwrap();
        client.write(&input(country, leaf)).unwrap();
        let edges = edges(&client);
        for (edge_type, node_type) in [("wrapper", active), ("had_wrapper", deleted)] {
            let expected = edge(URL, edge_type, &typed(node_type, "Nicaragua"));
            assert!(edges.contains(&expected), "{expected:?}: {edges:?}");
        }
    }
}

/// `Review` has the `idf` of its `Fact`, and both are the start of edges to the same nodes.
#[test]
fn edges_of_start_nodes_with_the_same_idf_are_independent() {
    let input = |of_fact: bool, of_review: bool| {
        let mut graph = fact_with(URL, [(EdgeType::TextInfo, node(NodeType::Review).0)]);
        let brand = graph.add_node(Node::new(NodeType::CigarBrand).with("v", "Cohiba"));
        if of_fact {
            graph.add_edge(EdgeType::Id, 0, brand);
        }
        if of_review {
            graph.add_edge(EdgeType::Reviews, 1, brand);
        }
        [graph]
    };
    let brand = "CigarBrand Cohiba";
    let [fact, review] = [NodeType::Fact, NodeType::Review].map(|v| typed(v, URL));
    for (of_fact, of_review, id, reviews, start) in [
        (true, false, "id", "had_reviews", &review),
        (false, true, "had_id", "reviews", &fact),
    ] {
        let client = client();
        client.write(&input(true, true)).unwrap();
        client.write(&input(of_fact, of_review)).unwrap();
        assert_eq!(
            edges(&client),
            [
                edge(URL, id, brand),
                edge(URL, "textInfo", &review),
                [review.clone(), reviews.into(), brand.into()],
            ]
        );
        assert_eq!(deletions(&client), [brand, start].map(|v| deletion(RUN, v)));
    }
}

/// All nodes have the `idf` of the `Fact`, and one of them changes.
#[test]
fn an_update_is_recorded_only_for_the_node_of_its_type() {
    let text = |node_type| (EdgeType::TextInfo, node(node_type).0.with("v", "old"));
    let media = |node_type| {
        let node = Node::new(node_type).with("url", URL);
        (EdgeType::Media, node.with("info", "old"))
    };
    let stored_graph = fact_with(
        URL,
        [
            text(NodeType::Description),
            text(NodeType::Review),
            media(NodeType::Image),
            media(NodeType::Video),
        ],
    );
    for (index, property, value) in [
        (0, "createdAt", Value::from(1)),
        (1, "v", "new".into()),
        (2, "v", "new".into()),
        (3, "info", "new".into()),
        (4, "info", "new".into()),
    ] {
        let client = client();
        client.write(std::slice::from_ref(&stored_graph)).unwrap();
        let mut graph = stored_graph.clone();
        graph.nodes[index] = graph.nodes[index].clone().with(property, value);
        client.write(std::slice::from_ref(&graph)).unwrap();

        for node in &graph.nodes {
            let node_type = node.r#type.parse().unwrap();
            assert_eq!(stored(&client, node_type), [expected(node, URL)]);
        }
        assert_eq!(
            texts(
                &client,
                "MATCH (:Commit)-[:nodeUpdated]->(n) RETURN labels(n)[0], n.idf"
            ),
            [[&graph.nodes[index].r#type, URL]]
        );
    }
}

/// Every property that does not identify the node, of every type, is set to the one of the input.
#[test]
fn stored_node_gets_the_properties_of_the_input() {
    let mut client = client();
    let mut covered = BTreeSet::new();
    for (from, edge_type, to) in model_edges() {
        let (first, idfs) = graph(from, edge_type, to);
        for (index, node) in first.nodes.iter().enumerate() {
            let node_type: NodeType = node.r#type.parse().unwrap();
            for (property, variant) in variants(node_type) {
                if covered.contains(&(node_type, property, variant.properties.len())) {
                    continue;
                }
                let mut second = first.clone();
                second.nodes[index] = variant.clone();
                client = emptied(client);
                client.write(std::slice::from_ref(&first)).unwrap();
                let nodes = count(&client, "(n)");
                // Two updates in one run, both are recorded.
                client = next_run(client, "run-2");
                for (input, stored_node) in [(&second, &variant), (&first, node)] {
                    client.write(std::slice::from_ref(input)).unwrap();
                    client.write(std::slice::from_ref(input)).unwrap();
                    assert_eq!(
                        stored(&client, node_type),
                        [expected(stored_node, idfs[index].as_deref())],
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
                    assert_eq!(row[..2], [text("run-2"), idf_value(idfs[index].as_deref())]);
                    let previous = previous.clone().with("identifier", identifier);
                    assert_eq!(row[3], expected(&previous, idfs[index].as_deref()));
                }
                // Only the second `Commit` is new.
                assert_eq!(count(&client, "(n)"), nodes + 1);
                covered.insert((node_type, property, variant.properties.len()));
            }
        }
    }
    // With the number of the properties: some of them are optional.
    let expected = [
        (NodeType::Fact, "createdAt", 2),
        (NodeType::Image, "info", 1),
        (NodeType::Image, "info", 2),
        (NodeType::Price, "lastCheckedAt", 5),
        (NodeType::PriceRaw, "lastCheckedAt", 5),
        (NodeType::Video, "info", 1),
        (NodeType::Video, "info", 2),
        (NodeType::Description, "v", 1),
        (NodeType::Review, "v", 4),
        (NodeType::Review, "source", 3),
        (NodeType::Review, "source", 4),
        (NodeType::Review, "score", 3),
        (NodeType::Review, "score", 4),
        (NodeType::Review, "date", 3),
        (NodeType::Review, "date", 4),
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
    assert_eq!(current_prices(&client), [DbValue::Float(10.5)]);
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);

    // The price returns to the first value: its node is the current one again.
    client.write(&[fact_with(URL, [price(9.5, 3)])]).unwrap();
    assert_eq!(
        stored_prices(&client),
        [price_row(9.5, 3), price_row(10.5, 2)]
    );
    assert_eq!(current_prices(&client), [DbValue::Float(9.5)]);
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 1);
}

/// The history of a `PriceRaw` is the one of a `Price`, and both are independent.
#[test]
fn a_raw_price_has_its_own_history() {
    let input = |raw: f64, time| {
        let (edge_type, mut raw_price) = price(raw, time);
        raw_price.r#type = NodeType::PriceRaw.into();
        [fact_with(URL, [(edge_type, raw_price), price(9.5, 1)])]
    };
    let client = client();
    for (raw, time) in [(9.5, 1), (9.5, 2), (10.5, 3)] {
        client.write(&input(raw, time)).unwrap();
    }
    assert_eq!(
        rows(
            &client,
            "MATCH (:Fact)-[r]->(n:PriceRaw)
             RETURN type(r), n.v, n.lastCheckedAt ORDER BY n.v",
        ),
        [("had_price", 9.5, 2), ("price", 10.5, 3)].map(|(edge_type, v, time)| {
            let mut row = vec![text(edge_type)];
            row.extend(price_row(v, time));
            row
        })
    );
    assert_eq!(stored_prices(&client), [price_row(9.5, 1)]);
    assert_eq!(current_prices(&client), [DbValue::Float(9.5)]);
    assert_eq!(count(&client, "()-[:nodeUpdated]->(:PriceRaw)"), 1);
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
        [1, 2].map(|i| [format!("https://x.com/{i}Shop9.5EUR20")])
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
            format!("https://x.com/{v}"),
            format!("{v} old"),
            format!("{v} new"),
        ])
    );
    assert_eq!(count(&client, "(:Description {v: 'same'})"), 3);
}

#[test]
fn missing_property_is_removed() {
    let input = |info| [fact_with(URL, [(EdgeType::Media, image(info))])];
    let client = client();

    client.write(&input(Some("front"))).unwrap();
    client.write(&input(None)).unwrap();
    assert_eq!(
        stored(&client, NodeType::Image),
        [expected(&image(None), IMAGE_URL)]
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
        [expected(&image(Some("back")), IMAGE_URL)]
    );
    let previous = "()-[r:nodeUpdated]->(:Image) WHERE r.info IS NULL AND r.url IS NOT NULL";
    assert_eq!(count(&client, previous), 1);
}

/// A database keeps the values of the data model that it was written with, e.g. the `score` of a
/// `Review` as a number. The next run replaces them, although only their type differs.
#[test]
fn a_stored_value_of_another_type_is_updated() {
    let review = node(NodeType::Review).0.with("score", "95");
    let input = [fact_with(URL, [(EdgeType::TextInfo, review.clone())])];
    let mut client = client();
    client.write(&input).unwrap();
    rows(&client, "MATCH (n:Review) SET n.score = 95.0");

    client = next_run(client, "run-2");
    client.write(&input).unwrap();
    assert_eq!(stored(&client, NodeType::Review), [expected(&review, URL)]);
    let updates = "MATCH (c:Commit)-[r:nodeUpdated]->(n:Review)
                   RETURN c.idf, r.idf, r.v, r.score, r.date, r.source";
    let previous = [
        text("run-2"),
        text(URL),
        text("Great stick"),
        DbValue::Float(95.0),
        text("02/2009"),
        text("Magazine"),
    ];
    assert_eq!(rows(&client, updates), [previous]);

    let before = dump(&client);
    client = next_run(client, "run-3");
    client.write(&input).unwrap();
    assert_eq!(dump(&client), before);
}

/// Every run states another strength, and the last one the first strength again.
#[test]
fn an_attribute_that_changes_and_returns_has_one_active_edge() {
    let fact = typed(NodeType::Fact, URL);
    let [medium, full] = ["CigarStrength Medium", "CigarStrength Full"];
    let input = |v| [fact_with(URL, [name("No. 2"), strength(v)])];
    let identifier = |client: &Client, to: &str| {
        let query = format!(
            "MATCH (:Fact)-[r]->(n) WHERE labels(n)[0] + coalesce(' ' + n.idf, '') = '{to}'
             RETURN r.identifier"
        );
        texts(client, &query).concat()
    };

    let mut client = client();
    client.write(&input("Medium")).unwrap();
    let first = identifier(&client, medium);
    let name_edge = identifier(&client, "CigarName No. 2");
    assert_eq!(deletions(&client), Vec::<Vec<String>>::new());

    client = next_run(client, "run-2");
    client.write(&input("Full")).unwrap();
    let second = identifier(&client, full);
    assert_eq!(
        edges(&client),
        [
            edge(URL, "id", "CigarName No. 2"),
            edge(URL, "experience", full),
            edge(URL, "had_experience", medium),
        ]
    );
    assert_eq!(identifier(&client, medium), first);
    let deleted = [deletion("run-2", medium), deletion("run-2", &fact)];
    assert_eq!(deletions(&client), deleted);

    client = next_run(client, "run-3");
    client.write(&input("Medium")).unwrap();
    assert_eq!(
        edges(&client),
        [
            edge(URL, "id", "CigarName No. 2"),
            edge(URL, "had_experience", full),
            edge(URL, "experience", medium),
        ]
    );
    assert_eq!(identifier(&client, medium), first);
    assert_eq!(identifier(&client, full), second);
    assert_eq!(identifier(&client, "CigarName No. 2"), name_edge);
    assert!(first.len() == 1 && first < second, "{first:?}, {second:?}");
    // The return of the edge is not recorded.
    let deleted = [
        &deleted[..],
        &[deletion("run-3", full), deletion("run-3", &fact)],
    ]
    .concat();
    assert_eq!(deletions(&client), deleted);
    assert_eq!(count(&client, "()-[:edgeCreated]->()"), 0);
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);

    let before = dump(&client);
    for run_id in ["run-3", "run-4"] {
        client = next_run(client, run_id);
        client.write(&input("Medium")).unwrap();
        assert_eq!(dump(&client), before);
    }
}

/// Every edge of the data model is deleted and restored with all its properties, and nothing else
/// changes.
#[test]
fn every_edge_is_deleted_and_restored() {
    let mut client = client();
    for (from, edge_type, to) in model_edges() {
        let place = Node::new(NodeType::Place).with("v", "sea side");
        let (mut full, idfs) = graph(from, edge_type, to);
        let mut reduced = full.clone();
        reduced.nodes.pop();
        reduced.edges.pop();
        for graph in [&mut full, &mut reduced] {
            let place = graph.add_node(place.clone());
            graph.add_edge(EdgeType::Experience, 0, place);
        }

        client = emptied(client);
        client.write(std::slice::from_ref(&full)).unwrap();
        rows(
            &client,
            "MATCH (a)-[r]->() WHERE NOT a:Commit SET r.note = 'kept'",
        );
        let (before, properties) = (edges(&client), edge_properties(&client));
        let nodes = count(&client, "(n)");

        client = next_run(client, "run-2");
        client.write(std::slice::from_ref(&reduced)).unwrap();
        let [start, end] = [
            typed(from, idfs[idfs.len() - 2].as_deref()),
            typed(to, idfs[idfs.len() - 1].as_deref()),
        ];
        let expected: Vec<_> = before
            .iter()
            .cloned()
            .map(|[from, stored, to]| {
                let is_deleted = from == start && to == end;
                let prefix = if is_deleted { "had_" } else { "" };
                [from, format!("{prefix}{stored}"), to]
            })
            .collect();
        assert_eq!(edges(&client), expected);
        assert_eq!(edge_properties(&client), properties);
        let mut deleted = [&start, &end].map(|node| deletion("run-2", node));
        deleted.sort();
        assert_eq!(deletions(&client), deleted);
        // Only the second `Commit` is new.
        assert_eq!(count(&client, "(n)"), nodes + 1);

        client = next_run(client, "run-3");
        client.write(std::slice::from_ref(&full)).unwrap();
        assert_eq!(edges(&client), before);
        assert_eq!(edge_properties(&client), properties);
        assert_eq!(deletions(&client), deleted);
    }
}

/// Every run states another weight of one flavour, and the last one the first weight again. The
/// previous weights are the history, as with a price.
#[test]
fn a_changed_weight_is_another_edge() {
    let input = |weight| [flavor_graph(&[("nuts", weight), ("earth", Some(0.5))])];
    let earth = || flavor_edge("experience", "earth", 0.5);
    let nuts = |edge_type, weight: Option<f64>| flavor_edge(edge_type, "nuts", weight);
    let fact = typed(NodeType::Fact, URL);

    let mut client = client();
    client.write(&input(Some(0.25))).unwrap();
    let mut identifiers = column(
        &client,
        "MATCH (:Fact)-[r]->(:Flavor) RETURN r.identifier ORDER BY r.identifier",
    );
    // the edges are created in the order of their ends
    assert_eq!(
        flavor_edges(&client),
        [earth(), nuts("experience", Some(0.25))]
    );

    let (active, deleted) = ("experience", "had_experience");
    for (run, weight, expected) in [
        (
            2,
            Some(0.75),
            vec![nuts(deleted, Some(0.25)), nuts(active, Some(0.75))],
        ),
        (
            3,
            None,
            vec![
                nuts(deleted, Some(0.25)),
                nuts(deleted, Some(0.75)),
                nuts(active, None),
            ],
        ),
        (
            4,
            Some(0.25),
            vec![
                nuts(active, Some(0.25)),
                nuts(deleted, Some(0.75)),
                nuts(deleted, None),
            ],
        ),
        (
            5,
            None,
            vec![
                nuts(deleted, Some(0.25)),
                nuts(deleted, Some(0.75)),
                nuts(active, None),
            ],
        ),
    ] {
        let run_id = format!("run-{run}");
        client = next_run(client, &run_id);
        client.write(&input(weight)).unwrap();
        assert_eq!(flavor_edges(&client), [vec![earth()], expected].concat());
        // the earlier edges keep their identifiers
        let stored = column(
            &client,
            "MATCH (:Fact)-[r]->(:Flavor) RETURN r.identifier ORDER BY r.identifier",
        );
        assert_eq!(stored[..identifiers.len()], identifiers);
        identifiers = stored;
        // only the changed flavour is recorded, its new edge is not
        let records: Vec<_> = deletions(&client)
            .into_iter()
            .filter(|record| record[0] == run_id)
            .collect();
        assert_eq!(
            records,
            [&fact, "Flavor nuts"].map(|node| deletion(&run_id, node))
        );

        let before = dump(&client);
        client = next_run(client, "repeated");
        client.write(&input(weight)).unwrap();
        assert_eq!(dump(&client), before);
    }
    assert_eq!(identifiers.len(), 4);
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);

    // without the flavour, none of its edges is active
    client
        .write(&[flavor_graph(&[("earth", Some(0.5))])])
        .unwrap();
    assert_eq!(count(&client, "()-[:experience]->(:Flavor {v: 'nuts'})"), 0);
    assert_eq!(
        count(&client, "()-[:had_experience]->(:Flavor {v: 'nuts'})"),
        3
    );
}

/// The weight and its history do not depend on the node that the `Fact` experiences.
#[test]
fn every_experience_keeps_its_previous_weight() {
    let mut client = client();
    let mut experiences = model_edges();
    experiences.retain(|&(_, edge_type, _)| edge_type == EdgeType::Experience);
    for (from, edge_type, to) in experiences {
        let (mut input, _) = graph(from, edge_type, to);
        client = emptied(client);
        for weight in [0.25, 0.5] {
            input.edges[0].weight = Some(weight);
            client.write(std::slice::from_ref(&input)).unwrap();
        }
        assert_eq!(
            rows(
                &client,
                "MATCH (:Fact)-[r]->(n) RETURN type(r), labels(n)[0], r.weight ORDER BY r.identifier",
            ),
            [("had_experience", 0.25), ("experience", 0.5)].map(|(edge_type, weight)| vec![
                text(edge_type),
                text(to.as_str()),
                DbValue::Float(weight)
            ])
        );
    }
}

/// The edge has no property for a missing weight, and the exact number for a stated one.
#[test]
fn a_weight_survives_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.rl");
    let path = path.to_str().unwrap();
    let input = [flavor_graph(&[
        ("a", Some(6.0 / 44.0)),
        ("b", Some(1.0)),
        ("c", None),
    ])];

    let client = open(path, RUN);
    client.write(&input).unwrap();
    let before = dump(&client);
    assert_eq!(
        flavor_edges(&client),
        [
            flavor_edge("experience", "a", 6.0 / 44.0),
            flavor_edge("experience", "b", 1.0),
            flavor_edge("experience", "c", None),
        ]
    );
    assert_eq!(
        count(&client, "(:Fact)-[r]->(:Flavor) WHERE size(keys(r)) = 1"),
        1
    );
    drop(client);

    let client = open(path, "run-2");
    client.write(&input).unwrap();
    assert_eq!(dump(&client), before);
}

#[test]
fn one_of_several_values_is_deleted_and_another_one_is_added() {
    let input = |flavors: [&str; 3]| [fact_with(URL, flavors.map(flavor))];
    let client = client();
    client.write(&input(["cocoa", "earth", "pepper"])).unwrap();
    client.write(&input(["cocoa", "nuts", "pepper"])).unwrap();
    assert_eq!(
        edges(&client),
        [
            edge(URL, "experience", "Flavor cocoa"),
            edge(URL, "had_experience", "Flavor earth"),
            edge(URL, "experience", "Flavor nuts"),
            edge(URL, "experience", "Flavor pepper"),
        ]
    );
    let fact = typed(NodeType::Fact, URL);
    assert_eq!(
        deletions(&client),
        [deletion(RUN, &fact), deletion(RUN, "Flavor earth")]
    );
}

/// The type of the edge counts: the same country is not the one of the wrapper anymore.
#[test]
fn edges_of_different_types_between_the_same_nodes_are_independent() {
    let country = |edge_type| (edge_type, Node::new(NodeType::Country).with("v", "Cuba"));
    let client = client();
    client
        .write(&[fact_with(
            URL,
            [EdgeType::Wrapper, EdgeType::Filler].map(country),
        )])
        .unwrap();
    client
        .write(&[fact_with(
            URL,
            [EdgeType::Binder, EdgeType::Filler].map(country),
        )])
        .unwrap();
    assert_eq!(
        edges(&client),
        ["binder", "filler", "had_wrapper"].map(|v| edge(URL, v, "Country Cuba"))
    );
}

#[test]
fn the_last_edge_of_a_node_is_deleted() {
    const OTHER_URL: &str = "https://x.com/2";
    let other = || fact_with(OTHER_URL, [name("No. 2")]);
    let client = client();
    client
        .write(&[fact_with(URL, [name("No. 1")]), other()])
        .unwrap();

    // The first `Fact` is in the input, without any edge.
    let mut graph = other();
    graph.add_node(fact(URL));
    let client = next_run(client, "run-2");
    client.write(&[graph]).unwrap();
    assert_eq!(
        edges(&client),
        [
            edge(URL, "had_id", "CigarName No. 1"),
            edge(OTHER_URL, "id", "CigarName No. 2"),
        ]
    );
    // The nodes stay.
    assert_eq!(count(&client, "(:Fact)"), 2);
    assert_eq!(count(&client, "(:CigarName)"), 2);
    assert_eq!(count(&client, "()-[:nodeDeleted]->()"), 0);
}

/// Neither the edges of the other `Fact`s to a node of the input, nor the ones of a `Fact` that is
/// not in the input are deleted.
#[test]
fn edges_of_other_nodes_are_not_deleted() {
    const URLS: [&str; 3] = ["https://x.com/1", "https://x.com/2", "https://x.com/3"];
    let client = client();
    client
        .write(&URLS.map(|url| fact_with(url, [strength("Medium"), name("No. 2")])))
        .unwrap();

    // "Medium" is in the input, as the value of the second `Fact`.
    client
        .write(&[
            fact_with(URLS[0], [strength("Full"), name("No. 2")]),
            fact_with(URLS[1], [strength("Medium"), name("No. 2")]),
        ])
        .unwrap();
    let [full, medium] = ["CigarStrength Full", "CigarStrength Medium"];
    let expected = [
        edge(URLS[0], "id", "CigarName No. 2"),
        edge(URLS[0], "experience", full),
        edge(URLS[0], "had_experience", medium),
        edge(URLS[1], "id", "CigarName No. 2"),
        edge(URLS[1], "experience", medium),
        edge(URLS[2], "id", "CigarName No. 2"),
        edge(URLS[2], "experience", medium),
    ];
    assert_eq!(edges(&client), expected);
    let changed = typed(NodeType::Fact, URLS[0]);
    assert_eq!(
        deletions(&client),
        [deletion(RUN, medium), deletion(RUN, &changed)]
    );
}

#[test]
fn edges_of_a_node_in_several_graphs_are_united() {
    let client = client();
    let input = [
        fact_with(URL, [strength("Full")]),
        fact_with(URL, [flavor("cocoa"), flavor("earth")]),
    ];
    client.write(&input).unwrap();
    let before = dump(&client);
    client.write(&input).unwrap();
    assert_eq!(dump(&client), before);
    assert_eq!(count(&client, "()-[:had_experience]->()"), 0);

    client
        .write(&[
            fact_with(URL, [flavor("earth")]),
            fact_with(URL, [strength("Full")]),
        ])
        .unwrap();
    assert_eq!(
        edges(&client),
        [
            edge(URL, "experience", "CigarStrength Full"),
            edge(URL, "had_experience", "Flavor cocoa"),
            edge(URL, "experience", "Flavor earth"),
        ]
    );

    // A call has the full state of its nodes: the next one does not add to it.
    client.write(&input[..1]).unwrap();
    assert_eq!(
        edges(&client),
        [
            edge(URL, "experience", "CigarStrength Full"),
            edge(URL, "had_experience", "Flavor cocoa"),
            edge(URL, "had_experience", "Flavor earth"),
        ]
    );
}

#[test]
fn edges_of_a_review_are_deleted() {
    let input = |brands: &[&str]| {
        let mut graph = Graph::default();
        let fact = graph.add_node(fact(URL));
        let review = graph.add_node(node(NodeType::Review).0);
        graph.add_edge(EdgeType::TextInfo, fact, review);
        for brand in brands {
            let brand = graph.add_node(Node::new(NodeType::CigarBrand).with("v", *brand));
            graph.add_edge(EdgeType::Reviews, review, brand);
        }
        [graph]
    };
    let review = typed(NodeType::Review, URL);
    let reviews = |edge_type: &str, brand: &str| [review.clone(), edge_type.into(), brand.into()];
    let text_info = edge(URL, "textInfo", &review);

    let client = client();
    client.write(&input(&["Cohiba", "Partagas"])).unwrap();
    client.write(&input(&["Partagas"])).unwrap();
    assert_eq!(
        edges(&client),
        [
            text_info.clone(),
            reviews("had_reviews", "CigarBrand Cohiba"),
            reviews("reviews", "CigarBrand Partagas"),
        ]
    );
    client.write(&input(&[])).unwrap();
    assert_eq!(
        edges(&client),
        [
            text_info,
            reviews("had_reviews", "CigarBrand Cohiba"),
            reviews("had_reviews", "CigarBrand Partagas"),
        ]
    );
    // One record per commit and node.
    assert_eq!(
        deletions(&client),
        ["CigarBrand Cohiba", "CigarBrand Partagas", &review].map(|v| deletion(RUN, v))
    );
}

/// The `Fact` of a product has the brand without its family: the hierarchy above stays as it is.
#[test]
fn a_product_of_a_brand_keeps_the_hierarchy_of_the_brands() {
    const OWNER: &str = "https://x.com/owner";
    let node = |node_type, v: &str| Node::new(node_type).with("v", v);
    let brand = |v| node(NodeType::CigarBrand, v);

    let mut hierarchy = Graph::default();
    let owner = hierarchy.add_node(fact(OWNER));
    let family = hierarchy.add_node(node(NodeType::CigarBrandFamily, "Oliva"));
    hierarchy.add_edge(EdgeType::Id, owner, family);
    for v in ["Nub", "Oliva"] {
        let brand = hierarchy.add_node(brand(v));
        hierarchy.add_edge(EdgeType::Sub, family, brand);
    }
    let client = client();
    client.write(&[hierarchy]).unwrap();

    let brands = "MATCH (f:CigarBrandFamily)-[:sub]->(b:CigarBrand) RETURN f.v, b.v ORDER BY b.v";
    let expected = [["Oliva", "Nub"], ["Oliva", "Oliva"]];
    assert_eq!(texts(&client, brands), expected);
    let before = edge_properties(&client);

    let client = next_run(client, "run-2");
    client
        .write(&[fact_with(URL, [(EdgeType::Id, brand("Oliva"))])])
        .unwrap();
    assert_eq!(texts(&client, brands), expected);
    assert_eq!(count(&client, "()-[:sub]->()"), 2);
    assert_eq!(edge_properties(&client)[..before.len()], before);
    assert_eq!(count(&client, "()-[:edgeDeleted]->()"), 0);
    assert_eq!(count(&client, "(:CigarBrand)"), 2);
}

#[test]
fn a_call_that_only_deletes_or_restores_edges_creates_its_commit() {
    let all = [fact_with(URL, [name("1"), name("2"), name("3")])];
    let client = client();
    client.write(&all).unwrap();
    let nodes = count(&client, "(n)");

    let client = next_run(client, "run-2");
    client.write(&[fact_with(URL, [name("1")])]).unwrap();
    let records = "MATCH (c:Commit {idf: 'run-2'})-[r]->(n)
         WITH type(r) AS type, labels(n)[0] + coalesce(' ' + n.idf, '') AS node RETURN type, node ORDER BY node";
    let expected = [
        "CigarName 2".to_owned(),
        "CigarName 3".to_owned(),
        typed(NodeType::Fact, URL),
    ]
    .map(|idf| vec!["edgeDeleted".to_owned(), idf]);
    assert_eq!(texts(&client, records), expected);
    let identifiers = texts(
        &client,
        "MATCH ()-[r:edgeDeleted]->() RETURN DISTINCT r.identifier",
    );
    assert_eq!(identifiers.len(), 3);
    assert_eq!(
        count(&client, "()-[r:edgeDeleted]->() WHERE size(keys(r)) = 1"),
        3
    );

    let client = next_run(client, "run-3");
    client.write(&all).unwrap();
    assert_eq!(count(&client, "(:Commit {idf: 'run-3'})"), 1);
    assert_eq!(count(&client, "(:Commit {idf: 'run-3'})-[]->()"), 0);
    assert_eq!(count(&client, "(n)"), nodes + 2);
}

#[test]
fn created_nodes_are_linked_to_the_commit() {
    let ends = "MATCH (c:Commit)-[r]->(n)
         WITH c.idf AS run, type(r) AS type, labels(n)[0] + coalesce(' ' + n.idf, '') AS node
         RETURN run, type, node ORDER BY run, type, node";
    let link = |run: &str, edge: &str, idf: &str| [run, edge, idf].map(str::to_owned).to_vec();
    let fact = typed(NodeType::Fact, URL);

    let client = client();
    client
        .write(&[fact_with(URL, [name("1"), name("2")])])
        .unwrap();
    let first = [
        link(RUN, "nodeCreated", "CigarName 1"),
        link(RUN, "nodeCreated", "CigarName 2"),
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

    // The next run replaces a node, and adds its own commit.
    let client = next_run(client, "run-2");
    client
        .write(&[fact_with(URL, [name("1"), name("3")])])
        .unwrap();
    let second = [
        link("run-2", "edgeDeleted", "CigarName 2"),
        link("run-2", "edgeDeleted", &fact),
        link("run-2", "nodeCreated", "CigarName 3"),
    ];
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
        client.write(&[fact_with(URL, ends.clone())]).unwrap();
        // another call of the run
        let ends = ends.into_iter().chain([name("No. 3")]);
        client.write(&[fact_with(URL, ends)]).unwrap();
    }

    assert_eq!(
        stored_commits(&client),
        versions.map(|(run_id, git_sha)| map([
            (IDF, text(run_id)),
            ("createdAt", DbValue::Int(1_767_139_200)),
            ("gitSha", text(git_sha)),
        ]))
    );
    let price = typed(NodeType::Price, format!("{URL}Shop9.5EUR20").as_str());
    let fact = typed(NodeType::Fact, URL);
    assert_eq!(
        texts(
            &client,
            "MATCH (c:Commit)-[r]->(n)
             WITH c.idf AS run, c.gitSha AS sha, type(r) AS type, labels(n)[0] + coalesce(' ' + n.idf, '') AS node
             RETURN sha, type, node ORDER BY run, type, node"
        ),
        [
            ["e19b6ce", "nodeCreated", "CigarName No. 2"],
            ["e19b6ce", "nodeCreated", "CigarName No. 3"],
            ["e19b6ce", "nodeCreated", "CigarName run-1"],
            ["e19b6ce", "nodeCreated", &fact],
            ["e19b6ce", "nodeCreated", &price],
            ["450f8b3", "edgeDeleted", "CigarName No. 3"],
            ["450f8b3", "edgeDeleted", "CigarName run-1"],
            ["450f8b3", "edgeDeleted", &fact],
            ["450f8b3", "nodeCreated", "CigarName run-2"],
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
    let price = format!("{URL}Shop9.5EUR20");
    assert_eq!(
        rows(
            &client,
            "MATCH (:Commit {idf: 'run-2'})-[r:nodeUpdated]->(n)
             RETURN n.idf, r.createdAt, r.lastCheckedAt ORDER BY n.idf"
        ),
        [
            vec![text(URL), DbValue::Int(1), DbValue::Null],
            vec![text(&price), DbValue::Null, DbValue::Int(1)],
        ]
    );
    let stored_fact = fact(URL).with("createdAt", 2);
    assert_eq!(
        stored(&client, NodeType::Fact),
        [expected(&stored_fact, URL)]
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
    client
        .write(&[fact_with(URL, [name("1"), name("2")])])
        .unwrap();
    assert_eq!(
        texts(
            &client,
            "MATCH (a:Fact)-[r:id]->(b:CigarName) RETURN a.idf, b.idf ORDER BY a.idf, b.idf"
        ),
        [(URL, "1"), (URL, "2"), (OTHER_URL, "2")].map(|(url, v)| [url.to_owned(), v.to_owned()])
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

/// The calls are split by the `Fact`s: each has the full state of its nodes.
#[test]
fn order_and_split_of_the_input_do_not_matter() {
    let items = [URL, "https://x.com/2"].map(|url| {
        let mut graphs = full_input();
        for graph in &mut graphs {
            graph.nodes[0] = fact(url);
        }
        graphs
    });
    let input = items.concat();
    let backwards: Vec<_> = input.iter().rev().map(reversed).collect();
    let joined_input = [joined(&input)];
    let by_fact = items.each_ref().map(|graphs| [joined(graphs)]);

    let mut first = client();
    first.write(&input).unwrap();
    let before = dump(&first);
    for run_id in [RUN, "run-2"] {
        first = next_run(first, run_id);
        first.write(&backwards).unwrap();
        first.write(&joined_input).unwrap();
        for graphs in by_fact.iter().rev() {
            first.write(graphs).unwrap();
        }
        assert_eq!(dump(&first), before);
    }

    // They create the same data as well.
    for calls in [
        vec![&backwards[..]],
        vec![&joined_input[..]],
        by_fact.iter().rev().map(|v| &v[..]).collect(),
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
    // The store has no constraint that would reject a second node of a type without `idf`.
    let input = |info| {
        let ends = [name("1"), (EdgeType::Media, image(Some(info)))];
        fact_with(URL, ends.into_iter().chain(flags()))
    };
    let client = client();
    client.write(&[input("front")]).unwrap();
    let before = dump(&client);

    // The queries do not rely on the client to skip the stored nodes: `CREATE_NODES` keeps their
    // values, and `UPDATE_NODES` skips the equal ones.
    let same = [input("front")];
    let mut graph = input("back");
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
        // there are no deleted ones
        store.restore_edges(kind, edges).unwrap();
    }
    drop(store);
    assert_eq!(dump(&client), before);

    // `delete_edges` skips the deleted ones, and records them once.
    let deleted = input.edges.iter().map(|(&kind, edges)| {
        let edges = edges
            .iter()
            .map(|&(from, to, weight)| (from.map(str::to_owned), to.map(str::to_owned), weight));
        (kind, edges.collect())
    });
    let deleted: StoredEdges = deleted.collect();
    let delete = || client.store.lock().unwrap().delete_edges(RUN, &deleted);
    delete().unwrap();
    let after = dump(&client);
    assert_ne!(after, before);
    delete().unwrap();
    assert_eq!(dump(&client), after);
}

#[test]
fn empty_input_writes_nothing() {
    let client = client();
    client.write(&[]).unwrap();
    assert_eq!(dump(&client), Vec::<String>::new());
}

/// A database with an active and a deleted edge of each `media` and `experience`, the graphs that
/// are its current state, and the ones that fail in the next run: they create nodes, update one,
/// and create, delete and restore edges.
fn failing_input(client: Client) -> (Client, Vec<Graph>, Vec<Graph>) {
    let image = |id: u8, info: &str| {
        let url = format!("https://example.com/{id}");
        let node = Node::new(NodeType::Image).with("url", url);
        (EdgeType::Media, node.with("info", info))
    };
    let gauge = (
        EdgeType::Shape,
        Node::new(NodeType::RingGauge).with("v", 52),
    );
    let stored = vec![fact_with(
        URL,
        [price(1.0, 1), image(1, "a"), image(2, "b")],
    )];
    client.write(&[fact_with(URL, [flavor("nuts")])]).unwrap();
    client.write(&stored).unwrap();
    let input = vec![
        fact_with("https://x.com/2", [name("No. 3")]),
        fact_with(URL, [price(2.0, 1), image(2, "a"), gauge, flavor("nuts")]),
    ];
    (next_run(client, "run-2"), stored, input)
}

#[test]
fn failure_of_any_operation_leaves_the_graph_intact() {
    let (client, _, input) = failing_input(client());
    // They would not pass the constraint below.
    rows(&client, "MATCH ()-[r:edgeDeleted]->() DELETE r");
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
            "()-[r:had_media]-() REQUIRE r.identifier IS :: INTEGER",
            "delete the edges",
        ),
        (
            "()-[r:edgeDeleted]-() REQUIRE r.identifier IS :: INTEGER",
            "record the deleted edges",
        ),
        (
            "()-[r:experience]-() REQUIRE r.identifier IS :: INTEGER",
            "restore the edges",
        ),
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
    assert_eq!(count(&client, "()-[:had_media]->()"), 1);
    assert_eq!(count(&client, "()-[:experience]->()"), 1);
}

/// The panic leaves the transaction open and the lock poisoned.
#[test]
fn panic_at_any_point_leaves_the_graph_intact() {
    let left = Arc::new(AtomicUsize::new(usize::MAX));
    let calls = Arc::clone(&left);
    let clock = move || {
        let left = calls.fetch_sub(1, Ordering::Relaxed);
        assert!(left > 0, "the clock fails");
        UNIX_EPOCH + NOW
    };
    let client = Client::open_with_clock(IN_MEMORY, RUN, GIT_SHA, Box::new(clock)).unwrap();
    let (client, stored, input) = failing_input(client);
    let before = dump(&client);

    // The time is read for the `Commit`, 4 created nodes, 1 updated node, 3 nodes that lose an
    // edge and 3 created edges.
    for calls in 0..12 {
        left.store(calls, Ordering::Relaxed);
        let result = catch_unwind(AssertUnwindSafe(|| client.write(&input)));
        assert!(result.is_err(), "{calls}: {result:?}");
        assert!(client.store.is_poisoned());

        left.store(usize::MAX, Ordering::Relaxed);
        client.write(&stored).unwrap();
        assert_eq!(dump(&client), before, "{calls}");
    }
    left.store(12, Ordering::Relaxed);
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
    let labels = NodeType::ALL.iter().filter(|v| v.has_idf());
    for label in labels.map(|v| v.as_str()).chain([COMMIT]) {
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

/// The number of the reads of the store.
fn reads(plan: &PlanNode) -> u64 {
    let own = plan.metrics.as_ref().map_or(0, |v| v.db_hits);
    own + plan.executed_children().map(reads).sum::<u64>()
}

/// Many nodes can share an end node, e.g. the placeholder of a missing image, while the most end
/// nodes of the same type have one edge only. `EXPLAIN` does not show the difference: `relate`
/// chooses the node to start from when it runs the query, by the average number of edges.
#[test]
fn writing_an_edge_does_not_read_the_ones_of_the_other_nodes() {
    let shared = |name: &str| format!("https://example.com/{name}");
    let images = |fact: usize, names: &[&str]| {
        let own = names[..3].iter().map(|v| shared(&format!("{fact}/{v}")));
        let urls = own.chain(names[3..].iter().map(|v| shared(v)));
        let ends = urls.map(|url| (EdgeType::Media, Node::new(NodeType::Image).with("url", url)));
        fact_with(&format!("https://x.com/{fact}"), ends)
    };
    let kind = (NodeType::Fact, EdgeType::Media, NodeType::Image);
    let reads_with = |facts: usize| {
        let client = client();
        for names in [["1", "2", "3", "old"], ["4", "5", "6", "new"]] {
            let graphs: Vec<_> = (1..=facts).map(|fact| images(fact, &names)).collect();
            client.write(&graphs).unwrap();
        }
        client.write(&[images(0, &["1", "2", "3"])]).unwrap();
        let mut store = client.store.lock().unwrap();
        [
            (DELETE_EDGES, 1, "new"),
            (RESTORE_EDGES, 1, "old"),
            (CREATE_EDGES, 0, "new"),
        ]
        .map(|(template, fact, image)| {
            let row = map([
                ("from", text(&format!("https://x.com/{fact}"))),
                ("to", text(&shared(image))),
                ("identifier", text("x")),
            ]);
            let query = format!("PROFILE {}", edge_query(template, kind));
            let rows = BTreeMap::from([("rows".to_owned(), list([row].into_iter()))]);
            let result = store.connection.query_with_params(&query, rows).unwrap();
            assert_eq!(result.stats.relationships_created, 1, "{query}");
            reads(result.plan_root().unwrap())
        })
    };
    let few = reads_with(10);
    assert!(few.iter().all(|&v| v > 0), "{few:?}");
    assert_eq!(reads_with(200), few);
}

/// All `Fact`s with a flag share its only node.
#[test]
fn writing_an_edge_to_a_node_without_idf_does_not_read_the_other_ones() {
    let url = |fact: usize| format!("https://x.com/{fact}");
    let reads_with = |facts: usize| {
        let client = client();
        let with_flags = |fact| fact_with(&url(fact), flags().into_iter().chain([name("1")]));
        let without = |fact| fact_with(&url(fact), [name("1")]);
        let mut graphs: Vec<_> = (1..=facts).map(with_flags).collect();
        graphs.push(without(0));
        client.write(&graphs).unwrap();
        client.write(&[without(1)]).unwrap();

        // The first `Fact` has lost the flags, the second one has them.
        let client = next_run(client, "run-2");
        let mut store = client.store.lock().unwrap();
        store.merge_commit("run-2", GIT_SHA).unwrap();
        let mut reads_of = |query: String, fact: usize| {
            let row = map([
                ("from", text(&url(fact))),
                ("to", DbValue::Null),
                (IDF, DbValue::Null),
                ("identifier", text("x")),
            ]);
            let parameters = BTreeMap::from([
                ("rows".to_owned(), list([row].into_iter())),
                ("runID".to_owned(), text("run-2")),
            ]);
            let query = format!("PROFILE {query}");
            let result = store
                .connection
                .query_with_params(&query, parameters)
                .unwrap();
            assert_eq!(result.stats.relationships_created, 1, "{query}");
            reads(result.plan_root().unwrap())
        };
        flags().map(|(edge_type, flag)| {
            let label = flag.r#type.parse().unwrap();
            let kind = (NodeType::Fact, edge_type, label);
            [
                reads_of(edge_query(DELETE_EDGES, kind), 2),
                reads_of(edge_query(RESTORE_EDGES, kind), 1),
                reads_of(edge_query(CREATE_EDGES, kind), 0),
                reads_of(node_query(RECORD_DELETED_EDGES, label), 2),
            ]
        })
    };
    let few = reads_with(10);
    assert!(few.iter().flatten().all(|&v| v > 0), "{few:?}");
    assert_eq!(reads_with(200), few);
}

#[test]
fn queries_do_not_scan_the_store() {
    let client = client();
    client.write(&full_input()).unwrap();
    let nodes = NodeType::ALL.iter().flat_map(|&label| {
        [
            FIND_NODES,
            CREATE_NODES,
            UPDATE_NODES,
            FIND_EDGES,
            RECORD_DELETED_EDGES,
        ]
        .map(|template| node_query(template, label))
    });
    let edges = model_edges().into_iter().flat_map(|kind| {
        [CREATE_EDGES, DELETE_EDGES, RESTORE_EDGES].map(|template| edge_query(template, kind))
    });
    // The label of a type without `idf` has a single node.
    let is_single_node = |operator: &str| {
        let mut labels = NodeType::ALL.iter().filter(|v| !v.has_idf());
        operator.starts_with("NodeByLabelScan ")
            && labels.any(|label| operator.contains(&format!(":{label})")))
    };
    for query in nodes.chain(edges).chain([MERGE_COMMIT.to_owned()]) {
        let operators = operators(&client, &query);
        assert!(
            operators
                .iter()
                .all(|v| !v.contains("Scan") || is_single_node(v)),
            "{query}: {operators:#?}"
        );
    }
    // The check recognises a scan.
    let scan = operators(&client, "MATCH (n:Image) WHERE n.info = 'x' RETURN n");
    assert!(scan.iter().any(|v| v.contains("Scan")), "{scan:#?}");
}
