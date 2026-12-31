//! The client that retries.

use std::fmt;
use std::sync::Arc;

use http::{HeaderMap, HeaderValue, Method, header};

use crate::backoff::{Backoff, is_retried, retry_after};
use crate::{
    Body, Cause, Config, Error, HttpTransport, RETRY_AFTER_MAX, Response, Timer, TokioTimer,
    Transport, TransportError, TransportRequest,
};

/// Sent as `User-Agent` if a request has none.
const USER_AGENT: HeaderValue = HeaderValue::from_static("http-client");

/// A request to a data source.
#[derive(Debug)]
pub struct Request {
    /// Method of the request.
    pub method: Method,
    /// Absolute url with the scheme `http` or `https`.
    pub url: String,
    /// Headers of the request.
    pub headers: HeaderMap,
    /// Body, empty if there is none.
    pub body: Body,
}

impl Request {
    /// A request without headers and body.
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: HeaderMap::new(),
            body: Body::empty(),
        }
    }
}

/// HTTP client which retries with a back-off.
///
/// Clones are cheap and share the connections, but every call backs off on its own.
#[derive(Clone)]
pub struct Client {
    backoff: Backoff,
    transport: Arc<dyn Transport>,
    timer: Arc<dyn Timer>,
}

impl Client {
    /// A client that sends the requests over the network.
    ///
    /// # Errors
    ///
    /// An argument of `config` is negative, or TLS cannot be initialised.
    pub fn new(config: Config) -> Result<Self, Error> {
        Self::with_transport(
            config,
            Arc::new(HttpTransport::new()?),
            Arc::new(TokioTimer),
        )
    }

    /// A client with the given transport and timer.
    ///
    /// # Errors
    ///
    /// An argument of `config` is negative.
    pub fn with_transport(
        config: Config,
        transport: Arc<dyn Transport>,
        timer: Arc<dyn Timer>,
    ) -> Result<Self, Error> {
        Ok(Self {
            backoff: config.try_into()?,
            transport,
            timer,
        })
    }

    /// Sends the request, the method `Do` of `README.md`.
    ///
    /// Connection errors, timeouts, and the statuses 408, 429 and 5xx that can succeed later are
    /// retried, with any method. A response of another status is returned as it is. The body of
    /// the request is read into memory first, to send the same one with every attempt. A failure
    /// while the body of the response is read is not retried.
    ///
    /// # Errors
    ///
    /// The body of the request cannot be read, the request cannot succeed, the retries are used
    /// up, or `Retry-After` is longer than [`RETRY_AFTER_MAX`].
    pub async fn send(&self, request: Request) -> Result<Response, Error> {
        let Request {
            method,
            url,
            mut headers,
            body,
        } = request;
        headers.entry(header::USER_AGENT).or_insert(USER_AGENT);
        let body = match body.bytes().await {
            Ok(body) => body,
            Err(cause) => return Err(Error::RequestBody { url, cause }),
        };
        let request = TransportRequest {
            method,
            url,
            headers,
            body,
        };

        let mut attempts = 0;
        loop {
            attempts += 1;
            let retries_left = attempts <= self.backoff.max_retries;
            let (cause, asked) = match self.transport.send(request.clone()).await {
                Ok(response) if !is_retried(response.status) => return Ok(response),
                Ok(response) => (
                    Cause::Status(response.status),
                    retry_after(&response.headers, self.timer.now()),
                ),
                Err(cause @ TransportError::Permanent(_)) => {
                    return Err(Error::Request {
                        url: request.url,
                        attempts,
                        cause,
                    });
                }
                Err(cause) => (Cause::Transport(cause), None),
            };

            if !retries_left {
                return Err(Error::RetriesExhausted {
                    url: request.url,
                    attempts,
                    cause,
                });
            }
            if let (&Cause::Status(status), Some(delay)) = (&cause, asked)
                && delay > RETRY_AFTER_MAX
            {
                return Err(Error::RetryAfterTooLong {
                    url: request.url,
                    attempts,
                    status,
                    delay,
                });
            }
            self.timer
                .sleep(asked.unwrap_or_else(|| self.backoff.delay(attempts)))
                .await;
        }
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Client")
            .field("backoff", &self.backoff)
            .finish_non_exhaustive()
    }
}
