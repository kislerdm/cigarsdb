## Unreleased

### Changed

- Changed the project's design fundamentally.

### Added

- Added provider-neutral agent instructions, skills, reviewer prompts, command permissions and a formatting helper in `AGENTS.md` and under `.agents/`.
- Added the orchestrator, worker and reviewer roles: a worker delivers a single step per session, and a reviewer reviews and fixes it.
- Added the Cargo workspace with the skeleton of the adapters `cli`, `http`, `logging` and `repoGraph`, and of the extractor `cigarfinder`.
- Added the types `Graph`, `Node` and `Edge`, the validation against the data model and the calculation of `idf` to the adapter `repoGraph`; `idf` is the key values of a node without its type, e.g. `50` for a `RingGauge`, so that a type can be renamed without updating it, and the types without key values, e.g. `Flavored`, have none, and a single node.
- Added the reading of a page of products of the cigarfinder.com API to the extractor `cigarfinder`; a malformed record is reported without failing the page.
- Added the unit of the length, and the names of the product attributes that are not read, to the records of the extractor `cigarfinder`; ratings are ignored.
- Added the validation to the adapter `repoGraph` that rejects the nodes with the same type and `idf` and different properties in one input.
- Added the conversion of a cigar of the cigarfinder.com API to a graph of the data model to the extractor `cigarfinder`; values that cannot be read with certainty are reported, and the seller's link is not read anymore.
- Added the `Client` to the adapter `repoGraph`: it opens, or creates the `.rl` database, stored as Parquet, and merges the graphs with `write` in a single transaction. The created and updated nodes, and the deleted edges are recorded against the `Commit` of the run, which has its `gitSha`; `edgeCreated` is left to the vault.
- Added the merge by node type and `idf` to the adapter `repoGraph`: a stored node of any type gets the properties of the input, missing ones are removed, and all previous ones are kept in `nodeUpdated`.
- Added the price history: `Price` has `lastCheckedAt` instead of `createdAt`, and is identified by its `Fact`, shop, amount, currency and unit. An unchanged price updates `lastCheckedAt`, a changed one is a new node, and only the current one is connected with `price`, the previous ones with `had_price`.
- Added the deletion of edges to the adapter `repoGraph`: a stored edge of a node of the input that is missing in the input gets the prefix `had_`, and loses it when it returns, so that only the current values are connected with active edges. All edges of a node have to be written in one call.
- Added the rule that the extractors preserve the original values to the skill `add-extractor`, and applied it to the extractor `cigarfinder`: texts are written exactly as sent, only numbers are converted, and flavours and countries of tobacco origin are split.
- Added a `Country` for every country named in a tobacco text, e.g. "Ecuador Habano", next to the leaf type of the whole text, to the extractor `cigarfinder`; a text with "seed" or "sandwich" gives none, and a text of countries only, e.g. "Ecuador Cameroon", gives no leaf type.
- Added the report of prices that cannot be stored, of implausible lengths, and of values that contradict each other within a record to the extractor `cigarfinder`.
- Added the `Client` to the adapter `http`: it retries failed requests after the delay of `Retry-After`, or of a `constant`, `linear` or `exp` back-off, and gives up with an error that names the url, the attempts and the last cause. `send` streams the response body, `fetch` reads it into memory and also retries if it breaks off.
- Added the toolchain pins for Rust 1.101.0 and Terraform 1.17.3, and the CI workflow to lint and test the Rust workspace and to validate the terraform manifests.
- Added the `Logger` to the adapter `logging`: it writes jsonl lines with a UTC `timestamp`, the `gitSha` and the `runID` to stdout and stderr, and to the file at `logPath`, filtered by `level`.
- Added the `Config` to the adapter `cli`: the arguments of the command line, `config` and `configPath`, with the new required `gitSha`, and the new optional `ccLimit`, `dbPath`, `runID`, `logLevel` and `logPath`, and early errors that name the source and the argument, also for an argument that is set in more than one source.
- Added the library `values` of the extractors with the conversions that several of them need: placeholders, the leaf type and countries of a tobacco text, the length in millimetres and the ring gauge. They moved from the extractor `cigarfinder`, which behaves as before.
- Added the extractor `humidordb` with the reading of the brands, lines, sizes and single cigars of the humidordb.com API: a malformed entry is reported without failing the response, and the member IDs are not read.
- Added the conversion of a single cigar of the humidordb.com API to a graph of the data model to the extractor `humidordb`: values are stored as sent, hidden cigars are not stored, unreadable values are reported, the cigar type and shape are ignored, `familyName` is the series only without a `line`, and a cigar with a malformed `hidden` fails.
- Added the run of the extractor `humidordb`: it takes the brands one after another, fetches their cigars in batches of `ccLimit` concurrent requests, each id once, and stores each batch; it logs every brand, everything left out and the counts of the site that differ from its lists, stops after 20 requests in a row without an answer of the API, and fails if something was lost or nothing was stored.
- Added the run of the extractor `cigarfinder`: it pages the cigar categories 1 and 3 in batches of `ccLimit` concurrent requests, stores each batch, logs failed pages and everything left out, and fails if pages were lost or nothing was stored.
- Added the mapping of every field of cigarfinder.com and humidordb.com to the nodes and attributes of the data model to `sources.yaml`. The orchestrator adds it for every new extractor, and gets the user's feedback on it before the review.
- Added the extractor `cigarworld` with the parsing of the German cigar listing, brand, series and cigar pages of cigarworld.de, without samplers and user reviews.
- Added the conversion of a brand, series and cigar of cigarworld.de to graphs of the data model to the extractor `cigarworld`: values are stored as stated, unreadable ones are reported, and user ratings and the prices of discontinued packages are left out.
- Added the magazine ratings of cigarworld.de that have a text as `Review` nodes, each with its own `Fact`, and the flavours of the average aroma wheel, weighted by their share in the sum of the scores, to the extractor `cigarworld`.
- Added the run of the extractor `cigarworld`: it pages the cigar listing, fetches each series, brand and cigar page once, with at most `ccSeriesLimit` (default 5) and `ccCigarLimit` (default 10) concurrent requests, both set in `config` or the file of `configPath`, and stores them batch by batch; it logs failed pages, everything left out and the series that do not list the number of articles they state, stops after 20 requests in a row without a page, and fails if pages were lost or no cigar was stored.
- Added the optional texts `score`, `date` and `source` to the node `Review`, and the optional property `weight` to every edge `experience`: an edge with a changed `weight` is a new edge, and the previous one is kept as `had_experience` with its `weight`.
- Added the German names of the countries, "Haiti" and "Iran", and the German placeholders, e.g. "unbekannt / geheim", to the library `values` of the extractors; the placeholders of all languages are recognised in every source.
- Added the hierarchy of the cigar brands to the data model and the adapter `repoGraph`: the node `CigarBrandFamily`, and the edge `sub` from a family to its brands.
- Added the `Raw` node types of the databases of the sources, e.g. `CigarBrandRaw`, and the transformers that normalize them for the vault, to the specification in `README.md`; the adapter `repoGraph` accepts the `Raw` types next to the other ones, the extractors do not write them yet.
- Added the library `transformers` of the extractors: it turns the `Raw` nodes of a source into the normalized nodes of the vault with their edges, either instead of the `Raw` nodes or next to them, and reports the values that are left out, taken over in part only, or not in the tables. The mapping of the brands, countries, strengths, tobaccos, vitolas and flavours is defined in csv files. No app runs it yet.

## 0.5.0 - 2026-11-23

### Added

- Added package `extract/cigarcentury` to extract data from cigarcentury.com, including the specialized ratings, colour, box-pressed flag and flavour profile.
- Added package `extract/cigargeeks` to extract data from cigargeeks.com, with retries and back-off delays for pages that return no data.
- Added the Neo4j storage client (`storage/neo4j`) and the `cmd/upsertdb` command to upsert the JSON records into the graph database; maps are serialised as JSON node parameters.
- Added the `wbulk` command line flag (default `true`) to overwrite records in bulk for every fetched page.
- Added the `Color` and `SpecializedRatings` attributes to the cigar record.
- Added the `transform/dimension` package with country, format, tobacco type and string normalisation.
- Added the knowledge graph data model (`graph-model.json`, `graph-model.png`) to the README.
- Added the landing page under `website/` and the GitHub Actions workflow to deploy it to GitHub Pages.
- Added the `db` git submodule pointing to the `data` branch.

### Changed

- **[BREAKING]** The storage `Write` method now accepts a slice of records and returns a slice of IDs; `WriteBulk`, `Seek` and the `Seeker` interface were removed.
- **[BREAKING]** The wrapper, binder and filler tobacco variety and property attributes changed from a string to a list of strings. JSON keys are now camel-cased, e.g. `BinderTobaccoVariety` is now `binderTobaccoVariety`.
- The record ID in the `fs` storage is now derived from the name, brand and URL, so records with the same name no longer collide.
- The page counter advances only after records were fetched; an empty page triggers a cool-off delay before the next request.
- Records are written to the destination only when the page was processed without errors.
- Added a 5-second delay between page requests to avoid overloading the source websites.
- Upgraded `actions/setup-go` to v5.3.0 and `golangci/golangci-lint-action` to v6.5.0; updated the linter configuration.

### Fixed

- Fixed the `noblego.de` extraction of the wrapper tobacco variety when the attribute is absent.

## 0.4.1 - 2025-02-15

### Added

- Added the dynamic backoff calculation to the http client.

### Fixed

- Fixed the floating point rounding when storing data after parsing string to float64 and converting cm to mm.
- Fixed extraction of the following attributes from noblego.de:
  - `WrapperTobaccoVariety`;
  - `Format`;
  - `Construction`.

## 0.4.0 - 2025-02-15

### Added

- Added package `extract/cigarworld` to extract data from cigarworld.de.
- Added data mini-batching to persist data between sink of the data from a single page. 

## 0.3.0 - 2025-02-12

### Added

- Added filter to fetch the data from noblego.de corresponding to the cigars with defined gauge.

### Fixed

- Fixed links and additional information extraction from noblego.

### Changed

- **[BREAKING]** Changed the video URL type from map to slice.

## 0.2.0 - 2025-02-11

### Added

- Added the `Seek` method to the `fs` storage implementation to search for records using cigar name.
- Added freetext description extraction to the package `extract/nobelgo`.
- Added youtube link extraction to the package `extract/nobelgo`.

## 0.1.0 - 2025-02-10

### Added

- Added the package `extract/nobelgo` to extract data from nobelgo.de.
- Added the command line configuration:
  - output directory;
  - number of records per page to limit data fetching;
  - the page to start data fetching;
  - the page to end data fetching.
