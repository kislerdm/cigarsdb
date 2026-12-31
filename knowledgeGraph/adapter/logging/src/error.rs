//! Typed errors.

use std::io;
use std::path::PathBuf;

/// The logger cannot be set up. The message is complete: it includes the cause.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A required argument is blank.
    #[error("`{argument}` is required")]
    Missing {
        /// Name of the argument.
        argument: &'static str,
    },
    /// `kind` is not one of the components.
    #[error("`kind` must be extractor, api or merger, got {0:?}")]
    Kind(String),
    /// `name` does not fit `kind`.
    #[error("`name` of the kind {kind} must be {expected}, got {name:?}")]
    Name {
        /// The component.
        kind: &'static str,
        /// Which names it accepts.
        expected: &'static str,
        /// The provided name.
        name: String,
    },
    /// `level` is not one of the levels.
    #[error("`level` must be INFO, DEBUG or ERROR, got {0:?}")]
    Level(String),
    /// The file, or one of its directories, cannot be created or opened.
    #[error("failed to open `logPath` {path:?}: {cause}")]
    LogPath {
        /// The provided path.
        path: PathBuf,
        /// Why it cannot be opened.
        cause: io::Error,
    },
}
