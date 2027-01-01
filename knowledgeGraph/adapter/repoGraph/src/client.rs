//! The client that merges the graphs into the database.

#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use relate::{Connection, Database, ErrorStage, Value as DbValue, error_info};
use uuid::{ContextV7, Timestamp, Uuid};

use crate::error::{OpenError, WriteError};
use crate::graph::{Graph, Value};
use crate::model::{COMMIT, DELETED_EDGE_PREFIX, EDGES, EdgeType, IDF, NodeType};
use crate::validate::{ValidGraph, ValidNode, check};

/// The path of a database that is kept in memory only, and is lost with the client.
const IN_MEMORY: &str = ":memory:";

/// Stores the graphs. The apps depend on it to be tested with a fake.
pub trait GraphRepository: Send + Sync {
    /// Merges all graphs in a single transaction, or none of them.
    ///
    /// The nodes are merged by their type and `idf`, or by the type alone if it has no key values:
    /// a new one is created, and a stored one gets the properties of the input. A property that the
    /// input does not have is removed.
    ///
    /// The input has the full current state of its nodes: a stored edge that starts at one of them,
    /// and that no graph of the call has, is marked as deleted, and is restored when it returns. An
    /// edge with another weight is another edge.
    /// Hence all edges of a node have to be in the same call: a second call with other edges of
    /// the node deletes the ones of the first call. The nodes that are not in the input keep their
    /// edges, and nodes are never deleted.
    ///
    /// Repeating the call with the same input changes nothing.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Invalid`] if a graph does not follow the data model, two nodes with
    /// the same type and `idf` have different properties, or two edges of the same type between the
    /// same nodes have different weights, and [`WriteError::Storage`] if the database fails.
    fn write(&self, graphs: &[Graph]) -> Result<(), WriteError>;
}

/// The client to the graph database of a single execution.
///
/// A database has one client at a time. The client can be shared between threads, the concurrent
/// calls are executed one after another. Every call blocks the thread.
pub struct Client {
    run_id: String,
    git_sha: String,
    store: Mutex<Store>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("run_id", &self.run_id)
            .field("git_sha", &self.git_sha)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// Opens the database, and creates it if it does not exist.
    ///
    /// `path` is the location of the `.rl` file, or `:memory:` to keep the data in memory only.
    /// `run_id` identifies the execution: its `Commit` records the created and updated nodes, and
    /// the deleted edges.
    /// `git_sha` is the version of the app, stored in the `Commit`.
    ///
    /// # Errors
    ///
    /// Returns [`OpenError`] if an argument is empty, or the database cannot be opened.
    pub fn open(path: &str, run_id: &str, git_sha: &str) -> Result<Self, OpenError> {
        Self::open_with_clock(path, run_id, git_sha, Box::new(SystemTime::now))
    }

    fn open_with_clock(
        path: &str,
        run_id: &str,
        git_sha: &str,
        now: Now,
    ) -> Result<Self, OpenError> {
        for (argument, value) in [("path", path), ("runID", run_id), ("gitSha", git_sha)] {
            if value.trim().is_empty() {
                return Err(OpenError::MissingArgument { argument });
            }
        }
        // Any other path would be created as a directory.
        if path != IN_MEMORY && Path::new(path).extension().is_none_or(|v| v != "rl") {
            return Err(OpenError::NotRlFile {
                path: path.to_owned(),
            });
        }
        let store = Store::open(path, now).map_err(|error| match error.unlocated() {
            relate::Error::Locked(_) => OpenError::Locked {
                path: path.to_owned(),
            },
            error => OpenError::Storage {
                path: path.to_owned(),
                reason: reason(error),
            },
        })?;
        Ok(Self {
            run_id: run_id.to_owned(),
            git_sha: git_sha.to_owned(),
            store: Mutex::new(store),
        })
    }
}

impl GraphRepository for Client {
    fn write(&self, graphs: &[Graph]) -> Result<(), WriteError> {
        let graphs = check(graphs)?;
        let input = Input::new(&graphs);
        // The store recovers from a panic of another thread on its own, see `Store::write`.
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        store.write(&self.run_id, &self.git_sha, &input)
    }
}

/// The start node's type, the edge's type and the end node's type.
type EdgeKind = (NodeType, EdgeType, NodeType);

/// `idf` of a node, or `None` if its type has none, see [`NodeType::has_idf`]. Nodes of other types
/// can have the same: it identifies a node only together with the type.
type Idf<'a> = Option<&'a str>;

/// What tells the edges of an [`EdgeKind`] apart: `idf` of the start and end nodes, and the weight.
/// An edge with another weight is another edge: both are stored, and only one of them is active.
type EdgeKey<'a> = (Idf<'a>, Idf<'a>, Option<Weight>);

type StoredEdges = BTreeMap<EdgeKind, BTreeSet<StoredEdgeKey>>;

/// [`EdgeKey`] as it is read from the database.
type StoredEdgeKey = (Option<String>, Option<String>, Option<Weight>);

/// The weight of an edge. It is finite, hence ordered: the validation rejects any other.
#[derive(Debug, Clone, Copy)]
struct Weight(f64);

impl Ord for Weight {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.partial_cmp(&other.0).unwrap_or(Ordering::Equal)
    }
}

impl PartialOrd for Weight {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Weight {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Weight {}

/// The distinct nodes and edges of all graphs. The nodes with the same type and `idf` are equal.
///
/// The sets are ordered, so that the same input is always written in the same order.
#[derive(Default)]
struct Input<'a> {
    nodes: BTreeMap<NodeType, BTreeMap<Idf<'a>, &'a ValidNode<'a>>>,
    edges: BTreeMap<EdgeKind, BTreeSet<EdgeKey<'a>>>,
}

impl<'a> Input<'a> {
    fn new(graphs: &'a [ValidGraph<'a>]) -> Self {
        let mut input = Self::default();
        for graph in graphs {
            for node in &graph.nodes {
                let nodes = input.nodes.entry(node.node_type).or_default();
                nodes.entry(node.idf.as_deref()).or_insert(node);
            }
            for edge in &graph.edges {
                let (from, to) = (&graph.nodes[edge.from], &graph.nodes[edge.to]);
                input
                    .edges
                    .entry((from.node_type, edge.edge_type, to.node_type))
                    .or_default()
                    .insert((
                        from.idf.as_deref(),
                        to.idf.as_deref(),
                        edge.weight.map(Weight),
                    ));
            }
        }
        input
    }
}

/// What has to be written to have the input stored.
#[derive(Default)]
struct Changes<'a> {
    created: BTreeMap<NodeType, Vec<&'a ValidNode<'a>>>,
    updated: BTreeMap<NodeType, Vec<&'a ValidNode<'a>>>,
    created_edges: BTreeMap<EdgeKind, Vec<EdgeKey<'a>>>,
    deleted_edges: StoredEdges,
    restored_edges: BTreeMap<EdgeKind, Vec<EdgeKey<'a>>>,
}

impl Changes<'_> {
    fn is_empty(&self) -> bool {
        self.created.is_empty()
            && self.updated.is_empty()
            && self.created_edges.is_empty()
            && self.deleted_edges.is_empty()
            && self.restored_edges.is_empty()
    }
}

type Now = Box<dyn Fn() -> SystemTime + Send>;

/// The source of the timestamps and identifiers.
struct Clock {
    now: Now,
    context: ContextV7,
}

impl Clock {
    fn since_epoch(&self) -> std::time::Duration {
        (self.now)().duration_since(UNIX_EPOCH).unwrap_or_default()
    }

    /// Unix epoch in seconds.
    fn timestamp(&self) -> i64 {
        i64::try_from(self.since_epoch().as_secs()).unwrap_or(i64::MAX)
    }

    /// A new uuidV7. The identifiers are ordered by their creation.
    fn identifier(&self) -> DbValue {
        let now = self.since_epoch();
        let timestamp = Timestamp::from_unix(&self.context, now.as_secs(), now.subsec_nanos());
        text(&Uuid::new_v7(timestamp).to_string())
    }
}

/// The open database with its only connection.
struct Store {
    connection: Connection,
    clock: Clock,
    /// Keeps the background work of the database, e.g. the checkpoints, running.
    _database: Database,
}

impl Store {
    fn open(path: &str, now: Now) -> relate::Result<Self> {
        /// The index behind the constraint serves the lookups by `idf`.
        const UNIQUE_IDF: &str = "CREATE CONSTRAINT {label}_idf IF NOT EXISTS
            FOR (n:{label}) REQUIRE n.idf IS UNIQUE";

        let database = Database::open(path)?;
        let mut connection = database.connect()?;
        connection.begin()?;
        let labels = NodeType::ALL.iter().filter(|v| v.has_idf());
        for label in labels.map(|v| v.as_str()).chain([COMMIT]) {
            connection.query(&UNIQUE_IDF.replace("{label}", label))?;
        }
        connection.commit()?;
        Ok(Self {
            connection,
            clock: Clock {
                now,
                context: ContextV7::new(),
            },
            _database: database,
        })
    }

    /// Merges the input in a single transaction.
    fn write(&mut self, run_id: &str, git_sha: &str, input: &Input<'_>) -> Result<(), WriteError> {
        // A panic in the previous call can leave its transaction open.
        self.rollback();
        self.connection
            .begin()
            .map_err(|error| storage_error("begin the transaction", &error))?;
        let result = self.merge(run_id, git_sha, input).and_then(|()| {
            self.connection
                .commit()
                .map(drop)
                .map_err(|error| storage_error("commit the transaction", &error))
        });
        if result.is_err() {
            self.rollback();
        }
        result
    }

    /// Ends the open transaction, if there is one. If it fails, the next `begin` reports it.
    fn rollback(&mut self) {
        if self.connection.in_transaction() {
            let _ = self.connection.rollback();
        }
    }

    fn merge(&mut self, run_id: &str, git_sha: &str, input: &Input<'_>) -> Result<(), WriteError> {
        let changes = self.find_changes(input)?;
        if changes.is_empty() {
            return Ok(());
        }
        self.merge_commit(run_id, git_sha)?;
        for (&label, nodes) in &changes.created {
            self.create_nodes(run_id, label, nodes)?;
        }
        for (&label, nodes) in &changes.updated {
            self.update_nodes(run_id, label, nodes)?;
        }
        self.delete_edges(run_id, &changes.deleted_edges)?;
        // These edges are not recorded against the commit: `edgeCreated` exists in the vault only.
        for (&kind, edges) in &changes.restored_edges {
            self.restore_edges(kind, edges)?;
        }
        for (&kind, edges) in &changes.created_edges {
            self.create_edges(kind, edges)?;
        }
        Ok(())
    }

    /// Compares the input with the stored data.
    fn find_changes<'a>(&mut self, input: &Input<'a>) -> Result<Changes<'a>, WriteError> {
        let mut changes = Changes::default();
        for (&label, nodes) in &input.nodes {
            let stored = self.find_nodes(label, nodes.keys())?;
            for (&idf, &node) in nodes {
                let target = match stored.get(&idf.map(str::to_owned)) {
                    None => &mut changes.created,
                    Some(properties) if *properties != db_properties(node) => &mut changes.updated,
                    Some(_) => continue,
                };
                target.entry(label).or_default().push(node);
            }
        }
        let (mut active, deleted) = self.find_edges(input)?;
        for (&kind, edges) in &input.edges {
            for &key in edges {
                let (from, to, weight) = key;
                let stored = (from.map(str::to_owned), to.map(str::to_owned), weight);
                // What is left in `active` is not in the input.
                if active.get_mut(&kind).is_some_and(|v| v.remove(&stored)) {
                    continue;
                }
                let is_deleted = deleted.get(&kind).is_some_and(|v| v.contains(&stored));
                let target = if is_deleted {
                    &mut changes.restored_edges
                } else {
                    &mut changes.created_edges
                };
                target.entry(kind).or_default().push(key);
            }
        }
        active.retain(|_, edges| !edges.is_empty());
        changes.deleted_edges = active;
        Ok(changes)
    }

    /// The properties of the stored nodes by their `idf`.
    fn find_nodes<'a>(
        &mut self,
        label: NodeType,
        idfs: impl Iterator<Item = &'a Idf<'a>>,
    ) -> Result<BTreeMap<Option<String>, DbValue>, WriteError> {
        let rows = self.run(
            "read the stored nodes",
            &node_query(FIND_NODES, label),
            [("rows", list(idfs.map(|&idf| map([(IDF, idf_value(idf))]))))],
        )?;
        Ok(rows
            .into_iter()
            .filter_map(|row| match row.as_slice() {
                [idf, properties] => Some((idf_from(idf), properties.clone())),
                _ => None,
            })
            .collect())
    }

    /// The stored edges that start at the nodes of the input: the active, and the deleted ones.
    fn find_edges(&mut self, input: &Input<'_>) -> Result<(StoredEdges, StoredEdges), WriteError> {
        let (mut active, mut deleted) = (StoredEdges::new(), StoredEdges::new());
        for (&label, nodes) in &input.nodes {
            // The other nodes are only the ends of edges.
            if !EDGES.iter().any(|&(from, ..)| from == label) {
                continue;
            }
            let rows = self.run(
                "read the stored edges",
                &node_query(FIND_EDGES, label),
                [(
                    "rows",
                    list(nodes.keys().map(|&idf| map([(IDF, idf_value(idf))]))),
                )],
            )?;
            for row in rows {
                let [
                    from,
                    DbValue::String(edge_type),
                    DbValue::String(end),
                    to,
                    weight,
                ] = row.as_slice()
                else {
                    continue;
                };
                let weight = match weight {
                    DbValue::Float(weight) => Some(Weight(*weight)),
                    _ => None,
                };
                let (edges, edge_type) = match edge_type.strip_prefix(DELETED_EDGE_PREFIX) {
                    Some(edge_type) => (&mut deleted, edge_type),
                    None => (&mut active, &**edge_type),
                };
                // An edge that the data model does not define is not managed here.
                if let (Ok(edge_type), Ok(end)) = (edge_type.parse(), end.parse()) {
                    edges.entry((label, edge_type, end)).or_default().insert((
                        idf_from(from),
                        idf_from(to),
                        weight,
                    ));
                }
            }
        }
        Ok((active, deleted))
    }

    fn merge_commit(&mut self, run_id: &str, git_sha: &str) -> Result<(), WriteError> {
        let created_at = DbValue::Int(self.clock.timestamp());
        self.run(
            "write the commit",
            MERGE_COMMIT,
            [
                ("runID", text(run_id)),
                ("createdAt", created_at),
                ("gitSha", text(git_sha)),
            ],
        )?;
        Ok(())
    }

    fn create_nodes(
        &mut self,
        run_id: &str,
        label: NodeType,
        nodes: &[&ValidNode<'_>],
    ) -> Result<(), WriteError> {
        self.run(
            "write the nodes",
            &node_query(CREATE_NODES, label),
            [("runID", text(run_id)), ("rows", self.node_rows(nodes))],
        )?;
        Ok(())
    }

    fn update_nodes(
        &mut self,
        run_id: &str,
        label: NodeType,
        nodes: &[&ValidNode<'_>],
    ) -> Result<(), WriteError> {
        self.run(
            "update the nodes",
            &node_query(UPDATE_NODES, label),
            [("runID", text(run_id)), ("rows", self.node_rows(nodes))],
        )?;
        Ok(())
    }

    /// The parameter `rows` of the queries that write the nodes. `identifier` is the one of the
    /// edge between the commit and the node.
    fn node_rows(&self, nodes: &[&ValidNode<'_>]) -> DbValue {
        list(nodes.iter().map(|node| {
            map([
                (IDF, idf_value(node.idf.as_deref())),
                ("properties", db_properties(node)),
                ("identifier", self.clock.identifier()),
            ])
        }))
    }

    fn create_edges(&mut self, kind: EdgeKind, edges: &[EdgeKey<'_>]) -> Result<(), WriteError> {
        let rows = edges.iter().map(|&key| {
            let identifier = ("identifier", self.clock.identifier());
            map(edge_row(key).into_iter().chain([identifier]))
        });
        let rows = list(rows);
        self.run(
            "write the edges",
            &edge_query(CREATE_EDGES, kind),
            [("rows", rows)],
        )?;
        Ok(())
    }

    /// Marks the edges as deleted, and records it against the commit.
    fn delete_edges(&mut self, run_id: &str, edges: &StoredEdges) -> Result<(), WriteError> {
        let mut ends: BTreeMap<NodeType, BTreeSet<Idf<'_>>> = BTreeMap::new();
        for (&kind, edges) in edges {
            let (from_type, _, to_type) = kind;
            for (from, to, _) in edges {
                ends.entry(from_type).or_default().insert(from.as_deref());
                ends.entry(to_type).or_default().insert(to.as_deref());
            }
            let rows = edges
                .iter()
                .map(|(from, to, weight)| map(edge_row((from.as_deref(), to.as_deref(), *weight))));
            self.run(
                "delete the edges",
                &edge_query(DELETE_EDGES, kind),
                [("rows", list(rows))],
            )?;
        }
        for (label, idfs) in ends {
            let rows = idfs.into_iter().map(|idf| {
                map([
                    (IDF, idf_value(idf)),
                    ("identifier", self.clock.identifier()),
                ])
            });
            let rows = list(rows);
            self.run(
                "record the deleted edges",
                &node_query(RECORD_DELETED_EDGES, label),
                [("runID", text(run_id)), ("rows", rows)],
            )?;
        }
        Ok(())
    }

    fn restore_edges(&mut self, kind: EdgeKind, edges: &[EdgeKey<'_>]) -> Result<(), WriteError> {
        let rows = edges.iter().map(|&key| map(edge_row(key)));
        self.run(
            "restore the edges",
            &edge_query(RESTORE_EDGES, kind),
            [("rows", list(rows))],
        )?;
        Ok(())
    }

    fn run<const N: usize>(
        &mut self,
        operation: &'static str,
        query: &str,
        parameters: [(&str, DbValue); N],
    ) -> Result<Vec<Vec<DbValue>>, WriteError> {
        let parameters = parameters.map(|(name, value)| (name.to_owned(), value));
        self.connection
            .query_with_params(query, BTreeMap::from(parameters))
            .map(|result| result.rows)
            .map_err(|error| storage_error(operation, &error))
    }
}

// The queries. `{label}`, `{from}`, `{type}`, `{deleted}` and `{to}` cannot be parameters: they are
// replaced with the names from `NodeType` and `EdgeType` only, `{deleted}` with the prefixed type.
// `row.properties` contain `idf`.
//
// `{key}`, `{from_key}`, `{to_key}` and `{and_to_key}` match `idf`. They are empty for the types
// without `idf`, see `node_query` and `edge_query`: it is null in the rows, which equals nothing,
// and the label alone finds their only node.

const FIND_NODES: &str = "UNWIND $rows AS row
    MATCH (n:{label}{key})
    RETURN row.idf, properties(n)";

/// All edges that start at the nodes. The system edges start at the commit only.
const FIND_EDGES: &str = "UNWIND $rows AS row
    MATCH (:{label}{key})-[r]->(b)
    RETURN row.idf, type(r), labels(b)[0], b.idf, r.weight";

const MERGE_COMMIT: &str = "MERGE (c:Commit {idf: $runID})
    ON CREATE SET c.createdAt = $createdAt, c.gitSha = $gitSha";

/// The commit's edges are merged from the side of the node: `relate` reads all the edges that the
/// transaction added to the first node of the pattern, and the commit gets one per created node.
const CREATE_NODES: &str = "UNWIND $rows AS row
    MATCH (c:Commit {idf: $runID})
    MERGE (n:{label}{key})
    ON CREATE SET n = row.properties
    MERGE (n)<-[r:nodeCreated]-(c)
    ON CREATE SET r.identifier = row.identifier";

/// The properties are copied to `nodeUpdated` before the last clause replaces them, which removes
/// the ones that the input does not have. An unchanged node is skipped, so that repeating the
/// query does not record it again. Every update has its own edge, hence `CREATE`: a `MERGE` would
/// read all the edges of the commit for each node that was updated before.
const UPDATE_NODES: &str = "UNWIND $rows AS row
    MATCH (c:Commit {idf: $runID})
    MATCH (n:{label}{key})
    WHERE properties(n) <> row.properties
    CREATE (n)<-[r:nodeUpdated {identifier: row.identifier}]-(c)
    SET r += properties(n)
    SET n = row.properties";

/// An edge without a weight gets none: to set null stores nothing. The weight is not in the pattern
/// of `MERGE`: the nodes have one active edge of a type at most, as the one with another weight is
/// deleted before.
const CREATE_EDGES: &str = "UNWIND $rows AS row
    MATCH (a:{from}{from_key})
    MATCH (b:{to}{to_key})
    MERGE (a)-[r:{type}]->(b)
    ON CREATE SET r.identifier = row.identifier, r.weight = row.weight";

/// The type of an edge cannot be changed: the edge is replaced by one with the same properties.
///
/// The end node is only a filter, without the label in the pattern: `relate` could start from it
/// otherwise, and would read all its edges for every row, e.g. the ones of a flavour that half of
/// the `Fact`s have. A node has a single label.
///
/// The same nodes can have several deleted edges of a type, each with another weight, hence the
/// weight is compared. It is null for an edge without one, and null equals nothing.
const DELETE_EDGES: &str = "UNWIND $rows AS row
    MATCH (a:{from}{from_key})-[old:{type}]->(b)
    WHERE labels(b)[0] = '{to}'{and_to_key}
        AND (old.weight = row.weight OR (old.weight IS NULL AND row.weight IS NULL))
    CREATE (a)-[new:{deleted}]->(b)
    SET new = properties(old)
    DELETE old";

/// The reverse of [`DELETE_EDGES`].
const RESTORE_EDGES: &str = "UNWIND $rows AS row
    MATCH (a:{from}{from_key})-[old:{deleted}]->(b)
    WHERE labels(b)[0] = '{to}'{and_to_key}
        AND (old.weight = row.weight OR (old.weight IS NULL AND row.weight IS NULL))
    CREATE (a)-[new:{type}]->(b)
    SET new = properties(old)
    DELETE old";

/// One edge per commit and node, however many edges the node has lost in the run. Merged from the
/// side of the node, as in [`CREATE_NODES`].
const RECORD_DELETED_EDGES: &str = "UNWIND $rows AS row
    MATCH (c:Commit {idf: $runID})
    MATCH (n:{label}{key})
    MERGE (n)<-[r:edgeDeleted]-(c)
    ON CREATE SET r.identifier = row.identifier";

/// The part of a pattern that matches `idf`. Empty if the type has none.
fn key(node_type: NodeType, value: &str) -> String {
    if node_type.has_idf() {
        format!(" {{{IDF}: {value}}}")
    } else {
        String::new()
    }
}

fn node_query(template: &str, label: NodeType) -> String {
    template
        .replace("{label}", label.as_str())
        .replace("{key}", &key(label, "row.idf"))
}

fn edge_query(template: &str, (from, edge_type, to): EdgeKind) -> String {
    let and_to_key = if to.has_idf() {
        " AND b.idf = row.to"
    } else {
        ""
    };
    template
        .replace("{from_key}", &key(from, "row.from"))
        .replace("{to_key}", &key(to, "row.to"))
        .replace("{and_to_key}", and_to_key)
        .replace("{from}", from.as_str())
        .replace("{type}", edge_type.as_str())
        .replace("{deleted}", &format!("{DELETED_EDGE_PREFIX}{edge_type}"))
        .replace("{to}", to.as_str())
}

/// The entries of the parameter `row` that identify an edge.
fn edge_row((from, to, weight): EdgeKey<'_>) -> [(&'static str, DbValue); 3] {
    let weight = weight.map_or(DbValue::Null, |Weight(v)| DbValue::Float(v));
    [
        ("from", idf_value(from)),
        ("to", idf_value(to)),
        ("weight", weight),
    ]
}

/// `idf` in the parameters of the queries. The null is never stored.
fn idf_value(idf: Idf<'_>) -> DbValue {
    idf.map_or(DbValue::Null, text)
}

/// `idf` in the results of the queries, null if the node has none.
fn idf_from(value: &DbValue) -> Option<String> {
    value.as_string().map(Into::into)
}

fn text(value: &str) -> DbValue {
    DbValue::String(value.into())
}

fn list(values: impl Iterator<Item = DbValue>) -> DbValue {
    DbValue::List(values.collect::<Vec<_>>().into())
}

fn map<'a>(entries: impl IntoIterator<Item = (&'a str, DbValue)>) -> DbValue {
    let entries: BTreeMap<_, _> = entries
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    DbValue::Map(std::sync::Arc::new(entries.into()))
}

/// All properties of the node as they are stored, including `idf` if it has one.
fn db_properties(node: &ValidNode<'_>) -> DbValue {
    let properties = node.properties.iter();
    map(properties
        .map(|(name, value)| (name.as_str(), db_value(value)))
        .chain(node.idf.as_deref().map(|idf| (IDF, text(idf)))))
}

fn db_value(value: &Value) -> DbValue {
    match value {
        Value::String(v) => text(v),
        Value::Int(v) => DbValue::Int(*v),
        Value::Float(v) => DbValue::Float(*v),
    }
}

fn storage_error(operation: &'static str, error: &relate::Error) -> WriteError {
    WriteError::Storage {
        operation,
        reason: reason(error),
    }
}

/// The message of the database. The ones about the query itself can quote it, hence the code.
fn reason(error: &relate::Error) -> String {
    let info = error_info(error);
    match info.stage {
        ErrorStage::Compile => info.neo4j_code.to_owned(),
        ErrorStage::Runtime | ErrorStage::Internal => error.to_string(),
    }
}
