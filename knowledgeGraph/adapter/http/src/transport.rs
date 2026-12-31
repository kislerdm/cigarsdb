//! The lower-level layers that the client relies on, which tests replace with stubs.

use std::error::Error as StdError;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::TryStreamExt;
use http::{HeaderMap, Method, StatusCode};

use crate::{Body, BodyError, Error, TransportError};

/// Time to establish a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Time to receive the head of the response, and then time between two chunks of its body.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Time of one attempt, from connecting to the end of the response body.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(60);

/// A request of one attempt: its body is in memory, so that it can be sent again.
#[derive(Debug, Clone)]
pub struct TransportRequest {
    /// Method of the request.
    pub method: Method,
    /// Absolute url.
    pub url: String,
    /// Headers of the request.
    pub headers: HeaderMap,
    /// Body, empty if there is none.
    pub body: Bytes,
}

/// A response of any status. Its body is a stream, or [`Bytes`] if it was read into memory.
#[derive(Debug)]
pub struct Response<B = Body> {
    /// Status code.
    pub status: StatusCode,
    /// Headers of the response.
    pub headers: HeaderMap,
    /// Body; a stream is received while it is read.
    pub body: B,
}

impl Response {
    /// Reads the whole body into memory.
    pub(crate) async fn into_memory(self) -> Result<Response<Bytes>, BodyError> {
        Ok(Response {
            status: self.status,
            headers: self.headers,
            body: self.body.bytes().await?,
        })
    }
}

/// Sends a request once.
#[async_trait]
pub trait Transport: Send + Sync {
    /// Sends the request and returns the response once its head is received.
    ///
    /// # Errors
    ///
    /// No response was received.
    async fn send(&self, request: TransportRequest) -> Result<Response, TransportError>;
}

/// The clock and the delay between the attempts.
#[async_trait]
pub trait Timer: Send + Sync {
    /// The current time, against which a date of `Retry-After` is compared.
    fn now(&self) -> SystemTime;

    /// Waits for `delay`.
    async fn sleep(&self, delay: Duration);
}

/// The system clock and the timer of `tokio`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokioTimer;

#[async_trait]
impl Timer for TokioTimer {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    async fn sleep(&self, delay: Duration) {
        tokio::time::sleep(delay).await;
    }
}

/// The transport over the network: HTTP/1.1 and HTTP/2 with pooled connections.
///
/// The TCP, pool and redirect settings are the defaults of `reqwest`.
#[derive(Debug, Clone)]
pub struct HttpTransport(reqwest::Client);

impl HttpTransport {
    /// Sets up the connection pool and TLS.
    ///
    /// # Errors
    ///
    /// TLS cannot be initialised.
    pub fn new() -> Result<Self, Error> {
        reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(IDLE_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .build()
            .map(Self)
            .map_err(|error| Error::Setup(with_causes(&error)))
    }
}

#[async_trait]
impl Transport for HttpTransport {
    async fn send(&self, request: TransportRequest) -> Result<Response, TransportError> {
        let response = self
            .0
            .request(request.method, &request.url)
            .headers(request.headers)
            .body(request.body)
            .send()
            .await
            .map_err(|error| {
                let permanent = error.is_builder() || error.is_redirect();
                // the errors of the client name the url themselves
                let reason = with_causes(&error.without_url());
                if permanent {
                    TransportError::Permanent(reason)
                } else {
                    TransportError::Transient(reason)
                }
            })?;

        Ok(Response {
            status: response.status(),
            headers: response.headers().clone(),
            body: Body::stream(
                response
                    .bytes_stream()
                    .map_err(|error| BodyError::new(with_causes(&error.without_url()))),
            ),
        })
    }
}

/// The message of an error followed by the ones of its causes, which `reqwest` leaves out.
fn with_causes(error: &dyn StdError) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        message = format!("{message}: {error}");
        cause = error.source();
    }
    message
}
