//! Errors of the client. The message of every error is complete: it includes the causes.

use std::time::Duration;

use http::StatusCode;

/// A body cannot be read to its end.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("failed to read the body: {0}")]
pub struct BodyError(String);

impl BodyError {
    /// An error with the reason why the body cannot be read.
    pub fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

/// A transport got no response.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// A later attempt can succeed, e.g. the connection failed, or timed out.
    #[error("{0}")]
    Transient(String),
    /// The request cannot succeed, e.g. its url is invalid.
    #[error("{0}")]
    Permanent(String),
}

/// Why the last attempt of a call has to be repeated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Cause {
    /// The server replied with a status that can be different later.
    #[error("status {0}")]
    Status(StatusCode),
    /// No response was received.
    #[error("{0}")]
    Transport(TransportError),
    /// The body of the response ended early, only with [`Client::fetch`](crate::Client::fetch).
    #[error("{0}")]
    Body(BodyError),
}

/// A call of the client failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// An argument of the [`Config`](crate::Config) is invalid.
    #[error("`{argument}` must not be negative, got {value}")]
    Config {
        /// Name of the argument.
        argument: &'static str,
        /// Its value.
        value: i16,
    },
    /// The HTTP transport cannot be set up.
    #[error("failed to set up the http transport: {0}")]
    Setup(String),
    /// The body of the request cannot be read, nothing was sent.
    #[error("request to {url} was not sent: {cause}")]
    RequestBody {
        /// Url of the request.
        url: String,
        /// Why the body cannot be read.
        cause: BodyError,
    },
    /// The request cannot succeed, it is not retried.
    #[error("request to {url} failed after {attempts} attempt(s): {cause}")]
    Request {
        /// Url of the request.
        url: String,
        /// Number of the attempts.
        attempts: u32,
        /// Error of the last attempt.
        cause: TransportError,
    },
    /// The last allowed attempt failed too.
    #[error("request to {url} failed, no retries left after {attempts} attempt(s): {cause}")]
    RetriesExhausted {
        /// Url of the request.
        url: String,
        /// Number of the attempts.
        attempts: u32,
        /// Outcome of the last attempt.
        cause: Cause,
    },
    /// The server asks in `Retry-After` to wait longer than 120 s.
    #[error(
        "request to {url} given up after {attempts} attempt(s): status {status} asks to retry \
         after {delay:?}"
    )]
    RetryAfterTooLong {
        /// Url of the request.
        url: String,
        /// Number of the attempts.
        attempts: u32,
        /// Status of the last response.
        status: StatusCode,
        /// The delay that the server asks for.
        delay: Duration,
    },
}
