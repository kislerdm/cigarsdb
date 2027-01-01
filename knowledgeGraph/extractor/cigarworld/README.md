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

## Rules

- Samplers are skipped, and user reviews are not stored.
- The listing also links single cigars under `a.search-result-item-inner`, e.g. its bestsellers. Step 2 takes the series links only.
