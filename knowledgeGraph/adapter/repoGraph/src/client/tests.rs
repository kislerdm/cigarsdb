//! The tests query the database of the client directly: the stored data are not readable through
//! the public API yet.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use relate::PlanNode;

use super::*;
use crate::error::ValidationError;
use crate::fixtures::{URL, graph, node};
use crate::graph::{Edge, Node};
use crate::model::EDGES;
use crate::validate::validate;

const RUN: &str = "run-1";
const NOW: Duration = Duration::from_millis(1_767_139_200_123);
const IMAGE_URL: &str = "https://example.com/1";

fn open(path: &str, run_id: &str) -> Client {
    Client::open_with_clock(path, run_id, Box::new(|| UNIX_EPOCH + NOW)).unwrap()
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
    let mut store = client.store.lock().unwrap();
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

#[test]
fn requires_the_arguments() {
    for (path, run_id, argument) in [
        ("", RUN, "path"),
        (IN_MEMORY, "", "runID"),
        (" ", RUN, "path"),
    ] {
        assert_eq!(
            Client::open(path, run_id).unwrap_err(),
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
    let error = Client::open(below_a_file.to_str().unwrap(), RUN).unwrap_err();
    assert!(matches!(error, OpenError::Storage { .. }), "{error:?}");

    let not_a_database = dir.path().join("text.rl");
    std::fs::copy(&file, &not_a_database).unwrap();
    let error = Client::open(not_a_database.to_str().unwrap(), RUN).unwrap_err();
    assert!(matches!(error, OpenError::Storage { .. }), "{error:?}");
    assert_eq!(std::fs::read_to_string(&not_a_database).unwrap(), "text");

    let directory = dir.path().join("db");
    let path = directory.to_str().unwrap().to_owned();
    assert_eq!(
        Client::open(&path, RUN).unwrap_err(),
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
        Client::open(path, RUN).unwrap_err(),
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
            let edges = "WHERE type(r) <> 'nodeCreated' AND type(r) <> 'edgeCreated'";
            assert_eq!(
                count(&client, &format!("()-[r]->() {edges}")),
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
fn nodes_with_the_same_idf_are_merged() {
    let other_fact = fact(URL)
        .with("uuid", "019b7a2c-5d1e-7c3a-9f00-ffffffffffff")
        .with("createdAt", 1)
        .with("gitSha", "other");
    let with_fact = |fact: Node, v: &str| {
        let mut graph = fact_with(URL, [name(v)]);
        graph.nodes[0] = fact;
        graph
    };
    let client = client();
    // In one call, and in the next one.
    client
        .write(&[
            with_fact(fact(URL), "No. 1"),
            with_fact(other_fact.clone(), "No. 1"),
        ])
        .unwrap();
    client.write(&[with_fact(other_fact, "No. 2")]).unwrap();

    assert_eq!(
        stored(&client, NodeType::Fact),
        [expected(&fact(URL), &format!("Fact{URL}"))]
    );
    assert_eq!(count(&client, "(:Fact)-[:id]->(:CigarName)"), 2);
    assert_eq!(count(&client, "()-[:nodeUpdated]->()"), 0);
}

#[test]
fn same_idf_of_different_types_is_not_merged() {
    let client = client();
    let series = Node::new(NodeType::CigarSeries).with("v", "X");
    let graph = fact_with(URL, [name("X"), (EdgeType::Id, series)]);
    client.write(&[graph]).unwrap();
    // The model has no such types yet, hence the value is set directly.
    rows(&client, "MATCH (n:CigarSeries) SET n.idf = 'CigarNameX'");
    client
        .write(&[fact_with("https://x.com/2", [name("X")])])
        .unwrap();
    assert_eq!(
        count(&client, "(:Fact)-[:id]->(:CigarName {idf: 'CigarNameX'})"),
        2
    );
    assert_eq!(count(&client, "(:Fact)-[:id]->(:CigarSeries)"), 1);
}

#[test]
fn changed_text_and_info_are_updated() {
    for (edge_type, node_type, property) in [
        (EdgeType::TextInfo, NodeType::Description, "v"),
        (EdgeType::TextInfo, NodeType::Review, "v"),
        (EdgeType::Media, NodeType::Image, "info"),
        (EdgeType::Media, NodeType::Video, "info"),
    ] {
        let (first, idf) = node(node_type);
        let versions = ["second", "third"].map(|v| first.clone().with(property, v));
        let input = |node: &Node| [fact_with(URL, [(edge_type, node.clone())])];

        let mut client = client();
        client.write(&input(&first)).unwrap();
        // Two updates in one run, both are preserved.
        client = next_run(client, "run-2");
        for version in &versions {
            client.write(&input(version)).unwrap();
            client.write(&input(version)).unwrap();
        }

        assert_eq!(stored(&client, node_type), [expected(&versions[1], &idf)]);
        let updates = rows(
            &client,
            &format!(
                "MATCH (c:Commit)-[r:nodeUpdated]->(n:{node_type})
                 RETURN c.idf, r.identifier, properties(r) ORDER BY r.identifier"
            ),
        );
        assert_eq!(updates.len(), 2, "{updates:?}");
        for (row, previous) in updates.iter().zip([&first, &versions[0]]) {
            let identifier = row[1].as_string().unwrap();
            assert_eq!(row[0], text("run-2"));
            let previous = previous.clone().with("identifier", identifier);
            assert_eq!(row[2], expected(&previous, &idf));
        }
    }
}

#[test]
fn info_is_kept_if_it_is_not_provided() {
    let input = |info| [fact_with(URL, [(EdgeType::Media, image(info))])];
    let idf = format!("Image{IMAGE_URL}");
    let client = client();

    client.write(&input(None)).unwrap();
    client.write(&input(Some("front"))).unwrap();
    assert_eq!(
        stored(&client, NodeType::Image),
        [expected(&image(Some("front")), &idf)]
    );
    // The previous properties have no `info`.
    let previous = "()-[r:nodeUpdated]->(:Image) WHERE r.info IS NULL AND r.url IS NOT NULL";
    assert_eq!(count(&client, previous), 1);

    let before = dump(&client);
    client.write(&input(None)).unwrap();
    assert_eq!(dump(&client), before);
}

#[test]
fn mutations_are_linked_to_the_commit() {
    let ends =
        "MATCH (c:Commit)-[r]->(n) RETURN c.idf, type(r), n.idf ORDER BY c.idf, type(r), n.idf";
    let link = |run: &str, edge: &str, idf: &str| [run, edge, idf].map(str::to_owned).to_vec();
    let fact = format!("Fact{URL}");

    let client = client();
    client
        .write(&[fact_with(URL, [name("1"), name("2")])])
        .unwrap();
    let first = [
        link(RUN, "edgeCreated", "CigarName1"),
        link(RUN, "edgeCreated", "CigarName2"),
        link(RUN, "edgeCreated", &fact),
        link(RUN, "nodeCreated", "CigarName1"),
        link(RUN, "nodeCreated", "CigarName2"),
        link(RUN, "nodeCreated", &fact),
    ];
    assert_eq!(texts(&client, ends), first);
    assert_eq!(
        stored_commits(&client),
        [map([
            (IDF, text(RUN)),
            ("createdAt", DbValue::Int(1_767_139_200))
        ])]
    );

    // The next run adds a node and an edge, and its own commit.
    let client = next_run(client, "run-2");
    client
        .write(&[fact_with(URL, [name("1"), name("3")])])
        .unwrap();
    let second = [
        link("run-2", "edgeCreated", "CigarName3"),
        link("run-2", "edgeCreated", &fact),
        link("run-2", "nodeCreated", "CigarName3"),
    ];
    assert_eq!(texts(&client, ends), [&first[..], &second[..]].concat());
    assert_eq!(stored_commits(&client).len(), 2);
}

#[test]
fn calls_of_one_run_share_the_commit() {
    let client = client();
    client.write(&[fact_with(URL, [name("1")])]).unwrap();
    client.write(&[fact_with(URL, [name("2")])]).unwrap();
    assert_eq!(stored_commits(&client).len(), 1);
    assert_eq!(count(&client, "(:Commit)-[:nodeCreated]->()"), 3);
    // One edge per run and node, although the `Fact` got an edge in both calls.
    assert_eq!(count(&client, "(:Commit)-[:edgeCreated]->(:Fact)"), 1);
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
fn repeated_queries_change_nothing() {
    let client = client();
    client
        .write(&[fact_with(
            URL,
            [name("1"), (EdgeType::Media, image(Some("front")))],
        )])
        .unwrap();
    let before = dump(&client);

    // The queries do not rely on the client to skip the stored nodes: they keep the first values.
    let mut graph = fact_with(URL, [name("1"), (EdgeType::Media, image(Some("back")))]);
    graph.nodes[0] = fact(URL).with("gitSha", "other");
    let input = [graph];
    let graphs = check(&input).unwrap();
    let input = Input::new(&graphs);
    let mut store = client.store.lock().unwrap();
    store.merge_commit(RUN).unwrap();
    for (&label, nodes) in &input.nodes {
        let nodes: Vec<_> = nodes.values().copied().collect();
        store.create_nodes(RUN, label, &nodes).unwrap();
    }
    let info = Value::from("front");
    let idf = format!("Image{IMAGE_URL}");
    store
        .update_nodes(RUN, NodeType::Image, "info", &[(&idf, &info)])
        .unwrap();
    let edges: BTreeMap<_, Vec<_>> = input
        .edges
        .iter()
        .map(|(&kind, edges)| (kind, edges.iter().copied().collect()))
        .collect();
    for (&kind, edges) in &edges {
        store.create_edges(kind, edges).unwrap();
    }
    store.record_edges(RUN, &edges).unwrap();
    drop(store);
    assert_eq!(dump(&client), before);
}

#[test]
fn empty_input_writes_nothing() {
    let client = client();
    client.write(&[]).unwrap();
    assert_eq!(dump(&client), Vec::<String>::new());
}

#[test]
fn failure_of_the_database_leaves_the_graph_intact() {
    let price = |v: f64| {
        let node = node(NodeType::Price).0.with("v", v);
        fact_with(URL, [(EdgeType::Price, node), name("No. 2")])
    };
    let client = client();
    client.write(&[price(1.0)]).unwrap();
    // The second price of the shop fails, after the other nodes were written.
    rows(
        &client,
        "CREATE CONSTRAINT one_price FOR (n:Price) REQUIRE n.shopName IS UNIQUE",
    );
    let before = dump(&client);

    let input = [fact_with("https://x.com/2", [name("No. 3")]), price(2.0)];
    let error = client.write(&input).unwrap_err();
    let WriteError::Storage { operation, reason } = &error else {
        unreachable!("wrong error: {error:?}")
    };
    assert_eq!(*operation, "write the nodes");
    assert!(!reason.is_empty() && !reason.contains("MERGE"), "{reason}");
    assert_eq!(dump(&client), before);

    // The client is usable after the failure.
    rows(&client, "DROP CONSTRAINT one_price");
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
    let client: Arc<dyn GraphRepository> = Arc::new(client());
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let client = Arc::clone(&client);
            std::thread::spawn(move || client.write(&full_input()))
        })
        .collect();
    for thread in threads {
        thread.join().unwrap().unwrap();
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
    let node = |template: &str| {
        template
            .replace("{label}", NodeType::Image.as_str())
            .replace("{property}", "info")
    };
    let kind = (NodeType::Fact, EdgeType::Manufacturing, NodeType::Country);
    for query in [
        node(FIND_NODES),
        node(CREATE_NODES),
        node(UPDATE_NODES),
        node(RECORD_EDGES),
        edge_query(FIND_EDGES, kind),
        edge_query(CREATE_EDGES, kind),
        MERGE_COMMIT.to_owned(),
    ] {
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
