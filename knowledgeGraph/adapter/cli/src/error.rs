//! Errors of the interface. The message of every error is complete: it includes the causes.

use std::fmt;
use std::io;

use crate::Kind;

/// Where an argument comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// An argument of the command line.
    CommandLine,
    /// The JSON of `config`.
    Config,
    /// The JSON file at the path `configPath`.
    ConfigPath(String),
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CommandLine => f.write_str("command line"),
            Self::Config => f.write_str("`config`"),
            Self::ConfigPath(path) => write!(f, "`configPath` file {path:?}"),
        }
    }
}

/// An argument that is set in more than one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// Name of the argument.
    pub argument: &'static str,
    /// Every source that sets it.
    pub origins: Vec<Origin>,
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let origins: Vec<String> = self.origins.iter().map(ToString::to_string).collect();
        write!(f, "`{}` in {}", self.argument, origins.join(" and "))
    }
}

fn list(conflicts: &[Conflict]) -> String {
    let conflicts: Vec<String> = conflicts.iter().map(ToString::to_string).collect();
    conflicts.join("; ")
}

/// The arguments give no [`Config`](crate::Config).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `--help` is requested: the text to print, the component has nothing else to do.
    #[error("{0}")]
    Help(String),
    /// The command line cannot be read, e.g. it has an unknown argument.
    #[error("command line: {0}")]
    CommandLine(String),
    /// The file of `configPath` cannot be read.
    #[error("`configPath` file {path:?} cannot be read: {cause}")]
    ConfigFile {
        /// Value of `configPath`.
        path: String,
        /// Why the file cannot be read.
        cause: io::Error,
    },
    /// A source is not a JSON object, or repeats a key.
    #[error("{origin}: {cause}")]
    Json {
        /// Where the JSON comes from.
        origin: Origin,
        /// Why it cannot be read.
        cause: serde_json::Error,
    },
    /// An argument is unknown, or its value is of the wrong type, or out of range.
    #[error("{origin}: invalid argument `{argument}`: {reason}")]
    Argument {
        /// Where the argument comes from.
        origin: Origin,
        /// Name of the argument.
        argument: String,
        /// Why it is rejected.
        reason: String,
    },
    /// Arguments are set in more than one source.
    #[error("every argument can be set in one source only, got: {}", list(.0))]
    Conflicts(Vec<Conflict>),
    /// No source has a required argument.
    #[error("`{argument}` is required: set it in `config`, `configPath`, or on the command line")]
    Missing {
        /// Name of the argument.
        argument: &'static str,
    },
    /// `api` and `merger` are the names of their own kind only, and have no other name.
    #[error("`name` must be {} with `kind` {}, got {name:?}", kind.expected_name(), kind.as_str())]
    KindName {
        /// Value of `kind`.
        kind: Kind,
        /// Value of `name`.
        name: String,
    },
}
