//! The client that merges the graphs into the database.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use relate::{Connection, Database, ErrorStage, Value as DbValue, error_info};
use uuid::{ContextV7, Timestamp, Uuid};

use crate::error::{OpenError, WriteError};
use crate::graph::{Graph, Value};
use crate::model::{COMMIT, EdgeType, IDF, NodeType};
use crate::validate::{ValidGraph, ValidNode, check};

/// The path of a database that is kept in memory only, and is lost with the client.
const IN_MEMORY: &str = ":memory:";

/// Stores the graphs. The apps depend on it to be tested with a fake.
pub trait GraphRepository: Send + Sync {
    /// Merges all graphs in a single transaction, or none of them.
    ///
    /// The nodes are merged by their type and `idf`: a new one is created, and a stored one gets
    /// the properties of the input. A property that the input does not have is removed.
    ///
    /// Repeating the call with the same input changes nothing.
    ///
    /// # Errors
    ///
    /// Returns [`WriteError::Invalid`] if a graph does not follow the data model, or two nodes
    /// with the same type and `idf` have different properties, and [`WriteError::Storage`] if the
    /// database fails.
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
    /// `run_id` identifies the execution: its `Commit` records the created and updated nodes.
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

/// `idf` of the start and end nodes.
type Ends<'a> = (&'a str, &'a str);

/// The distinct nodes and edges of all graphs. The nodes with the same type and `idf` are equal.
///
/// The sets are ordered, so that the same input is always written in the same order.
#[derive(Default)]
struct Input<'a> {
    nodes: BTreeMap<NodeType, BTreeMap<&'a str, &'a ValidNode<'a>>>,
    edges: BTreeMap<EdgeKind, BTreeSet<Ends<'a>>>,
}

impl<'a> Input<'a> {
    fn new(graphs: &'a [ValidGraph<'a>]) -> Self {
        let mut input = Self::default();
        for graph in graphs {
            for node in &graph.nodes {
                let nodes = input.nodes.entry(node.node_type).or_default();
                nodes.entry(&node.idf).or_insert(node);
            }
            for edge in &graph.edges {
                let (from, to) = (&graph.nodes[edge.from], &graph.nodes[edge.to]);
                input
                    .edges
                    .entry((from.node_type, edge.edge_type, to.node_type))
                    .or_default()
                    .insert((&from.idf, &to.idf));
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
    edges: BTreeMap<EdgeKind, Vec<Ends<'a>>>,
}

impl Changes<'_> {
    fn is_empty(&self) -> bool {
        self.created.is_empty() && self.updated.is_empty() && self.edges.is_empty()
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
        for label in NodeType::ALL.iter().map(|v| v.as_str()).chain([COMMIT]) {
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
        // The edges are not recorded against the commit: `edgeCreated` exists in the vault only.
        for (&kind, edges) in &changes.edges {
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
                let target = match stored.get(idf) {
                    None => &mut changes.created,
                    Some(properties) if *properties != db_properties(node) => &mut changes.updated,
                    Some(_) => continue,
                };
                target.entry(label).or_default().push(node);
            }
        }
        for (&kind, edges) in &input.edges {
            let stored = self.find_edges(kind, edges)?;
            for &(from, to) in edges {
                if !stored.contains(&(from.to_owned(), to.to_owned())) {
                    changes.edges.entry(kind).or_default().push((from, to));
                }
            }
        }
        Ok(changes)
    }

    /// The properties of the stored nodes by their `idf`.
    fn find_nodes<'a>(
        &mut self,
        label: NodeType,
        idfs: impl Iterator<Item = &'a &'a str>,
    ) -> Result<BTreeMap<String, DbValue>, WriteError> {
        let rows = self.run(
            "read the stored nodes",
            &FIND_NODES.replace("{label}", label.as_str()),
            [("idfs", list(idfs.map(|idf| text(idf))))],
        )?;
        Ok(rows
            .into_iter()
            .filter_map(|row| match row.as_slice() {
                [DbValue::String(idf), properties] => Some((idf.to_string(), properties.clone())),
                _ => None,
            })
            .collect())
    }

    /// The stored edges of the kind, out of the given ones.
    fn find_edges(
        &mut self,
        kind: EdgeKind,
        edges: &BTreeSet<Ends<'_>>,
    ) -> Result<BTreeSet<(String, String)>, WriteError> {
        let rows = edges
            .iter()
            .map(|&(from, to)| map([("from", text(from)), ("to", text(to))]));
        let rows = self.run(
            "read the stored edges",
            &edge_query(FIND_EDGES, kind),
            [("rows", list(rows))],
        )?;
        Ok(rows
            .into_iter()
            .filter_map(|row| match row.as_slice() {
                [DbValue::String(from), DbValue::String(to)] => {
                    Some((from.to_string(), to.to_string()))
                }
                _ => None,
            })
            .collect())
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
            &CREATE_NODES.replace("{label}", label.as_str()),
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
            &UPDATE_NODES.replace("{label}", label.as_str()),
            [("runID", text(run_id)), ("rows", self.node_rows(nodes))],
        )?;
        Ok(())
    }

    /// The parameter `rows` of the queries that write the nodes. `identifier` is the one of the
    /// edge between the commit and the node.
    fn node_rows(&self, nodes: &[&ValidNode<'_>]) -> DbValue {
        list(nodes.iter().map(|node| {
            map([
                (IDF, text(&node.idf)),
                ("properties", db_properties(node)),
                ("identifier", self.clock.identifier()),
            ])
        }))
    }

    fn create_edges(&mut self, kind: EdgeKind, edges: &[Ends<'_>]) -> Result<(), WriteError> {
        let rows = edges.iter().map(|&(from, to)| {
            map([
                ("from", text(from)),
                ("to", text(to)),
                ("identifier", self.clock.identifier()),
            ])
        });
        let rows = list(rows);
        self.run(
            "write the edges",
            &edge_query(CREATE_EDGES, kind),
            [("rows", rows)],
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

// The queries. `{label}`, `{from}`, `{type}` and `{to}` cannot be parameters: they are replaced
// with the names from `NodeType` and `EdgeType` only. `row.properties` contain `idf`.

const FIND_NODES: &str = "UNWIND $idfs AS idf
    MATCH (n:{label} {idf: idf})
    RETURN n.idf, properties(n)";

const FIND_EDGES: &str = "UNWIND $rows AS row
    MATCH (a:{from} {idf: row.from})-[:{type}]->(b:{to} {idf: row.to})
    RETURN row.from, row.to";

const MERGE_COMMIT: &str = "MERGE (c:Commit {idf: $runID})
    ON CREATE SET c.createdAt = $createdAt, c.gitSha = $gitSha";

/// The commit's edges are merged from the side of the node: `relate` reads all the edges that the
/// transaction added to the first node of the pattern, and the commit gets one per created node.
const CREATE_NODES: &str = "UNWIND $rows AS row
    MATCH (c:Commit {idf: $runID})
    MERGE (n:{label} {idf: row.idf})
    ON CREATE SET n = row.properties
    MERGE (n)<-[r:nodeCreated]-(c)
    ON CREATE SET r.identifier = row.identifier";

/// The properties are copied to `nodeUpdated` before the last clause replaces them, which removes
/// the ones that the input does not have. An unchanged node is skipped, so that repeating the
/// query does not record it again. Every update has its own edge, hence `CREATE`: a `MERGE` would
/// read all the edges of the commit for each node that was updated before.
const UPDATE_NODES: &str = "UNWIND $rows AS row
    MATCH (c:Commit {idf: $runID})
    MATCH (n:{label} {idf: row.idf})
    WHERE properties(n) <> row.properties
    CREATE (n)<-[r:nodeUpdated {identifier: row.identifier}]-(c)
    SET r += properties(n)
    SET n = row.properties";

const CREATE_EDGES: &str = "UNWIND $rows AS row
    MATCH (a:{from} {idf: row.from})
    MATCH (b:{to} {idf: row.to})
    MERGE (a)-[r:{type}]->(b)
    ON CREATE SET r.identifier = row.identifier";

fn edge_query(template: &str, (from, edge_type, to): EdgeKind) -> String {
    template
        .replace("{from}", from.as_str())
        .replace("{type}", edge_type.as_str())
        .replace("{to}", to.as_str())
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

/// All properties of the node as they are stored, including `idf`.
fn db_properties(node: &ValidNode<'_>) -> DbValue {
    let properties = node.properties.iter();
    map(properties
        .map(|(name, value)| (name.as_str(), db_value(value)))
        .chain([(IDF, text(&node.idf))]))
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
