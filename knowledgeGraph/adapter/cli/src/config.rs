//! The configuration of a component.

use std::ffi::OsString;
use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::Parser;
use clap::error::ErrorKind;
use serde::Deserialize;
use uuid::Uuid;

use crate::arguments::Arguments;
use crate::{Error, Origin};

const DEFAULT_CC_LIMIT: NonZeroUsize = NonZeroUsize::new(20).unwrap();

/// `kind`: the component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// `extractor`
    Extractor,
    /// `api`
    Api,
    /// `merger`
    Merger,
}

impl Kind {
    /// The value of the argument `kind`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Extractor => "extractor",
            Self::Api => "api",
            Self::Merger => "merger",
        }
    }

    /// An extractor is named after its source, the other components after their kind.
    fn allows(self, name: &str) -> bool {
        match self {
            Self::Extractor => name != Self::Api.as_str() && name != Self::Merger.as_str(),
            Self::Api | Self::Merger => name == self.as_str(),
        }
    }

    /// What [`Kind::allows`], for the error.
    pub(crate) fn expected_name(self) -> &'static str {
        match self {
            Self::Extractor => "the name of a source",
            Self::Api | Self::Merger => self.as_str(),
        }
    }
}

/// `logLevel`: which messages to log, as the section `logging` of `README.md` defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Deserialize)]
#[value(rename_all = "UPPER")]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    /// `INFO`: all messages.
    Info,
    /// `DEBUG`: the `DEBUG` and `ERROR` messages.
    Debug,
    /// `ERROR`: the `ERROR` messages only.
    Error,
}

impl LogLevel {
    /// The value of the argument `logLevel`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Error => "ERROR",
        }
    }
}

/// The arguments of a component, with the defaults of the ones that are not provided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// `kind`: the component.
    pub kind: Kind,
    /// `name`: the name of the source of an extractor, or `api`, or `merger`.
    pub name: String,
    /// `gitSha`: the version of the app, for the logs and the database.
    pub git_sha: String,
    /// `runID`: the ID of the execution, for the logs and the database.
    pub run_id: String,
    /// `ccLimit`: the max number of concurrent requests of an extractor.
    pub cc_limit: NonZeroUsize,
    /// `dbPath`: where the `.rl` file is stored.
    pub db_path: String,
    /// `logLevel`: which messages to log, `None` for the default of the `logging` adapter, `INFO`.
    pub log_level: Option<LogLevel>,
    /// `logPath`: the log file on disk, if the logs are written to one.
    pub log_path: Option<PathBuf>,
    /// The `httpBackoff*` arguments.
    pub http: adapter_http::Config,
}

/// Set every argument in one place only: the command line, --config, or the file of --configPath.
#[derive(Parser)]
#[command(long_about = None)]
struct CommandLine {
    #[command(flatten)]
    arguments: Arguments,
    /// Path to a file with a JSON object of the arguments
    #[arg(long = "configPath")]
    config_path: Option<String>,
    /// JSON object of the arguments, e.g. {"ccLimit": 5}
    #[arg(long)]
    config: Option<String>,
}

impl Config {
    /// Reads the arguments of the command line `args`, which starts with the name of the program,
    /// and of the sources that it names. A component passes [`std::env::args_os`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Help`] if `--help` is requested, else the error of the first source that
    /// is invalid, or of the arguments that several sources set, or that are missing.
    pub fn parse<I, T>(args: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        Self::parse_with(args, || Uuid::now_v7().to_string())
    }

    /// The arguments of the `logging` adapter.
    #[must_use]
    pub fn logging(&self) -> adapter_logging::Config {
        adapter_logging::Config {
            kind: self.kind.as_str().to_owned(),
            name: self.name.clone(),
            git_sha: self.git_sha.clone(),
            run_id: self.run_id.clone(),
            level: self.log_level.map(|level| level.as_str().to_owned()),
            log_path: self.log_path.clone(),
        }
    }

    fn parse_with<I, T>(args: I, new_run_id: impl FnOnce() -> String) -> Result<Self, Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let command_line = CommandLine::try_parse_from(args).map_err(|error| {
            let message = error.to_string();
            match error.kind() {
                ErrorKind::DisplayHelp => Error::Help(message),
                // the variant says that it is an error
                _ => Error::CommandLine(message.trim_start_matches("error: ").to_owned()),
            }
        })?;
        command_line.arguments.check(&Origin::CommandLine)?;

        let mut sources = Vec::new();
        if let Some(json) = command_line.config {
            let arguments = Arguments::from_json(&json, &Origin::Config)?;
            sources.push((Origin::Config, arguments));
        }
        if let Some(path) = command_line.config_path {
            let arguments = read_file(&path)?;
            sources.push((Origin::ConfigPath(path), arguments));
        }
        sources.push((Origin::CommandLine, command_line.arguments));

        Self::new(Arguments::combine(&sources)?, new_run_id)
    }

    fn new(arguments: Arguments, new_run_id: impl FnOnce() -> String) -> Result<Self, Error> {
        let kind = arguments.kind.ok_or(Error::Missing { argument: "kind" })?;
        let name = arguments.name.ok_or(Error::Missing { argument: "name" })?;
        let git_sha = arguments
            .git_sha
            .ok_or(Error::Missing { argument: "gitSha" })?;
        if !kind.allows(&name) {
            return Err(Error::KindName { kind, name });
        }

        let mut http = adapter_http::Config::default();
        if let Some(retries) = arguments.http_backoff_max_retries {
            http.http_backoff_max_retries = retries;
        }
        if let Some(delay) = arguments.http_backoff_delay_ms_initial {
            http.http_backoff_delay_ms_initial = delay;
        }
        if let Some(delay) = arguments.http_backoff_delay_ms_max {
            http.http_backoff_delay_ms_max = Some(delay);
        }
        if let Some(algorithm) = arguments.http_backoff_delay_algorithm {
            http.http_backoff_delay_algorithm = algorithm;
        }

        Ok(Self {
            kind,
            git_sha,
            run_id: arguments.run_id.unwrap_or_else(new_run_id),
            cc_limit: arguments.cc_limit.unwrap_or(DEFAULT_CC_LIMIT),
            db_path: arguments.db_path.unwrap_or_else(|| format!("{name}.rl")),
            log_level: arguments.log_level,
            log_path: arguments.log_path.map(PathBuf::from),
            http,
            name,
        })
    }
}

fn read_file(path: &str) -> Result<Arguments, Error> {
    let json = fs::read_to_string(path).map_err(|cause| Error::ConfigFile {
        path: path.to_owned(),
        cause,
    })?;
    Arguments::from_json(&json, &Origin::ConfigPath(path.to_owned()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const ARGS: [&str; 4] = [
        "extractor",
        "--kind=extractor",
        "--name=cigarfinder",
        "--gitSha=e19b57c",
    ];

    #[test]
    fn takes_the_default_run_id_from_the_injected_source() {
        let config = Config::parse_with(ARGS, || "injected".to_owned()).unwrap();

        assert_eq!(config.run_id, "injected");
    }

    #[test]
    fn creates_no_run_id_if_one_is_provided() {
        let mut created = false;

        let config = Config::parse_with([&ARGS[..], &["--runID=run-1"]].concat(), || {
            created = true;
            String::new()
        })
        .unwrap();

        assert_eq!(config.run_id, "run-1");
        assert!(!created);
    }
}
