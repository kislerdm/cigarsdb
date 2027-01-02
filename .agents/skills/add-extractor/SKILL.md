---
name: add-extractor
description: Step-by-step procedure to add or change a data extractor for one source from sources.yaml. Use when asked to add, fix or extend an extractor under knowledgeGraph/extractor/.
---

# Add an extractor

One source in `sources.yaml` is one binary crate `knowledgeGraph/extractor/<source>/` named `extractor_<source>`.

`<source>` is the host name without `www.` and without the top-level domain, lower-case, with `-` replaced by `_`:

- `https://www.noblego.de/` → `noblego`
- `https://cigar-coop.com/` → `cigar_coop`
- on a collision, append the top-level domain: `whisky_de`, `whisky_com`

The same id names the output file `<source>.rl` and the S3 key in the README.

## Before coding

1. Find the entry in `sources.yaml`. If `detailFilters` is empty, the detail-page marker is unverified: ask the user for it, or for permission to fetch a few pages to determine it.
2. Check the site's `robots.txt` and terms. If scraping the needed paths is disallowed, stop and tell the user.
3. Ask the user before fetching live pages to capture fixtures. Fetch the minimum (one listing page, two or three detail pages), save them unmodified under `tests/fixtures/`, and never fetch from tests.

## Structure

```
knowledgeGraph/extractor/<source>/
├── Cargo.toml          package extractor_<source>, [lints] workspace = true
├── src/
│   ├── main.rs         only wires: arguments, logger, client, database, run, exit status
│   ├── lib.rs          exports the parsing, the conversion and run
│   ├── run.rs          fetch → parse → convert → write, with everything injected
│   ├── page.rs         bytes of a page → typed records
│   └── convert.rs      record → graph
└── tests/
    ├── fixtures/       saved html/json
    ├── page.rs         fixtures → records
    ├── graph.rs        records → graphs
    ├── run.rs          a whole run with a stubbed transport and an in-memory database
    └── binary.rs       --help and wrong arguments only: nothing that could reach the source
```

`extractor/cigarfinder` is the reference for a paged listing, `extractor/humidordb` for an API with several levels, e.g. brands, their lines, and the single cigars. A source with listing and detail pages adds a module that reads the detail urls of a listing.

- `run` takes the `adapter_http::Client`, the `GraphRepository`, the `Logger` and the `Timer`, so that tests need no network, clock or sleep. Build one client and one repository per run.
- Use `adapter_http` for every request, with `Client::fetch` for a page: it owns retries, back-off and the default User-Agent. Do not create another HTTP client. It returns a response of a status that is not retried, e.g. 404: check the status.
- Fetch in batches of at most `ccLimit` concurrent requests, and start the next batch when the previous one is stored. With several levels, take the entries of the upper one, e.g. the brands, one after another, and finish and store each before the next one. Do not pause between requests or batches: the retries of `adapter_http`, which follow `Retry-After`, slow the extractor down when the server asks for it. Do not add another retry or delay.
- Use `adapter_repo_graph` for every write: `write` blocks, call it in `tokio::task::spawn_blocking`. Do not write Cypher in an extractor; if a needed operation is missing, add it to `adapter_repo_graph` following the `neo4j` skill.
- Use `adapter_cli` to parse the arguments, so that every extractor is run the same way. It only returns the `Config`, or an error, also for `--help`: `main.rs` prints, checks `kind` and `name`, builds the logger (`adapter_logging`, `Config::logging`) and sets the exit status. Open the database, with the `runID` and the `gitSha` of the `Config`, before the first request. Do not parse arguments in the extractor, except for its own configs.
- A config that only one extractor has, e.g. `ccSeriesLimit` of `cigarworld`, does not modify `adapter_cli`: it is provided with `config`, or `configPath`, and the extractor reads it and passes the rest on to `adapter_cli`. Such limits replace `ccLimit`.
- Log the start and the end with counts, each batch (with several levels: each entry of the upper one instead, with its position), failed pages with their url, a count of the source that differs from the entries of its list, and everything that is left out. No response bodies: cut quoted texts short, and limit lists of values, which can differ in every record.
- A failed page does not stop the run, but the run ends with an error, also if nothing could be stored. A failed batch of several pages, two failed batches in a row, or a failed write stops it. With several levels, where single requests fail rather than pages: 20 failed requests in a row, or a failed write. An answer of the API without the item, i.e. 400, 404, 410 or a malformed item, is lost, but ends the row: a run that stops at many of them would never get behind them.
- With several levels, fetch an item once per run, also if several entries name it, and check that the response is of the requested one. Keep no more than the ids and the counts in memory.
- Records move to later pages while a run lasts: a page of known records does not mean that the paging is broken. An empty page is the end of the listing only if its `count` says so, otherwise it is a failed page.
- Parsing functions are pure: bytes in, typed record out. Keep fetching and parsing separate.

## Mapping to the graph

- `mapping` of the source in `sources.yaml` defines which field goes to which `{{nodeType}}.{{attr}}`: every field of a record, or `null` if it is not stored. For a new extractor the orchestrator writes it after the initial implementation and gets the user's feedback before the review, see the `dispatch` skill: the worker reports the target of every field, and the reviewer brings the code in line with the confirmed `mapping`. Later, change both together. Do not repeat the mapping in `.decisions/`.
- **Write the `Raw` node types**, e.g. `CigarBrandRaw`, for every type that has one in the README. The types without a `Raw` counter-type, e.g. `Fact`, `Review` and `Flavored`, are written as they are, except `CigarBrandFamily`, which no extractor writes. The type names in this skill stand for their `Raw` counter-types. An extractor never normalizes: that is the task of the transformers in `extractor/values`, which prepare the graph for the merge into the vault.
- Follow the README data model exactly. Each scraped page produces one `Fact` (`url`, `createdAt`) linked to value nodes by the listed edge types, and another one with a `#fragment` in its `url` per `Review` on the page.
- **Always preserve the original values.** Write texts exactly as the source has them: no synonyms, no change of case, nothing cut off or rephrased. Only these conversions are allowed:
  - a text that holds a number becomes the number if the data model defines the property as one, e.g. ring gauge `"50"` → `50`, but the `score` of a `Review` stays the text `"95"`;
  - a text that lists several flavours is split into one node per item;
  - a tobacco text of nothing but countries, separated by spaces, punctuation or "and", is split into one `Country` per item, e.g. `"Ecuador Cameroon"` → `"Ecuador"` and `"Cameroon"`. Adjectives count, and stay as spelled: `"Nicaraguan"`;
  - a tobacco text that holds anything else, e.g. `"Ecuador Habano"`, stays whole and unchanged as one `CigarTobaccoLeafType`, and each country named in it, here `"Ecuador"`, also gives a `Country`. Here only names count, as whole words, not adjectives: `"Habano (Nicaraguan)"` gives no `Country`. Neither does a text with "seed" or "sandwich": it names the origin of the seed, or the style;
  - a length is converted to millimetres, because the data model has only `mm`.
- Apart from these conversions, a source field is mapped as a whole to its node, and names are not taken apart to fill other nodes, e.g. the vitola `"Robusto Connecticut (Cellophane)"` is one `Vitola`.
- Prices are not converted either: `v` and `originalCurrency` as in the source, and `unit` is the number of cigars that the price buys. Connect every `Price` to exactly one `Fact`. A changed price becomes a new node without any action of the extractor: only the new one keeps the edge `price`, the old ones get `had_price`.
- Code for these conversions that several extractors need belongs in the library `extractor/values` (`extractor_values`), not in the extractor. Use `tobacco` for every tobacco text, `millimetres_per` and `millimetres` for a length, and `ring_gauge` for a ring gauge given as text. A new spelling of a country is added to its `COUNTRIES`, in lower case.
- A missing attribute means no edge. Never write empty strings, `"N/A"` or guessed values: leave out what `extractor_values::is_placeholder` recognises.
- **Use the single `is_placeholder` for every source, regardless of its language.** A placeholder in another language is added to its list `PLACEHOLDERS`. Never add a function or a list per language, or per source.
- One `Write` must not contain two nodes with the same type and `idf` but different properties, e.g. two `Fact` nodes with the same `url`: the whole call is rejected. Remove the duplicates of an item before the call.
- One `Write` must contain all edges of its nodes, e.g. all attributes of a `Fact`: `Write` marks the stored edges of these nodes that are missing in the call as deleted. A second call in the same run with other edges of the same `Fact` deletes the ones of the first call. Hence remove the duplicates of an item over the whole run. An attribute that is left out, e.g. because it cannot be read, counts as removed.
- `Write` is idempotent: repeating it with the same graphs changes nothing. A new run on unchanged pages adds no nodes except its `Commit`: it updates the times, i.e. `createdAt` of `Fact` and `lastCheckedAt` of `Price`, and a property that is not written is removed from the stored node. The edge of an attribute that disappeared or changed is renamed to `had_<type>` by `Write`, and back if the attribute returns. Every mutation is tied to the run's `Commit` node.
- If the source has data that the model cannot hold, stop and propose a README model change to the user.

## Tests (write first)

- Each fixture detail page → asserted record, field by field.
- Listing fixture → asserted detail URLs and next page.
- A page with missing attributes → no edges for them, no panic.
- A run with a stubbed transport and an in-memory graph: paging, the concurrency limit, duplicates, failed pages, write errors. `GraphRepository` cannot read yet: run twice and assert that the second run writes the same graphs, except for the values of the run.

## Wiring

- Add the crate to the workspace members.
- Add the source to the scheduled extraction workflow in `.github/workflows/` (S3 download → extract → S3 upload, as in the README "Data Extraction"). If that workflow does not exist yet, ask the user before creating it.
- Fill in `detailFilters` in `sources.yaml` if it was verified.
- Add the `CHANGELOG.md` entry.
