//! A run of the extractor: the pages of the listing of every category of cigars are fetched in
//! batches, converted and stored, one batch after the other.

use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adapter_http::{Client, Method, Request, Timer};
use adapter_logging::Logger;
use adapter_repo_graph::{Graph, GraphRepository, WriteError};
use futures_util::future::join_all;
use serde_json::json;
use tokio::task::{self, JoinError};
use uuid::Uuid;

use crate::convert::{CIGAR_CATEGORIES, NoGraph, Stamp, to_graph};
use crate::page::{Page, Product, RecordError, parse_page};
use crate::report::{Report, attrs, shorten};

/// The listing of the products.
const PRODUCTS_URL: &str = "https://cigarfinder.com/api/v1/products";
/// Number of records on a page.
const PER_PAGE: u64 = 15;
/// The pause after every batch, not to load the server without a break.
const BATCH_DELAY: Duration = Duration::from_secs(1);
/// `Fact.gitSha`, set by the build script.
const GIT_SHA: &str = env!("GIT_SHA");

/// Why a run failed. The batches that were stored before are kept.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// No page of a batch could be extracted: a batch of several pages, the first page of a
    /// category, or a single page after a batch that failed as well.
    #[error("all pages from {first} to {last} of category {category} failed")]
    BatchFailed {
        /// Identifier of the category.
        category: u64,
        /// First page of the batch.
        first: u64,
        /// Last page of the batch.
        last: u64,
    },
    /// The server returns the same page again, e.g. it ignores `page`.
    #[error(
        "the paging does not work as assumed: the pages from {first} to {last} of category \
         {category} have the same records as the page before"
    )]
    PagingIgnored {
        /// Identifier of the category.
        category: u64,
        /// First page of the batch.
        first: u64,
        /// Last page of the batch.
        last: u64,
    },
    /// The graphs of a batch are not stored.
    #[error("cannot store the graphs: {0}")]
    Write(#[from] WriteError),
    /// The thread of a write panicked.
    #[error("the write did not finish: {0}")]
    WriteTask(#[from] JoinError),
    /// Pages could not be extracted, all the other ones are stored.
    #[error("{pages} page(s) could not be extracted, the other ones are stored")]
    LostPages {
        /// Number of the pages that failed, had no records, or were not listed anymore.
        pages: u64,
    },
    /// The pages were read, but none of their records gives a graph, e.g. the API has changed.
    #[error("none of the records could be stored")]
    NothingStored,
}

/// Extracts the cigars of the listing, and stores their graphs: one `write` per batch of up to
/// `cc_limit` pages. The start, the batches, everything that is left out, and the end are logged,
/// also the reason of a failure.
///
/// The `timer` tells the time of the conversion, and waits between the batches.
///
/// # Errors
///
/// See [`RunError`].
pub async fn run(
    client: &Client,
    repository: &Arc<dyn GraphRepository>,
    cc_limit: NonZeroUsize,
    logger: &Logger,
    timer: &dyn Timer,
) -> Result<(), RunError> {
    let start = attrs([("ccLimit", json!(cc_limit)), ("gitSha", json!(GIT_SHA))]);
    logger.info("extraction started", Some(&start));

    let mut run = Run {
        client,
        repository,
        cc_limit,
        logger,
        timer,
        listed: HashSet::new(),
        previous_page: HashSet::new(),
        converted: HashSet::new(),
        report: Report::default(),
    };
    let result = run.extract().await;
    run.report.log(logger, result.as_ref().err());
    result
}

/// What the pages of a batch give.
#[derive(Default)]
struct Batch {
    /// The largest number of records of the category that a page tells, none if all pages are lost.
    count: Option<u64>,
    /// Whether a page was received, even if it is lost because it has no records.
    is_received: bool,
    /// Whether a page differs from the one before.
    has_other_page: bool,
    records: u64,
    graphs: Vec<Graph>,
}

struct Run<'a> {
    client: &'a Client,
    repository: &'a Arc<dyn GraphRepository>,
    cc_limit: NonZeroUsize,
    logger: &'a Logger,
    timer: &'a dyn Timer,
    /// The `id`s of the records that the category lists.
    listed: HashSet<u64>,
    /// The `id`s of the records of the page that was read last.
    previous_page: HashSet<u64>,
    /// The `id`s of the records that were converted: they move between the pages during a run.
    converted: HashSet<u64>,
    report: Report,
}

impl Run<'_> {
    async fn extract(&mut self) -> Result<(), RunError> {
        for category in CIGAR_CATEGORIES {
            self.category(category).await?;
        }
        match self.report.failed_pages {
            0 if self.report.stored == 0 => Err(RunError::NothingStored),
            0 => Ok(()),
            pages => Err(RunError::LostPages { pages }),
        }
    }

    async fn category(&mut self, category: u64) -> Result<(), RunError> {
        let cc_limit = u64::try_from(self.cc_limit.get()).unwrap_or(u64::MAX);
        self.report.categories.entry(category).or_default();
        self.listed.clear();
        // the first page tells the number of pages
        let (mut first, mut last, mut pages) = (1, 1, 1);
        let mut was_lost = false;
        loop {
            let batch = self.batch(category, first, last).await?;
            let is_lost = batch.count.is_none();
            pages = batch.count.map_or(pages, page_count);
            // a single page can be lost, more of them in a row cannot
            if is_lost && (first == 1 || first < last || was_lost) {
                if batch.is_received {
                    self.end_early(category, last, pages);
                    return Ok(());
                }
                return Err(RunError::BatchFailed {
                    category,
                    first,
                    last,
                });
            }
            if first > 1 && !is_lost && !batch.has_other_page {
                return Err(RunError::PagingIgnored {
                    category,
                    first,
                    last,
                });
            }
            if last >= pages {
                return Ok(());
            }
            was_lost = is_lost;
            first = last + 1;
            last = pages.min(last.saturating_add(cc_limit));
        }
    }

    /// The listing has no more records, but should have more pages: they are lost.
    fn end_early(&mut self, category: u64, last: u64, pages: u64) {
        if last < pages {
            self.report.failed_pages += pages - last;
            let line = attrs([
                ("category", json!(category)),
                ("lastPage", json!(last)),
                ("pages", json!(pages)),
            ]);
            self.logger.error("listing ended early", Some(&line));
        }
    }

    /// Fetches the pages at the same time, stores their graphs, and pauses.
    async fn batch(&mut self, category: u64, first: u64, last: u64) -> Result<Batch, RunError> {
        let client = self.client;
        let pages = join_all((first..=last).map(async |page| {
            let url =
                format!("{PRODUCTS_URL}?per_page={PER_PAGE}&page={page}&category_id={category}");
            (page, fetch(client, &url).await, url)
        }))
        .await;

        let created_at = unix_seconds(self.timer.now());
        let mut batch = Batch::default();
        for (number, page, url) in pages {
            self.report.pages += 1;
            match page {
                Ok(page) => self.read(number, &url, page, created_at, &mut batch),
                Err(error) => self.lose(&url, &error),
            }
        }
        let listing = self.report.categories.entry(category).or_default();
        listing.count = batch.count.unwrap_or(listing.count);
        listing.distinct = self.listed.len() as u64;

        let graphs = std::mem::take(&mut batch.graphs);
        let stored = graphs.len() as u64;
        if stored > 0 {
            let repository = Arc::clone(self.repository);
            task::spawn_blocking(move || repository.write(&graphs)).await??;
        }
        self.report.stored += stored;
        if let Some(count) = batch.count {
            let line = attrs([
                ("category", json!(category)),
                ("firstPage", json!(first)),
                ("lastPage", json!(last)),
                ("count", json!(count)),
                ("records", json!(batch.records)),
                ("stored", json!(stored)),
            ]);
            self.logger.info("batch stored", Some(&line));
        }

        self.timer.sleep(BATCH_DELAY).await;
        Ok(batch)
    }

    /// Counts and logs a page that could not be extracted.
    fn lose(&mut self, url: &str, error: &str) {
        self.report.failed_pages += 1;
        let line = attrs([("url", json!(url)), ("error", json!(error))]);
        self.logger.error("page failed", Some(&line));
    }

    /// Adds the records of a page to the batch.
    fn read(&mut self, number: u64, url: &str, page: Page, created_at: i64, batch: &mut Batch) {
        batch.is_received = true;
        let records = (page.products.len() + page.rejected.len()) as u64;
        // only the pages behind the last one can be empty, and no category is
        if records == 0 && (page.count == 0 || number <= page_count(page.count)) {
            self.lose(url, &format!("no records, `count` is {}", page.count));
            return;
        }
        batch.count = batch.count.max(Some(page.count));
        batch.records += records;
        self.report.records += records;

        let products = page.products.iter().filter_map(|product| product.id);
        let ids: HashSet<u64> = products
            .chain(page.rejected.iter().filter_map(RecordError::id))
            .collect();
        batch.has_other_page |= records == 0 || ids != self.previous_page;
        self.listed.extend(&ids);
        self.previous_page = ids;

        for error in page.rejected {
            self.report.malformed += 1;
            let line = attrs([
                ("url", json!(url)),
                ("error", json!(shorten(&error.to_string()))),
            ]);
            self.logger.error("malformed record", Some(&line));
        }
        for product in page.products {
            if product.id.is_some_and(|id| !self.converted.insert(id)) {
                self.report.duplicates += 1;
                continue;
            }
            batch.graphs.extend(self.convert(url, &product, created_at));
        }
    }

    /// The graph of the product, if it has one. What is left out is counted.
    fn convert(&mut self, url: &str, product: &Product, created_at: i64) -> Option<Graph> {
        let stamp = Stamp {
            uuid: Uuid::now_v7(),
            created_at,
            git_sha: GIT_SHA.to_owned(),
        };
        let conversion = to_graph(product, &stamp);
        if let Err(NoGraph::NotACigar { .. }) = conversion {
            let title = product.category_title.as_deref().unwrap_or("unknown");
            *self.report.skipped.entry(shorten(title)).or_default() += 1;
            return None;
        }
        // also of a record without a graph: they can tell why it has none
        for name in &product.specifications.unread {
            let names = &mut self.report.unread_specifications;
            *names.entry(shorten(name)).or_default() += 1;
        }
        match conversion {
            Ok(conversion) => {
                for unread in conversion.unread_values {
                    let values = self.report.unread_values.entry(unread.field).or_default();
                    *values.entry(shorten(&unread.value)).or_default() += 1;
                }
                Some(conversion.graph)
            }
            Err(reason) => {
                self.report.without_graph += 1;
                let line = attrs([
                    ("url", json!(url)),
                    ("id", json!(product.id)),
                    ("reason", json!(shorten(&reason.to_string()))),
                ]);
                self.logger.error("record without a graph", Some(&line));
                None
            }
        }
    }
}

/// Number of the pages that have the records.
fn page_count(records: u64) -> u64 {
    records.div_ceil(PER_PAGE)
}

/// The page at the url, or why there is none.
async fn fetch(client: &Client, url: &str) -> Result<Page, String> {
    let response = client
        .fetch(Request::new(Method::GET, url))
        .await
        .map_err(|error| error.to_string())?;
    if !response.status.is_success() {
        return Err(format!("status {}", response.status));
    }
    parse_page(&response.body).map_err(|error| shorten(&error.to_string()))
}

/// Unix epoch in seconds.
fn unix_seconds(time: SystemTime) -> i64 {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX)
}
