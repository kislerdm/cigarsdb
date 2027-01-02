# cigarsdb - Cigars Database

A comprehensive cigars knowledge graph to learn about cigars and find which cigar where and with which beverage or food you will enjoy it the most.

## Features

### Search and Filtering

_Classical_:

- by name
- by manufacturer
- by flavor profile
- by vitola
- by tobacco country
- by pairing
- by smoking duration
- by place to smoke

_Chat-bot_ for interactive search. For instance, the user may ask to find a stick to enjoy after light lunch on a crisp winter afternoon on the porch of the châlet in the Alps. The user will be able to rank the recommendation and provide a feedback and suggestion.

### Cigar Profile

- Comprehensive cigar overview:
  - Characteristics;
  - Description;
  - History.
- Pairing recommendations;
- Recommendations for where (in part, at the beach) and when (after dinner, on a Sunny day, or rainy afternoon) to enjoy a stick.
- Reviews, blogs, forums, and social media posts that depict that cigar.
- Where to buy and price history.

### Manufacturer Profile

- History.
- Info about the manufacturer's plants and tobacco farms.
- Blend masters.
- List of available cigar series.

## Architecture

### Data Extraction

```mermaid
C4Container
    title Data collection from the "Data SourceX" container diagram
    Container_Ext(website, "Raw Data Source X", "Website", "Contains the raw source data")
    Container(extractor, "Collector", "GitHub Actions Runner", "Retrieves the data from a single data source, converts them to the data model and writes them on disk.")
    ContainerDb(sourceDb, "Data Source X", ".rl file, GitHub Actions Runner FS", "Preserves the original data from a single data source.")
    Container(injectionRepoSync, "Synchronizer", "aws s3sync client, GitHub Actions Runner", "Sync the data with the s3 object.")
    ContainerDb(sourceDbRepo, "Data Source X", "aws s3", "Versions the original data from a single data source.")
    Rel(extractor, website, "Reads from", "sync / HTTPS, html, json")
    Rel(extractor, sourceDb, "Reads from / Writes to", "sync / syscall, *.rl - neo4j compatible")
    Rel(injectionRepoSync, sourceDb, "Reads from / Writes to", "sync / HTTPS, AWS SDK")
    Rel(injectionRepoSync, sourceDbRepo, "Reads from / Writes to", "sync / HTTPS, AWS SDK")
```

_Modus operandi_:

1. The execution thread is started on schedule, it runs in the environment of the Ubuntu GitHub Actions runner.
2. The `aws s3client` synchronizes the sourceX.rl from `s3://org.cigarsdb/knowledgeGraph/cigar/{{sourceX}}.rl` to the runner's filesystem `file://knowledgeGraph/extract/cigar/{{sourceX}}/{{sourceX}}.rl`.
3. The `extractor` located at `file://knowledgeGraph/extract/cigar/{{sourceX}}/` fetches raw data from the "Raw Data Source X" system, converts them to the [Data Model](#data-model) with the original values preserved and stores to `file://knowledgeGraph/extract/cigar/{{sourceX}}/{{sourceX}}.rl`.
4. The `aws s3client` synchronizes the sourceX.rl from the runner's filesystem `file://knowledgeGraph/extract/cigar/{{sourceX}}/{{sourceX}}.rl` to `s3://org.cigarsdb/knowledgeGraph/cigar/{{sourceX}}.rl`.

### Data Vault

```mermaid
C4Container
    title Data merging container diagram
    ContainerDb(sourceDbRepo, "Data Source X", "aws s3", "Updated data snapshot from the Data Source X.")
    ContainerQueue(pipe, "Queue", "AWS SQS", "Queues which individual Data Source X to merge next.")
    ContainerDb(vault, "Data Vault", "aws s3", "Persist and versions the data vault.")
    Container(agg, "Merger", "Rust, AWS Lambda", "Merges every individual Data Source X into the Data Vault main.rl.")
    Rel(sourceDbRepo, pipe, "Queues", "sync / HTTPS")
    Rel(agg, pipe, "Dequeues", "sync / HTTPS")
    Rel(agg, sourceDbRepo, "Reads from", "sync / HTTPS, AWS SDK")
    Rel(agg, vault, "Reads from / Writes to", "sync / HTTPS, AWS SDK")
```

_Modus operandi_:

1. The execution thread is started upon completion of the upload of the individual Data Source X to `s3://org.cigarsdb/knowledgeGraph/cigar/{{sourceX}}.rl`.
2. AWS S3 publishes the message with the individual Data Source X URI, `{"uri":"s3://org.cigarsdb/knowledgeGraph/cigar/{{sourceX}}.rl"}`, to the AWS SQS topic `individualDataSourceCollected`.
3. The merger system is invoked upon notification by AWS SQS.
4. Read `s3://org.cigarsdb/knowledgeGraph/vault.rl` to `/tmp/destination.rl` and keep the `ETag` of the object.
5. Read the source data from URI defined in the SQS message to `/tmp/{{sourceX}}.rl`.
6. Merge the data from `/tmp/{{sourceX}}.rl` to `/tmp/destination.rl`.
7. Write `/tmp/destination.rl` to `s3://org.cigarsdb/knowledgeGraph/vault.rl` conditionally: with the header `If-Match` set to the `ETag` from the step 4, or with the header `If-None-Match: *` if the vault did not exist.
8. Terminate with an error if S3 rejects the write with `412 Precondition Failed`: the vault was modified by a concurrent execution. The message returns to the queue and the execution is retried from the step 4.

_Concurrency and idempotency_:

- No lock is used. The conditional write guarantees that the vault is never overwritten with the result of a merge into its stale state.
- A failed execution leaves the vault intact.
- The merge is idempotent: merging the same individual Data Source X repeatedly yields the same vault. The idempotency is defined on the level of the graph queries.

#### Merger

_Requirements_:

- Reconciliation: the merger reads the active edges of the individual Data Source, i.e. the current values of the attributes. The previous ones, e.g., the old `CigarStrength`, are connected with the edges prefixed with `had_`. The merger reconciles the values per Data Source: it picks the last value across all `Fact`s from the single Data Source for the given cigar.

### Data Distribution

```mermaid
C4Container
    title Data distribution container diagram
    Person(user, "User")
    System_Ext(client, "Rest, or MCP Client")
    System_Ext(webClient, "Webbrowser")
    System(dns, "Cloudflair DNS")
    System_Boundary(websiteServer, "GitHub Pages") {
      Container(webSite, "Landing page", "static html", "The static landing page.")
    }
    System_Boundary(serv, "Server") {
      Container(gw, "API Gateway", "AWS Gateway", "Routes the requests.")
      Container(api, "Server", "Rust, AWS Lambda", "Handles communication with clients to distribute the data: renders the webUI as HTML (htmx), serves the JSON API and MCP.")
      ContainerDb(vault, "Data Vault", "aws s3", "Persist and versions the data vault.")
      ContainerDb(transactionalDb, "Transactional Data", "Postgres, Neon", "Persist the users transactions data, e.g., their feedback on recommendations.")
    }

    Rel(user, webClient, "Uses", "sync / HTTPS")
    Rel(client, dns, "Reads from", "sync / HTTPS")
    Rel(webClient, dns, "Communicates with", "sync / HTTPS")
    Rel(dns, gw, "Forwrards to", "sync / HTTPS")
    Rel(dns, websiteServer, "Forwrards to", "sync / HTTPS")
    Rel(gw, api, "Routes to", "sync / HTTPS")
    Rel(api, vault, "Sync with", "async / AWS SDK")
    Rel(api, transactionalDb, "Writes to / Reads from", "sync / Postgres driver")
```

### App Components

The design following the port-adapters architecture.

#### Adapter

The framework defined in `../knowledgeGraph/adapter`, with the following components:

- `cli`: defines common interface to configure and execute the `extractor` process.
- `http`: defines the HTTP client used by `extractor` processes to communicate to a data source.
- `logging`: defines the logging functions.
- `repoGraph`: defines the client to communicate to [relate db](https://relatedb.ai/).
- `repoRecommendation`: defines the client to communicate to a postgres db to store users' requests.

##### cli

The component is defined in `../knowledgeGraph/adapter/cli`.

Requirements:
- Expects the arguments provided from command line:
  - `kind`: component name, required, type:string, enum:extractor|api|merger.
  - `name`: system name, required, type:string, enum:{{sourceName}}|api|merger.
  - `gitSha`: version of the app, the SHA of its git commit, used for the logs and the database, required, type:string.
  - `httpBackoffMaxRetries`: max number of http retries, type:i8, optional, default: 10.
  - `httpBackoffDelayMsInitial`: initial backoff delay in ms for the http retry, optional, type:i16, default: 100.
  - `httpBackoffDelayMsMax`: backoff delay max in ms for the http retry, optional, type:i16, ignore if not provided.
  - `httpBackoffDelayAlgorithm`: backoff delay algorithm, optional, type:string, enum:constant,linear,exp, default: exp.
  - `ccLimit`: max number of concurrent requests of an extractor, optional, type:int, default: 20, at least 1. The extractor `cigarworld` does not use it: it takes limits of its own out of `config`, or the file of `configPath`, before this adapter reads them, see its [README](knowledgeGraph/extractor/cigarworld/README.md#arguments).
  - `dbPath`: where the `.rl` file is stored, optional, type:string, default: `<name>.rl` in the current directory.
  - `runID`: the ID of the execution, used for the logs and the database, optional, type:string, default: a new uuidV7 per run.
  - `logLevel`: which messages to log, as [logging](#logging) defines its `level`, optional, type:string, enum:INFO|DEBUG|ERROR, default: INFO.
  - `logPath`: log file on disk, optional, type:string, default: none.
  - `configPath`: path to the config json-encoded file, optional, type:string.
  - `config`: config as json-encoded string, optional, type:string.
- The command line spells the arguments `--<name> <value>`, or `--<name>=<value>`, e.g. `--ccLimit 5`. `--help` lists them.
- `config`, and the file of `configPath`, is a json object with the same names as keys, except `configPath` and `config`. The numbers are json numbers, e.g. `{"kind":"extractor","name":"cigarfinder","gitSha":"e19b57c","ccLimit":5}`.
- Every argument is set in one source only: `config`, the file of `configPath`, or the command line. There is no precedence between them.
  - An argument set in more than one of them is an early failure, also if the values are equal. One error names every such argument, and every source that sets it.
  - Different arguments can come from different sources, also the required ones. `config` and `configPath` can be given together.
  - The defaults apply to the arguments that no source sets, and do not count as set.
- The `name` of the `kind` `api` is `api`, and of `merger` it is `merger`. An `extractor` cannot have either of these names.
- Fails early, with an error that names the source and the argument:
  - an unknown argument or key, or a repeated one;
  - a value of the wrong type, including json `null`;
  - a value out of range: a negative `httpBackoff*` number, `ccLimit` of 0, a blank string, or a `name` with a path separator, which would move the default `dbPath` out of the current directory.
- Outputs the `Config` with arguments set using the arguments. This object is used by the component that uses the `cli` adapter. The `httpBackoff*` arguments are given as the configuration of the `http` adapter, and `kind`, `name`, `gitSha`, `runID`, `logLevel` and `logPath` as the one of the `logging` adapter.
- Returns the errors, and the text of `--help`, to the component, and does not exit the process.
- Leaves out:
  - whether the `name` of an extractor is a source of [sources.yaml](sources.yaml);
  - the extension of `dbPath`, checked by `repoGraph`, and the access to `logPath`, checked by `logging`;
  - environment variables and subcommands.

Tests:
- Verify the output `Config` attributes given various combinations of the inputs.
- Verify that different arguments can come from different sources, and the defaults.
- Verify early failure if an argument is set in more than one source, with equal and different values, and that the error names every argument and source.
- Verify that the default `runID` is a uuidV7 that comes from an injectable source.
- Verify early failure if the config file `configPath` does not exist.
- Verify early failure if the config file `configPath` cannot be accessed.
- Verify early failure if the config file `configPath` cannot be deserialized from json.
- Verify early failure if the `config` cannot be deserialized from json.
- Verify early failure given an unknown, repeated, or missing required argument, a value of the wrong type or out of range, and a `name` that does not fit the `kind`.
- Verify that `--help` returns the list of the arguments.

##### http

The component is defined in `../knowledgeGraph/adapter/http`.

Requirements:
- Expects the arguments:
  - `httpBackoffMaxRetries`: max number of http retries, type:i8, optional, default: 10.
  - `httpBackoffDelayMsInitial`: initial backoff delay in ms for the http retry, optional, type:i16, default: 100.
  - `httpBackoffDelayMsMax`: backoff delay max in ms for the http retry, optional, type:i16, ignore if not provided.
  - `httpBackoffDelayAlgorithm`: backoff delay algorithm, optional, type:string, enum:constant,linear,exp, default: exp.
- Negative arguments are rejected.
- Allows stubbing of the lower-level http transport, and of the delay, for mocks and tests.
- Defines the `Client` with the method `send` (`do` is a Rust keyword) that takes the `request` object and returns the `response` and error/exception. Clones of the `Client` share the connections.
  - The `request` object is defined by the http method, url, request body as the stream and headers as hashmap (`http::HeaderMap`).
  - The `response` object contains the response status code, headers and body as the stream.
- Sends the `User-Agent` `http-client` if the request has none.
- Retries, with any method:
  - connection errors, timeouts and other failures to get a response; an invalid url and too many redirects are not retried;
  - the statuses 408, 429 and 5xx, except 501, 505, 506, 508, 510 and 511.
- Returns a response of any other status as a response, not as an error.
- Reads the request body into memory before the first attempt, to send the same bytes with every attempt.
- `send` returns the response once its head is received: a failure while its body is read is returned by the stream and is not retried.
- Defines the method `fetch`, which differs from `send` only in the response body: it is read into memory, and a failure while it is read is retried too.
- When the retries are used up, returns an error with the url, the number of attempts, and the last status or cause.
- Backoff delays before the retry `n` (starting at 1), capped by `httpBackoffDelayMsMax`, without random jitter:
  - `constant`: `httpBackoffDelayMsInitial`;
  - `linear`: `httpBackoffDelayMsInitial * n`;
  - `exp`: `httpBackoffDelayMsInitial * 2^(n-1)`.
- Backoff delays using the response header `Retry-After` (seconds or HTTP date) if it's present, otherwise, uses on the configuration set by the component that relies on the `http` adapter.
  - A `Retry-After` of more than 120 s is not waited for: the call fails at once, the server is not called earlier than it asks.
  - A `Retry-After` that cannot be read, or whose date is over, is treated as absent.
- Data-race safety: concurrent calls do not interfere with the backoff nor with response.
- Has no rate and no concurrency limit: the component that uses it limits its calls.
- Relies on prod-recommended http transport's configurations, i.e., the tcp timings: the TCP, pool and redirect defaults of `reqwest`.
  - Timeouts of every attempt: 10 s to connect, 30 s to receive the head of the response, 30 s between two chunks of its body, 60 s in total.

Tests:
- Verify data-race safety for several calls, use stub of the underlying http transport.
- Verify retry mechanism, use stub of the underlying http transport:
  - Backoff config is ignored if the response's headers include `Retry-After`.
  - Backoff config is respected in the absence of the `Retry-After` header.
- Verify correct propagation of the request attributes, use stub of the underlying http transport.
- Verify correct propagation of the response attributes, use stub of the underlying http transport.
- Verify unhappy path returning the non-empty error, use stub of the underlying http transport.

##### logging

The component is defined in `../knowledgeGraph/adapter/logging`.

Requirements:
- Requires the arguments:
  - `kind`: component name, required, type:string, enum:extractor|api|merger.
  - `name`: system name, required, type:string, enum:{{sourceName}}|api|merger. It is `api` for the `kind` `api`, `merger` for `merger`, and the name of a source for `extractor`.
  - `gitSha`: version of the app, the SHA of its git commit, required, type:string
  - `runID`: the ID of the execution, required, type:string
  - `level`: which messages to report, optional, type:string, enum:INFO|DEBUG|ERROR, default:INFO.
    - `INFO`: log all messages;
    - `DEBUG`: log `DEBUG` and `ERROR` only.
    - `ERROR: log `ERROR` only.
  - `logPath`: where to store the logs in the filesystem, type:string, optional
- Implements the methods:
  - `INFO`: to report the info message.
  - `DEBUG`: to report the info message.
  - `ERROR`: to report the error message.
- Each method has the following arguments:
  - `msg`: log message, required, type:string.
  - `attrs`: hash-map of the attributes, optional, type:hashmap<string,any>.
- Logs to stdout and stderr by default: the `ERROR` messages to stderr, the `INFO` and `DEBUG` messages to stdout.
- Logs to the file on disk if `logPath` is specified, in addition to stdout and stderr. The file gets the lines of all reported messages, it is appended to, and it is created with its missing directories.
- Initialisation fails if a required argument is missing or blank, an argument is invalid, or the file at `logPath` cannot be opened.
- A logging call never fails: a line that cannot be written is dropped for that output only, and reported on stderr.
- Every log message is one whole line, also with concurrent callers, and after an incomplete line in the file, e.g. of a run that filled the disk.
- Logs the message as jsonl-encoded data with the attributes:
  - `timestamp`: the time of the call, RFC 3339 text in UTC with milliseconds, e.g. `2026-12-31T20:15:04.123Z`.
  - `kind`
  - `name`
  - `gitSha`
  - `runID`
  - `level`
  - `msg`
  - `attrs` if it's provided by the caller.

Tests:
- Verify the log message given various inputs of each method.
- Verify `logging` init failure if required arguments not provided.
- Verify `logging` init failure if `level` does not correspond to the enum.
- Verify `logging` init failure if `kind` does not correspond to the enum, `name` does not fit `kind`, or `logPath` cannot be opened.
- Verify which messages every `level` reports, and to which output.
- Verify that every line has the `gitSha` and the `runID`, at every level.
- Verify the `timestamp` with an injected time source.
- Verify that the file at `logPath` is appended to, and that its missing directories are created.
- Verify that a line that cannot be written is reported, and does not stop the caller.
- Verify that concurrent callers get whole lines, also if one of them panics, or the file ends with an incomplete line.

##### repoGraph

The component is defined in `../knowledgeGraph/adapter/repoGraph`.

Requirements:
- Requires the arguments:
  - `path`: where to store the relate `.rl` file in the filesystem, required, type:string. The extension `.rl` is required, `:memory:` keeps the data in memory only.
  - `runID`: the ID of the execution, required, type:string. It matches the `runID` of the `logging` component.
  - `gitSha`: version of the app, the SHA of its git commit, required, type:string. It matches the `gitSha` of the `logging` component.
- Opens the database at `path`, and creates it if it does not exist. A database that was created before a node type was added to the data model is opened as well, with its data preserved.
- Defines the `Client` with the methods:
  - `Write`: takes the array of `Graph` object to store, and returns the error/exception only.
  - `Read`: takes the argument `filter`, optional, type:`Filter`, and returns the array of `Graph` object, and the error/exception as the second output.
- Defines the type `Graph` object with the attributes:
  - `nodes`: array of `Node`, required.
  - `edges`: array of `Edge`, required.
- Defines the type `Node` with the attributes:
  - `type`: node type, required, type:string, enum: the nodes defined in the [Data Model](#the-knowledge-graph), e.g., `CigarName`, and their `Raw` counter-types, e.g., `CigarNameRaw`.
  - `properties`: node properties defined in the [Data Model](#the-knowledge-graph), type:hashmap<string,any>.
- Defines the type `Edge` with the attributes:
  - `type`: edge type, required, type:string, enum: the edges defined in the [Data Model](#the-knowledge-graph), e.g., `manufacturing`.
  - `from`: zero-based index of the start node in the `nodes` array of the same `Graph` object, required, type:int.
  - `to`: zero-based index of the end node in the `nodes` array of the same `Graph`, required, type:int.
  - `weight`: edge property defined in the [Data Model](#the-knowledge-graph) for some edges, optional, type:float64.
- Defines the type `Filter`: TODO.
- The `Client` is synchronous and can be shared between threads: the concurrent calls are executed one after another. Async callers run it on a blocking thread.
- The callers never see the query text.
- `Write` requires every `Graph` to contain both `nodes` and `edges`, neither can be empty.
- `Write` enforces the [Data Model](#the-knowledge-graph): it validates the whole input before the graph is mutated, and returns the error that identifies the invalid node, or edge. The input is valid if:
  - `type` of every node and edge corresponds to the enum. The system nodes and edges, e.g., `Commit`, `nodeCreated`, and the edges prefixed with `had_` are managed by the client and are rejected in the input.
  - `properties` of every node contain all properties defined for its `type`, except the ones marked as optional, and no other properties.
  - the value of every property corresponds to the type defined for that property, e.g., `mm` of `Length` is float64.
  - `from` and `to` of every edge are within the range of the `nodes` array.
  - the combination of the start node's type, the edge's type and the end node's type is defined in the data model, e.g., `Fact-[:shape]->Vitola`.
  - `weight` is set only for the edges that have this property in the data model, and is finite.
  - the edges of the same type between the same nodes, in one graph or across all graphs of the array, have the same `weight`. A `weight` that only one of them has is a difference as well. The error identifies both edges. The exact duplicates are valid, and become one edge.
  - `Description`, `Review` and `Price` are connected to exactly one `Fact` of the same `Graph`. The exact duplicates of a `Fact` count as one.
  - the nodes with the same `type` and `idf`, in one graph or across all graphs of the array, have the same properties. A property that only one of them has is a difference as well. The error identifies both nodes. The exact duplicates are valid, and become one node.
- All rules for a node type apply to its `Raw` counter-type as well: the properties, the `idf` keys, the edges and their `weight`, e.g., a `PriceRaw` is connected to exactly one `Fact`. A `Raw` node and its counterpart are different nodes, also if their `idf` is equal. Both can be in the same call, e.g., connected to the same `Fact`: `Write` does not restrict which of them a database has. The client defines the relation between both types once, and provides it to the callers.
- `Write` calculates `idf` of every node as defined in the [Data Model](#the-knowledge-graph), and merges the nodes by `type`, i.e. the label, and `idf` as two separate criteria, or by `type` alone if it has no key values, e.g., `Flavored`: it creates the node if none exists, and sets the properties of the existing node to the ones of the input otherwise. A property that is missing in the input is removed from the existing node. The logic is the same for every node type. The `idf` does not contain the `type`, so that a label can be renamed without updating any stored `idf`. The input is rejected if the caller provides `idf`.
- `Write` takes the input as the full current state of its nodes. The logic is the same for every node type:
  - the stored active edges that start at a node of the input, and are missing in the input, are deleted: their type `<type>` is changed to `had_<type>`.
  - the deleted edges that are in the input again are restored: the prefix `had_` is removed.
  - `identifier` and all other properties of the edge are preserved in both cases. The edges are compared by the type, the start node, the end node and the `weight`, and the nodes by `type` and `idf`, or by `type` alone if it has no `idf`.
  - hence an edge with another `weight`, or without one, is another edge: the stored one is deleted and keeps its `weight`, and the one of the input is created, or restored if it was stored before.
  - the edges of the same node in several graphs of the array are united before the comparison.
  - the edges that end at a node of the input, and start at a node that is not in the input, are left intact, as well as the nodes that are not in the input, and their edges. The nodes are never deleted.
- The caller has to provide all edges of a node in a single `Write` call: a second call with other edges of the same node deletes the ones of the first call, also within the same run.
- `Write` merges the system node `Commit` with the property `idf` set to `runID` if the call changes anything, also if it only creates, deletes or restores edges. `createdAt` and `gitSha` are set when the `Commit` is created. The created and updated nodes are recorded against it with `nodeCreated` and `nodeUpdated`. Every update is recorded with all previous properties of the node, also if only `lastCheckedAt` of `Price` changed. The deleted edges are recorded with `edgeDeleted` to their start and end nodes, one edge per `Commit` and node. The created and restored edges are not recorded: `edgeCreated` is recorded in the vault only. The mutations and their `Commit` records are written in the same transaction.
- `Write` is idempotent: repeating the call with the same input changes nothing and adds no `Commit` records.
- `Write` stores all graphs of the array in a single transaction: if it fails, the graph is left intact. The exception is a failure to write the file itself, e.g., on a full disk: the call may be stored as a whole, never partially.

Tests:
- Verify `repoGraph` init failure if required arguments not provided.
- Verify `repoGraph` init failure if `path` cannot be accessed.
- Verify that the database is created if `path` does not exist, and that the existing data are preserved if it does.
- Verify that a database that was created before the `Raw` types is opened with its data preserved and accepts them, and that opening it again does not change the file.
- Verify `Write` success given the valid input, use the in-memory database:
  - every node type with its properties defined in the data model.
  - `Image` and `Video` with and without the optional property `info`, and `Review` with and without `score`, `date` and `source`.
  - every combination of the start node, edge and end node defined in the data model.
- Verify that every node type has a `Raw` counter-type with the same properties, `idf` keys and edges, except the ones that the data model lists as types without it, e.g., `FactRaw` is an unknown type. The tests of every node type and edge include the `Raw` ones.
- Verify that a `Raw` node and its counterpart with the same `idf` are stored as different nodes, and that the edge to one of them is deleted and restored without an effect on the other one, use the in-memory database.
- Verify `Write` failure if `nodes`, or `edges` of a `Graph` is missing or empty.
- Verify `Write` failure if the `type` of a node, or an edge does not correspond to the enum.
- Verify `Write` failure if `from`, or `to` of an edge is out of range of the `nodes` array.
- Verify `Write` failure if the input contains a system node, a system edge, or an edge prefixed with `had_`.
- Verify `Write` failure if a required property of a node is missing, a property is not defined in the data model, or its value is of the wrong type.
- Verify `Write` failure if the combination of the start node, edge and end node is not defined in the data model, e.g., `Vitola-[:shape]->Fact`.
- Verify `Write` failure if an edge that has no `weight` in the data model is given one, a `weight` is not finite, or two edges of the same type between the same nodes have different ones, in one graph and across the graphs of the array.
- Verify `Write` failure if `idf` is provided by the caller.
- Verify `Write` failure if a `Description`, `Review`, or `Price` is not connected to exactly one `Fact` in the same `Graph`.
- Verify `Write` failure if the nodes with the same `type` and `idf` have different properties, or a property is missing in one of them, given every node type, in one graph and across the graphs of the array, and that nothing is stored, use the in-memory database.
- Verify the `idf` value of every node type, that the types without key values have none, and that it does not depend on the type if the key values are equal, use the in-memory database.
- Verify that the nodes of different types with the same `idf` are stored as different nodes, each with its own edges, e.g., `CigarName` and `Vitola` "Toro", or `RingGauge` 50 and `Length` 50, in one graph, in several graphs of the array and in two calls, use the in-memory database.
- Verify that changing, deleting and restoring the edge to one of the nodes with the same `idf` leaves the other ones intact, and that `nodeUpdated` and `edgeDeleted` are recorded only for the affected nodes, use the in-memory database.
- Verify that the nodes of different types with the same `idf` and different properties are valid in one input.
- Verify that `CigarBoxpressed`, `CigarShortfiller`, `Discontinued` and `Flavored` are stored as a single node each, without any property, if several `Fact`s, calls and runs have them, and that the edge of one `Fact` to them is deleted and restored without an effect on the other edges, use the in-memory database.
- Verify that the equal nodes of the input are merged into one, also if a `Price` is connected to the duplicates of its `Fact`, use the in-memory database.
- Verify that the existing node of every type gets the properties of the input, and that all previous properties are preserved in `nodeUpdated`, also if only the type of a stored value differs, e.g., a `score` of `Review` stored as a number, use the in-memory database.
- Verify that the property missing in the input is removed from the existing node, and that its value is preserved in `nodeUpdated`, use the in-memory database.
- Verify that the unchanged price updates `lastCheckedAt` of the existing `Price`, that the changed price creates a new `Price` next to the existing ones, and that the price returning to an earlier value updates the `Price` with that value, use the in-memory database.
- Verify that only the current price is connected with `price`, and the previous ones with `had_price`, use the in-memory database.
- Verify that an attribute that changes, and returns to the first value over three runs has a single active edge after every run, that the edges keep their `identifier`, and that every run records its deleted edges with `edgeDeleted`, use the in-memory database.
- Verify that every edge defined in the data model is deleted if it is missing in the input, and restored if it returns, with all its properties, use the in-memory database.
- Verify that the edge with a changed `weight` is replaced: the previous one is deleted and keeps its `weight` and `identifier`, and is restored if the `weight` returns, over several runs, also from and to an edge without a `weight`, use the in-memory database.
- Verify that one of several values, and the last edge of a node are deleted, use the in-memory database.
- Verify that the edges of other nodes to a node of the input, and the edges of the nodes that are not in the input are left intact, use the in-memory database.
- Verify that the edges of a node in several graphs of the array are united, use the in-memory database.
- Verify that `Write` that only deletes, or only restores edges creates the `Commit` node, use the in-memory database.
- Verify that creating, deleting and restoring an edge does not read the edges of the other nodes that are connected to the same end node, use the in-memory database.
- Verify that the graph is left intact if a single `Graph` of the array is invalid, use the in-memory database.
- Verify that `Read` returns the graphs stored by `Write` given various inputs, use the in-memory database.
- Verify that every created and updated node is linked to the `Commit` node with `idf` equal to `runID` and the `gitSha` of its run, also after two runs with different `gitSha`, and that no `edgeCreated` is recorded, use the in-memory database.
- Verify that `Write` of the new edges between the stored nodes creates the edges and the `Commit` node, use the in-memory database.
- Verify that the repeated `Write` with the same input changes nothing, use the in-memory database.
- Verify that `Write` of the unchanged data in another run creates no node except the `Commit`, use the in-memory database.
- Verify unhappy path of `Write` and `Read` returning the non-empty error, and the failed `Write` leaving the graph intact, use the in-memory database.

#### repoRecommendations

TODO

#### Extractors

The extractors are defined in `../knowledgeGraph/extractor`: one app per source of [sources.yaml](sources.yaml), and the library `values` with the code that several of them need. The extractors of html pages parse them with the crate `scraper`.

##### values

The component is defined in `../knowledgeGraph/extractor/values`. It is a library, not the extractor of a source.

It takes texts and plain values, and depends on no app and no adapter. Texts are only recognised, split, or read as a number: a text that cannot be read with certainty gives no value.

- `is_placeholder`: whether a text stands for a missing value, e.g. "N/A", "Various", or "unbekannt", regardless of the language of the source.
- `tobacco`: the `v` of the `CigarTobaccoLeafTypeRaw` and of the `CountryRaw` nodes of the description of a tobacco:
  - a placeholder gives neither;
  - a text of nothing but countries, by name or adjective, separated by spaces, punctuation or "and", gives the countries only;
  - any other text is one leaf type, and gives the countries that it names as whole words as well, adjectives excluded. A text with "seed" or "sandwich" gives no country.
- `millimetres_per`, `millimetres`: the `mm` of `Length` from a unit, i.e. inches, `cm` or `mm`, and a decimal number, rounded to 0.001 mm. A missing unit is not guessed: `INCH` is for a source known to use inches. A length out of 50 to 300 mm is not read.
- `ring_gauge`: a positive integer written with digits.
- The results correspond to the raw values, i.e., properties of the nodes with the `Raw` suffix (e.g., `CountryRaw`).

###### transformers

The component is defined in `../knowledgeGraph/extractor/values/transformers` to carry the data interface between the individual source's knowledge graph and the merged vault.

It transforms the results of applying the logic of the [`values`](#values) library to normalize the knowledge graph and prepare it for the merging step.

Requirements:
- It is a library of its own, the crate `extractor_transformers`: it depends on the graph types of the adapter [`repoGraph`](#repograph), and on `is_placeholder` of [`values`](#values), which stays free of adapters. It neither reads nor writes a database.
- The mapping of the values is defined in csv files that are embedded at compile time, so that it can be changed without touching the code:
  - `tables/country.csv`, `tables/strength.csv` and `tables/vitola.csv` map a `key` to the `v` of the normalized node, `tables/tobacco.csv` and `tables/flavor.csv` to its `type` and `v`. `v` is empty for the types without properties, e.g., `Flavored`. Several values are separated by a semicolon, e.g., "Honey; Berry".
  - [cigarBrandGroups.csv](cigarBrandGroups.csv) maps the brands: the raw value in `CigarBrand.v`, and the normalized one in `CigarBrandGroup.v`, which is empty if the raw value is not a brand.
  - The keys are compared without case, accents, apostrophes and other punctuation, e.g., "San-Andrés" is "san andres", and "&" is "and".
- Defines the `Transformer` with the methods, which take a single `Graph` that follows the [Data Model](#the-knowledge-graph), and return an error otherwise, or if a node of the input contradicts a normalized one, e.g., a `Price` and a `PriceRaw` of one `Fact` with different `lastCheckedAt`:
  - `normalize`: returns the graph for the vault: the nodes that are not `Raw`, and the normalized nodes instead of the `Raw` ones, or no graph if no edge is left, because `Write` does not accept it. The edges that the vault already has of such a `Fact` are not deleted then.
  - `extend`: returns the input with the normalized nodes and their edges added to it: `Write` requires all edges of a `Fact` in one call.
  - Both return the same normalized nodes, and the same report. The result is valid input of `Write`.
- A normalized node gets the edges of its `Raw` node with the same type, direction and `weight`. If the data model does not define that edge for the type of the normalized node, the node gets the only one that it defines between both types, without a `weight` if that edge has none, e.g., `manufacturing` for the `CigarShortfiller` of a `filler`, and for the `Flavored` of a flavour. If it defines none, or several, the node is left out and reported, e.g., a `CigarTobaccoLeafType` of `withTobacco`.
- A raw value can give several nodes, also of other types, e.g., the tobacco "Natural Connecticut Shade (Ecuadorian)" gives a `CigarTobaccoProperty`, a `CigarTobaccoLeafType` and a `Country`.
- Equal nodes, and equal edges of a graph are merged. If the raw values of one normalized node have different `weight`s, e.g., the flavours "Earth" and "Earthy", the highest one is kept. An edge that the input has already keeps its `weight`. A `Price` is merged only if it belongs to the same `Fact`.
- A value that `is_placeholder` recognises gives no node, whatever its type.
- The rules per type:
  - `CigarBrand`: the table. A brand that is not in the table keeps its text, with the spacing cleaned, and capitalised if it has no upper-case letters.
  - `CigarName`: the packaging at the end is cut off, e.g., "- Box of 25", "(20)", or "| 5 Pack", up to 10 times.
  - `CigarTobaccoLeafType`, `CigarTobaccoProperty`: every leaf type, property and country of the tables that the text names, by the longest key, and its ages, e.g., "5 years", "2.5 years", or "3-6 years". A text with "seed", or "sandwich" gives no country. A text of more than 12 words is a sentence, and gives no property.
  - `Vitola`: the most specific, i.e. the longest, vitola of the table that the text names, without the length and ring gauge. A vitola that is not in the table keeps its text, without "box-pressed" and "tubo". "Box-pressed" gives a `CigarBoxpressed` as well.
  - `CigarStrength`: the table. A text with several lines that differ gives no node.
  - `Country`: every country of the table that the text names.
  - `Flavor`: the table. A flavour that is not in the table keeps its words, capitalised. The variations of coffee, i.e. Black Coffee, Espresso and Cappuccino, and of chocolate, i.e. Dark, Milk and Very Dark Chocolate, are flavours of their own, and so are the Coffee Beans, e.g., of "roasted coffee".
  - `Length`, `RingGauge`, `Price`: the properties are copied. A ring gauge over 100 is left out.
  - All other types have no rules yet: only the spacing of the text is cleaned.
- The report lists the type and the value, each once, of:
  - `left_out`: the raw values that give no node.
  - `unknown`: the raw values that are not in the tables.
  - `partly_known`: the texts of a tobacco, a country, or a vitola that are taken over in part only: some words are not in the tables, or a rule leaves them out, e.g., the country of "Nicaraguan Cuban Seed", or the second vitola of "Toro / Churchill". What is no part of the value is not reported: the packaging of a name, and the size, "box-pressed" and "tubo" of a vitola.
  - `without_edge`: the normalized nodes that are left out because of their edge.

Tests:
- The embedded tables change often: no test depends on their ordinary rows, the rules are tested with tables of their own.
- Verify that the embedded tables have no duplicate, or empty key, no unknown type, no value that the type cannot have, and a single spelling of every value, that every row has an effect, i.e. its key gives its value, and that invalid tables are rejected.
- Verify the rules of every type given its raw values, and that the types without rules keep their texts.
- Verify that the variations of coffee and of chocolate, and the coffee beans stay separate flavours in the embedded table.
- Verify that every `Raw` type gives its counter-type with the same edge and `weight`, given every edge that the data model defines for it.
- Verify the edges of the nodes of another type than the one of the raw value, and that a node without an edge in the data model is left out and reported.
- Verify that equal nodes and edges are merged, also if their `weight` differs, that the prices and reviews of different `Fact`s are not, and that several `Fact`s can share a node.
- Verify that `extend` keeps the nodes and the edges of the input, that repeating it changes nothing, and that its normalized nodes and edges are the ones of `normalize`.
- Verify that the results of both methods pass the validation of `repoGraph`, and that the extended graph is stored with `Write`, use the in-memory database.
- Verify that no graph is returned for the vault if no edge is left, that a graph without `Raw` nodes stays as it is, and that an invalid graph, or a node that contradicts a normalized one, is rejected.
- Verify the report of the values that are left out, unknown, and partly known.

### API

A single server handles all clients. The requests are routed by the path prefix:

| Prefix     | Response                 | Client       |
|:-----------|:-------------------------|:-------------|
| `/api/{*}` | JSON                     | REST clients |
| `/mcp/{*}` | JSON-RPC                 | MCP clients  |
| `/{*}`     | HTML pages and fragments | Webbrowser   |

The webUI is rendered on the server and enhanced with [htmx](https://htmx.org); its templates and static assets are in `knowledgeGraph/api/website`.

#### Endpoints

TODO

### AuthN/Z

The website is public except that submitting feedback requires the user to log in. All JSON API and MCP operations require login. 

TODO: the authentication provider and the session/token mechanism

## Data Model

### The Knowledge Graph

The model defined the knowledge graph around the cigar experience.

```yaml
Nodes:
  # where the data are coming from
  Fact:
    url: string, url
    createdAt: Unix epoch, int64
  # cigar's name, e.g., No. 2
  CigarName:
    v: string
  # cigar's series, e.g., Gold Label
  CigarSeries:
    v: string
  # cigar's brand, e.g., Montecristo
  CigarBrand:
    v: string
  # owner of the brand, top level of the brands' hierarchy, e.g., Oliva for the brands Oliva, and Nub
  CigarBrandFamily:
    v: string
  # manufacture factory, e.g., AJ Fernandez factory
  CigarManufacturer:
    v: string
  # blend master, e.g., Eladio Díaz
  CigarBlendMaster:
    v: string
  # e.g., Sun Grown
  CigarTobaccoLeafType:
    v: string
  # if the tobacco was aged, e.g., '5 years', or '3-6 years'
  CigarTobaccoAge:
    v: string
  # cigar's tobacco property, e.g., Sun Grown
  CigarTobaccoProperty:
    v: string
  # cigar's geometry - length in millimeters
  Length:
    mm: float64
  # cigar's ring gauge, e.g., 50, 42
  RingGauge:
    v: int
  # cigar's format, e.g., perfecto, robusto
  Vitola:
    v: string
  # cigar's strength in terms of nicotine: strong, medium, mild, mild-to-medium, medium-to-strong, very strong
  CigarStrength:
    v: string
  # cigar's body in terms of flavor intensity: full-body, medium, mild, medium-to-full, mild-to-medium
  CigarBody:
    v: string
  # image of a item
  Image:
    url: string, url
    info: string, optional
  # country, e.g., where the cigar was manufactured, or where the tobacco grew
  Country:
    v: string
  # cigar's price in a particular store
  Price:
    v: float64
    originalCurrency: string
    # when the price was checked last, the latest one marks the current price
    lastCheckedAt: Unix epoch, int64
    shopName: string
    # defines how many units correspond to the price, e.g., 1 - for a single cigar, or 20 - for a box of 20.
    unit: int
  # cigar, or food, or beverage flavour
  Flavor:
    v: string
  # indicates if the cigar is box-pressed
  CigarBoxpressed:
  # indicates is the cigar is made of chopped, or mixed tabacco, a/k/a Cuban sandwich
  CigarShortfiller:
  # indicates if the product was discontinued
  Discontinued:
  # indicates if the product is flavored, e.g., rum infused
  Flavored:
  # link to a video
  Video:
    url: string, url
    info: string, optional
  # free text description of a cigar, or brand
  Description:
    v: string
  # free text review, e.g., of a magazine
  Review:
    v: string
    # points that the source gives, as stated, e.g., 95
    score: string, optional
    # when the source published the review, as stated, e.g., the issue 02/2009
    date: string, optional
    # who published the review, e.g., the name of the magazine
    source: string, optional
  # beverage name, e.g, Coke Zero
  BeverageName:
    v: string
  # brand name of a beverage, e.g, Coca-Cola, or Aberlour
  BeverageBrand:
    v: string
  # beverage's strength in terms of ABV
  BeverageStrength:
    v: string
  # beverage's body in terms of flavor intensity and mouthfeel
  BeverageBody:
    v: string
  # food, e.g., dark chocolate 80%
  FoodName:
    v: string
  # food brad, e.g., Lindt
  FoodBrand:
    v: string
  # food's strength in terms of pungency, spiciness, acidity
  FoodStrength:
    v: string
  # food's body in terms of richness, viscosity, chewiness
  FoodBody:
    v: string
  # place to enjoy the cigar, e.g., sea side, or tropical forest, or on-a-go
  Place:
    v: string
  # weather to enjoy the cigar, e.g., sunny, or rainy day
  WeatherCondition:
    v: string

Edges:
  - Fact-[:id]->CigarName
  - Fact-[:id]->CigarSeries
  - Fact-[:id]->CigarBrand
  - Fact-[:id]->CigarBrandFamily
  - Fact-[:id]->BeverageBrand
  - Fact-[:id]->BeverageName
  - Fact-[:id]->FoodBrand
  - Fact-[:id]->FoodName
  - Fact-[:manufacturing]->CigarManufacturer
  - Fact-[:manufacturing]->CigarBlendMaster
  - Fact-[:manufacturing]->Country
  - Fact-[:manufacturing]->Discontinued
  - Fact-[:manufacturing]->CigarShortfiller
  - Fact-[:manufacturing]->Flavored
  - Fact-[:wrapper]->CigarTobaccoLeafType
  - Fact-[:binder]->CigarTobaccoLeafType
  - Fact-[:filler]->CigarTobaccoLeafType
  - Fact-[:wrapper]->CigarTobaccoProperty
  - Fact-[:binder]->CigarTobaccoProperty
  - Fact-[:filler]->CigarTobaccoProperty
  - Fact-[:binder]->CigarTobaccoProperty
  - Fact-[:filler]->CigarTobaccoProperty
  - Fact-[:wrapper]->CigarTobaccoProperty
  - Fact-[:binder]->CigarTobaccoAge
  - Fact-[:filler]->CigarTobaccoAge
  - Fact-[:wrapper]->CigarTobaccoAge
  - Fact-[:wrapper]->Country
  - Fact-[:binder]->Country
  - Fact-[:filler]->Country
  - Fact-[:wrapper]->CigarTobaccoAge
  - Fact-[:binder]->CigarTobaccoAge
  - Fact-[:filler]->CigarTobaccoAge
  - Fact-[:withTobacco]->CigarTobaccoProperty
  - Fact-[:withTobacco]->CigarTobaccoAge
  - Fact-[:shape]->Length
  - Fact-[:shape]->RingGauge
  - Fact-[:shape]->Vitola
  - Fact-[:shape]->CigarBoxpressed
  - Fact-[:experience]->Flavor:
      # share of the flavour in the whole flavour profile, e.g., 0.25 for the score 2 if all scores sum up to 8
      weight: float64, optional
  - Fact-[:experience]->CigarStrength:
      weight: float64, optional
  - Fact-[:experience]->CigarBody:
      weight: float64, optional
  - Fact-[:experience]->Place:
      weight: float64, optional
  - Fact-[:experience]->WeatherCondition:
      weight: float64, optional
  - Fact-[:experience]->BeverageStrength:
      weight: float64, optional
  - Fact-[:experience]->BeverageBody:
      weight: float64, optional
  - Fact-[:experience]->FoodStrength:
      weight: float64, optional
  - Fact-[:experience]->FoodBody:
      weight: float64, optional
  - Fact-[:price]->Price
  - Fact-[:media]->Image
  - Fact-[:media]->Video
  - Fact-[:textInfo]->Description
  - Fact-[:textInfo]->Review
  - Review-[:reviews]->CigarName
  - Review-[:reviews]->CigarBrand
  - Review-[:reviews]->CigarSeries
  - Review-[:reviews]->BeverageName
  - Review-[:reviews]->BeverageBrand
  - CigarBrandFamily-[:sub]->CigarBrand
```

- Every node is identified by two separate criteria: its label, i.e. the node's type, and the attribute `idf`, which is required except for the types without key values. The `idf` does not contain the label, so that a label can be renamed without updating any stored `idf`. The nodes with the same type and `idf` are merged into one. The nodes of different types can have the same `idf`, e.g., `CigarName` and `Vitola` "Toro", and stay different nodes.
  - `idf` is the concatenation of the node's key values in the order listed below, without the node's type, and without a separator, e.g., `Eladio Díaz` for a `CigarBlendMaster`, `50` for a `RingGauge`, or the `url` for a `Fact`. The values are used as is, the numbers are converted to strings.
  - The key values are:
    - `Fact`: `url`.
    - `Image`, `Video`: `url`.
    - `Description`, `Review`: `url` of the `Fact` that the node is connected to.
    - `Price`: `url` of the `Fact` that the node is connected to, `shopName`, `v`, `originalCurrency`, `unit`.
    - `Length`: `mm`.
    - `RingGauge`: `v`.
    - `CigarBoxpressed`, `CigarShortfiller`, `Discontinued`, `Flavored`: none. They have no `idf`, and no other property: all nodes of such a type are the same, so their merge and recreation are always identical, and the label alone identifies them. A database has at most one node of each of these types.
    - all other nodes: `v`.
  - `idf` of the system node `Commit` is the run ID.
  - When a node is merged into the existing node with the same type and `idf`, the existing node gets the properties of the merged one, whatever its type:
    - the changed properties are updated, and the missing ones are removed.
    - all previous properties are preserved in the system edge `nodeUpdated`, one edge per update. Nothing is recorded if the properties are equal.
  - Price history: the unchanged price updates `lastCheckedAt` of its node, and the changed price is a new node next to the existing ones. The `Fact` is connected to the current price with `price`, and to the previous ones with `had_price`: a query of the price history reads both. The latest `lastCheckedAt` marks the current price, unless the `Fact` has no edge `price`: then it has no current price.
  - `url` of a `Fact` is unique per item: if a page describes several cigars, or has several reviews, the extractor adds a `#fragment` to the `url`.
  - Note: it is assumed that there is a dedicated `Fact` per `Review`, or `Description`. Every `Review`, `Description` and `Price` is connected to exactly one `Fact`.
  - `CigarBrandFamily` is created only if a `Fact` backs it, e.g., the website of the brands' owner. The `Fact` is connected to the family, and not to its brands.
  - The `Fact` of a product is connected to its `CigarBrand` only, and not to the family.
- Every edge has the system field `identifier` with uuidV7 set upon creation.
- The type of every edge is changed upon deletion: the string `had_` is prefixed to the original value.
- The type of every deleted edge is changed upon recreating: the prefix `had_` is removed.
- The `experience` edge has optional property `weight` stored as float.
- `weight` is a part of the identity of an edge. Weight history: the edge with a changed `weight` is a new edge next to the previous one, which is deleted and keeps its `weight`, e.g., `had_experience` with 0.25 next to `experience` with 0.5. Two nodes have one active edge of a type at most.
- The graph contains the system node `Commit` with the properties:
  - `idf`: string, the `runID` as is, provided by the system that mutates the database state, e.g., data extraction run, or data aggregation run ID.
  - `gitSha`: string, git state SHA that corresponds to the app that mutates the database state.
  - `createdAt`: int64, creation timestamp as Unix epoch in seconds.
- The graph contains the following system edges that connect the system node `Commit` with the knowledge graph nodes:
  - `nodeCreated`: indicates that a knowledge graph's node was created.
  - `nodeDeleted`: indicates that a knowledge graph's node was deleted.
  - `nodeUpdated`: indicates that a knowledge graph node's properties were modified. It keeps all the properties of the node before its mutation to allow rollback.
  - `edgeCreated`: indicates that an edge between two knowledge graph's nodes was created. It connects the `Commit` node with the star and end nodes of the created edge. It is recorded in the vault only, not in the databases of the individual Data Sources: their edges are dated by the uuidV7 in `identifier`.
  - `edgeDeleted`: indicates that an edge between two knowledge graph's nodes was deleted. It connects the `Commit` node with the star and end nodes of the deleted edge, one edge per `Commit` and node. It is recorded in the databases of the individual Data Sources as well. The recreation of a deleted edge is recorded as its creation, i.e. not in the individual Data Sources.
- Every node type has the "Raw" counter-type used by [extractors](#extractors) to record fetched data from the [source](sources.yaml), e.g., `CigarBrandRaw`, `CigarNameRaw`.
- A `Raw` type has the same properties semantic (not values!) and the same edges as its counter-type, e.g., `Fact-[:id]->CigarBrandRaw`, and `Review-[:reviews]->CigarBrandRaw`.
- The nodes without `Raw` counter-types:
  - `Fact`
  - `Image`
  - `Video`
  - `Review`
  - `CigarBrandFamily`
  - `CigarBoxpressed`
  - `CigarShortfiller`
  - `Discontinued`
  - `Flavored`
  - `Description`
- The knowledge graph vault that merges data from all extracted sources only maintains nodes without the suffix `Raw`.

### Users Feedback

TODO

## Data Sources

The data sources are listed in the file [sources.yaml](sources.yaml).
For every source with an extractor, `mapping` maps every field of its records to `{{nodeType}}.{{attr}}` of the [Data Model](#the-knowledge-graph), or to `null` if the field is not stored.

## Repo Structure

```command-line
.
├── infrastructure            <- contains the terraform manifest to provision the app infra
├── knowledgeGraph            <- the core: logic to maintain and distribute the data
│   ├── adapter               <- shared crates that define source and destination adapters
│   │   ├── cli               <- common interface to run the extractors
│   │   ├── http              <- http client
│   │   ├── logging           <- logs sink client
│   │   ├── repoGraph         <- client to the graph database
│   │   └── repoRecommendation <- client to the database with the users requests and feedback
│   ├── api                   <- interface access to the data graph: webUI, JSON API and MCP
│   │   └── website           <- webUI artifacts: templates, static assets
│   ├── extractor             <- apps to extract the data from a source and store it to a dedicated graph, one app per source
│   │   └── values            <- library: conversions of the source values that several extractors need
│   │       └── transformers  <- library: transformers of the source's raw nodes into the normalized nodes of the vault
│   └── merger                <- app to merge individual source's knowedge graphs into the main knowledge graph
└── website
    └── lp                    <- static landing page
```
