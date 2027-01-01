//! A run of the extractor: the brands are processed one after another. For each one, its lines are
//! read, then the sizes of the lines, and then its single cigars, which are stored batch by batch.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use adapter_http::{Client, Method, Request, StatusCode, Timer};
use adapter_logging::Logger;
use adapter_repo_graph::{Graph, GraphRepository, WriteError};
use futures_util::future::join_all;
use serde_json::json;
use tokio::task::{self, JoinError};

use crate::convert::{NoGraph, Stamp, to_graph};
use crate::id::{API, CigarId};
use crate::page::{
    Brand, Cigar, Line, RecordError, ResponseError, parse_brand, parse_brands, parse_cigar,
    parse_sizes,
};
use crate::report::{Counts, Report, attrs};

/// Number of the requests that get no answer of the API one after another, after which the source is
/// taken to be down, or to block the extractor.
const MAX_FAILURES_IN_A_ROW: u32 = 20;

/// Why a run failed. The cigars that were stored before are kept.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// There is nothing to extract without the brands.
    #[error("cannot get the list of the brands: {0}")]
    Brands(String),
    /// Too many requests got no answer of the API one after another.
    #[error("{MAX_FAILURES_IN_A_ROW} requests in a row failed: the source is down, or blocks them")]
    SourceDown,
    /// The graphs of a batch are not stored.
    #[error("cannot store the graphs: {0}")]
    Write(#[from] WriteError),
    /// The thread of a write panicked.
    #[error("the write did not finish: {0}")]
    WriteTask(#[from] JoinError),
    /// Brands, sizes or cigars could not be extracted, all the other ones are stored.
    #[error("{lost} item(s) could not be extracted, the other ones are stored")]
    Lost {
        /// Number of the failed requests and of the malformed entries of the lists.
        lost: u64,
    },
    /// No cigar gives a graph, e.g. the API has changed.
    #[error("none of the cigars could be stored")]
    NothingStored,
}

/// Extracts the cigars of all brands, and stores their graphs: one `write` per batch of up to
/// `cc_limit` cigars of a brand. The start, every brand, everything that is left out, and the end
/// are logged, also the reason of a failure.
///
/// Every id of a cigar is fetched once. The `timer` tells the time of the conversion. There is no
/// pause between the requests: `cc_limit` and the retries of the client limit the load of the
/// server.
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
    let start = attrs([("ccLimit", json!(cc_limit))]);
    logger.info("extraction started", Some(&start));

    let mut run = Run {
        client,
        repository,
        cc_limit: cc_limit.get(),
        logger,
        timer,
        fetched: HashSet::new(),
        sized: HashSet::new(),
        failures_in_a_row: 0,
        is_down: false,
        report: Report::default(),
    };
    let result = run.extract().await;
    run.report.log(logger, result.as_ref().err());
    result
}

/// The state of a run. Besides the counts, it keeps the ids only: a run has tens of thousands of
/// cigars.
struct Run<'a> {
    client: &'a Client,
    repository: &'a Arc<dyn GraphRepository>,
    cc_limit: usize,
    logger: &'a Logger,
    timer: &'a dyn Timer,
    /// The cigars that were requested.
    fetched: HashSet<CigarId>,
    /// The lines whose sizes were requested.
    sized: HashSet<CigarId>,
    failures_in_a_row: u32,
    /// Whether [`MAX_FAILURES_IN_A_ROW`] was reached, also if a request succeeded after that in the
    /// same batch.
    is_down: bool,
    report: Report,
}

/// Why a request gives nothing.
struct Failure {
    error: String,
    /// The source works, but it does not have the item, or sends a malformed one. Any number of
    /// these in a row must not stop a run: it would stop at the same item every time.
    is_answer: bool,
}

impl Run<'_> {
    async fn extract(&mut self) -> Result<(), RunError> {
        let url = format!("{API}/brands");
        let brands = match get(self.client, &url, parse_brands).await {
            Ok(brands) => brands,
            Err(Failure { error, .. }) => {
                self.lose(&url, &error);
                return Err(RunError::Brands(error));
            }
        };
        let total = brands.brands.len();
        self.report.brands = total as u64;
        let listed = attrs([("brands", json!(total))]);
        self.logger.info("brands listed", Some(&listed));
        self.reject(&url, &brands.rejected);
        self.report.unread_attributes(brands.unread);

        for (index, brand) in brands.brands.iter().enumerate() {
            self.brand(brand, index + 1, total).await?;
        }

        match self.report.counts {
            Counts { stored: 0, .. } => Err(RunError::NothingStored),
            Counts { lost: 0, .. } => Ok(()),
            Counts { lost, .. } => Err(RunError::Lost { lost }),
        }
    }

    /// Extracts and stores the cigars of one brand.
    async fn brand(
        &mut self,
        brand: &Brand,
        position: usize,
        total: usize,
    ) -> Result<(), RunError> {
        let before = self.report.counts;
        // the slug is a single segment of a path, as the parser checks
        let url = format!("{API}/brands/{}", brand.slug);
        let response = get(self.client, &url, parse_brand).await;
        let Some(response) = self.receive(&url, response) else {
            return self.check_source();
        };
        self.reject(&url, &response.rejected);
        self.report.unread_attributes(response.unread);
        let listed = (response.lines.len() + response.rejected.len()) as u64;
        match brand.count {
            Some(count) if listed == 0 && count > 0 => {
                self.lose(&url, &format!("no lines, `count` is {count}"));
            }
            Some(count) if count != listed => {
                let line = attrs([
                    ("brand", json!(brand.slug)),
                    ("count", json!(count)),
                    ("lines", json!(listed)),
                ]);
                self.logger.info("brand count differs", Some(&line));
            }
            _ => {}
        }
        self.report.counts.lines += response.lines.len() as u64;

        let cigars = self.cigars_of(&response.lines).await?;
        for batch in cigars.chunks(self.cc_limit) {
            self.store(batch).await?;
        }

        let counts = self.report.counts;
        let line = attrs([
            ("brand", json!(brand.slug)),
            ("position", json!(position)),
            ("brands", json!(total)),
            ("lines", json!(counts.lines - before.lines)),
            ("cigars", json!(counts.cigars - before.cigars)),
            ("stored", json!(counts.stored - before.stored)),
            ("lost", json!(counts.lost - before.lost)),
        ]);
        self.logger.info("brand done", Some(&line));
        self.report.done_brands += 1;
        Ok(())
    }

    /// The cigars of the lines that were not fetched yet, in the order of the lines. The sizes of
    /// the lines that have several of them are fetched first.
    async fn cigars_of(&mut self, lines: &[Line]) -> Result<Vec<CigarId>, RunError> {
        let with_sizes: Vec<&Line> = lines
            .iter()
            .filter(|line| line.size_count != Some(1) && self.sized.insert(line.id))
            .collect();
        let mut sizes = HashMap::new();
        for batch in with_sizes.chunks(self.cc_limit) {
            self.sizes(batch, &mut sizes).await?;
        }

        let mut cigars = Vec::new();
        for line in lines {
            let mut named = sizes.remove(&line.id).unwrap_or_default();
            // the cigar of the line exists, whatever its sizes tell
            if !named.contains(&line.id) {
                named.push(line.id);
            }
            for id in named {
                if self.fetched.insert(id) {
                    cigars.push(id);
                } else {
                    self.report.counts.duplicates += 1;
                }
            }
        }
        Ok(cigars)
    }

    /// Fetches the sizes of the lines at the same time, and adds them to `sizes`.
    async fn sizes(
        &mut self,
        lines: &[&Line],
        sizes: &mut HashMap<CigarId, Vec<CigarId>>,
    ) -> Result<(), RunError> {
        let client = self.client;
        let responses = join_all(lines.iter().map(async |&line| {
            let url = format!("{API}/cigars/{}/sizes", line.id);
            (line, get(client, &url, parse_sizes).await, url)
        }))
        .await;

        for (line, response, url) in responses {
            let Some(response) = self.receive(&url, response) else {
                continue;
            };
            self.reject(&url, &response.rejected);
            self.report.unread_attributes(response.unread);
            let listed = (response.cigars.len() + response.rejected.len()) as u64;
            if listed == 0 {
                self.lose(&url, "no sizes");
            } else if let Some(count) = line.size_count
                && count != listed
            {
                // the missing ones, if there are any, are not known
                let line = attrs([
                    ("url", json!(url)),
                    ("sizeCount", json!(count)),
                    ("sizes", json!(listed)),
                ]);
                self.logger.info("size count differs", Some(&line));
            }
            sizes.insert(line.id, response.cigars);
        }
        self.check_source()
    }

    /// Fetches the cigars at the same time, and stores their graphs.
    async fn store(&mut self, cigars: &[CigarId]) -> Result<(), RunError> {
        let client = self.client;
        let responses = join_all(cigars.iter().map(async |&id| {
            let url = id.url();
            (id, fetch_cigar(client, id).await, url)
        }))
        .await;

        let stamp = Stamp {
            created_at: unix_seconds(self.timer.now()),
        };
        let mut graphs = Vec::new();
        for (id, response, url) in responses {
            self.report.counts.cigars += 1;
            if let Some(cigar) = self.receive(&url, response) {
                graphs.extend(self.convert(cigar, id, &stamp));
            }
        }

        let stored = graphs.len() as u64;
        if stored > 0 {
            let repository = Arc::clone(self.repository);
            task::spawn_blocking(move || repository.write(&graphs)).await??;
        }
        self.report.counts.stored += stored;
        self.check_source()
    }

    /// The graph of the cigar, if it has one. What is left out is counted.
    fn convert(&mut self, cigar: Cigar, id: CigarId, stamp: &Stamp) -> Option<Graph> {
        let conversion = to_graph(&cigar, id, stamp);
        // also of a cigar without a graph: they can tell why it has none
        self.report.unread_attributes(cigar.unread);
        match conversion {
            Ok(conversion) => {
                self.report.unread_values(&conversion.unread_values);
                Some(conversion.graph)
            }
            Err(NoGraph::Hidden) => {
                self.report.counts.hidden += 1;
                None
            }
            Err(NoGraph::NoAttributes { unread_values }) => {
                self.report.unread_values(&unread_values);
                self.report.counts.without_attributes += 1;
                None
            }
        }
    }

    /// What the request of the url gives. A failure is logged and counted as lost. It counts
    /// towards the stop of the run, unless the source answered.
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

    /// Counts and logs what the request of the url does not give.
    fn lose(&mut self, url: &str, error: &str) {
        self.report.counts.lost += 1;
        let line = attrs([("url", json!(url)), ("error", json!(error))]);
        self.logger.error("request failed", Some(&line));
    }

    /// Counts the malformed entries of a response, and logs the first ones in one line: a list can
    /// have thousands of them.
    fn reject(&mut self, url: &str, rejected: &[RecordError]) {
        const MAX_ERRORS: usize = 10;
        if rejected.is_empty() {
            return;
        }
        self.report.counts.lost += rejected.len() as u64;
        let errors: Vec<String> = rejected
            .iter()
            .take(MAX_ERRORS)
            .map(ToString::to_string)
            .collect();
        let line = attrs([
            ("url", json!(url)),
            ("count", json!(rejected.len())),
            ("errors", json!(errors)),
        ]);
        self.logger.error("malformed records", Some(&line));
    }
}

/// The response at the url, read by `parse`, or why there is none. The errors of the parsers quote
/// no more than the start of slugs and ids.
async fn get<T>(
    client: &Client,
    url: &str,
    parse: fn(&[u8]) -> Result<T, ResponseError>,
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
            // about the item, unlike e.g. 403
            is_answer: matches!(
                status,
                StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::GONE
            ),
        });
    }
    parse(&response.body).map_err(|error| Failure {
        // a body that is not a JSON object is not of the API, e.g. the page of a firewall
        is_answer: matches!(error, ResponseError::Field { .. }),
        error: error.to_string(),
    })
}

/// The single cigar of the id. The response of another one must not be stored under its url.
async fn fetch_cigar(client: &Client, id: CigarId) -> Result<Cigar, Failure> {
    let cigar = get(client, &id.url(), parse_cigar).await?;
    if cigar.id != id.number {
        return Err(Failure {
            error: format!("the response is of the cigar {}", cigar.id),
            is_answer: true,
        });
    }
    Ok(cigar)
}

/// Unix epoch in seconds.
fn unix_seconds(time: SystemTime) -> i64 {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX)
}
