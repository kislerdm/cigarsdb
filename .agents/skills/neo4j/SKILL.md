---
name: neo4j
description: Rules for writing graph queries and the adapter_repo_graph crate. Use when writing, changing or reviewing any Cypher/GQL query, graph schema, or code that uses the relate crate.
---

# Graph queries (Neo4j GQL on relate)

The graph is stored with the `relate` crate: an embedded, in-process property-graph engine queried in Cypher. A store is `:memory:`, a directory, or a single `.rl` file. There is no Neo4j server.

## Query language

- Write native Neo4j GQL-conformant Cypher (Cypher 25). Prefer the GQL form where Neo4j offers both, e.g. `FILTER`, `LET`, `NEXT`, quantified path patterns `((a)-[:t]->(b)){1,3}`, `IS :: TYPE` predicates, `elementId()`.
- **Never use APOC**: no `apoc.*` procedure or function anywhere, including tests.
- Never use other plugin namespaces (`gds.*`, `genai.*`) either.
- Use only what `relate` executes. Before relying on a construct, check `relate`'s limitations document (https://github.com/relatedb/relate/blob/main/docs/limitations.md) and prove it with a test. If a GQL construct is not supported, use the closest native Cypher form that is, and say so in the change summary.
- Always pass values as parameters (`$name`). Never interpolate values into query text. Labels and relationship types cannot be parameters: take them only from the fixed enums that mirror the README model, never from input data.
- Load in batches with `UNWIND $rows AS r ...`, tens of thousands of rows per statement at most.
- Create a uniqueness constraint or an index for every property used as a `MERGE` key.
- To match an edge between two known nodes, start at the node with few edges, i.e. the start node of the edge, e.g. the `Fact`, `Review` or `CigarBrandFamily`, and filter the end node in `WHERE` with `labels(b)[0]`, as in the example below. With the label and `idf` of both nodes in the pattern, `relate` selects the start by the average number of edges when it runs the query. It then reads all edges of an end node that many `Fact`s share, for every row: 3 s instead of 20 ms per call. `EXPLAIN` does not show it, the reads of `PROFILE` do.

## Data model rules

The README "Data Model" section is the source of truth.

- Node labels, properties and edge types are spelled exactly as in the README (`CigarName`, `v`, `withTobacco`, ...). Do not add a label, property or edge type without updating the README in the same change.
- The database of a source has the `Raw` counter-types of the README, e.g. `CigarBrandRaw`, with the values as the source spells them. The vault has only the types without the suffix `Raw`. Both have semantically the same properties, the same properties as `idf` keys, and the same edges, but not the same values, e.g. `v` "Rocky Patel Decade" and "Rocky Patel": never match a `Raw` node with its counterpart by `v` or `idf`. The examples below use the types of the vault.
- A node is identified by its label and its `idf`, as two separate criteria. `idf` does not contain or depend on the label, so that a label can be renamed without updating any stored `idf`. Nodes of different types often have the same one, e.g. `CigarName` and `Vitola` "Toro", or a `Fact` and its `Description`. Never look up, group or compare nodes by `idf` alone: every node that a query matches by `idf` has its label, in the pattern or in `WHERE`, and a query that returns `idf` of mixed types returns `labels(n)[0]` too.
- The types without key values, `CigarBoxpressed`, `CigarShortfiller`, `Discontinued` and `Flavored`, have no `idf` and no properties: the label alone identifies their only node. Match them without `idf`, as null equals nothing in Cypher, and store no `idf`. Only `NodeType::has_idf` in `model.rs` makes this distinction, derived from the keys: do not list the types in a query.
- Nodes are unique per type and `idf`, calculated by `adapter_repo_graph` as the README defines: `MERGE (n:Vitola {idf: $idf}) ON CREATE SET n = $properties`, never `CREATE`.
- **Merge by type and `idf`**: create the node if none exists, otherwise set its properties to those of the input. A property that is missing in the input is removed: use `SET n = $properties`, not `+=`, with `idf` in `$properties`. Never delete and recreate a node or the store.
- The merge knows nothing about particular node types. Only the properties and the `idf` keys depend on the type, and they are defined in `model.rs`.
- Two nodes with the same type and `idf` but different properties in one input are invalid: reject them before the first query.
- Every edge gets `identifier` (uuidV7) on creation: `MERGE (a)-[r:shape]->(b) ON CREATE SET r.identifier = $identifier`. The exception is `nodeUpdated`: one edge per update, so use `CREATE` after skipping the nodes whose properties are equal. `MERGE` would make the time of a call grow quadratically.
- `Write` has the full current state of its nodes. For every node of the input, of any type, the stored active edges that start at it and are missing in the input are deleted, and the deleted ones that are in the input again are restored. Edges are compared by type, start and end node, and `weight`, after uniting the graphs of the call. Edges that only end at a node of the input, and nodes that are not in the input stay untouched. Nodes are never deleted.
- Deleting an edge means renaming its type to `had_<type>`; recreating it removes the prefix. An active and a deleted edge of the same type exist together between the same two nodes only if their `weight` differs, and at most one is active: a changed `weight` is another edge, and the deleted ones are its history. Two edges of the input that differ in `weight` only are rejected. Cypher cannot change a relationship type in place and APOC is forbidden, so do it natively in one transaction: create the new edge, copy all properties including `identifier`, delete the old edge.

  ```cypher
  UNWIND $rows AS row
  MATCH (a:Fact {idf: row.from})-[old:shape]->(b)
  WHERE labels(b)[0] = 'Vitola' AND b.idf = row.to
      AND (old.weight = row.weight OR (old.weight IS NULL AND row.weight IS NULL))
  CREATE (a)-[new:had_shape]->(b)
  SET new = properties(old)
  DELETE old
  ```

- Every mutation is recorded against a `Commit {idf, createdAt, gitSha}` node, whose `idf` is the `runID`, with the system edges `nodeCreated`, `nodeDeleted`, `nodeUpdated`, `edgeCreated`, `edgeDeleted` as the README defines. Every update of a node of any type records `nodeUpdated` with all its properties from before the change, in every database, also if only `lastCheckedAt` of `Price` changed. `edgeCreated` is recorded in the vault only, never in the `.rl` file of an individual source: a run that only creates or restores edges there still merges its `Commit`, and the edges are dated by their uuidV7 `identifier`. `edgeDeleted` is recorded in every database, from the `Commit` to the start and the end node, merged to one per `Commit` and node, with its own `identifier`. A restored edge is recorded like a created one, i.e. in the vault only. A mutation and its commit bookkeeping happen in the same transaction.
- Every write query is idempotent: running it again with the same parameters changes nothing and records no new `Commit` bookkeeping. This is what makes re-running an extractor and re-merging a source into the vault safe, so idempotency is guaranteed here, in the queries, and not by the callers.
- Timestamps are Unix epoch `int64`. UUIDs are v7, generated in Rust and passed as parameters.

## relate usage

- Only the `adapter_repo_graph` crate imports `relate`. Other crates call its typed functions and never see query text.
- Keep each query as a `const` string next to the function that runs it.
- `relate` is synchronous: in async code run it on a blocking thread.
- A store accepts one writer. Match on `relate::Error` variants (`Locked`, `Conflict`, ...) instead of parsing messages; the engine does not retry a `Conflict`.
- Check the API against the installed version (`docs.rs/relate`, or the crate source under `~/.cargo/registry`), not from memory.

## Tests

Every query has a test that runs it against `Database::open(":memory:")` with a small fixture graph and asserts on the returned rows. Mutation tests also assert the `Commit` bookkeeping edges, and run the mutation twice to assert that the second run changes nothing.
