//! A run of the extractor: the pages of the listing are read one after another. The series of a page
//! are fetched in batches, each with the brand pages that its series are the first to link, and then
//! their cigars. Everything is stored batch by batch.

use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use adapter_http::{Client, Method, Request, StatusCode, Timer};
use adapter_logging::Logger;
use adapter_repo_graph::{Graph, GraphRepository, WriteError};
use futures_util::future::join_all;
use serde_json::json;
use tokio::task::{self, JoinError};

use crate::convert::{Conversion, NoGraph, Stamp, brand_graph, cigar_graph, series_graph};
use crate::page::{
    Link, Listing, PageError, Series, is_of_site, listing_url, parse_brand, parse_cigar,
    parse_listing, parse_series,
};
use crate::report::{Counts, PageKind, Report, attrs};

/// Number of the requests that get no page of the site one after another, after which the source is
/// taken to be down, or to block the extractor.
const MAX_FAILURES_IN_A_ROW: u32 = 20;

/// The max numbers of concurrent requests.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// `ccSeriesLimit`: of series pages, and of brand pages.
    pub series: NonZeroUsize,
    /// `ccCigarLimit`: of cigar pages. It is also the number of the graphs of a write at most.
    pub cigars: NonZeroUsize,
}

/// Why a run failed. The graphs that were stored before are kept.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// There is nothing to extract without the first page of the listing.
    #[error("cannot get the first page of the listing: {0}")]
    Listing(String),
    /// The site returns the same series again, e.g. it ignores `von`.
    #[error(
        "the paging does not work as assumed: page {page} of the listing links the series of the \
         page before"
    )]
    PagingIgnored {
        /// The page of the listing.
        page: u32,
    },
    /// Too many requests got no page of the site one after another.
    #[error("{MAX_FAILURES_IN_A_ROW} requests in a row failed: the source is down, or blocks them")]
    SourceDown,
    /// The graphs of a batch are not stored.
    #[error("cannot store the graphs: {0}")]
    Write(#[from] WriteError),
    /// The thread of a write panicked.
    #[error("the write did not finish: {0}")]
    WriteTask(#[from] JoinError),
    /// Pages could not be extracted, all the other ones are stored.
    #[error("{lost} page(s) could not be extracted, the other ones are stored")]
    Lost {
        /// Number of the failed requests, and of the series that list none of their cigars.
        lost: u64,
    },
    /// No cigar page gives a graph, e.g. the site has changed.
    #[error("none of the cigars could be stored")]
    NothingStored,
}

/// Extracts the brands, series and cigars that the listing leads to, and stores their graphs. The
/// start, every page of the listing, everything that is left out, and the end are logged, also the
/// reason of a failure.
///
/// Every page is requested once, and stored once under the url that it gives itself. The `timer`
/// tells the time of the conversion. There is no pause between the requests: the `limits` and the
/// retries of the client limit the load of the server.
///
/// # Errors
///
/// See [`RunError`].
pub async fn run(
    client: &Client,
    repository: &Arc<dyn GraphRepository>,
    limits: Limits,
    logger: &Logger,
    timer: &dyn Timer,
) -> Result<(), RunError> {
    let start = attrs([
        ("ccSeriesLimit", json!(limits.series)),
        ("ccCigarLimit", json!(limits.cigars)),
    ]);
    logger.info("extraction started", Some(&start));

    let mut run = Run {
        client,
        repository,
        limits,
        logger,
        timer,
        requested: HashSet::new(),
        read: HashSet::new(),
        failures_in_a_row: 0,
        is_down: false,
        report: Report::default(),
    };
    let result = run.extract().await;
    run.report.log(logger, result.as_ref().err());
    result
}

/// The state of a run. Besides the counts, it keeps the urls and the values to log only.
struct Run<'a> {
    client: &'a Client,
    repository: &'a Arc<dyn GraphRepository>,
    limits: Limits,
    logger: &'a Logger,
    timer: &'a dyn Timer,
    /// The urls that are not to be requested anymore.
    requested: HashSet<String>,
    /// The urls that the pages which were read give themselves.
    read: HashSet<String>,
    failures_in_a_row: u32,
    /// Whether [`MAX_FAILURES_IN_A_ROW`] was reached, also if a request succeeded after that in the
    /// same batch.
    is_down: bool,
    report: Report,
}

/// Why a request gives nothing.
struct Failure {
    error: String,
    /// The site works, but it does not have the page, or one that cannot be read. Any number of
    /// these in a row must not stop a run: it would stop at the same pages every time.
    is_answer: bool,
}

impl Run<'_> {
    async fn extract(&mut self) -> Result<(), RunError> {
        let (mut page, mut pages) = (1, 1);
        let mut previous: Vec<Link> = Vec::new();
        while page <= pages {
            let url = listing_url(page);
            match get(self.client, &url, parse_listing).await {
                Err(failure) if page == 1 => {
                    self.lose(&url, &failure.error);
                    return Err(RunError::Listing(failure.error));
                }
                response => {
                    if let Some(listing) = self.receive(&url, response) {
                        // a page without series, e.g. of single cigars only, tells nothing
                        if !listing.series.is_empty() && listing.series == previous {
                            return Err(RunError::PagingIgnored { page });
                        }
                        previous.clone_from(&listing.series);
                        pages = listing.pages;
                        self.report.pages = pages;
                        self.listing_page(listing, page).await?;
                    }
                }
            }
            self.check_source()?;
            page += 1;
        }

        match self.report.counts {
            Counts {
                stored_cigars: 0, ..
            } => Err(RunError::NothingStored),
            Counts { lost: 0, .. } => Ok(()),
            Counts { lost, .. } => Err(RunError::Lost { lost }),
        }
    }

    /// Extracts and stores the series of a page of the listing that were not requested yet, with
    /// their brands and cigars.
    async fn listing_page(&mut self, listing: Listing, page: u32) -> Result<(), RunError> {
        let before = self.report.counts;
        self.report.left_out.extend(listing.left_out);
        let urls = self.not_requested(listing.series.into_iter().map(|link| link.url));
        for batch in urls.chunks(self.limits.series.get()) {
            self.series(batch).await?;
        }

        let counts = self.report.counts;
        let line = attrs([
            ("page", json!(page)),
            ("pages", json!(self.report.pages)),
            ("brands", json!(counts.brands - before.brands)),
            ("series", json!(counts.series - before.series)),
            ("cigars", json!(counts.cigars - before.cigars)),
            ("stored", json!(counts.stored() - before.stored())),
            ("lost", json!(counts.lost - before.lost)),
        ]);
        self.logger.info("listing page done", Some(&line));
        self.report.done_pages += 1;
        Ok(())
    }

    /// Extracts and stores a batch of series, the brands that they are the first to link, and then
    /// their cigars.
    async fn series(&mut self, urls: &[String]) -> Result<(), RunError> {
        let mut series = Vec::new();
        for (url, response) in get_all(self.client, urls, parse_series).await {
            self.report.counts.series += 1;
            if let Some(record) = self.receive(url, response)
                && self.is_new(&record.url)
            {
                self.compare_articles(&record);
                series.push(record);
            }
        }

        // the series of a brand link it each: that is no duplicate to count
        let links = series.iter().filter_map(|series| series.brand.as_ref());
        let urls: Vec<String> = links
            .filter(|link| self.requested.insert(link.url.clone()))
            .map(|link| link.url.clone())
            .collect();
        let mut brands = Vec::new();
        for (url, response) in get_all(self.client, &urls, parse_brand).await {
            self.report.counts.brands += 1;
            if let Some(record) = self.receive(url, response)
                && self.is_new(&record.url)
            {
                brands.push(record);
            }
        }

        let stamp = self.stamp();
        let mut graphs = Vec::new();
        for brand in &brands {
            let graph = self.graph(&brand.url, brand_graph(brand, &stamp));
            graphs.extend(graph.map(|graph| (PageKind::Brand, graph)));
        }
        let mut cigars = Vec::new();
        for series in series {
            let graph = self.graph(&series.url, series_graph(&series, &stamp));
            graphs.extend(graph.map(|graph| (PageKind::Series, graph)));
            self.report.left_out.extend(series.left_out);
            cigars.extend(series.cigars.into_iter().map(|cigar| cigar.url));
        }
        self.store(graphs).await?;
        self.check_source()?;

        let cigars = self.not_requested(cigars);
        for batch in cigars.chunks(self.limits.cigars.get()) {
            self.cigars(batch).await?;
        }
        Ok(())
    }

    /// Reports a series whose page does not list the number of articles that it states. Without any
    /// of them it is lost: its cigars exist, but the page does not lead to them.
    fn compare_articles(&mut self, series: &Series) {
        let Some(articles) = series.articles else {
            return;
        };
        let listed = series.cigars.len() + series.left_out.len();
        if listed == 0 && articles > 0 {
            let error = format!("no cigars, the page states {articles} article(s)");
            self.lose(&series.url, &error);
        } else if u64::from(articles) != listed as u64 {
            // the missing ones, if there are any, are not known
            let line = attrs([
                ("url", json!(series.url)),
                ("articles", json!(articles)),
                ("listed", json!(listed)),
            ]);
            self.logger.info("article count differs", Some(&line));
        }
    }

    /// Extracts and stores a batch of cigars.
    async fn cigars(&mut self, urls: &[String]) -> Result<(), RunError> {
        let responses = get_all(self.client, urls, parse_cigar).await;

        let stamp = self.stamp();
        let mut graphs = Vec::new();
        for (url, response) in responses {
            self.report.counts.cigars += 1;
            if let Some(cigar) = self.receive(url, response)
                && self.is_new(&cigar.url)
            {
                let graph = self.graph(&cigar.url, cigar_graph(&cigar, &stamp));
                graphs.extend(graph.map(|graph| (PageKind::Cigar, graph)));
                // also of a cigar without a graph: they can tell why it has none
                self.report.unread_attributes(cigar.unread);
            }
        }
        self.store(graphs).await?;
        self.check_source()
    }

    /// The urls that were not requested yet, in their order. They count as requested from now on.
    fn not_requested(&mut self, urls: impl IntoIterator<Item = String>) -> Vec<String> {
        let mut new = Vec::new();
        for url in urls {
            if self.requested.insert(url.clone()) {
                new.push(url);
            } else {
                self.report.counts.duplicates += 1;
            }
        }
        new
    }

    /// Whether the page is read for the first time: it can have several urls, and the one that it
    /// gives itself identifies it.
    fn is_new(&mut self, url: &str) -> bool {
        self.requested.insert(url.to_owned());
        let is_new = self.read.insert(url.to_owned());
        if !is_new {
            self.report.counts.duplicates += 1;
        }
        is_new
    }

    fn stamp(&self) -> Stamp {
        Stamp {
            created_at: unix_seconds(self.timer.now()),
        }
    }

    /// The graph of the page, if it has one. What is left out is counted.
    fn graph(&mut self, url: &str, conversion: Result<Conversion, NoGraph>) -> Option<Graph> {
        match conversion {
            Ok(conversion) => {
                self.report.unread_values(&conversion.unread_values);
                Some(conversion.graph)
            }
            Err(NoGraph { unread_values }) => {
                self.report.unread_values(&unread_values);
                self.report.counts.without_attributes += 1;
                let line = attrs([("url", json!(url))]);
                self.logger.info("page without a graph", Some(&line));
                None
            }
        }
    }

    /// Writes the graphs, at most `ccCigarLimit` of them per call.
    async fn store(&mut self, mut graphs: Vec<(PageKind, Graph)>) -> Result<(), RunError> {
        while !graphs.is_empty() {
            let rest = graphs.split_off(graphs.len().min(self.limits.cigars.get()));
            let (kinds, batch): (Vec<PageKind>, Vec<Graph>) = graphs.into_iter().unzip();
            let repository = Arc::clone(self.repository);
            task::spawn_blocking(move || repository.write(&batch)).await??;
            for kind in kinds {
                self.report.counts.add_stored(kind);
            }
            graphs = rest;
        }
        Ok(())
    }

    /// What the request of the url gives. A failure is logged and counted as lost. It counts
    /// towards the stop of the run, unless the site answered.
    fn receive<T>(&mut self, url: &str, response: Result<T, Failure>) -> Option<T> {
        match response {
            Ok(received) => {
                self.failures_in_a_row = 0;
                Some(received)
            }
            Err(Failure { error, is_answer }) => {
                self.failures_in_a_row = if is_answer {
                    0
                } else {
                    self.failures_in_a_row + 1
                };
                self.is_down |= self.failures_in_a_row >= MAX_FAILURES_IN_A_ROW;
                self.lose(url, &error);
                None
            }
        }
    }

    fn check_source(&self) -> Result<(), RunError> {
        if self.is_down {
            return Err(RunError::SourceDown);
        }
        Ok(())
    }

    /// Counts and logs a page that could not be extracted.
    fn lose(&mut self, url: &str, error: &str) {
        self.report.counts.lost += 1;
        let line = attrs([("url", json!(url)), ("error", json!(error))]);
        self.logger.error("page failed", Some(&line));
    }
}

/// The pages at the urls, fetched at the same time, in the order of the urls.
async fn get_all<'a, T>(
    client: &Client,
    urls: &'a [String],
    parse: fn(&[u8]) -> Result<T, PageError>,
) -> Vec<(&'a str, Result<T, Failure>)> {
    join_all(
        urls.iter()
            .map(async |url| (url.as_str(), get(client, url, parse).await)),
    )
    .await
}

/// The page at the url, read by `parse`, or why there is none. The errors of the parsers quote
/// nothing of the page.
async fn get<T>(
    client: &Client,
    url: &str,
    parse: fn(&[u8]) -> Result<T, PageError>,
) -> Result<T, Failure> {
    let response = client
        .fetch(Request::new(Method::GET, url))
        .await
        .map_err(|error| Failure {
            error: error.to_string(),
            is_answer: false,
        })?;
    let status = response.status;
    if !status.is_success() {
        return Err(Failure {
            error: format!("status {status}"),
            // about the page, unlike e.g. 403
            is_answer: matches!(
                status,
                StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::GONE
            ),
        });
    }
    parse(&response.body).map_err(|error| Failure {
        // anything else is not a page of the site, e.g. the one of a firewall
        is_answer: is_of_site(&response.body),
        error: error.to_string(),
    })
}

/// Unix epoch in seconds.
fn unix_seconds(time: SystemTime) -> i64 {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX)
}
