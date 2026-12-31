//! The arguments as one source gives them.

use std::num::NonZeroUsize;
use std::path;

use adapter_http::BackoffDelayAlgorithm;
use serde::{Deserialize, Deserializer, de};
use serde_json::{Map, Value};

use crate::{Conflict, Error, Kind, LogLevel, Origin};

/// The arguments that every source can have. The field names, in camelCase, are the names on the
/// command line and in the JSON.
#[derive(Debug, Default, clap::Args, Deserialize)]
#[command(rename_all = "camelCase")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Arguments {
    /// Component: extractor, api or merger, required
    #[arg(long, hide_possible_values = true)]
    pub(crate) kind: Option<Kind>,
    /// Required: the name of the source for an extractor, else the same as the kind
    #[arg(long)]
    pub(crate) name: Option<String>,
    /// Required: version of the app, the SHA of its git commit
    #[arg(long)]
    pub(crate) git_sha: Option<String>,
    /// Max number of retries of an http call
    #[arg(long, allow_negative_numbers = true)]
    pub(crate) http_backoff_max_retries: Option<i8>,
    /// Delay before the first retry of an http call, in ms
    #[arg(long, allow_negative_numbers = true)]
    pub(crate) http_backoff_delay_ms_initial: Option<i16>,
    /// Max delay between the retries of an http call, in ms
    #[arg(long, allow_negative_numbers = true)]
    pub(crate) http_backoff_delay_ms_max: Option<i16>,
    /// How the delay grows with every retry: constant, linear or exp
    #[arg(long)]
    #[serde(default, deserialize_with = "algorithm")]
    pub(crate) http_backoff_delay_algorithm: Option<BackoffDelayAlgorithm>,
    /// Max number of concurrent requests of an extractor [default: 20]
    #[arg(long, allow_negative_numbers = true)]
    pub(crate) cc_limit: Option<NonZeroUsize>,
    /// Where the .rl file is stored [default: <name>.rl]
    #[arg(long)]
    pub(crate) db_path: Option<String>,
    /// ID of the execution [default: a new uuidV7]
    #[arg(long = "runID")]
    #[serde(rename = "runID")]
    pub(crate) run_id: Option<String>,
    /// Which messages to log: INFO, DEBUG or ERROR [default: INFO]
    #[arg(long, hide_possible_values = true)]
    pub(crate) log_level: Option<LogLevel>,
    /// Log file, besides stdout and stderr
    #[arg(long)]
    pub(crate) log_path: Option<String>,
}

fn algorithm<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BackoffDelayAlgorithm>, D::Error> {
    String::deserialize(deserializer)?
        .parse()
        .map(Some)
        .map_err(de::Error::custom)
}

impl Arguments {
    /// Reads the arguments of a JSON object.
    pub(crate) fn from_json(json: &str, origin: &Origin) -> Result<Self, Error> {
        let not_read = |cause| Error::Json {
            origin: origin.clone(),
            cause,
        };
        let Value::Object(object) = serde_json::from_str(json).map_err(not_read)? else {
            return Err(not_read(de::Error::custom("must be a JSON object")));
        };
        // one key at a time, for the error to name the argument: serde does not for a wrong value
        for (key, value) in object {
            let invalid = |reason| Error::Argument {
                origin: origin.clone(),
                argument: key.clone(),
                reason,
            };
            let single = !value.is_null() && !value.is_object();
            Self::deserialize(Value::Object(Map::from_iter([(key.clone(), value)])))
                .map_err(|error| invalid(error.to_string()))?;
            // serde reads `null` as an argument that is not set, and `{"INFO": null}` as `INFO`
            if !single {
                return Err(invalid("must not be null, or an object".to_owned()));
            }
        }
        // reads the text again: the object above keeps only the last one of the repeated keys
        let arguments: Self = serde_json::from_str(json).map_err(not_read)?;
        arguments.check(origin)?;
        Ok(arguments)
    }

    /// Rejects the values that have the right type, but are out of range.
    pub(crate) fn check(&self, origin: &Origin) -> Result<(), Error> {
        let invalid = |argument: &str, reason: &str| Error::Argument {
            origin: origin.clone(),
            argument: argument.to_owned(),
            reason: reason.to_owned(),
        };
        for (argument, value) in [
            (
                "httpBackoffMaxRetries",
                self.http_backoff_max_retries.map(i16::from),
            ),
            (
                "httpBackoffDelayMsInitial",
                self.http_backoff_delay_ms_initial,
            ),
            ("httpBackoffDelayMsMax", self.http_backoff_delay_ms_max),
        ] {
            if value.is_some_and(i16::is_negative) {
                return Err(invalid(argument, "must not be negative"));
            }
        }
        for (argument, value) in [
            ("name", &self.name),
            ("gitSha", &self.git_sha),
            ("dbPath", &self.db_path),
            ("runID", &self.run_id),
            ("logPath", &self.log_path),
        ] {
            if value.as_deref().is_some_and(|text| text.trim().is_empty()) {
                return Err(invalid(argument, "must not be blank"));
            }
        }
        // the default `dbPath` is a file of this name in the current directory
        if (self.name.as_deref()).is_some_and(|name| name.contains(path::is_separator)) {
            return Err(invalid("name", "must not have a path separator"));
        }
        Ok(())
    }

    /// Combines the arguments of the sources. None has precedence: an argument that more than one
    /// source sets is rejected, also if the values are equal.
    pub(crate) fn combine(sources: &[(Origin, Self)]) -> Result<Self, Error> {
        let mut conflicts = Vec::new();
        let c = &mut conflicts;
        let combined = Self {
            kind: only(sources, "kind", |a| &a.kind, c),
            name: only(sources, "name", |a| &a.name, c),
            git_sha: only(sources, "gitSha", |a| &a.git_sha, c),
            http_backoff_max_retries: only(
                sources,
                "httpBackoffMaxRetries",
                |a| &a.http_backoff_max_retries,
                c,
            ),
            http_backoff_delay_ms_initial: only(
                sources,
                "httpBackoffDelayMsInitial",
                |a| &a.http_backoff_delay_ms_initial,
                c,
            ),
            http_backoff_delay_ms_max: only(
                sources,
                "httpBackoffDelayMsMax",
                |a| &a.http_backoff_delay_ms_max,
                c,
            ),
            http_backoff_delay_algorithm: only(
                sources,
                "httpBackoffDelayAlgorithm",
                |a| &a.http_backoff_delay_algorithm,
                c,
            ),
            cc_limit: only(sources, "ccLimit", |a| &a.cc_limit, c),
            db_path: only(sources, "dbPath", |a| &a.db_path, c),
            run_id: only(sources, "runID", |a| &a.run_id, c),
            log_level: only(sources, "logLevel", |a| &a.log_level, c),
            log_path: only(sources, "logPath", |a| &a.log_path, c),
        };
        if conflicts.is_empty() {
            Ok(combined)
        } else {
            Err(Error::Conflicts(conflicts))
        }
    }
}

/// The value of the only source that sets the argument. More than one is added to `conflicts`.
fn only<T: Clone>(
    sources: &[(Origin, Arguments)],
    argument: &'static str,
    value: impl Fn(&Arguments) -> &Option<T>,
    conflicts: &mut Vec<Conflict>,
) -> Option<T> {
    let set: Vec<(&Origin, &T)> = sources
        .iter()
        .filter_map(|(origin, arguments)| Some((origin, value(arguments).as_ref()?)))
        .collect();
    if set.len() > 1 {
        conflicts.push(Conflict {
            argument,
            origins: set.iter().map(|(origin, _)| (*origin).clone()).collect(),
        });
    }
    set.first().map(|(_, value)| (*value).clone())
}
