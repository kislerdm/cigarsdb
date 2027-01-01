//! A run of the extractor: the requests, the storage and the log, with a stubbed transport that
//! serves short pages, or the saved ones, and an in-memory database.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;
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
use extractor_cigarworld::{
    Limits, RunError, Stamp, brand_graph, cigar_graph, parse_brand, parse_cigar, parse_series, run,
    series_graph,
};
use serde_json::{Value as Json, json};

const SITE: &str = "https://www.cigarworld.de";
const LISTING: &str = include_str!("fixtures/listing.html");
const DAVIDOFF: &str = include_str!("fixtures/brand-davidoff.html");
const GRAND_CRU: &str = include_str!("fixtures/series-davidoff-grand-cru.html");
const NO_2: &str = include_str!("fixtures/cigar-davidoff-grand-cru-no-2.html");
const START: u64 = 1_798_700_000;

const A: &str = "/zigarren/kuba/a-10001";
const B: &str = "/zigarren/kuba/b-10002";
const C: &str = "/zigarren/kuba/c-10003";
const A1: &str = "/zigarren/kuba/a-one-10001_1";
const A2: &str = "/zigarren/kuba/a-two-10001_2";
const B1: &str = "/zigarren/kuba/b-one-10002_1";
const B2: &str = "/zigarren/kuba/b-two-10002_2";
const B3: &str = "/zigarren/kuba/b-three-10002_3";
const C1: &str = "/zigarren/kuba/c-one-10003_1";
const ALPHA: &str = "/alpha";
const GAMMA: &str = "/gamma";

fn canonical(path: &str) -> String {
    format!(r#"<link rel="canonical" href="{SITE}{path}">"#)
}

fn page_of_listing(page: u32) -> String {
    format!("/zigarren?von={}", (page - 1) * 30)
}

/// A page of a listing of `pages` pages.
fn listing(pages: u32, links: &[&str]) -> String {
    let mut html = String::from(r#"<select id="pagination_select">"#);
    for page in 1..=pages {
        write!(html, r#"<option value="{page}">{page}</option>"#).unwrap();
    }
    html.push_str("</select>");
    for link in links {
        write!(
            html,
            r#"<a class="search-result-item-inner" href="{link}" title="T"></a>"#
        )
        .unwrap();
    }
    html
}

fn series(path: &str, brand: Option<&str>, cigars: &[&str]) -> String {
    let mut html = canonical(path);
    write!(
        html,
        r#"<div class="DetailInfo-title"><h1>Series {path}</h1></div>"#
    )
    .unwrap();
    if let Some(brand) = brand {
        write!(
            html,
            r#"<a class="DetailInfo-titlebrand" href="{brand}" title="Brand {brand}"></a>"#
        )
        .unwrap();
    }
    html.push_str(r#"<ul class="DetailVariant-list">"#);
    for cigar in cigars {
        write!(
            html,
            r#"<li class="DetailVariant"><a class="DetailVariant-variantName" href="{cigar}">C</a></li>"#
        )
        .unwrap();
    }
    html.push_str("</ul>");
    html
}

/// A series page that states the number of its articles.
fn series_of(articles: u32, path: &str, cigars: &[&str]) -> String {
    format!(
        r#"{}<div class="DetailInfo-logoText"><div><b>{articles}</b> Artikel</div></div>"#,
        series(path, None, cigars)
    )
}

/// A cigar page with the attributes, each a label and a value.
fn cigar_with(path: &str, name: &str, attributes: &[(&str, &str)]) -> String {
    let mut html = canonical(path);
    write!(
        html,
        r#"<div class="VariantTitle"><h1>{name}</h1></div><div class="VariantInfo">"#
    )
    .unwrap();
    for (label, value) in attributes {
        write!(
            html,
            r#"<div class="VariantInfo-item"><span class="VariantInfo-itemName">{label}</span><span class="VariantInfo-itemValue">{value}</span></div>"#
        )
        .unwrap();
    }
    html.push_str("</div>");
    html
}

fn cigar(path: &str) -> String {
    cigar_with(path, &format!("Cigar {path}"), &[])
}

fn brand(path: &str) -> String {
    format!(
        r#"{}<div class="wgrbanner__inner"><div class="h-alt"><img title="Brand {path}" src="/logo.png"></div></div><div class="search-result"></div>"#,
        canonical(path)
    )
}

/// What a request of a path gets.
#[derive(Clone)]
enum Served {
    Page(String),
    Status(u16),
    NoAnswer,
}

/// The pages of the site by their path. A request of any other path fails the test.
#[derive(Clone, Default)]
struct Site(BTreeMap<String, Served>);

impl Site {
    fn page(mut self, path: &str, body: impl Into<String>) -> Self {
        self.0.insert(path.to_owned(), Served::Page(body.into()));
        self
    }

    fn serve(mut self, path: &str, served: Served) -> Self {
        self.0.insert(path.to_owned(), served);
        self
    }

    fn listing(self, page: u32, pages: u32, links: &[&str]) -> Self {
        self.page(&page_of_listing(page), listing(pages, links))
    }

    fn series(self, path: &str, brand: Option<&str>, cigars: &[&str]) -> Self {
        self.page(path, series(path, brand, cigars))
    }

    fn cigars(mut self, paths: &[&str]) -> Self {
        for path in paths {
            self = self.page(path, cigar(path));
        }
        self
    }

    fn brand(self, path: &str) -> Self {
        self.page(path, brand(path))
    }
}

/// Two pages of the listing with three series of two brands. A cigar is named by two series, and a
/// series by both pages.
fn two_pages() -> Site {
    let single = "/zigarren/kuba/single-10009_1";
    let sampler = "/zigarren/sampler/many-10008";
    Site::default()
        .listing(1, 2, &[A, single, B, sampler])
        .listing(2, 2, &[B, C, single])
        .series(A, Some(ALPHA), &[A1, A2, B1])
        .series(B, Some(ALPHA), &[B1, B2])
        .series(C, Some(GAMMA), &[C1])
        .cigars(&[A1, A2, B1, B2, C1])
        .brand(ALPHA)
        .brand(GAMMA)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// Path of a request.
    Get(String),
    /// Number of the graphs of a call.
    Write(usize),
}

fn get(path: &str) -> Event {
    Event::Get(path.to_owned())
}

/// What kind of page a path is of.
fn kind(path: &str) -> &'static str {
    match path.strip_prefix("/zigarren") {
        Some(rest) if rest.starts_with('?') => "listing",
        Some(rest) if rest.contains('_') => "cigar",
        Some(_) => "series",
        None => "brand",
    }
}

/// What happened, in its order.
#[derive(Default)]
struct World {
    events: Mutex<Vec<Event>>,
    /// The requests in flight by their kind, and their max number.
    requests: Mutex<BTreeMap<&'static str, (usize, usize)>>,
}

impl World {
    fn record(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }
}

struct StubTransport {
    site: Site,
    world: Arc<World>,
}

#[async_trait]
impl Transport for StubTransport {
    async fn send(&self, request: TransportRequest) -> Result<Response, TransportError> {
        assert_eq!(request.method, Method::GET);
        let path = request.url.strip_prefix(SITE).unwrap().to_owned();
        self.world.record(Event::Get(path.clone()));
        let kind = kind(&path);
        {
            let mut requests = self.world.requests.lock().unwrap();
            let (now, max) = requests.entry(kind).or_default();
            *now += 1;
            *max = (*max).max(*now);
        }
        // lets the other requests of the batch start
        for _ in 0..3 {
            tokio::task::yield_now().await;
        }
        self.world
            .requests
            .lock()
            .unwrap()
            .entry(kind)
            .or_default()
            .0 -= 1;

        let served = self.site.0.get(&path);
        let (status, body) = match served.unwrap_or_else(|| panic!("unexpected request {path}")) {
            Served::Page(body) => (200, body.clone()),
            Served::Status(status) => (*status, String::new()),
            Served::NoAnswer => return Err(TransportError::Transient("no answer".to_owned())),
        };
        Ok(Response {
            status: StatusCode::from_u16(status).unwrap(),
            headers: HeaderMap::new(),
            body: Body::from(body),
        })
    }
}

struct StubTimer(SystemTime);

#[async_trait]
impl Timer for StubTimer {
    fn now(&self) -> SystemTime {
        self.0
    }

    async fn sleep(&self, delay: Duration) {
        panic!("a pause of {delay:?}");
    }
}

/// Records the calls, and passes them on to an in-memory database.
struct Repository {
    database: adapter_repo_graph::Client,
    world: Arc<World>,
    graphs: Mutex<Vec<Graph>>,
    fails: bool,
}

impl GraphRepository for Repository {
    fn write(&self, graphs: &[Graph]) -> Result<(), WriteError> {
        // panics on a thread of the async runtime that must not be blocked
        tokio::runtime::Handle::current().block_on(async {});
        self.world.record(Event::Write(graphs.len()));
        if self.fails {
            return Err(WriteError::Storage {
                operation: "write",
                reason: "disk full".to_owned(),
            });
        }
        self.database.write(graphs)?;
        self.graphs.lock().unwrap().extend_from_slice(graphs);
        Ok(())
    }
}

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for Buffer {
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
        Self::with_database(false)
    }

    fn with_database(fails: bool) -> Self {
        let world = Arc::new(World::default());
        let repository = Arc::new(Repository {
            database: adapter_repo_graph::Client::open(":memory:", "run-1", "e19b57c").unwrap(),
            world: Arc::clone(&world),
            graphs: Mutex::default(),
            fails,
        });
        Self {
            world,
            repository,
            log: Buffer::default(),
        }
    }

    /// A run with `ccSeriesLimit` and `ccCigarLimit`.
    async fn run(&self, limits: (usize, usize), site: Site) -> Result<(), RunError> {
        self.run_at(START, limits, site).await
    }

    async fn run_at(
        &self,
        now: u64,
        (series, cigars): (usize, usize),
        site: Site,
    ) -> Result<(), RunError> {
        let timer = Arc::new(StubTimer(UNIX_EPOCH + Duration::from_secs(now)));
        let transport = StubTransport {
            site,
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
                name: "cigarworld".to_owned(),
                git_sha: "e19b57c".to_owned(),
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
        let limits = Limits {
            series: NonZeroUsize::new(series).unwrap(),
            cigars: NonZeroUsize::new(cigars).unwrap(),
        };
        run(&client, &repository, limits, &logger, timer.as_ref()).await
    }

    fn events(&self) -> Vec<Event> {
        self.world.events.lock().unwrap().clone()
    }

    /// The paths of the requests of a kind of page.
    fn requested(&self, of: &str) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Get(path) if kind(&path) == of => Some(path),
                _ => None,
            })
            .collect()
    }

    fn max_requests(&self, of: &str) -> usize {
        self.world.requests.lock().unwrap()[of].1
    }

    fn graphs(&self) -> Vec<Graph> {
        self.repository.graphs.lock().unwrap().clone()
    }

    /// The path of the page of every stored graph, sorted.
    fn stored(&self) -> Vec<String> {
        let graphs = self.graphs();
        let mut stored: Vec<String> = graphs
            .iter()
            .map(|graph| {
                assert_eq!(graph.nodes[0].r#type, "Fact");
                let Value::String(url) = &graph.nodes[0].properties["url"] else {
                    panic!("no url");
                };
                url.strip_prefix(SITE).unwrap().to_owned()
            })
            .collect();
        stored.sort_unstable();
        stored
    }

    /// The lines of the log with the message.
    fn log(&self, message: &str) -> Vec<Json> {
        let log = String::from_utf8(self.log.0.lock().unwrap().clone()).unwrap();
        log.lines()
            .map(|line| serde_json::from_str::<Json>(line).unwrap())
            .filter(|line| line["msg"] == message)
            .collect()
    }

    /// The attributes of the only line of the log with the message.
    fn logged(&self, message: &str) -> Json {
        let lines = self.log(message);
        assert_eq!(lines.len(), 1, "{message}: {lines:?}");
        lines[0]["attrs"].clone()
    }

    /// The urls of the failed pages without the site.
    fn failed(&self) -> Vec<String> {
        self.log("page failed")
            .iter()
            .map(|line| {
                let url = line["attrs"]["url"].as_str().unwrap();
                url.strip_prefix(SITE).unwrap().to_owned()
            })
            .collect()
    }
}

fn sorted(paths: &[&str]) -> Vec<String> {
    let mut paths: Vec<String> = paths.iter().map(|&path| path.to_owned()).collect();
    paths.sort_unstable();
    paths
}

#[tokio::test]
async fn every_page_is_read_once_and_stored_once() {
    let harness = Harness::new();

    harness.run((5, 2), two_pages()).await.unwrap();

    assert_eq!(
        harness.events(),
        [
            get(&page_of_listing(1)),
            get(A),
            get(B),
            get(ALPHA),
            // the brand and the series, in writes of `ccCigarLimit` graphs at most
            Event::Write(2),
            Event::Write(1),
            get(A1),
            get(A2),
            Event::Write(2),
            get(B1),
            get(B2),
            Event::Write(2),
            get(&page_of_listing(2)),
            get(C),
            get(GAMMA),
            Event::Write(2),
            get(C1),
            Event::Write(1),
        ]
    );
    assert_eq!(
        harness.stored(),
        sorted(&[ALPHA, GAMMA, A, B, C, A1, A2, B1, B2, C1])
    );
    let stored = harness.graphs();
    assert!(
        stored
            .iter()
            .all(|graph| graph.nodes[0].properties["createdAt"] == Value::Int(START.cast_signed()))
    );
}

#[tokio::test]
async fn the_start_every_page_of_the_listing_and_the_end_are_logged() {
    let harness = Harness::new();

    harness.run((5, 10), two_pages()).await.unwrap();

    assert_eq!(
        harness.logged("extraction started"),
        json!({"ccSeriesLimit": 5, "ccCigarLimit": 10})
    );
    let pages: Vec<Json> = harness
        .log("listing page done")
        .iter()
        .map(|line| line["attrs"].clone())
        .collect();
    assert_eq!(
        pages,
        [
            json!({"page": 1, "pages": 2, "brands": 1, "series": 2, "cigars": 4, "stored": 7, "lost": 0}),
            json!({"page": 2, "pages": 2, "brands": 1, "series": 1, "cigars": 1, "stored": 3, "lost": 0}),
        ]
    );
    assert_eq!(
        harness.logged("extraction finished"),
        json!({
            "pages": 2,
            "donePages": 2,
            "brands": 2,
            "series": 3,
            "cigars": 5,
            "storedBrands": 2,
            "storedSeries": 3,
            "storedCigars": 5,
            "lost": 0,
            "withoutAttributes": 0,
            "duplicates": 2,
        })
    );
    // the single cigar of the listing and the sampler, each once
    assert_eq!(
        harness.logged("links left out"),
        json!({
            "count": 2,
            "links": ["/zigarren/kuba/single-10009_1", "/zigarren/sampler/many-10008"],
        })
    );
}

#[tokio::test]
async fn no_more_requests_at_once_than_the_limit_of_their_kind() {
    let mut site = Site::default();
    let mut series_paths = Vec::new();
    for i in 0..7 {
        let series = format!("/zigarren/kuba/s-1100{i}");
        let brand = format!("/brand{i}");
        let cigars = [
            format!("/zigarren/kuba/s-1100{i}_1"),
            format!("/zigarren/kuba/s-1100{i}_2"),
        ];
        let links: Vec<&str> = cigars.iter().map(String::as_str).collect();
        site = site
            .series(&series, Some(&brand), &links)
            .brand(&brand)
            .cigars(&links);
        series_paths.push(series);
    }
    let links: Vec<&str> = series_paths.iter().map(String::as_str).collect();
    let site = site.listing(1, 1, &links);
    let harness = Harness::new();

    harness.run((3, 4), site).await.unwrap();

    assert_eq!(harness.max_requests("listing"), 1);
    assert_eq!(harness.max_requests("series"), 3);
    assert_eq!(harness.max_requests("brand"), 3);
    assert_eq!(harness.max_requests("cigar"), 4);
    assert_eq!(harness.stored().len(), 28);
    let writes = harness
        .events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Write(graphs) => Some(graphs),
            Event::Get(_) => None,
        });
    assert!(writes.clone().all(|graphs| graphs <= 4), "{writes:?}");
}

/// A sibling link can name a page by another url: its canonical one identifies it.
#[tokio::test]
async fn a_page_with_two_urls_is_stored_once() {
    let (series_alias, cigar_alias, brand_alias) = (
        "/zigarren/a-10001",
        "/zigarren/a-one-10001_1",
        "/alpha-alias",
    );
    let site = Site::default()
        .listing(1, 1, &[A, series_alias, B])
        .series(A, Some(ALPHA), &[A1, cigar_alias])
        .page(series_alias, series(A, Some(ALPHA), &[A1, cigar_alias]))
        .series(B, Some(brand_alias), &[B1])
        .cigars(&[A1, B1])
        .page(cigar_alias, cigar(A1))
        .brand(ALPHA)
        .page(brand_alias, brand(ALPHA));
    let harness = Harness::new();

    harness.run((2, 10), site).await.unwrap();

    assert_eq!(harness.stored(), sorted(&[ALPHA, A, B, A1, B1]));
    assert_eq!(harness.requested("cigar"), [A1, cigar_alias, B1]);
    // both aliases of the pages, and the one of the brand
    assert_eq!(harness.logged("extraction finished")["duplicates"], 3);
}

/// The canonical url, which a later page links, is not requested after the alias.
#[tokio::test]
async fn a_page_that_was_read_by_its_alias_is_not_requested_again() {
    let (series_alias, cigar_alias) = ("/zigarren/a-10001", "/zigarren/a-one-10001_1");
    let site = Site::default()
        .listing(1, 2, &[series_alias])
        .listing(2, 2, &[A, B])
        .page(series_alias, series(A, None, &[cigar_alias]))
        .page(cigar_alias, cigar(A1))
        .series(B, None, &[A1, B1])
        .cigars(&[B1]);
    let harness = Harness::new();

    harness.run((5, 10), site).await.unwrap();

    assert_eq!(harness.requested("series"), [series_alias, B]);
    assert_eq!(harness.requested("cigar"), [cigar_alias, B1]);
    assert_eq!(harness.stored(), sorted(&[A, B, A1, B1]));
}

#[tokio::test]
async fn a_failed_page_does_not_stop_the_run_but_fails_it() {
    let unreadable = canonical(B3);
    let site = Site::default()
        .listing(1, 1, &[A, B, C])
        .serve(A, Served::Status(404))
        .series(B, Some(ALPHA), &[B1, B2, B3])
        .series(C, None, &[C1])
        .serve(ALPHA, Served::Status(500))
        .cigars(&[B1, C1])
        .serve(B2, Served::Status(410))
        .page(B3, unreadable);
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 4 }), "{error}");
    assert_eq!(harness.stored(), sorted(&[B, C, B1, C1]));
    assert_eq!(harness.failed(), [A, ALPHA, B2, B3]);
    assert_eq!(harness.logged("extraction failed")["lost"], 4);
}

/// One series with `cigars` cigar pages, which all get the same.
fn one_series(cigars: usize, served: &Served) -> Site {
    let paths: Vec<String> = (1..=cigars)
        .map(|i| format!("/zigarren/kuba/a-10001_{i}"))
        .collect();
    let links: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut site = Site::default().listing(1, 1, &[A]).series(A, None, &links);
    for path in &paths {
        site = site.serve(path, served.clone());
    }
    site
}

#[tokio::test]
async fn the_run_stops_if_20_requests_in_a_row_get_no_page() {
    for served in [
        Served::NoAnswer,
        Served::Status(403),
        Served::Status(500),
        // the page of a firewall, which is none of the site
        Served::Page("<h1>Are you human?</h1>".to_owned()),
    ] {
        let harness = Harness::new();

        let error = harness.run((5, 6), one_series(30, &served)).await;

        assert!(matches!(error, Err(RunError::SourceDown)), "{error:?}");
        // the batch with the 20th failure is the last one
        assert_eq!(harness.requested("cigar").len(), 24);
    }
}

#[tokio::test]
async fn failed_series_stop_the_run_as_well() {
    let paths: Vec<String> = (10..40)
        .map(|i| format!("/zigarren/kuba/s-110{i}"))
        .collect();
    let links: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut site = Site::default().listing(1, 1, &links);
    for path in &paths {
        site = site.serve(path, Served::Status(403));
    }
    let harness = Harness::new();

    let error = harness.run((6, 10), site).await.unwrap_err();

    assert!(matches!(error, RunError::SourceDown), "{error}");
    assert_eq!(harness.requested("series").len(), 24);
}

/// One series, whose cigar pages are served, or fail, in this order.
fn cigars_in_a_row(served: &[bool]) -> Site {
    let mut site = one_series(served.len(), &Served::NoAnswer);
    for (i, _) in served
        .iter()
        .enumerate()
        .filter(|(_, is_served)| **is_served)
    {
        let path = format!("/zigarren/kuba/a-10001_{}", i + 1);
        site = site.cigars(&[&path]);
    }
    site
}

#[tokio::test]
async fn a_page_ends_the_row_of_the_failed_requests() {
    let served = [vec![false; 19], vec![true], vec![false; 19]].concat();
    let harness = Harness::new();

    let error = harness
        .run((5, 6), cigars_in_a_row(&served))
        .await
        .unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 38 }), "{error}");
    assert_eq!(harness.requested("cigar").len(), 39);
}

/// The rest of the batch was requested at the same time: it is stored, and nothing else requested.
#[tokio::test]
async fn a_page_after_the_20th_failure_of_a_batch_does_not_keep_the_run_going() {
    let served = [vec![false; 20], vec![true; 4], vec![false], vec![true; 5]].concat();
    let harness = Harness::new();

    let error = harness
        .run((5, 25), cigars_in_a_row(&served))
        .await
        .unwrap_err();

    assert!(matches!(error, RunError::SourceDown), "{error}");
    assert_eq!(harness.requested("cigar").len(), 25);
    assert_eq!(harness.logged("extraction failed")["storedCigars"], 4);
}

/// A run that stops at many of these would never get behind them.
#[tokio::test]
async fn pages_that_the_site_does_not_have_or_that_cannot_be_read_stop_nothing() {
    for served in [
        Served::Status(400),
        Served::Status(404),
        Served::Status(410),
        Served::Page(canonical(A1)),
    ] {
        let harness = Harness::new();

        let error = harness.run((5, 6), one_series(30, &served)).await;

        assert!(matches!(error, Err(RunError::NothingStored)), "{error:?}");
        assert_eq!(harness.requested("cigar").len(), 30);
    }
}

#[tokio::test]
async fn failed_pages_of_the_listing_stop_the_run_as_well() {
    let mut site = Site::default()
        .listing(1, 30, &[A])
        .series(A, None, &[A1])
        .cigars(&[A1]);
    for page in 2..=30 {
        site = site.serve(&page_of_listing(page), Served::NoAnswer);
    }
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(matches!(error, RunError::SourceDown), "{error}");
    assert_eq!(harness.requested("listing").len(), 21);
    assert_eq!(harness.stored(), sorted(&[A, A1]));
}

#[tokio::test]
async fn nothing_can_be_read_without_the_first_page_of_the_listing() {
    for served in [Served::Status(404), Served::Page(canonical("/zigarren"))] {
        let harness = Harness::new();
        let site = Site::default().serve(&page_of_listing(1), served);

        let error = harness.run((5, 10), site).await.unwrap_err();

        assert!(matches!(error, RunError::Listing(_)), "{error}");
        assert_eq!(harness.events(), [get(&page_of_listing(1))]);
        assert_eq!(harness.logged("extraction failed")["lost"], 1);
    }
}

#[tokio::test]
async fn a_later_page_of_the_listing_that_fails_is_skipped() {
    let site = Site::default()
        .listing(1, 3, &[A])
        .serve(&page_of_listing(2), Served::Status(500))
        .listing(3, 3, &[B])
        .series(A, None, &[A1])
        .series(B, None, &[B1])
        .cigars(&[A1, B1]);
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 1 }), "{error}");
    assert_eq!(harness.stored(), sorted(&[A, B, A1, B1]));
    assert_eq!(harness.logged("extraction failed")["donePages"], 2);
}

#[tokio::test]
async fn the_run_stops_if_a_page_of_the_listing_links_the_series_of_the_page_before() {
    let site = Site::default()
        .listing(1, 49, &[A])
        .listing(2, 49, &[A])
        .series(A, None, &[A1])
        .cigars(&[A1]);
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(
        matches!(error, RunError::PagingIgnored { page: 2 }),
        "{error}"
    );
    assert_eq!(harness.requested("listing").len(), 2);
    assert_eq!(harness.stored(), sorted(&[A, A1]));
}

/// Series move between the pages while a run lasts: only the page right before counts.
#[tokio::test]
async fn a_page_of_the_listing_is_compared_with_the_page_before_only() {
    let site = Site::default()
        .listing(1, 4, &[A])
        .listing(2, 4, &[B])
        .listing(3, 4, &[A])
        .listing(4, 4, &[A])
        .series(A, None, &[A1])
        .series(B, None, &[B1])
        .cigars(&[A1, B1]);
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(
        matches!(error, RunError::PagingIgnored { page: 4 }),
        "{error}"
    );
}

/// The site adds and removes series while a run lasts.
#[tokio::test]
async fn the_listing_ends_where_its_latest_page_says() {
    for (stated, requested) in [([3, 2, 2], 2), ([1, 1, 1], 1), ([2, 3, 3], 3)] {
        let site = Site::default()
            .listing(1, stated[0], &[A])
            .listing(2, stated[1], &[B])
            .listing(3, stated[2], &[C])
            .series(A, None, &[A1])
            .series(B, None, &[B1])
            .series(C, None, &[C1])
            .cigars(&[A1, B1, C1]);
        let harness = Harness::new();

        harness.run((5, 10), site).await.unwrap();

        assert_eq!(harness.requested("listing").len(), requested, "{stated:?}");
        assert_eq!(harness.logged("extraction finished")["pages"], requested);
    }
}

/// Only single cigars are left on a page: it links no series, which is not a failure of the paging.
#[tokio::test]
async fn pages_of_the_listing_without_series_do_not_stop_the_run() {
    let single = "/zigarren/kuba/single-10009_1";
    let site = Site::default()
        .listing(1, 3, &[A])
        .listing(2, 3, &[single])
        .listing(3, 3, &[single])
        .series(A, None, &[A1])
        .cigars(&[A1]);
    let harness = Harness::new();

    harness.run((5, 10), site).await.unwrap();

    assert_eq!(harness.requested("listing").len(), 3);
}

#[tokio::test]
async fn a_failed_write_stops_the_run() {
    let harness = Harness::with_database(true);

    let error = harness.run((5, 10), two_pages()).await.unwrap_err();

    assert!(matches!(error, RunError::Write(_)), "{error}");
    assert_eq!(harness.events().last(), Some(&Event::Write(3)));
    assert_eq!(harness.logged("extraction failed")["storedCigars"], 0);
    assert_eq!(harness.logged("extraction failed")["storedSeries"], 0);
}

#[tokio::test]
async fn a_run_that_stores_no_cigar_fails() {
    let site = Site::default()
        .listing(1, 1, &[A])
        .series(A, Some(ALPHA), &[])
        .brand(ALPHA);
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(matches!(error, RunError::NothingStored), "{error}");
    assert_eq!(harness.stored(), sorted(&[ALPHA, A]));
}

#[tokio::test]
async fn a_page_without_anything_to_store_is_logged_and_does_not_fail_the_run() {
    // "ohne" is a German placeholder
    let site = Site::default()
        .listing(1, 1, &[A])
        .series(A, None, &[A1, A2])
        .page(A1, cigar_with(A1, "ohne", &[]))
        .cigars(&[A2]);
    let harness = Harness::new();

    harness.run((5, 10), site).await.unwrap();

    assert_eq!(harness.stored(), sorted(&[A, A2]));
    let line = harness.logged("page without a graph");
    assert_eq!(line, json!({"url": format!("{SITE}{A1}")}));
    assert_eq!(
        harness.logged("extraction finished")["withoutAttributes"],
        1
    );
}

#[tokio::test]
async fn a_series_that_does_not_list_the_number_of_articles_it_states_is_logged() {
    let sampler = "/zigarren/sampler/a-10001_9";
    let site = Site::default()
        .listing(1, 1, &[A, B, C])
        .page(A, series_of(3, A, &[A1, A2]))
        .page(B, series_of(1, B, &[B1, B2]))
        // a sampler is an article as well
        .page(C, series_of(2, C, &[C1, sampler]))
        .cigars(&[A1, A2, B1, B2, C1]);
    let harness = Harness::new();

    harness.run((5, 10), site).await.unwrap();

    let lines: Vec<Json> = harness
        .log("article count differs")
        .iter()
        .map(|line| line["attrs"].clone())
        .collect();
    assert_eq!(
        lines,
        [
            json!({"url": format!("{SITE}{A}"), "articles": 3, "listed": 2}),
            json!({"url": format!("{SITE}{B}"), "articles": 1, "listed": 2}),
        ]
    );
    assert_eq!(
        harness.logged("links left out"),
        json!({"count": 1, "links": [sampler]})
    );
}

/// The cigars exist, hence they are lost. What the page tells about the series is stored.
#[tokio::test]
async fn a_series_that_states_articles_but_lists_none_fails_the_run() {
    let site = Site::default()
        .listing(1, 1, &[A, B, C])
        .page(A, series_of(8, A, &[]))
        .page(B, series_of(0, B, &[]))
        .series(C, None, &[C1])
        .cigars(&[C1]);
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 1 }), "{error}");
    assert_eq!(harness.failed(), [A]);
    assert_eq!(harness.stored(), sorted(&[A, B, C, C1]));
    assert_eq!(harness.log("article count differs"), [] as [Json; 0]);
}

/// They can tell why there is no graph.
#[tokio::test]
async fn the_unread_values_of_a_page_without_a_graph_are_logged() {
    let site = Site::default()
        .listing(1, 1, &[A])
        .series(A, None, &[A1, A2])
        .page(A1, cigar_with(A1, "ohne", &[("Länge", "long")]))
        .cigars(&[A2]);
    let harness = Harness::new();

    harness.run((5, 10), site).await.unwrap();

    assert_eq!(
        harness.logged("unread values"),
        json!({
            "field": "attributes.length",
            "count": 1,
            "distinct": 1,
            "values": {"long": 1},
        })
    );
}

#[tokio::test]
async fn what_cannot_be_read_is_logged_and_cut_short() {
    let long = "x".repeat(300);
    let attributes = [("Länge", long.as_str()), (long.as_str(), "1")];
    let site = Site::default()
        .listing(1, 1, &[A])
        .series(A, None, &[A1, A2])
        .page(A1, cigar_with(A1, "One", &attributes))
        .page(A2, cigar_with(A2, "Two", &attributes));
    let harness = Harness::new();

    harness.run((5, 10), site).await.unwrap();

    let short = format!("{}…", "x".repeat(100));
    assert_eq!(
        harness.logged("unread values"),
        json!({
            "field": "attributes.length",
            "count": 2,
            "distinct": 1,
            "values": {short.clone(): 2},
        })
    );
    assert_eq!(
        harness.logged("unread attributes"),
        json!({"distinct": 1, "names": {short: 2}})
    );
}

#[tokio::test]
async fn the_second_run_writes_the_same_graphs_with_its_time() {
    let harness = Harness::new();

    harness.run((5, 2), two_pages()).await.unwrap();
    let first = harness.graphs().len();
    harness
        .run_at(START + 60, (5, 2), two_pages())
        .await
        .unwrap();

    let graphs = harness.graphs();
    let (before, after) = graphs.split_at(first);
    let without_time = |graphs: &[Graph]| {
        let mut graphs = graphs.to_vec();
        for node in graphs.iter_mut().flat_map(|graph| &mut graph.nodes) {
            node.properties.remove("createdAt");
        }
        graphs
    };
    assert_eq!(without_time(before), without_time(after));
    assert_ne!(before, after);
}

/// The first page of the listing, a series with its brand and one of its cigars as the site serves
/// them. The other pages are short ones.
#[tokio::test]
async fn the_saved_pages_give_their_graphs() {
    let stamp = Stamp {
        created_at: START.cast_signed(),
    };
    let series = parse_series(GRAND_CRU.as_bytes()).unwrap();
    let cigar = parse_cigar(NO_2.as_bytes()).unwrap();
    let path = |url: &str| url.strip_prefix(SITE).unwrap().to_owned();
    let mut site = Site::default().page(&page_of_listing(1), LISTING);
    for page in 2..=49 {
        site = site.listing(page, 49, &[&format!("/zigarren/kuba/single-10009_{page}")]);
    }
    for link in extractor_cigarworld::parse_listing(LISTING.as_bytes())
        .unwrap()
        .series
    {
        site = site.serve(&path(&link.url), Served::Status(404));
    }
    for entry in &series.cigars {
        site = site.serve(&path(&entry.url), Served::Status(404));
    }
    let site = site
        .page(&path(&series.url), GRAND_CRU)
        .page("/davidoff", DAVIDOFF)
        .page(&path(&cigar.url), NO_2);
    let harness = Harness::new();

    let error = harness.run((5, 10), site).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { .. }), "{error}");
    assert_eq!(harness.requested("listing").len(), 49);
    assert_eq!(harness.requested("series").len(), 29);
    assert_eq!(harness.requested("brand"), ["/davidoff"]);
    assert_eq!(harness.requested("cigar").len(), series.cigars.len());
    let davidoff = parse_brand(DAVIDOFF.as_bytes()).unwrap();
    let expected = [
        brand_graph(&davidoff, &stamp),
        series_graph(&series, &stamp),
        cigar_graph(&cigar, &stamp),
    ]
    .map(|conversion| conversion.unwrap().graph);
    assert_eq!(harness.graphs(), expected);
}
