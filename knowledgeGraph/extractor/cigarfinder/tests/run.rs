//! A run of the extractor: the paging, the storage and the log, with a stubbed transport that
//! serves pages made from the fixture, and an in-memory database.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adapter_http::{
    Body, Client, Config, HeaderMap, Method, Response, StatusCode, Timer, Transport,
    TransportError, TransportRequest,
};
use adapter_logging::Logger;
use adapter_repo_graph::{Graph, GraphRepository, Value, WriteError};
use async_trait::async_trait;
use extractor_cigarfinder::{RunError, run};
use serde_json::{Value as Json, json};

const PAGE: &[u8] = include_bytes!("fixtures/products.json");
const PER_PAGE: usize = 15;
const START: u64 = 1_798_700_000;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// Category and page of a request.
    Fetch(u64, u64),
    /// Number of the graphs of a call.
    Write(usize),
    Sleep(Duration),
}

/// What happened, in its order.
#[derive(Default)]
struct World {
    events: Mutex<Vec<Event>>,
    /// The requests in flight, and their max number.
    requests: Mutex<(usize, usize)>,
}

impl World {
    fn record(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }
}

/// The status and the body of the response to the request of a category and a page.
type Server = Box<dyn Fn(u64, u64) -> (u16, String) + Send + Sync>;

struct StubTransport {
    server: Server,
    world: Arc<World>,
}

#[async_trait]
impl Transport for StubTransport {
    async fn send(&self, request: TransportRequest) -> Result<Response, TransportError> {
        let query = |name: &str| -> u64 {
            let (_, rest) = request.url.split_once(name).unwrap();
            rest.split('&').next().unwrap().parse().unwrap()
        };
        let (page, category) = (query("&page="), query("category_id="));
        assert_eq!(request.method, Method::GET);
        assert_eq!(
            request.url,
            format!(
                "https://cigarfinder.com/api/v1/products?per_page=15&page={page}&category_id={category}"
            )
        );
        self.world.record(Event::Fetch(category, page));
        {
            let mut requests = self.world.requests.lock().unwrap();
            requests.0 += 1;
            requests.1 = requests.1.max(requests.0);
        }
        // lets the other requests of the batch start
        for _ in 0..3 {
            tokio::task::yield_now().await;
        }
        self.world.requests.lock().unwrap().0 -= 1;

        let (status, body) = (self.server)(category, page);
        Ok(Response {
            status: StatusCode::from_u16(status).unwrap(),
            headers: HeaderMap::new(),
            body: Body::from(body),
        })
    }
}

struct StubTimer {
    now: SystemTime,
    world: Arc<World>,
}

#[async_trait]
impl Timer for StubTimer {
    fn now(&self) -> SystemTime {
        self.now
    }

    async fn sleep(&self, delay: Duration) {
        self.world.record(Event::Sleep(delay));
    }
}

/// Records the calls, and passes them on to an in-memory database.
struct Repository {
    database: adapter_repo_graph::Client,
    world: Arc<World>,
    graphs: Mutex<Vec<Graph>>,
    /// The number of calls that succeed before the database fails, and how.
    failure: Option<(usize, fn() -> WriteError)>,
    calls: Mutex<usize>,
}

impl GraphRepository for Repository {
    fn write(&self, graphs: &[Graph]) -> Result<(), WriteError> {
        // panics on a thread of the async runtime that must not be blocked
        tokio::runtime::Handle::current().block_on(async {});
        self.world.record(Event::Write(graphs.len()));
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        if let Some((succeed, failure)) = self.failure
            && *calls > succeed
        {
            return Err(failure());
        }
        self.database.write(graphs)?;
        self.graphs.lock().unwrap().extend_from_slice(graphs);
        Ok(())
    }
}

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Harness {
    world: Arc<World>,
    repository: Arc<Repository>,
    log: Buffer,
}

impl Harness {
    fn new() -> Self {
        Self::failing_database(None)
    }

    fn failing_database(failure: Option<(usize, fn() -> WriteError)>) -> Self {
        let world = Arc::new(World::default());
        let repository = Arc::new(Repository {
            database: adapter_repo_graph::Client::open(":memory:", "run-1").unwrap(),
            world: Arc::clone(&world),
            graphs: Mutex::default(),
            failure,
            calls: Mutex::default(),
        });
        Self {
            world,
            repository,
            log: Buffer::default(),
        }
    }

    async fn run(&self, cc_limit: usize, server: Server) -> Result<(), RunError> {
        self.run_at(START, cc_limit, server).await
    }

    async fn run_at(&self, now: u64, cc_limit: usize, server: Server) -> Result<(), RunError> {
        let timer = Arc::new(StubTimer {
            now: UNIX_EPOCH + Duration::from_secs(now),
            world: Arc::clone(&self.world),
        });
        let transport = StubTransport {
            server,
            world: Arc::clone(&self.world),
        };
        let config = Config {
            http_backoff_max_retries: 0,
            ..Config::default()
        };
        let client =
            Client::with_transport(config, Arc::new(transport), Arc::clone(&timer) as _).unwrap();
        let logger = Logger::with_writers(
            &adapter_logging::Config {
                kind: "extractor".to_owned(),
                name: "cigarfinder".to_owned(),
                run_id: "run-1".to_owned(),
                level: None,
                log_path: None,
            },
            self.log.clone(),
            self.log.clone(),
            || UNIX_EPOCH,
        )
        .unwrap();
        let repository: Arc<dyn GraphRepository> = Arc::clone(&self.repository) as _;

        run(
            &client,
            &repository,
            NonZeroUsize::new(cc_limit).unwrap(),
            &logger,
            &*timer,
        )
        .await
    }

    fn events(&self) -> Vec<Event> {
        self.world.events.lock().unwrap().clone()
    }

    fn fetches(&self) -> Vec<(u64, u64)> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Fetch(category, page) => Some((category, page)),
                _ => None,
            })
            .collect()
    }

    fn writes(&self) -> Vec<usize> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Write(graphs) => Some(graphs),
                _ => None,
            })
            .collect()
    }

    /// The `id` of the product of every stored graph, in the order of the calls.
    fn stored(&self) -> Vec<u64> {
        let graphs = self.repository.graphs.lock().unwrap();
        graphs.iter().map(product_id).collect()
    }

    fn log_text(&self) -> String {
        String::from_utf8(self.log.0.lock().unwrap().clone()).unwrap()
    }

    /// The attributes of the lines with the message. What is lost is visible at every level.
    fn logged(&self, msg: &str) -> Vec<Json> {
        const ERRORS: [&str; 5] = [
            "page failed",
            "listing ended early",
            "malformed record",
            "record without a graph",
            "extraction failed",
        ];
        let level = if ERRORS.contains(&msg) {
            "ERROR"
        } else {
            "INFO"
        };
        self.log_text()
            .lines()
            .map(|line| serde_json::from_str::<Json>(line).unwrap())
            .filter(|line| line["msg"] == msg)
            .inspect(|line| assert_eq!(line["level"], level, "{line}"))
            .map(|line| line["attrs"].clone())
            .collect()
    }

    /// The attributes of the only line with the message.
    fn line(&self, msg: &str) -> Json {
        let mut lines = self.logged(msg);
        assert_eq!(lines.len(), 1, "{msg}: {}", self.log_text());
        lines.remove(0)
    }
}

fn product_id(graph: &Graph) -> u64 {
    let Value::String(url) = &graph.nodes[0].properties["url"] else {
        panic!("not a text");
    };
    url.rsplit('/').next().unwrap().parse().unwrap()
}

/// A cigar of the fixture with the given `id` and category.
fn record(id: u64, category: u64) -> Json {
    let fixture: Json = serde_json::from_slice(PAGE).unwrap();
    let cigars: Vec<&Json> = fixture["products"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|product| product["category_id"] != 8)
        .collect();
    let mut record = cigars[usize::try_from(id).unwrap() % cigars.len()].clone();
    record["id"] = json!(id);
    record["category_id"] = json!(category);
    record
}

fn body(records: &[Json], count: usize) -> (u16, String) {
    (
        200,
        json!({"products": records, "count": count}).to_string(),
    )
}

/// The records of a category have the `id`s from `category * 1000`.
fn ids(category: u64, records: usize) -> Vec<u64> {
    (0..records as u64).map(|i| category * 1000 + i).collect()
}

/// The page of the listing of the category.
fn page_of(category: u64, page: u64, records: usize) -> (u16, String) {
    let listed: Vec<Json> = ids(category, records)
        .into_iter()
        .skip((usize::try_from(page).unwrap() - 1) * PER_PAGE)
        .take(PER_PAGE)
        .map(|id| record(id, category))
        .collect();
    body(&listed, records)
}

/// A listing with `first` records in category 1, and `third` ones in category 3.
fn catalogue(first: usize, third: usize) -> Server {
    Box::new(move |category, page| {
        let records = if category == 1 { first } else { third };
        page_of(category, page, records)
    })
}

/// As [`catalogue`], with other responses for the given pages.
fn catalogue_but(
    first: usize,
    third: usize,
    other: impl Fn(u64, u64) -> Option<(u16, String)> + Send + Sync + 'static,
) -> Server {
    let catalogue = catalogue(first, third);
    Box::new(move |category, page| {
        other(category, page).unwrap_or_else(|| catalogue(category, page))
    })
}

fn all_ids(first: usize, third: usize) -> Vec<u64> {
    [ids(1, first), ids(3, third)].concat()
}

#[tokio::test]
async fn pages_both_categories() {
    let harness = Harness::new();

    harness.run(3, catalogue(100, 20)).await.unwrap();

    assert_eq!(
        harness.fetches(),
        [
            (1, 1),
            (1, 2),
            (1, 3),
            (1, 4),
            (1, 5),
            (1, 6),
            (1, 7),
            (3, 1),
            (3, 2)
        ]
    );
    assert_eq!(harness.writes(), [15, 45, 40, 15, 5]);
    assert_eq!(harness.stored(), all_ids(100, 20));
    assert_eq!(harness.logged("page failed"), [] as [Json; 0]);
}

#[tokio::test]
async fn runs_no_more_than_cc_limit_requests_at_a_time() {
    let harness = Harness::new();

    harness.run(4, catalogue(200, 1)).await.unwrap();

    assert_eq!(harness.world.requests.lock().unwrap().1, 4);
}

#[tokio::test]
async fn starts_a_batch_after_the_previous_one_is_stored_and_a_second_passed() {
    let harness = Harness::new();

    harness.run(2, catalogue(70, 1)).await.unwrap();

    let delay = Event::Sleep(Duration::from_secs(1));
    assert_eq!(
        harness.events(),
        [
            Event::Fetch(1, 1),
            Event::Write(15),
            delay.clone(),
            Event::Fetch(1, 2),
            Event::Fetch(1, 3),
            Event::Write(30),
            delay.clone(),
            Event::Fetch(1, 4),
            Event::Fetch(1, 5),
            Event::Write(25),
            delay.clone(),
            Event::Fetch(3, 1),
            Event::Write(1),
            delay,
        ]
    );
}

#[tokio::test]
async fn stamps_the_facts_of_the_run() {
    let harness = Harness::new();

    harness.run(1, catalogue(1, 1)).await.unwrap();

    let graphs = harness.repository.graphs.lock().unwrap();
    let uuids: BTreeSet<String> = graphs
        .iter()
        .map(|graph| graph.nodes[0].properties["uuid"].to_string())
        .collect();
    assert_eq!(uuids.len(), 2);
    for graph in graphs.iter() {
        let fact = &graph.nodes[0].properties;
        assert_eq!(fact["createdAt"], Value::Int(1_798_700_000));
        let git_sha = fact["gitSha"].to_string();
        assert_eq!(git_sha.len(), 40, "{git_sha}");
        assert!(git_sha.bytes().all(|b| b.is_ascii_hexdigit()), "{git_sha}");
    }
}

/// Records move between the pages while the run lasts, and their offers are refreshed.
#[tokio::test]
async fn stores_a_record_once() {
    let harness = Harness::new();
    let server = catalogue_but(45, 1, |category, page| {
        // the page 3 starts with a record of the page 2 of the same batch, and one of page 1
        ((category, page) == (1, 3)).then(|| {
            let mut moved = record(1015, 1);
            moved["refreshed_at"] = json!("2026-12-30T00:00:00Z");
            let mut records = vec![moved, record(1000, 1)];
            records.extend((1030..1043).map(|id| record(id, 1)));
            body(&records, 45)
        })
    });

    harness.run(2, server).await.unwrap();

    assert_eq!(harness.stored(), all_ids(43, 1));
    assert_eq!(harness.line("extraction finished")["duplicates"], 2);
    assert_eq!(
        harness.line("extraction finished")["categories"],
        json!({
            "1": {"count": 45, "distinct": 43, "difference": 2},
            "3": {"count": 1, "distinct": 1, "difference": 0},
        })
    );
}

#[tokio::test]
async fn goes_on_after_a_failed_page_and_fails_at_the_end() {
    for (status, body, reason) in [
        (500, String::new(), "500"),
        (404, "<html>secret</html>".to_owned(), "status 404"),
        (200, "<html>secret</html>".to_owned(), "malformed page"),
        (
            200,
            format!("\"{}\"", "secret".repeat(100)),
            "malformed page",
        ),
    ] {
        let harness = Harness::new();
        let failed = (status, body);
        let server = catalogue_but(60, 1, move |category, page| {
            ((category, page) == (1, 2)).then(|| failed.clone())
        });

        let error = harness.run(3, server).await.unwrap_err();

        assert!(matches!(error, RunError::LostPages { pages: 1 }), "{error}");
        let stored: Vec<u64> = all_ids(60, 1)
            .into_iter()
            .filter(|id| !(1015..1030).contains(id))
            .collect();
        assert_eq!(harness.stored(), stored);
        let line = harness.line("page failed");
        assert_eq!(
            line["url"],
            "https://cigarfinder.com/api/v1/products?per_page=15&page=2&category_id=1"
        );
        assert!(line["error"].as_str().unwrap().contains(reason), "{line}");
        assert!(line["error"].as_str().unwrap().len() < 400, "{line}");
        assert!(!harness.log_text().contains(&"secret".repeat(60)));
        assert!(!harness.log_text().contains("<html>"));
        assert_eq!(harness.line("extraction failed")["failedPages"], 1);
    }
}

#[tokio::test]
async fn stops_after_a_failed_batch() {
    let harness = Harness::new();
    let server = catalogue_but(100, 20, |_, page| {
        (page == 4 || page == 5).then(|| (500, String::new()))
    });

    let error = harness.run(2, server).await.unwrap_err();

    assert!(
        matches!(
            error,
            RunError::BatchFailed {
                category: 1,
                first: 4,
                last: 5
            }
        ),
        "{error}"
    );
    assert_eq!(harness.stored(), ids(1, 45));
    assert_eq!(harness.fetches().len(), 5);
    assert_eq!(harness.logged("page failed").len(), 2);
    let line = harness.line("extraction failed");
    assert_eq!(line["error"], error.to_string());
    assert_eq!(line["stored"], 45);
}

/// The last page of the category 1 is a batch of its own.
#[tokio::test]
async fn goes_on_after_a_failed_batch_of_one_page() {
    let harness = Harness::new();
    let server = catalogue_but(50, 20, |category, page| {
        ((category, page) == (1, 4)).then(|| (500, String::new()))
    });

    let error = harness.run(2, server).await.unwrap_err();

    assert!(matches!(error, RunError::LostPages { pages: 1 }), "{error}");
    assert_eq!(harness.stored(), [ids(1, 45), ids(3, 20)].concat());
    assert_eq!(harness.logged("page failed").len(), 1);
    assert_eq!(harness.logged("batch stored").len(), 4);
    // it pauses after the failed one too
    let after = harness.events().split_off(7);
    assert_eq!(
        after[..3],
        [
            Event::Fetch(1, 4),
            Event::Sleep(Duration::from_secs(1)),
            Event::Fetch(3, 1)
        ]
    );
}

#[tokio::test]
async fn goes_on_after_single_pages_failed_but_not_after_two_in_a_row() {
    let harness = Harness::new();
    let server = catalogue_but(150, 1, |_, page| {
        [3, 5, 8, 9].contains(&page).then(|| (500, String::new()))
    });

    let error = harness.run(1, server).await.unwrap_err();

    assert!(
        matches!(
            error,
            RunError::BatchFailed {
                category: 1,
                first: 9,
                last: 9
            }
        ),
        "{error}"
    );
    assert_eq!(harness.fetches().len(), 9);
    assert_eq!(harness.logged("page failed").len(), 4);
    assert_eq!(harness.stored().len(), 5 * PER_PAGE);
}

#[tokio::test]
async fn stops_if_the_first_page_fails() {
    let harness = Harness::new();

    let error = harness
        .run(20, Box::new(|_, _| (503, String::new())))
        .await
        .unwrap_err();

    assert!(matches!(error, RunError::BatchFailed { .. }), "{error}");
    assert_eq!(harness.fetches(), [(1, 1)]);
    assert_eq!(harness.writes(), [] as [usize; 0]);

    let harness = Harness::new();
    let server = catalogue_but(1, 20, |category, _| {
        (category == 3).then(|| (503, String::new()))
    });

    let error = harness.run(1, server).await.unwrap_err();

    assert!(
        matches!(error, RunError::BatchFailed { category: 3, .. }),
        "{error}"
    );
    assert_eq!(harness.fetches(), [(1, 1), (3, 1)]);
}

/// The server returns the same page for every number, for all of them, or from one on.
#[tokio::test]
async fn stops_if_the_paging_is_ignored() {
    for (cc_limit, served, first, last) in [(2, 1, 2, 3), (1, 1, 2, 2), (2, 5, 6, 7)] {
        let harness = Harness::new();
        let server: Server = Box::new(move |category, page| {
            let (_, listed) = page_of(category, page.min(served), 200);
            (200, listed)
        });

        let error = harness.run(cc_limit, server).await.unwrap_err();

        let RunError::PagingIgnored {
            category: 1,
            first: from,
            last: to,
        } = error
        else {
            panic!("{error}");
        };
        assert_eq!((from, to), (first, last));
        assert!(
            error.to_string().contains("paging does not work"),
            "{error}"
        );
        assert_eq!(harness.fetches().last(), Some(&(1, last)));
        let stored = usize::try_from(served).unwrap() * PER_PAGE;
        assert_eq!(harness.stored(), ids(1, stored));
    }
}

/// New records move the known ones to the last page: the paging works nevertheless.
#[tokio::test]
async fn goes_on_if_the_last_page_has_only_known_records() {
    let harness = Harness::new();
    let server = catalogue_but(47, 20, |category, page| {
        ((category, page) == (1, 4)).then(|| {
            let moved: Vec<Json> = [1043, 1044].map(|id| record(id, 1)).into();
            body(&moved, 47)
        })
    });

    harness.run(2, server).await.unwrap();

    assert_eq!(harness.stored(), all_ids(45, 20));
    assert_eq!(harness.line("extraction finished")["duplicates"], 2);
}

/// The category 1 can include the one of the machine made cigars.
#[tokio::test]
async fn goes_on_if_a_category_lists_the_records_of_another_one() {
    let harness = Harness::new();

    harness
        .run(2, Box::new(|_, page| page_of(1, page, 70)))
        .await
        .unwrap();

    assert_eq!(harness.stored(), ids(1, 70));
    let listing = json!({"count": 70, "distinct": 70, "difference": 0});
    assert_eq!(
        harness.line("extraction finished")["categories"],
        json!({"1": listing, "3": listing})
    );
}

#[tokio::test]
async fn stops_after_a_write_error() {
    let full_disk = || WriteError::Storage {
        operation: "write the nodes",
        reason: "the disk is full".to_owned(),
    };
    let harness = Harness::failing_database(Some((1, full_disk)));

    let error = harness.run(2, catalogue(100, 20)).await.unwrap_err();

    assert!(matches!(error, RunError::Write(_)), "{error}");
    assert_eq!(harness.fetches(), [(1, 1), (1, 2), (1, 3)]);
    assert_eq!(harness.writes(), [15, 30]);
    let line = harness.line("extraction failed");
    assert!(line["error"].as_str().unwrap().contains("the disk is full"));
    assert_eq!(line["stored"], 15);
}

#[tokio::test]
async fn stops_and_reports_a_panic_of_the_database() {
    let harness = Harness::failing_database(Some((1, || panic!("a broken index"))));

    let error = harness.run(2, catalogue(100, 20)).await.unwrap_err();

    assert!(matches!(error, RunError::WriteTask(_)), "{error}");
    assert_eq!(harness.fetches().len(), 3);
    let line = harness.line("extraction failed");
    assert!(line["error"].as_str().unwrap().contains("a broken index"));
}

#[tokio::test]
async fn follows_a_count_that_changes() {
    for (grown, pages) in [(75, 5), (30, 2)] {
        let harness = Harness::new();
        // the count of the first page is 45
        let server: Server = Box::new(move |category, page| match (category, page) {
            (1, 1) => page_of(1, 1, 45),
            (1, _) => page_of(1, page, grown),
            _ => page_of(category, page, 1),
        });

        harness.run(1, server).await.unwrap();

        let fetched: Vec<u64> = harness
            .fetches()
            .into_iter()
            .filter_map(|(category, page)| (category == 1).then_some(page))
            .collect();
        assert_eq!(fetched, (1..=pages).collect::<Vec<u64>>(), "{grown}");
        assert_eq!(harness.stored(), all_ids(grown, 1));
    }
}

/// A page without records inside the listing is lost like a failed one, whatever `count` it tells.
#[tokio::test]
async fn goes_on_after_an_empty_page_and_fails_at_the_end() {
    for count in [0, 100] {
        let harness = Harness::new();
        let server = catalogue_but(100, 1, move |category, page| {
            ((category, page) == (1, 3)).then(|| body(&[], count))
        });

        let error = harness.run(2, server).await.unwrap_err();

        assert!(matches!(error, RunError::LostPages { pages: 1 }), "{error}");
        assert_eq!(harness.fetches().len(), 8);
        assert_eq!(harness.stored().len(), 86);
        let line = harness.line("page failed");
        assert!(line["url"].as_str().unwrap().contains("&page=3&"), "{line}");
        assert!(
            line["error"].as_str().unwrap().contains("no records"),
            "{line}"
        );
    }
}

/// The listing ends before its count, e.g. the server limits the paging, or fails for a while.
#[tokio::test]
async fn fails_at_the_end_if_a_listing_ends_too_early() {
    for (cc_limit, last, failed) in [(2, 5, 2), (1, 4, 2)] {
        for count in [0, 1000] {
            let harness = Harness::new();
            let server: Server = Box::new(move |category, page| match (category, page) {
                (1, 1 | 2) => {
                    let (_, listed) = page_of(1, page, 1000);
                    (200, listed)
                }
                (1, _) => body(&[], count),
                _ => page_of(category, page, 1),
            });

            let error = harness.run(cc_limit, server).await.unwrap_err();

            // 67 pages, and 2 of them have records
            assert!(
                matches!(error, RunError::LostPages { pages: 65 }),
                "{error}"
            );
            let fetches = harness.fetches();
            assert_eq!(fetches[fetches.len() - 2..], [(1, last), (3, 1)]);
            assert_eq!(harness.stored(), all_ids(30, 1));
            assert!(harness.logged("page failed").len() >= failed);
            assert_eq!(
                harness.line("listing ended early"),
                json!({"category": 1, "lastPage": last, "pages": 67})
            );
        }
    }
}

#[tokio::test]
async fn fails_at_the_end_if_a_category_is_empty() {
    let harness = Harness::new();

    let error = harness.run(2, catalogue(0, 20)).await.unwrap_err();

    assert!(matches!(error, RunError::LostPages { pages: 1 }), "{error}");
    assert_eq!(harness.stored(), ids(3, 20));
}

/// The listing shrinks while its last pages are requested.
#[tokio::test]
async fn ends_a_category_at_an_empty_page_behind_its_count() {
    for cc_limit in [1, 2, 3] {
        let harness = Harness::new();
        let server: Server = Box::new(|category, page| match (category, page) {
            (1, 1 | 2) => page_of(1, page, 50),
            (1, _) => page_of(1, page, 30),
            _ => page_of(category, page, 1),
        });

        harness.run(cc_limit, server).await.unwrap();

        assert_eq!(harness.stored(), all_ids(30, 1), "{cc_limit}");
        assert_eq!(harness.logged("page failed"), [] as [Json; 0]);
    }
}

#[tokio::test]
async fn reports_the_records_that_are_not_stored() {
    let harness = Harness::new();
    let mut accessory = record(1, 8);
    accessory["category_title"] = json!("Accessories");
    let mut untitled = record(2, 9);
    untitled["category_title"] = Json::Null;
    let mut nameless = record(3, 1);
    nameless["id"] = Json::Null;
    let bare = json!({"id": 4, "category_id": 1});
    let malformed = json!({"id": 5, "price": "ten".repeat(1000)});
    let records = [
        accessory.clone(),
        accessory,
        untitled,
        nameless,
        bare,
        malformed,
    ];
    let server: Server = Box::new(move |category, _| match category {
        1 => body(&records, 6),
        _ => page_of(3, 1, 1),
    });

    harness.run(20, server).await.unwrap();

    assert_eq!(harness.writes(), [1]);
    let url = "https://cigarfinder.com/api/v1/products?per_page=15&page=1&category_id=1";
    let malformed = harness.line("malformed record");
    assert_eq!(malformed["url"], url);
    let error = malformed["error"].as_str().unwrap();
    assert!(
        error.starts_with("record 5 (id 5): field `price`"),
        "{error}"
    );
    assert!(error.len() < 300, "{error}");
    assert_eq!(
        harness.logged("record without a graph"),
        [
            json!({"url": url, "id": null, "reason": "the product has no id"}),
            json!({"url": url, "id": 4, "reason": "the product has no attribute to store"}),
        ]
    );
    let summary = harness.line("extraction finished");
    assert_eq!(summary["skipped"], json!({"Accessories": 1, "unknown": 1}));
    assert_eq!(summary["withoutGraph"], 2);
    assert_eq!(summary["malformed"], 1);
    assert_eq!(summary["duplicates"], 1);
    assert_eq!(summary["categories"]["1"]["distinct"], 4);
}

#[tokio::test]
async fn reports_the_unread_data_once_with_their_counts() {
    let harness = Harness::new();
    let cigar = |id: u64, size: &str| {
        json!({
            "id": id,
            "category_id": 1,
            "name": "No. 2",
            "price": 100,
            "seller": "Shop",
            "quantity": size,
            "refreshed_at": "2026-12-27T18:53:02Z",
            "specifications": {"body": "Full"},
        })
    };
    let server: Server = Box::new(move |category, page| match (category, page) {
        (1, 1) => body(&[cigar(1, "Single"), cigar(2, "Single")], 16),
        (1, 2) => body(&[cigar(3, "Sampler"), cigar(1, "Single")], 16),
        _ => body(&[json!({"id": 4, "category_id": 3, "name": "No. 3"})], 1),
    });

    harness.run(20, server).await.unwrap();

    assert_eq!(
        harness.logged("unread values"),
        [
            json!({"field": "price", "count": 3, "distinct": 1, "values": {"100": 3}}),
            json!({
                "field": "quantity",
                "count": 3,
                "distinct": 2,
                "values": {"Sampler": 1, "Single": 2},
            }),
        ]
    );
    assert_eq!(
        harness.line("unread specifications"),
        json!({"distinct": 1, "names": {"body": 3}})
    );
}

/// A value can differ in every record of the listing: the log gets the most frequent ones.
#[tokio::test]
async fn limits_the_unread_data_in_the_log() {
    let harness = Harness::new();
    let records: Vec<Json> = (0..300)
        .map(|id| {
            let size = if id < 2 {
                "Tin".to_owned()
            } else {
                format!("Tin {id}")
            };
            json!({
                "id": id,
                "category_id": 1,
                "name": "No. 2",
                "quantity": size,
                "specifications": {format!("spec {}", id.max(1)): "Full"},
            })
        })
        .collect();
    let server: Server = Box::new(move |category, _| match category {
        1 => body(&records, 15),
        _ => body(&[json!({"id": 1000, "category_id": 3, "name": "No. 3"})], 1),
    });

    harness.run(20, server).await.unwrap();

    let sizes = harness.line("unread values");
    assert_eq!(
        (&sizes["count"], &sizes["distinct"]),
        (&json!(300), &json!(299))
    );
    assert_eq!(sizes["values"].as_object().unwrap().len(), 100);
    assert_eq!(sizes["values"]["Tin"], 2);
    let specifications = harness.line("unread specifications");
    assert_eq!(specifications["distinct"], 299);
    assert_eq!(specifications["names"].as_object().unwrap().len(), 100);
    assert_eq!(specifications["names"]["spec 1"], 2);
}

/// E.g. the API renamed a field.
#[tokio::test]
async fn fails_if_nothing_can_be_stored() {
    let harness = Harness::new();
    let server: Server = Box::new(|category, _| body(&[json!({"id": category})], 1));

    let error = harness.run(2, server).await.unwrap_err();

    assert!(matches!(error, RunError::NothingStored), "{error}");
    assert_eq!(
        harness.line("extraction failed")["skipped"],
        json!({"unknown": 2})
    );
}

#[tokio::test]
async fn logs_the_start_the_batches_and_the_end() {
    let harness = Harness::new();

    harness.run(2, catalogue(20, 1)).await.unwrap();

    let start = harness.line("extraction started");
    assert_eq!(start["ccLimit"], 2);
    assert_eq!(start["gitSha"].as_str().unwrap().len(), 40);
    assert_eq!(
        harness.logged("batch stored"),
        [
            json!({"category": 1, "firstPage": 1, "lastPage": 1, "count": 20, "records": 15, "stored": 15}),
            json!({"category": 1, "firstPage": 2, "lastPage": 2, "count": 20, "records": 5, "stored": 5}),
            json!({"category": 3, "firstPage": 1, "lastPage": 1, "count": 1, "records": 1, "stored": 1}),
        ]
    );
    let end = harness.line("extraction finished");
    assert_eq!(end["pages"], 3);
    assert_eq!(end["failedPages"], 0);
    assert_eq!(end["records"], 21);
    assert_eq!(end["stored"], 21);
}

/// The graphs without the values that every run sets anew.
fn without_stamps(graphs: &[Graph]) -> Vec<Graph> {
    let mut graphs = graphs.to_vec();
    for graph in &mut graphs {
        for property in ["uuid", "createdAt"] {
            graph.nodes[0].properties.remove(property).unwrap();
        }
    }
    graphs
}

/// The same nodes are written again, only the values of the run differ: by the idempotency of
/// `write`, no node is created. The database cannot be read back yet.
#[tokio::test]
async fn writes_the_same_nodes_in_a_second_run() {
    let harness = Harness::new();

    harness.run(3, catalogue(100, 20)).await.unwrap();
    let first = harness.repository.graphs.lock().unwrap().clone();
    harness
        .run_at(START + 86_400, 3, catalogue(100, 20))
        .await
        .unwrap();
    let graphs = harness.repository.graphs.lock().unwrap().clone();
    let second = &graphs[first.len()..];

    assert_eq!(without_stamps(second), without_stamps(&first));
    assert_eq!(
        second[0].nodes[0].properties["createdAt"],
        Value::Int(1_798_786_400)
    );
}
