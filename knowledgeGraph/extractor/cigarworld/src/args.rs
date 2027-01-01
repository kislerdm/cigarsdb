//! The arguments of the extractor: the ones of `adapter_cli`, and its own limits, which are keys of
//! the JSON of `--config`, or of the file of `--configPath`. `adapter_cli` knows no such keys, hence
//! they are blanked out before it reads the JSON. They replace `ccLimit`, which this extractor does
//! not use.

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::num::NonZeroUsize;

use adapter_cli::{Config, Conflict, Error, Origin};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use tempfile::{NamedTempFile, TempPath};

use crate::run::Limits;

const SERIES: (&str, NonZeroUsize) = ("ccSeriesLimit", NonZeroUsize::new(5).unwrap());
const CIGARS: (&str, NonZeroUsize) = ("ccCigarLimit", NonZeroUsize::new(10).unwrap());

const CONFIG: &str = "--config";
const CONFIG_PATH: &str = "--configPath";

/// Reads the arguments of the command line `args`, which starts with the name of the program: the
/// `Config` of `adapter_cli`, and the limits `ccSeriesLimit`, default 5, and `ccCigarLimit`,
/// default 10, of the JSON of `--config`, or of the file of `--configPath`.
///
/// # Errors
///
/// The ones of `adapter_cli`, also for the limits: a wrong value, or a limit that is set more than
/// once.
pub fn arguments<I, T>(args: I) -> Result<(Config, Limits), Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    let mut args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let mut own = Own::default();
    own.take(&mut args)?;
    let parsed = Config::parse(args).map_err(|error| own.with_paths_of_user(error));
    own.delete_copies()?;

    // in the order of `adapter_cli`: a wrong value comes before the conflicts, which are one error
    let (config, mut conflicts) = match parsed {
        Ok(config) => (Some(config), Vec::new()),
        Err(Error::Conflicts(conflicts)) => (None, conflicts),
        Err(error) => return Err(error),
    };
    let limits = Limits {
        series: limit(&own.limits, SERIES, &mut conflicts)?,
        cigars: limit(&own.limits, CIGARS, &mut conflicts)?,
    };
    match config {
        Some(config) if conflicts.is_empty() => Ok((config, limits)),
        _ => Err(Error::Conflicts(conflicts)),
    }
}

/// A limit that a source sets.
struct Limit {
    origin: Origin,
    argument: &'static str,
    /// The JSON of the value as written.
    value: String,
}

/// What `adapter_cli` reads instead of the file of `--configPath`. Only the user can read it, and it
/// is deleted when it is dropped.
struct FileCopy {
    path: TempPath,
    /// Path of the file as the user gives it.
    original: String,
}

/// What the extractor takes out of the arguments.
#[derive(Default)]
struct Own {
    limits: Vec<Limit>,
    copies: Vec<FileCopy>,
}

impl Own {
    /// Takes the limits out of the JSON of `--config`, and of the file of `--configPath`, which is
    /// replaced with a copy. Everything else stays, also what is wrong: `adapter_cli` reports it.
    fn take(&mut self, args: &mut [OsString]) -> Result<(), Error> {
        let mut pending = None;
        for argument in args.iter_mut().skip(1) {
            let text = argument.to_str().unwrap_or_default();
            // the value follows as the next argument, unless that looks like an option, or after `=`
            let is_option = text.starts_with('-') && text != "-";
            let (option, value, start) = match pending.take().filter(|_| !is_option) {
                Some(option) => (option, text, String::new()),
                None => match text.split_once('=') {
                    Some((option @ (CONFIG | CONFIG_PATH), value)) => {
                        (option, value, format!("{option}="))
                    }
                    // no options follow
                    _ if text == "--" => break,
                    _ => {
                        pending = [CONFIG, CONFIG_PATH].into_iter().find(|name| *name == text);
                        continue;
                    }
                },
            };
            let value = if option == CONFIG {
                self.without_limits(value, &Origin::Config)
            } else {
                self.copy(value)?
            };
            if let Some(value) = value {
                *argument = format!("{start}{value}").into();
            }
        }
        // the order in which `adapter_cli` reads and names the sources
        self.limits
            .sort_by_key(|limit| limit.origin != Origin::Config);
        Ok(())
    }

    /// The path of a copy of the file without the limits. `None` if it can be read as it is, or not
    /// at all.
    fn copy(&mut self, path: &str) -> Result<Option<String>, Error> {
        let Ok(json) = fs::read_to_string(path) else {
            return Ok(None);
        };
        let rest = self.without_limits(&json, &Origin::ConfigPath(path.to_owned()));
        // e.g. a pipe is empty after it is read
        let is_read_again = fs::metadata(path).is_ok_and(|metadata| metadata.is_file());
        let Some(json) = rest.or_else(|| (!is_read_again).then_some(json)) else {
            return Ok(None);
        };
        let copy = temporary(&json).map_err(|cause| copy_error(path, "write", &cause))?;
        let name = copy
            .to_str()
            .ok_or_else(|| copy_error(path, "write", &"its path is not a text"))?
            .to_owned();
        self.copies.push(FileCopy {
            path: copy,
            original: path.to_owned(),
        });
        Ok(Some(name))
    }

    /// The JSON object with spaces in place of the limits, so that an error names the place of
    /// everything else in the JSON as it was given. `None` if it stays as it is: it has no limits,
    /// or it is not a JSON object.
    fn without_limits(&mut self, json: &str, origin: &Origin) -> Option<String> {
        let Members(members) = serde_json::from_str(json).ok()?;
        let before = self.limits.len();
        let mut rest = json.as_bytes().to_vec();
        let mut start = json.find('{')? + 1;
        let mut is_first = true;
        for (key, value) in members {
            let value = value.get();
            // the value is a part of `json`
            let end = value.as_ptr().addr() - json.as_ptr().addr() + value.len();
            // the comma before the key, the key and the value
            let member = rest.get_mut(start..end)?;
            start = end;
            if let Some(argument) = [SERIES.0, CIGARS.0].into_iter().find(|name| *name == key) {
                member
                    .iter_mut()
                    .filter(|byte| **byte != b'\n')
                    .for_each(|byte| *byte = b' ');
                self.limits.push(Limit {
                    origin: origin.clone(),
                    argument,
                    value: value.to_owned(),
                });
            } else {
                // the first one that is left has no comma before it
                let first_byte = member.iter_mut().find(|byte| !byte.is_ascii_whitespace());
                if is_first && let Some(comma @ b',') = first_byte {
                    *comma = b' ';
                }
                is_first = false;
            }
        }
        if self.limits.len() == before {
            return None;
        }
        String::from_utf8(rest).ok()
    }

    /// The error with the paths of the user in place of the ones of the copies.
    fn with_paths_of_user(&self, error: Error) -> Error {
        let original = |path: String| {
            let mut copies = self.copies.iter();
            copies
                .find(|copy| copy.path.to_str() == Some(&path))
                .map_or(path, |copy| copy.original.clone())
        };
        let of_user = |origin| match origin {
            Origin::ConfigPath(path) => Origin::ConfigPath(original(path)),
            origin => origin,
        };
        match error {
            Error::ConfigFile { path, cause } => Error::ConfigFile {
                path: original(path),
                cause,
            },
            Error::Json { origin, cause } => Error::Json {
                origin: of_user(origin),
                cause,
            },
            Error::Argument {
                origin,
                argument,
                reason,
            } => Error::Argument {
                origin: of_user(origin),
                argument,
                reason,
            },
            Error::Conflicts(conflicts) => Error::Conflicts(
                conflicts
                    .into_iter()
                    .map(|Conflict { argument, origins }| Conflict {
                        argument,
                        origins: origins.into_iter().map(of_user).collect(),
                    })
                    .collect(),
            ),
            error => error,
        }
    }

    fn delete_copies(&mut self) -> Result<(), Error> {
        for FileCopy { path, original } in self.copies.drain(..) {
            path.close()
                .map_err(|cause| copy_error(&original, "delete", &cause))?;
        }
        Ok(())
    }
}

/// Writes the JSON to a new file that only the user can read.
fn temporary(json: &str) -> io::Result<TempPath> {
    let mut file = NamedTempFile::new()?;
    file.write_all(json.as_bytes())?;
    Ok(file.into_temp_path())
}

fn copy_error(original: &str, action: &str, cause: &dyn fmt::Display) -> Error {
    Error::ConfigFile {
        path: original.to_owned(),
        cause: io::Error::other(format!(
            "cannot {action} its copy without the limits: {cause}"
        )),
    }
}

/// The members of a JSON object in their order, also the repeated ones.
struct Members<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Members<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Object;

        impl<'de> Visitor<'de> for Object {
            type Value = Members<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Members<'de>, A::Error> {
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

/// The value of the limit, or its default. A limit that several sources set is added to
/// `conflicts`.
fn limit(
    limits: &[Limit],
    (argument, default): (&'static str, NonZeroUsize),
    conflicts: &mut Vec<Conflict>,
) -> Result<NonZeroUsize, Error> {
    let mut limit = default;
    let mut origins = Vec::new();
    for set in limits.iter().filter(|limit| limit.argument == argument) {
        let invalid = |reason: &str| Error::Argument {
            origin: set.origin.clone(),
            argument: argument.to_owned(),
            reason: reason.to_owned(),
        };
        if origins.contains(&set.origin) {
            return Err(invalid("is set more than once"));
        }
        limit = serde_json::from_str(&set.value)
            .map_err(|_| invalid("must be an integer of at least 1"))?;
        origins.push(set.origin.clone());
    }
    if origins.len() > 1 {
        conflicts.push(Conflict { argument, origins });
    }
    Ok(limit)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn without_limits(json: &str) -> Option<String> {
        Own::default().without_limits(json, &Origin::Config)
    }

    #[test]
    fn spaces_replace_the_limits_and_nothing_else() {
        for (json, rest) in [
            (r#"{"ccSeriesLimit":1}"#, "{                 }"),
            (
                r#"{"ccSeriesLimit":1,"a":2}"#,
                r#"{                  "a":2}"#,
            ),
            (
                r#"{"a":"ä,\"" , "ccSeriesLimit":1}"#,
                r#"{"a":"ä,\""                    }"#,
            ),
            (
                "{\n\"ccSeriesLimit\":1\n,\"ccCigarLimit\":1,\"a\":2,\n\"b\":3}",
                "{\n                 \n                  \"a\":2,\n\"b\":3}",
            ),
            // the key has a comma, and is the same one written in another way
            (
                r#"{",":1,"cc\u0053eriesLimit":1,",":1}"#,
                r#"{",":1                       ,",":1}"#,
            ),
        ] {
            assert_eq!(without_limits(json).as_deref(), Some(rest), "{json}");
        }
        for json in [
            "{}",
            r#"{"a":1}"#,
            r#"["ccSeriesLimit"]"#,
            r#"{"ccSeriesLimit":1"#,
        ] {
            assert_eq!(without_limits(json), None, "{json}");
        }
    }

    /// A config can have anything in it.
    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_copy() {
        use std::os::unix::fs::PermissionsExt as _;

        let copy = temporary("{}").unwrap();

        let mode = fs::metadata(&copy).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
