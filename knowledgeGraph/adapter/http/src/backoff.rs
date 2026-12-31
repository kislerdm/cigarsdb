//! Which responses are retried, and after which delay.

use std::time::{Duration, SystemTime};

use http::{HeaderMap, StatusCode, header};

use crate::{BackoffDelayAlgorithm, Config, Error};

/// The longest `Retry-After` that is waited for. A server that asks for more is not called again:
/// the call fails, so that the server can neither stall a run nor get called earlier than it asks.
pub(crate) const RETRY_AFTER_MAX: Duration = Duration::from_secs(120);

/// The [`Config`] after validation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Backoff {
    pub(crate) max_retries: u32,
    initial_ms: u64,
    max_ms: Option<u64>,
    algorithm: BackoffDelayAlgorithm,
}

impl TryFrom<Config> for Backoff {
    type Error = Error;

    fn try_from(config: Config) -> Result<Self, Error> {
        fn unsigned(argument: &'static str, value: i16) -> Result<u16, Error> {
            u16::try_from(value).map_err(|_| Error::Config { argument, value })
        }

        Ok(Self {
            max_retries: unsigned(
                "httpBackoffMaxRetries",
                config.http_backoff_max_retries.into(),
            )?
            .into(),
            initial_ms: unsigned(
                "httpBackoffDelayMsInitial",
                config.http_backoff_delay_ms_initial,
            )?
            .into(),
            max_ms: config
                .http_backoff_delay_ms_max
                .map(|max| unsigned("httpBackoffDelayMsMax", max))
                .transpose()?
                .map(u64::from),
            algorithm: config.http_backoff_delay_algorithm,
        })
    }
}

impl Backoff {
    /// The configured delay before the retry number `retry`, starting at 1.
    pub(crate) fn delay(self, retry: u32) -> Duration {
        let factor = match self.algorithm {
            BackoffDelayAlgorithm::Constant => 1,
            BackoffDelayAlgorithm::Linear => u64::from(retry),
            BackoffDelayAlgorithm::Exp => 1_u64.checked_shl(retry - 1).unwrap_or(u64::MAX),
        };
        let delay = self.initial_ms.saturating_mul(factor);
        Duration::from_millis(self.max_ms.map_or(delay, |max| delay.min(max)))
    }
}

/// Whether a later attempt can get a different reply.
pub(crate) fn is_retried(status: StatusCode) -> bool {
    match status.as_u16() {
        408 | 429 => true,
        // the server lacks a feature, is set up wrongly, or a network wants a login
        501 | 505 | 506 | 508 | 510 | 511 => false,
        _ => status.is_server_error(),
    }
}

/// The delay that `Retry-After` asks for, given as seconds or as an HTTP date.
///
/// A date that is over gives no delay: the clocks differ, or the header is outdated. Retrying at
/// once would use up the retries within a moment, and possibly earlier than the server asks.
pub(crate) fn retry_after(headers: &HeaderMap, now: SystemTime) -> Option<Duration> {
    let value = headers.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        // only a number that does not fit fails to parse
        return Some(Duration::from_secs(value.parse().unwrap_or(u64::MAX)));
    }
    let date = httpdate::parse_http_date(value).ok()?;
    date.duration_since(now).ok()
}
