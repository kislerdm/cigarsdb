//! The arguments of the extractor: the ones of `adapter_cli`, and its own limits, which are keys of
//! the JSON of `--config`. `adapter_cli` knows no such keys, hence they are taken out of the JSON
//! before it reads it. They replace `ccLimit`, which this extractor does not use.

use std::ffi::OsString;
use std::fmt;
use std::num::NonZeroUsize;

use adapter_cli::Config;
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;

use crate::run::Limits;

const SERIES: (&str, NonZeroUsize) = ("ccSeriesLimit", NonZeroUsize::new(5).unwrap());
const CIGARS: (&str, NonZeroUsize) = ("ccCigarLimit", NonZeroUsize::new(10).unwrap());

/// The arguments give no configuration.
#[derive(Debug, thiserror::Error)]
pub enum ArgumentError {
    /// An argument of `adapter_cli`, also `--help`.
    #[error(transparent)]
    Cli(#[from] adapter_cli::Error),
    /// A limit of this extractor.
    #[error("`config`: invalid argument `{argument}`: {reason}")]
    Limit {
        /// Name of the argument.
        argument: &'static str,
        /// Why it is rejected.
        reason: &'static str,
    },
}

/// Reads the arguments of the command line `args`, which starts with the name of the program: the
/// `Config` of `adapter_cli`, and the limits `ccSeriesLimit`, default 5, and `ccCigarLimit`,
/// default 10, of the JSON of `--config`.
///
/// # Errors
///
/// See [`ArgumentError`]. The errors of `adapter_cli` come first.
pub fn arguments<I, T>(args: I) -> Result<(Config, Limits), ArgumentError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    let mut args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let limits = take_limits(&mut args);
    let config = Config::parse(args)?;
    let limits = Limits {
        series: limit(&limits, SERIES)?,
        cigars: limit(&limits, CIGARS)?,
    };
    Ok((config, limits))
}

/// A limit that `--config` sets, with its value as written.
type Taken = (&'static str, Box<RawValue>);

/// Removes the limits from the JSON of `--config <json>` and `--config=<json>`, and returns them.
/// Everything else stays, also what is wrong: `adapter_cli` reports it.
fn take_limits(args: &mut [OsString]) -> Vec<Taken> {
    let mut taken = Vec::new();
    let mut is_value = false;
    for argument in args.iter_mut().skip(1) {
        let text = argument.to_str().unwrap_or_default();
        let rest = if is_value {
            without_limits(text, &mut taken)
        } else {
            text.strip_prefix("--config=")
                .and_then(|json| without_limits(json, &mut taken))
                .map(|rest| format!("--config={rest}"))
        };
        is_value = !is_value && text == "--config";
        if let Some(rest) = rest {
            *argument = rest.into();
        }
    }
    taken
}

/// The members of a JSON object in their order, also the repeated ones.
struct Members(Vec<(String, Box<RawValue>)>);

impl<'de> Deserialize<'de> for Members {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Object;

        impl<'de> Visitor<'de> for Object {
            type Value = Members;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Members, A::Error> {
                let mut members = Vec::new();
                while let Some(member) = map.next_entry()? {
                    members.push(member);
                }
                Ok(Members(members))
            }
        }

        deserializer.deserialize_map(Object)
    }
}

/// The JSON object without the limits, which are added to `taken`. `None` if it stays as it is: it
/// has none, or it is not a JSON object.
fn without_limits(json: &str, taken: &mut Vec<Taken>) -> Option<String> {
    let Members(members) = serde_json::from_str(json).ok()?;
    let before = taken.len();
    let mut rest = Vec::new();
    for (key, value) in members {
        match [SERIES.0, CIGARS.0].into_iter().find(|name| *name == key) {
            Some(name) => taken.push((name, value)),
            None => rest.push(format!("{}:{}", serde_json::Value::from(key), value.get())),
        }
    }
    (taken.len() > before).then(|| format!("{{{}}}", rest.join(",")))
}

fn limit(
    taken: &[Taken],
    (argument, default): (&'static str, NonZeroUsize),
) -> Result<NonZeroUsize, ArgumentError> {
    let mut values = taken.iter().filter(|(name, _)| *name == argument);
    let Some((_, value)) = values.next() else {
        return Ok(default);
    };
    let invalid = |reason| ArgumentError::Limit { argument, reason };
    if values.next().is_some() {
        return Err(invalid("is set more than once"));
    }
    serde_json::from_str(value.get()).map_err(|_| invalid("must be an integer of at least 1"))
}
