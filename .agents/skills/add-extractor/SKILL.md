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
│   ├── main.rs         only wires the source into adapter_cli and exits with its result
│   ├── lib.rs          implements the extractor trait from the adapter crates
│   ├── listing.rs      listing/search page → detail URLs, pagination
│   └── detail.rs       detail page → typed record
└── tests/
    ├── fixtures/       saved html/json
    └── extract.rs      fixtures → expected graph
```

- Use `adapter_http` for every request. It owns retries, back-off, the delay between requests and the User-Agent. Do not create another HTTP client.
- Use `adapter_repo_graph` for every write. Do not write Cypher in an extractor; if a needed operation is missing, add it to `adapter_repo_graph` following the `neo4j` skill.
- Use `adapter_cli` for arguments, logging and exit codes so that every extractor is run the same way. Do not parse arguments in the extractor.
- Parsing functions are pure: bytes in, typed record out. Keep fetching and parsing separate.

## Mapping to the graph

- Follow the README data model exactly. Each scraped page produces one `Fact` (`uuid` v7, `url`, `createdAt`, `gitSha`) linked to value nodes by the listed edge types.
- **Always preserve the original values.** Write texts exactly as the source has them: no synonyms, no change of case, nothing cut off or rephrased. Only these conversions are allowed:
  - a text that holds a number becomes the number, e.g. ring gauge `"50"` → `50`;
  - a text that lists several flavours is split into one node per item;
  - a tobacco text of nothing but countries, separated by spaces, punctuation or "and", is split into one `Country` per item, e.g. `"Ecuador Cameroon"` → `"Ecuador"` and `"Cameroon"`. Adjectives count, and stay as spelled: `"Nicaraguan"`;
  - a tobacco text that holds anything else, e.g. `"Ecuador Habano"`, stays whole and unchanged as one `CigarTobaccoLeafType`, and each country named in it, here `"Ecuador"`, also gives a `Country`. Here only names count, as whole words, not adjectives: `"Habano (Nicaraguan)"` gives no `Country`. Neither does a text with "seed" or "sandwich": it names the origin of the seed, or the style;
  - a length is converted to millimetres, because the data model has only `mm`.
- Prices are not converted either: `v` and `originalCurrency` as in the source, and `unit` is the number of cigars that the price buys. Connect every `Price` to exactly one `Fact`. A changed price becomes a new node next to the old ones without any action of the extractor.
- Code for these conversions that several extractors need belongs in an adapter crate, not in the extractor.
- A missing attribute means no edge. Never write empty strings, `"N/A"` or guessed values.
- One `Write` must not contain two nodes with the same type and `idf` but different properties, e.g. two `Fact` nodes with the same `url`: the whole call is rejected. Remove the duplicates of an item before the call.
- `Write` is idempotent: repeating it with the same graphs changes nothing. A new run on unchanged pages adds no nodes except its `Commit`: it updates the properties of the run, i.e. `uuid`, `createdAt` and `gitSha` of `Fact` and `lastCheckedAt` of `Price`, and a property that is not written is removed from the stored node. Attributes that disappeared are handled with the `had_` rename, and every mutation is tied to the run's `Commit` node.
- If the source has data that the model cannot hold, stop and propose a README model change to the user.

## Tests (write first)

- Each fixture detail page → asserted record, field by field.
- Listing fixture → asserted detail URLs and next page.
- A page with missing attributes → no edges for them, no panic.
- End to end with fixtures and an in-memory graph: write the same graphs twice and assert that the second call changes nothing.

## Wiring

- Add the crate to the workspace members.
- Add the source to the scheduled extraction workflow in `.github/workflows/` (S3 download → extract → S3 upload, as in the README "Data Extraction"). If that workflow does not exist yet, ask the user before creating it.
- Fill in `detailFilters` in `sources.yaml` if it was verified.
- Add the `CHANGELOG.md` entry.
