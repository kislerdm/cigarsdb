//! HTTP client to communicate with the data sources.
//!
//! [`Client::send`] sends a [`Request`] and retries the failures that can succeed later, after a
//! delay that the server asks for in `Retry-After`, or that follows the [`Config`].

mod backoff;
mod body;
mod client;
mod config;
mod error;
mod transport;

pub use backoff::RETRY_AFTER_MAX;
pub use body::Body;
pub use bytes::Bytes;
pub use client::{Client, Request};
pub use config::{BackoffDelayAlgorithm, Config, UnknownAlgorithm};
pub use error::{BodyError, Cause, Error, TransportError};
pub use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
pub use transport::{HttpTransport, Response, Timer, TokioTimer, Transport, TransportRequest};
