//! Stubs of the transport and of the timer: no test uses the network or the clock.

#![allow(dead_code)] // every test binary uses its own subset

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adapter_http::{
    Body, Client, Config, HeaderMap, HeaderValue, Method, Response, StatusCode, Timer, Transport,
    TransportError, TransportRequest, header,
};
use async_trait::async_trait;

pub const URL: &str = "https://source.test/products";

/// `Sun, 06 Nov 1994 08:49:37 GMT`, the date of the examples of RFC 9110.
pub fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(784_111_777)
}

type Reply = Result<Response, TransportError>;
type Script = Box<dyn Fn(&TransportRequest, usize) -> Reply + Send + Sync>;

/// Replies as the script says, given the request and the number of earlier calls.
pub struct Stub {
    script: Script,
    pub requests: Mutex<Vec<TransportRequest>>,
}

impl Stub {
    pub fn new(
        script: impl Fn(&TransportRequest, usize) -> Reply + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            script: Box::new(script),
            requests: Mutex::default(),
        })
    }

    pub fn calls(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

#[async_trait]
impl Transport for Stub {
    async fn send(&self, request: TransportRequest) -> Reply {
        let earlier = {
            let mut requests = self.requests.lock().unwrap();
            let earlier = requests.iter().filter(|r| r.url == request.url).count();
            requests.push(request.clone());
            earlier
        };
        (self.script)(&request, earlier)
    }
}

/// Records the delays instead of waiting.
#[derive(Default)]
pub struct StubTimer {
    pub sleeps: Mutex<Vec<Duration>>,
}

impl StubTimer {
    pub fn sleeps_ms(&self) -> Vec<u128> {
        let sleeps = self.sleeps.lock().unwrap();
        sleeps.iter().map(Duration::as_millis).collect()
    }
}

#[async_trait]
impl Timer for StubTimer {
    fn now(&self) -> SystemTime {
        now()
    }

    async fn sleep(&self, delay: Duration) {
        self.sleeps.lock().unwrap().push(delay);
    }
}

pub fn client(config: Config, stub: &Arc<Stub>) -> (Client, Arc<StubTimer>) {
    let timer = Arc::new(StubTimer::default());
    let client = Client::with_transport(config, stub.clone(), timer.clone()).unwrap();
    (client, timer)
}

pub fn retries(max: i8) -> Config {
    Config {
        http_backoff_max_retries: max,
        ..Config::default()
    }
}

pub fn response(status: u16) -> Response {
    Response {
        status: StatusCode::from_u16(status).unwrap(),
        headers: HeaderMap::new(),
        body: Body::empty(),
    }
}

pub fn retry_after(status: u16, value: &str) -> Response {
    let mut response = response(status);
    response
        .headers
        .insert(header::RETRY_AFTER, HeaderValue::from_str(value).unwrap());
    response
}

pub fn get(url: &str) -> adapter_http::Request {
    adapter_http::Request::new(Method::GET, url)
}
