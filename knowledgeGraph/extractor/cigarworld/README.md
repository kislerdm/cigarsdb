# extractor_cigarworld

Extracts series and cigars from <https://www.cigarworld.de/> (German pages).

## Algorithm

1. Fetch `https://www.cigarworld.de/zigarren?von={offset}`, with `offset = (page - 1) * 30`. `maxPage` is the last option of `select#pagination_select`.
2. Take the links to the series pages from the `href` of the tags `a.search-result-item-inner`.
3. Loop over the series, at most `ccSeriesLimit` at a time.
4. On the series page:
   1. take the inner content of `div.DetailInfo-descriptionText` as the information connected to the `Fact` of the series;
   2. take the links to the cigars from the `href` of the tags `a.DetailVariant-variantName`.
5. Loop over these links and extract the information of each cigar, at most `ccCigarLimit` at a time.
6. Store the data in the database in batches of `ccCigarLimit`.

The information of a brand comes from its brand page, e.g. `https://www.cigarworld.de/davidoff`, which a series page links to. Each brand page is read once, when a series first links to it.

## Run

From `knowledgeGraph/`:

```sh
cargo run --release --locked -p extractor_cigarworld -- \
  --kind extractor --name cigarworld --gitSha "$(git rev-parse HEAD)" \
  --config '{"ccSeriesLimit": 5, "ccCigarLimit": 10}' \
  --logPath cigarworld.log
```

The graphs are stored in `cigarworld.rl`, unless `dbPath` says otherwise.

### Arguments

The ones of `adapter_cli`, and two of this extractor:

| Argument | Max number of concurrent requests of | Default |
|---|---|---|
| `ccSeriesLimit` | series pages, and brand pages | 5 |
| `ccCigarLimit` | cigar pages. Also the max number of graphs of a write | 10 |

- They are keys of the JSON of `--config`, or of the file of `--configPath`, whole numbers of at least 1. They are not flags of the command line, and `--help` does not list them.
- As every argument, a limit is set in one source only: one in both `--config` and the file is an error.
- The extractor takes them out, and `adapter_cli` reads the rest. The file is never changed: if it has a limit, or is a pipe, `adapter_cli` reads a temporary copy, which only the user can read, and which is deleted before the run starts.
- `ccLimit` is not used: `adapter_cli` accepts it, and it has no effect.

### Storage

- The brand and series graphs of a batch of series are stored before their cigars are read.
- A page is requested once per run, and stored once under its canonical url, also if several links name it.
- The magazine ratings of a cigar are part of its graph.

### Failures

- A page that fails does not stop the run. The run ends with an error, if a page failed, or no cigar could be stored.
- A series page that states a number of articles ("8 Artikel"), but lists none of them, counts as failed. Another difference between the two is only logged.
- The run stops after 20 requests in a row that give no page of the site, e.g. no answer, status 403, or the page of a firewall. It finishes the batch first. Status 400, 404, 410, and a page of the site that cannot be read, end the row.
- A failed write stops the run.
- It also stops without the first page of the listing, and if a page of the listing links the same series as the page before: the paging would not work.

## Rules

- Samplers are skipped, and user reviews are not stored.
- The listing also links single cigars under `a.search-result-item-inner`, e.g. its bestsellers. Step 2 takes the series links only.

## Mapping

The fields of every page are mapped in `sources.yaml`. The decisions behind it:

- The cigar name is the one within the series, e.g. "No. 2", and the series name is without the brand, e.g. "Grand Cru".
- The introduction (teaser) of a brand is dropped when the brand has a longer description.
- The mark "Auslaufartikel" defines `Discontinued`.
- `CigarShortfiller` is set only if the production type says "(Shortfiller)".
- The ratings of the users are not stored, except for the average of their aroma wheels, see below.
- Prices of packages that are out of stock are current prices. Discontinued packages give no `Price`.
- Countries stay as the German pages name them, e.g. "Kuba".

### Magazine ratings

Each magazine rating with a text is a `Review` node: the text is `v`, the magazine name `source`, "Punkte: 95" `score`, and "Ausgabe: 02/2009" `date`.

- The points are stored as the text that the page states, e.g. "95", and not as a number.
- A rating without a text is not stored. The points and the issue can be missing.
- Each rating has its own `Fact`. Its `url` is the one of the cigar page with the magazine and the issue as the fragment, e.g. `#magazinbewertung-finest-tabacco-02-2009`, so that it stays the same when the page adds another rating. A second rating of the same issue ends with `-2`.
- The `Review` is connected with `reviews` to the name, the series and the brand of the cigar.

### Aromas

The aromas come from the first aroma wheel of a cigar page, the average: the attribute `data-content` of the tag `canvas.aromaimg`. The other wheels of the page belong to user reviews and are not read. Each digit is the score of one flavour, in this order:

`Holz`, `Pfeffer`, `Gras`, `Frucht`, `Creme`, `Süß`, `Nuss`, `Schokolade`, `Kaffee`, `Toast`, `Leder`, `Erde`

Each flavour is a `Flavor` node, connected to the `Fact` with the edge `experience`. The property `weight` of the edge is the share of the score in the sum of all scores of the wheel, e.g. "634263423344" has the sum 44, so that `Holz` gets 6/44.

- A score of 0 gives no flavour. A wheel without exactly 12 digits is not stored, and reported.
- One changed score changes the sum, and with it the weights of all flavours: their previous edges are kept as `had_experience`.
