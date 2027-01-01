//! A run of the extractor: the requests, the storage and the log, with a stubbed transport that
//! serves responses made from the fixtures, and an in-memory database.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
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
use extractor_humidordb::{RunError, run};
use serde_json::{Value as Json, json};

const API: &str = "https://humidordb.com/api/";
const BRAND: &[u8] = include_bytes!("fixtures/brand-tatuaje.json");
const SIZES: &[u8] = include_bytes!("fixtures/sizes-added-4935.json");
const CIGAR: &[u8] = include_bytes!("fixtures/cigar-4935.json");
const START: u64 = 1_798_700_000;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// Path of a request after `/api/`.
    Get(String),
    /// Number of the graphs of a call.
    Write(usize),
}

fn get(path: &str) -> Event {
    Event::Get(path.to_owned())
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

/// The status and the body of the response to the request of a path.
type Server = Box<dyn Fn(&str) -> (u16, String) + Send + Sync>;

struct StubTransport {
    server: Server,
    world: Arc<World>,
}

#[async_trait]
impl Transport for StubTransport {
    async fn send(&self, request: TransportRequest) -> Result<Response, TransportError> {
        assert_eq!(request.method, Method::GET);
        let path = request.url.strip_prefix(API).unwrap().to_owned();
        self.world.record(Event::Get(path.clone()));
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

        let (status, body) = (self.server)(&path);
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
            database: adapter_repo_graph::Client::open(":memory:", "run-1", "e19b57c").unwrap(),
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
        let timer = Arc::new(StubTimer(UNIX_EPOCH + Duration::from_secs(now)));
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
                name: "humidordb".to_owned(),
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

    /// The paths of the requests.
    fn requests(&self) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Get(path) => Some(path),
                Event::Write(_) => None,
            })
            .collect()
    }

    fn writes(&self) -> Vec<usize> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Write(graphs) => Some(graphs),
                Event::Get(_) => None,
            })
            .collect()
    }

    /// The path of the `Fact` url of every stored graph, in the order of the calls.
    fn stored(&self) -> Vec<String> {
        let graphs = self.repository.graphs.lock().unwrap();
        graphs.iter().map(fact_path).collect()
    }

    fn log_text(&self) -> String {
        String::from_utf8(self.log.0.lock().unwrap().clone()).unwrap()
    }

    /// Level, message and attributes of every line.
    fn lines(&self) -> Vec<(String, String, Json)> {
        self.log_text()
            .lines()
            .map(|line| {
                let line: Json = serde_json::from_str(line).unwrap();
                let text = |name: &str| line[name].as_str().unwrap().to_owned();
                (text("level"), text("msg"), line["attrs"].clone())
            })
            .collect()
    }

    /// The attributes of the lines with the message. What is lost is visible at every level.
    fn logged(&self, msg: &str) -> Vec<Json> {
        const ERRORS: [&str; 3] = ["request failed", "malformed records", "extraction failed"];
        let level = if ERRORS.contains(&msg) {
            "ERROR"
        } else {
            "INFO"
        };
        self.lines()
            .into_iter()
            .filter(|(_, message, _)| message == msg)
            .map(|(actual, _, attrs)| {
                assert_eq!(actual, level, "{msg}: {attrs}");
                attrs
            })
            .collect()
    }

    /// The attributes of the only line with the message.
    fn line(&self, msg: &str) -> Json {
        let mut lines = self.logged(msg);
        assert_eq!(lines.len(), 1, "{msg}: {}", self.log_text());
        lines.remove(0)
    }

    /// The urls of the failed requests.
    fn failed(&self) -> Vec<String> {
        self.logged("request failed")
            .iter()
            .map(|line| {
                line["url"]
                    .as_str()
                    .unwrap()
                    .strip_prefix(API)
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }
}

fn fact_path(graph: &Graph) -> String {
    let Value::String(url) = &graph.nodes[0].properties["url"] else {
        panic!("not a text");
    };
    url.strip_prefix(API).unwrap().to_owned()
}

/// A brand and its lines. A line has the ids of its sizes, the first one is the id of the line.
type Catalogue = Vec<(&'static str, Vec<Vec<String>>)>;

fn added(numbers: impl IntoIterator<Item = u64>) -> Vec<String> {
    numbers.into_iter().map(|n| format!("added-{n}")).collect()
}

/// One line for every number, each with this one size.
fn singles(numbers: impl IntoIterator<Item = u64>) -> Vec<Vec<String>> {
    numbers.into_iter().map(|n| added([n])).collect()
}

/// The path of a single cigar.
fn cigar(number: u64) -> String {
    format!("user-submitted-cigars/{number}")
}

fn cigars(numbers: impl IntoIterator<Item = u64>) -> Vec<String> {
    numbers.into_iter().map(cigar).collect()
}

fn sizes(number: u64) -> String {
    format!("cigars/added-{number}/sizes")
}

fn json_of(bytes: &[u8]) -> Json {
    serde_json::from_slice(bytes).unwrap()
}

fn brands_body(catalogue: &Catalogue) -> String {
    let brands: Vec<Json> = catalogue
        .iter()
        .map(|(slug, lines)| json!({"slug": slug, "name": slug, "count": lines.len()}))
        .collect();
    json!({ "brands": brands }).to_string()
}

fn brand_body(slug: &str, lines: &[Vec<String>]) -> String {
    let mut fixture = json_of(BRAND);
    let line = fixture["brand"]["families"][0].clone();
    let families: Vec<Json> = lines
        .iter()
        .map(|sizes| {
            let mut line = line.clone();
            line["id"] = json!(sizes[0]);
            line["sizeCount"] = json!(sizes.len());
            line
        })
        .collect();
    fixture["brand"]["slug"] = json!(slug);
    fixture["brand"]["families"] = json!(families);
    fixture.to_string()
}

fn sizes_body(ids: &[String]) -> String {
    let mut fixture = json_of(SIZES);
    let size = fixture["sizes"][0].clone();
    let sizes: Vec<Json> = ids
        .iter()
        .map(|id| {
            let mut size = size.clone();
            size["id"] = json!(id);
            size
        })
        .collect();
    fixture["sizes"] = json!(sizes);
    fixture.to_string()
}

fn cigar_json(number: u64) -> Json {
    let mut fixture = json_of(CIGAR);
    fixture["cigar"]["id"] = json!(number);
    fixture
}

fn ok(body: String) -> (u16, String) {
    (200, body)
}

/// The server of the brands and their lines. Every cigar exists.
fn serve(catalogue: Catalogue) -> Server {
    Box::new(move |path| {
        if path == "brands" {
            return ok(brands_body(&catalogue));
        }
        if let Some(slug) = path.strip_prefix("brands/") {
            let (_, lines) = catalogue.iter().find(|(name, _)| *name == slug).unwrap();
            return ok(brand_body(slug, lines));
        }
        if let Some(rest) = path.strip_prefix("cigars/") {
            let id = rest.strip_suffix("/sizes").unwrap();
            let line = catalogue
                .iter()
                .flat_map(|(_, lines)| lines)
                .find(|line| line[0] == id)
                .unwrap();
            return ok(sizes_body(line));
        }
        let number = path.rsplit('/').next().unwrap().parse().unwrap();
        ok(cigar_json(number).to_string())
    })
}

/// As [`serve`], with other responses for some paths.
fn serve_but(
    catalogue: Catalogue,
    other: impl Fn(&str) -> Option<(u16, String)> + Send + Sync + 'static,
) -> Server {
    let server = serve(catalogue);
    Box::new(move |path| other(path).unwrap_or_else(|| server(path)))
}

/// Two brands: one with a line of three sizes and one of one size, one with a single line.
fn small() -> Catalogue {
    vec![
        ("tatuaje", vec![added([10, 11, 12]), added([20])]),
        ("padron", singles([30])),
    ]
}

#[tokio::test]
async fn requests_the_brands_one_after_another_and_stores_each_batch() {
    let harness = Harness::new();
    let catalogue = vec![
        (
            "tatuaje",
            vec![added([10, 11, 12]), added([20]), added([40, 41])],
        ),
        ("padron", singles([30])),
        ("cohiba", vec![added([50, 51])]),
    ];

    harness.run(2, serve(catalogue)).await.unwrap();

    assert_eq!(
        harness.events(),
        [
            get("brands"),
            get("brands/tatuaje"),
            get(&sizes(10)),
            get(&sizes(40)),
            get(&cigar(10)),
            get(&cigar(11)),
            Event::Write(2),
            get(&cigar(12)),
            get(&cigar(20)),
            Event::Write(2),
            get(&cigar(40)),
            get(&cigar(41)),
            Event::Write(2),
            get("brands/padron"),
            get(&cigar(30)),
            Event::Write(1),
            get("brands/cohiba"),
            get(&sizes(50)),
            get(&cigar(50)),
            get(&cigar(51)),
            Event::Write(2),
        ]
    );
    assert_eq!(
        harness.stored(),
        cigars([10, 11, 12, 20, 40, 41, 30, 50, 51])
    );
}

#[tokio::test]
async fn runs_no_more_than_cc_limit_requests_at_a_time() {
    for cc_limit in [1, 4, 7] {
        let harness = Harness::new();
        let lines = (1..=20).map(|line| added([line * 10, line * 10 + 1]));
        let catalogue = vec![("tatuaje", lines.collect())];

        harness.run(cc_limit, serve(catalogue)).await.unwrap();

        assert_eq!(harness.world.requests.lock().unwrap().1, cc_limit);
        assert_eq!(harness.stored().len(), 40);
    }
}

/// A size count that is not 1, also an absent or wrong one, is not trusted.
#[tokio::test]
async fn asks_for_the_sizes_unless_a_line_has_one() {
    let harness = Harness::new();
    let server = serve_but(small(), |path| {
        (path == "brands/tatuaje").then(|| {
            ok(json!({"brand": {"families": [
                {"id": "added-20", "sizeCount": 1},
                {"id": "added-10"},
                {"id": "added-40", "sizeCount": 0},
                {"id": "added-50", "sizeCount": "1"},
            ]}})
            .to_string())
        })
    });
    let server: Server = Box::new(move |path| match path {
        "cigars/added-10/sizes" => ok(sizes_body(&added([10]))),
        "cigars/added-40/sizes" => ok(sizes_body(&added([40]))),
        "cigars/added-50/sizes" => ok(sizes_body(&added([50]))),
        _ => server(path),
    });

    harness.run(20, server).await.unwrap();

    assert_eq!(harness.requests()[2..5], [sizes(10), sizes(40), sizes(50)]);
    assert!(!harness.requests().contains(&sizes(20)));
    assert_eq!(harness.stored(), cigars([20, 10, 40, 50, 30]));
}

#[tokio::test]
async fn takes_the_community_cigars_from_their_endpoint() {
    let harness = Harness::new();
    let ids: Vec<String> = ["community-7", "added-7"].map(str::to_owned).into();
    let server = serve(vec![("tatuaje", vec![ids])]);

    harness.run(2, server).await.unwrap();

    assert_eq!(
        harness.requests()[2..],
        [
            "cigars/community-7/sizes",
            "community-cigars/7",
            "user-submitted-cigars/7"
        ]
    );
    assert_eq!(
        harness.stored(),
        ["community-cigars/7", "user-submitted-cigars/7"]
    );
}

/// The same id in another line or brand is not fetched again, nor are the sizes of a line.
#[tokio::test]
async fn fetches_an_id_once_in_a_run() {
    let harness = Harness::new();
    let catalogue = vec![
        (
            "tatuaje",
            vec![added([10, 11, 11]), added([10, 11]), added([11])],
        ),
        ("padron", vec![added([10, 11]), added([30])]),
    ];

    harness.run(1, serve(catalogue)).await.unwrap();

    assert_eq!(
        harness.requests(),
        [
            "brands".to_owned(),
            "brands/tatuaje".to_owned(),
            sizes(10),
            cigar(10),
            cigar(11),
            "brands/padron".to_owned(),
            cigar(30),
        ]
    );
    let line = harness.line("extraction finished");
    assert_eq!(line["cigars"], 3);
    assert_eq!(line["stored"], 3);
    // 11 in the sizes of the first line, and the ids of the three lines whose sizes are not
    // requested again
    assert_eq!(line["duplicates"], 4);
}

fn failures() -> [(u16, String, &'static str); 4] {
    [
        (500, String::new(), "500"),
        (404, "<html>secret</html>".to_owned(), "status 404"),
        (200, "<html>secret</html>".to_owned(), "malformed"),
        (200, format!("\"{}\"", "secret".repeat(100)), "malformed"),
    ]
}

fn assert_reason(harness: &Harness, reason: &str) {
    let line = harness.line("request failed");
    assert!(line["error"].as_str().unwrap().contains(reason), "{line}");
    assert!(line["error"].as_str().unwrap().len() < 400, "{line}");
    assert!(!harness.log_text().contains(&"secret".repeat(3)));
    assert!(!harness.log_text().contains("<html>"));
}

#[tokio::test]
async fn goes_on_after_a_failed_brand() {
    for (status, body, reason) in failures() {
        let harness = Harness::new();
        let failed = (status, body);
        let server = serve_but(small(), move |path| {
            (path == "brands/tatuaje").then(|| failed.clone())
        });

        let error = harness.run(2, server).await.unwrap_err();

        assert!(matches!(error, RunError::Lost { lost: 1 }), "{error}");
        assert_eq!(harness.stored(), cigars([30]));
        assert_eq!(harness.failed(), ["brands/tatuaje"]);
        assert_reason(&harness, reason);
        assert_eq!(harness.logged("brand done").len(), 1);
        let line = harness.line("extraction failed");
        assert_eq!(line["brands"], 2);
        assert_eq!(line["doneBrands"], 1);
        assert_eq!(line["lost"], 1);
        assert_eq!(line["error"], error.to_string());
    }
}

/// The line has its own cigar, whatever happens to the sizes.
#[tokio::test]
async fn fetches_the_cigar_of_a_line_whose_sizes_are_lost() {
    let empty = json!({"sizes": []}).to_string();
    let lost = failures().into_iter().chain([(200, empty, "no sizes")]);
    for (status, body, reason) in lost {
        let harness = Harness::new();
        let failed = (status, body);
        let server = serve_but(small(), move |path| {
            (path == sizes(10)).then(|| failed.clone())
        });

        let error = harness.run(2, server).await.unwrap_err();

        assert!(matches!(error, RunError::Lost { lost: 1 }), "{error}");
        assert_eq!(harness.stored(), cigars([10, 20, 30]));
        assert_eq!(harness.failed(), [sizes(10)]);
        assert_reason(&harness, reason);
        assert_eq!(harness.logged("brand done")[0]["lost"], 1);
    }
}

#[tokio::test]
async fn fetches_the_cigar_of_a_line_that_its_sizes_do_not_name() {
    let harness = Harness::new();
    let server = serve_but(small(), |path| {
        (path == sizes(10)).then(|| ok(sizes_body(&added([11, 12]))))
    });

    harness.run(20, server).await.unwrap();

    assert_eq!(harness.stored(), cigars([11, 12, 10, 20, 30]));
    assert_eq!(harness.logged("request failed"), [] as [Json; 0]);
}

#[tokio::test]
async fn goes_on_after_a_failed_cigar() {
    let mut wrong_attribute = cigar_json(11);
    wrong_attribute["cigar"]["strength"] = json!(["secret"]);
    let mut others = failures().to_vec();
    others.push((200, cigar_json(12).to_string(), "of the cigar 12"));
    others.push((200, wrong_attribute.to_string(), "`strength`"));
    for (status, body, reason) in others {
        let harness = Harness::new();
        let failed = (status, body);
        let server = serve_but(small(), move |path| {
            (path == cigar(11)).then(|| failed.clone())
        });

        let error = harness.run(20, server).await.unwrap_err();

        assert!(matches!(error, RunError::Lost { lost: 1 }), "{error}");
        assert_eq!(harness.stored(), cigars([10, 12, 20, 30]));
        assert_eq!(harness.failed(), [cigar(11)]);
        assert_reason(&harness, reason);
        let line = harness.line("extraction failed");
        assert_eq!((&line["cigars"], &line["stored"]), (&json!(5), &json!(4)));
    }
}

#[tokio::test]
async fn logs_the_malformed_entries_of_a_response_once_and_counts_them_as_lost() {
    let harness = Harness::new();
    let bad_lines: Vec<Json> = (0..30).map(|_| json!({"id": "x".repeat(500)})).collect();
    let server = serve_but(small(), move |path| match path {
        "brands" => Some(ok(json!({"brands": [
            {"slug": "a/b"},
            {"slug": "tatuaje", "count": 31},
        ]})
        .to_string())),
        "brands/tatuaje" => {
            let mut lines = bad_lines.clone();
            lines.push(json!({"id": "added-10", "sizeCount": 2}));
            Some(ok(json!({"brand": {"families": lines}}).to_string()))
        }
        "cigars/added-10/sizes" => Some(ok(json!({"sizes": [{"id": "added-10"}, 5]}).to_string())),
        _ => None,
    });

    let error = harness.run(2, server).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 32 }), "{error}");
    assert_eq!(harness.stored(), cigars([10]));
    let lines = harness.logged("malformed records");
    let summary: Vec<(&str, u64, usize)> = lines
        .iter()
        .map(|line| {
            (
                line["url"].as_str().unwrap().strip_prefix(API).unwrap(),
                line["count"].as_u64().unwrap(),
                line["errors"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("brands", 1, 1),
            ("brands/tatuaje", 30, 10),
            ("cigars/added-10/sizes", 1, 1)
        ]
    );
    assert!(harness.log_text().lines().all(|line| line.len() < 4_000));
    // the malformed entries are not a difference to the counts
    assert_eq!(harness.logged("brand count differs"), [] as [Json; 0]);
    assert_eq!(harness.logged("size count differs"), [] as [Json; 0]);
    assert_eq!(harness.line("brand done")["lost"], 31);
}

#[tokio::test]
async fn stops_without_the_list_of_brands() {
    for (status, body, reason) in failures() {
        let harness = Harness::new();

        let error = harness
            .run(2, Box::new(move |_| (status, body.clone())))
            .await
            .unwrap_err();

        let RunError::Brands(cause) = &error else {
            panic!("{error}");
        };
        assert!(cause.contains(reason), "{cause}");
        assert_eq!(harness.requests(), ["brands"]);
        assert_eq!(harness.failed(), ["brands"]);
        assert_eq!(harness.line("extraction failed")["brands"], 0);
    }
}

/// Serves the brands `a` and `b` with single cigars. The cigars of the given numbers fail.
fn failing_cigars(first: u64, second: u64, fails: fn(u64) -> bool) -> Server {
    let catalogue = vec![
        ("a", singles(1..=first)),
        ("b", singles(first + 1..=first + second)),
    ];
    serve_but(catalogue, move |path| {
        let number = path.strip_prefix("user-submitted-cigars/")?;
        fails(number.parse().unwrap()).then(|| (500, String::new()))
    })
}

/// The failures run over the batches.
#[tokio::test]
async fn goes_on_after_19_failures_in_a_row() {
    let harness = Harness::new();
    // 5 to 23, and again after the success of 24
    let server = failing_cigars(50, 2, |n| (5..=23).contains(&n) || (25..=43).contains(&n));

    let error = harness.run(4, server).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 38 }), "{error}");
    assert_eq!(harness.stored().len(), 52 - 38);
}

#[tokio::test]
async fn stops_after_20_failures_in_a_row() {
    // with 30, the batch of the 20th failure has a success, and one more failure after it
    for (cc_limit, lost) in [(1, 20), (3, 20), (30, 21)] {
        let harness = Harness::new();
        let server = failing_cigars(40, 5, |n| (7..=26).contains(&n) || n == 28);

        let error = harness.run(cc_limit, server).await.unwrap_err();

        assert!(matches!(error, RunError::SourceDown), "{error}");
        // the batch of the 20th failure is the last one, and it is stored
        let requested = 26_usize.div_ceil(cc_limit) * cc_limit;
        let requested = requested.min(40);
        assert_eq!(harness.requests().len(), 2 + requested);
        let stored: Vec<String> = cigars(
            (1..=requested as u64).filter(|n| !(7..=26).contains(n) && (lost == 20 || *n != 28)),
        );
        assert_eq!(harness.stored(), stored);
        let line = harness.line("extraction failed");
        assert_eq!(line["lost"], lost);
        assert_eq!(line["stored"], stored.len());
        assert_eq!(line["doneBrands"], 0);
        assert!(line["error"].as_str().unwrap().contains("20 requests"));
    }
}

/// The failures run over the brands: the cigars of `a`, and the requests of `b` and `c`.
#[tokio::test]
async fn counts_the_failures_over_the_brands() {
    for (cigars_of_a, is_down) in [(17, false), (18, true)] {
        let harness = Harness::new();
        let catalogue = vec![
            ("a", singles(1..=cigars_of_a)),
            ("b", vec![]),
            ("c", vec![]),
            ("d", singles([100])),
        ];
        let server = serve_but(catalogue, |path| {
            let fails = !["brands", "brands/a", "brands/d", &cigar(100)].contains(&path);
            fails.then(|| (500, String::new()))
        });

        let error = harness.run(5, server).await.unwrap_err();

        assert_eq!(matches!(error, RunError::SourceDown), is_down, "{error}");
        let last = if is_down {
            "brands/c".to_owned()
        } else {
            cigar(100)
        };
        assert_eq!(harness.requests().last(), Some(&last));
        assert_eq!(harness.line("extraction failed")["lost"], cigars_of_a + 2);
    }
}

/// The request of the brand is a success: the failures of the sizes and of the cigars count on
/// their own, together.
#[tokio::test]
async fn counts_the_failures_over_sizes_and_cigars() {
    let harness = Harness::new();
    let lines = (1..=10).map(|n| added([n, n + 100])).collect();
    let server = serve_but(vec![("a", lines)], |path| {
        let fails = !["brands", "brands/a"].contains(&path);
        fails.then(|| (500, String::new()))
    });

    let error = harness.run(20, server).await.unwrap_err();

    assert!(matches!(error, RunError::SourceDown), "{error}");
    assert_eq!(harness.line("extraction failed")["lost"], 20);
    assert_eq!(harness.requests().last(), Some(&cigar(10)));
    assert_eq!(harness.writes(), [] as [usize; 0]);
}

#[tokio::test]
async fn stops_after_20_failed_brands_or_sizes() {
    let slugs: Vec<String> = (0..30).map(|n| format!("brand-{n}")).collect();
    let harness = Harness::new();
    let listed: Vec<Json> = slugs.iter().map(|slug| json!({"slug": slug})).collect();
    let server: Server = Box::new(move |path| match path {
        "brands" => ok(json!({ "brands": listed }).to_string()),
        _ => (500, String::new()),
    });

    let error = harness.run(5, server).await.unwrap_err();

    assert!(matches!(error, RunError::SourceDown), "{error}");
    assert_eq!(harness.requests().len(), 1 + 20);

    let harness = Harness::new();
    let lines = (1..=50).map(|n| added([n, n + 100])).collect();
    let server = serve_but(vec![("a", lines)], |path| {
        path.ends_with("/sizes").then(|| (500, String::new()))
    });

    let error = harness.run(6, server).await.unwrap_err();

    assert!(matches!(error, RunError::SourceDown), "{error}");
    // 4 batches of sizes, no cigar
    assert_eq!(harness.requests().len(), 2 + 24);
}

/// The first pages of a firewall, or of a site that is being repaired.
#[tokio::test]
async fn stops_if_the_source_blocks_the_requests() {
    for (status, body) in [
        (403, "<html>blocked</html>"),
        (200, "<html>blocked</html>"),
        (200, "\"blocked\""),
    ] {
        let harness = Harness::new();
        let server = serve_but(vec![("a", singles(1..=100))], move |path| {
            let number: u64 = path.strip_prefix("user-submitted-cigars/")?.parse().ok()?;
            (number > 10).then(|| (status, body.to_owned()))
        });

        let error = harness.run(10, server).await.unwrap_err();

        assert!(matches!(error, RunError::SourceDown), "{body}: {error}");
        assert_eq!(harness.requests().len(), 2 + 30);
        assert_eq!(harness.stored(), cigars(1..=10));
    }
}

/// A healthy source can lack many cigars one after another, e.g. of a brand that is deleted. The
/// run would stop at them every time, and never reach the brands behind them.
#[tokio::test]
async fn goes_on_after_any_number_of_answers_without_a_cigar() {
    let mut malformed = cigar_json(0);
    malformed["cigar"]["strength"] = json!([]);
    for (status, body, reason) in [
        (400, String::new(), "status 400"),
        (404, String::new(), "status 404"),
        (410, String::new(), "status 410"),
        (200, malformed.to_string(), "`strength`"),
        (200, json!({"error": "deleted"}).to_string(), "`cigar`"),
        (200, cigar_json(1000).to_string(), "of the cigar 1000"),
    ] {
        let harness = Harness::new();
        let catalogue = vec![("a", singles(1..=45)), ("b", singles([100]))];
        let server = serve_but(catalogue, move |path| {
            let number: u64 = path.strip_prefix("user-submitted-cigars/")?.parse().ok()?;
            (3..=42).contains(&number).then(|| (status, body.clone()))
        });

        let error = harness.run(4, server).await.unwrap_err();

        assert!(matches!(error, RunError::Lost { lost: 40 }), "{error}");
        assert_eq!(harness.stored(), cigars([1, 2, 43, 44, 45, 100]));
        let lines = harness.logged("request failed");
        assert_eq!(lines.len(), 40);
        assert!(lines[0]["error"].as_str().unwrap().contains(reason));
    }
}

#[tokio::test]
async fn counts_the_failures_in_a_row_from_the_last_answer() {
    let harness = Harness::new();
    let server = serve_but(vec![("a", singles(1..=40))], |path| {
        let number: u64 = path.strip_prefix("user-submitted-cigars/")?.parse().ok()?;
        let status = if number == 20 { 404 } else { 500 };
        (number < 40).then(|| (status, String::new()))
    });

    let error = harness.run(4, server).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 39 }), "{error}");
    assert_eq!(harness.stored(), cigars([40]));
}

#[tokio::test]
async fn stops_after_a_write_error() {
    let full_disk = || WriteError::Storage {
        operation: "write the nodes",
        reason: "the disk is full".to_owned(),
    };
    let harness = Harness::failing_database(Some((1, full_disk)));
    let catalogue = vec![("a", singles(1..=6)), ("b", singles(7..=8))];

    let error = harness.run(2, serve(catalogue)).await.unwrap_err();

    assert!(matches!(error, RunError::Write(_)), "{error}");
    assert_eq!(harness.requests().len(), 2 + 4);
    assert_eq!(harness.writes(), [2, 2]);
    let line = harness.line("extraction failed");
    assert!(line["error"].as_str().unwrap().contains("the disk is full"));
    assert_eq!(line["stored"], 2);
}

#[tokio::test]
async fn stops_and_reports_a_panic_of_the_database() {
    let harness = Harness::failing_database(Some((0, || panic!("a broken index"))));

    let error = harness.run(2, serve(small())).await.unwrap_err();

    assert!(matches!(error, RunError::WriteTask(_)), "{error}");
    let line = harness.line("extraction failed");
    assert!(line["error"].as_str().unwrap().contains("a broken index"));
}

#[tokio::test]
async fn does_not_store_hidden_cigars_and_cigars_without_attributes() {
    let harness = Harness::new();
    let server = serve_but(small(), |path| {
        let mut response = cigar_json(match path {
            "user-submitted-cigars/10" => 10,
            "user-submitted-cigars/11" => 11,
            _ => return None,
        });
        if path.ends_with("10") {
            response["cigar"]["hidden"] = json!(true);
        } else {
            response = json!({"cigar": {"id": 11, "lengthInches": "long", "userId": "someone"}});
        }
        Some(ok(response.to_string()))
    });

    harness.run(20, server).await.unwrap();

    assert_eq!(harness.stored(), cigars([12, 20, 30]));
    let line = harness.line("extraction finished");
    assert_eq!(line["hidden"], 1);
    assert_eq!(line["withoutAttributes"], 1);
    assert_eq!(line["cigars"], 5);
    assert_eq!(line["stored"], 3);
    assert_eq!(line["lost"], 0);
    assert_eq!(harness.line("unread values")["field"], "lengthInches");
    assert!(!harness.log_text().contains("someone"));
    assert!(!harness.log_text().contains("member-id"));
}

/// A batch without any graph is not written.
#[tokio::test]
async fn fails_if_nothing_is_stored() {
    let hidden = serve_but(small(), |path| {
        let number = path.strip_prefix("user-submitted-cigars/")?;
        let mut response = cigar_json(number.parse().unwrap());
        response["cigar"]["hidden"] = json!(true);
        Some(ok(response.to_string()))
    });
    let malformed = serve_but(small(), |path| {
        path.starts_with("user-submitted-cigars/")
            .then(|| ok(json!({"data": {}}).to_string()))
    });
    let no_brands: Server = Box::new(|_| ok(json!({"brands": []}).to_string()));
    let no_lines = serve(vec![("a", vec![])]);

    for server in [hidden, malformed, no_brands, no_lines] {
        let harness = Harness::new();

        let error = harness.run(2, server).await.unwrap_err();

        assert!(matches!(error, RunError::NothingStored), "{error}");
        assert_eq!(harness.writes(), [] as [usize; 0]);
        assert_eq!(harness.line("extraction failed")["stored"], 0);
    }
}

#[tokio::test]
async fn goes_on_after_a_brand_without_lines() {
    let harness = Harness::new();

    harness
        .run(2, serve(vec![("a", vec![]), ("b", singles([1]))]))
        .await
        .unwrap();

    assert_eq!(
        harness.requests(),
        ["brands", "brands/a", "brands/b", &cigar(1)]
    );
    assert_eq!(harness.logged("brand done")[0]["lines"], 0);
}

#[tokio::test]
async fn logs_a_brand_whose_count_differs_from_its_lines() {
    let harness = Harness::new();
    let server = serve_but(small(), |path| {
        (path == "brands").then(|| {
            ok(json!({"brands": [
                {"slug": "tatuaje", "count": 5},
                {"slug": "padron", "count": "many"},
            ]})
            .to_string())
        })
    });

    harness.run(2, server).await.unwrap();

    assert_eq!(
        harness.logged("brand count differs"),
        [json!({"brand": "tatuaje", "count": 5, "lines": 2})]
    );
}

/// The site lists the brand with lines, hence they are lost.
#[tokio::test]
async fn loses_a_brand_without_the_lines_of_its_count() {
    let harness = Harness::new();
    let server = serve_but(small(), |path| {
        (path == "brands/tatuaje").then(|| ok(json!({"brand": {"families": []}}).to_string()))
    });

    let error = harness.run(2, server).await.unwrap_err();

    assert!(matches!(error, RunError::Lost { lost: 1 }), "{error}");
    assert_eq!(harness.stored(), cigars([30]));
    assert_eq!(harness.failed(), ["brands/tatuaje"]);
    assert_reason(&harness, "no lines, `count` is 2");
    assert_eq!(harness.logged("brand count differs"), [] as [Json; 0]);
}

#[tokio::test]
async fn logs_a_line_whose_size_count_differs_from_its_sizes() {
    for listed in [10..12, 10..14] {
        let harness = Harness::new();
        let body = sizes_body(&added(listed.clone()));
        let server = serve_but(small(), move |path| {
            (path == sizes(10)).then(|| ok(body.clone()))
        });

        harness.run(2, server).await.unwrap();

        let url = format!("{API}{}", sizes(10));
        assert_eq!(
            harness.logged("size count differs"),
            [json!({"url": url, "sizeCount": 3, "sizes": listed.count()})]
        );
    }
}

#[tokio::test]
async fn logs_a_run_line_by_line() {
    let harness = Harness::new();
    let server = serve_but(small(), |path| {
        (path == cigar(11)).then(|| (404, String::new()))
    });

    harness.run(2, server).await.unwrap_err();

    let line = |level: &str, msg: &str, attrs: Json| (level.to_owned(), msg.to_owned(), attrs);
    let url = format!("{API}{}", cigar(11));
    assert_eq!(
        harness.lines(),
        [
            line("INFO", "extraction started", json!({"ccLimit": 2})),
            line("INFO", "brands listed", json!({"brands": 2})),
            line(
                "ERROR",
                "request failed",
                json!({"url": url, "error": "status 404 Not Found"})
            ),
            line(
                "INFO",
                "brand done",
                json!({"brand": "tatuaje", "position": 1, "brands": 2, "lines": 2, "cigars": 4,
                    "stored": 3, "lost": 1})
            ),
            line(
                "INFO",
                "brand done",
                json!({"brand": "padron", "position": 2, "brands": 2, "lines": 1, "cigars": 1,
                    "stored": 1, "lost": 0})
            ),
            line(
                "ERROR",
                "extraction failed",
                json!({"brands": 2, "doneBrands": 2, "lines": 3, "cigars": 5, "stored": 4,
                    "lost": 1, "hidden": 0, "withoutAttributes": 0, "duplicates": 0,
                    "error": "1 item(s) could not be extracted, the other ones are stored"})
            ),
        ]
    );
}

#[tokio::test]
async fn reports_the_unread_attributes_and_values_at_the_end() {
    let harness = Harness::new();
    let lines = singles(1..=150);
    let server = serve_but(vec![("a", lines)], |path| {
        let number: u64 = path
            .strip_prefix("user-submitted-cigars/")?
            .parse()
            .unwrap();
        let mut response = cigar_json(number);
        let mut attributes: BTreeMap<String, Json> = BTreeMap::new();
        attributes.insert("binder".to_owned(), json!("secret"));
        attributes.insert("b".repeat(300), json!("secret"));
        // one value that all have, and one that differs in every cigar
        attributes.insert(
            "ringGauge".to_owned(),
            json!(if number % 2 == 0 {
                "thick".to_owned()
            } else {
                "x".repeat(300) + &number.to_string()
            }),
        );
        attributes.insert(
            "lengthInches".to_owned(),
            // the most frequent one is the last one in the order of the texts
            json!(if number > 120 {
                "very long".to_owned()
            } else {
                "long ".to_owned() + &number.to_string()
            }),
        );
        for (name, value) in attributes {
            response["cigar"][name.as_str()] = value;
        }
        Some(ok(response.to_string()))
    });

    harness.run(20, server).await.unwrap();

    let values = harness.logged("unread values");
    assert_eq!(values.len(), 2);
    assert_eq!(values[0]["field"], "lengthInches");
    assert_eq!(values[0]["distinct"], 121);
    assert_eq!(values[0]["values"].as_object().unwrap().len(), 100);
    assert_eq!(values[0]["values"]["very long"], 30);
    assert_eq!(values[1]["field"], "ringGauge");
    assert_eq!(values[1]["count"], 150);
    // the ones that differ are the same once they are cut
    assert_eq!(values[1]["distinct"], 2);
    assert_eq!(values[1]["values"]["thick"], 75);
    let attributes = harness.line("unread attributes");
    assert_eq!(attributes["distinct"], 2);
    assert_eq!(attributes["names"]["cigar.binder"], 150);
    assert!(harness.log_text().lines().all(|line| line.len() < 30_000));
    assert!(!harness.log_text().contains("secret"));
}

#[tokio::test]
async fn reports_the_unread_attributes_of_every_response() {
    let harness = Harness::new();
    let server = serve(small());
    let server: Server = Box::new(move |path| {
        let (status, body) = server(path);
        let mut response = json_of(body.as_bytes());
        let level = path.split('/').next().unwrap();
        response[format!("new {level}")] = json!("secret");
        (status, response.to_string())
    });

    harness.run(2, server).await.unwrap();

    // the list and the two brands, the sizes of one line, and the cigars
    assert_eq!(
        harness.line("unread attributes")["names"],
        json!({"new brands": 3, "new cigars": 1, "new user-submitted-cigars": 5})
    );
    assert!(!harness.log_text().contains("secret"));
}

/// The database cannot be read yet: the second run writes the same graphs, and the database takes
/// them.
#[tokio::test]
async fn writes_the_same_graphs_in_a_second_run() {
    let harness = Harness::new();
    let catalogue = small;

    harness.run(2, serve(catalogue())).await.unwrap();
    let first = std::mem::take(&mut *harness.repository.graphs.lock().unwrap());
    harness
        .run_at(START + 60, 2, serve(catalogue()))
        .await
        .unwrap();
    let mut second = std::mem::take(&mut *harness.repository.graphs.lock().unwrap());

    assert_eq!(first.len(), 5);
    for graph in &mut second {
        let created_at = graph.nodes[0].properties.get_mut("createdAt").unwrap();
        assert_eq!(*created_at, Value::Int(1_798_700_060));
        *created_at = Value::Int(1_798_700_000);
    }
    assert_eq!(first, second);
}
