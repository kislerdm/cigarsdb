//! Arguments of the logger.

use std::path::PathBuf;

use crate::Error;

/// Which messages are logged, ordered by the `level` that selects them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub(crate) enum Level {
    Info,
    Debug,
    Error,
}

/// The arguments of the logger, as `README.md` defines them, not validated yet: the
/// [`Logger`](crate::Logger) validates them. A blank required argument is
/// not provided.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// `kind`: the component, `extractor`, `api` or `merger`.
    pub kind: String,
    /// `name`: `api` for the kind `api`, `merger` for `merger`, and the name of the source, e.g.
    /// `cigarfinder`, for `extractor`.
    pub name: String,
    /// `gitSha`: the version of the app, the SHA of its git commit.
    pub git_sha: String,
    /// `runID`: the ID of the execution.
    pub run_id: String,
    /// `level`: which messages are reported, `INFO` if it is `None`.
    ///
    /// - `INFO`: all messages;
    /// - `DEBUG`: `DEBUG` and `ERROR` only;
    /// - `ERROR`: `ERROR` only.
    pub level: Option<String>,
    /// `logPath`: the file that gets the lines in addition to stdout and stderr. It is appended
    /// to, and created with its directories if it does not exist.
    pub log_path: Option<PathBuf>,
}

impl Config {
    /// Checks all arguments, and returns the lowest level that is logged.
    pub(crate) fn validate(&self) -> Result<Level, Error> {
        for (argument, value) in [
            ("kind", &self.kind),
            ("name", &self.name),
            ("gitSha", &self.git_sha),
            ("runID", &self.run_id),
        ] {
            if value.trim().is_empty() {
                return Err(Error::Missing { argument });
            }
        }
        let name = self.name.as_str();
        let (kind, fits, expected) = match self.kind.as_str() {
            "extractor" => (
                "extractor",
                !matches!(name, "api" | "merger"),
                "the name of a source",
            ),
            "api" => ("api", name == "api", "api"),
            "merger" => ("merger", name == "merger", "merger"),
            kind => return Err(Error::Kind(kind.to_owned())),
        };
        if !fits {
            return Err(Error::Name {
                kind,
                expected,
                name: name.to_owned(),
            });
        }
        match self.level.as_deref() {
            None | Some("INFO") => Ok(Level::Info),
            Some("DEBUG") => Ok(Level::Debug),
            Some("ERROR") => Ok(Level::Error),
            Some(level) => Err(Error::Level(level.to_owned())),
        }
    }
}
