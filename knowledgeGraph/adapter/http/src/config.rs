//! Arguments of the client.

use std::str::FromStr;

/// The arguments of the client, as `README.md` defines them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// `httpBackoffMaxRetries`: the max number of retries of a call.
    pub http_backoff_max_retries: i8,
    /// `httpBackoffDelayMsInitial`: the delay before the first retry, in ms.
    pub http_backoff_delay_ms_initial: i16,
    /// `httpBackoffDelayMsMax`: the max delay in ms; the delay is not capped if it is `None`.
    pub http_backoff_delay_ms_max: Option<i16>,
    /// `httpBackoffDelayAlgorithm`: how the delay grows with every retry.
    pub http_backoff_delay_algorithm: BackoffDelayAlgorithm,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            http_backoff_max_retries: 10,
            http_backoff_delay_ms_initial: 100,
            http_backoff_delay_ms_max: None,
            http_backoff_delay_algorithm: BackoffDelayAlgorithm::default(),
        }
    }
}

/// How the delay grows from the initial one with the number of the retry `n`, starting at 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BackoffDelayAlgorithm {
    /// `constant`: always the initial delay.
    Constant,
    /// `linear`: the initial delay times `n`.
    Linear,
    /// `exp`: the initial delay times `2^(n-1)`.
    #[default]
    Exp,
}

/// The text is not the name of a [`BackoffDelayAlgorithm`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`httpBackoffDelayAlgorithm` must be constant, linear or exp, got {0:?}")]
pub struct UnknownAlgorithm(String);

impl FromStr for BackoffDelayAlgorithm {
    type Err = UnknownAlgorithm;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "constant" => Ok(Self::Constant),
            "linear" => Ok(Self::Linear),
            "exp" => Ok(Self::Exp),
            _ => Err(UnknownAlgorithm(name.to_owned())),
        }
    }
}
