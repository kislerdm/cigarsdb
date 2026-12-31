//! Common command-line interface to configure and run the components.
//!
//! [`Config::parse`] reads the arguments of the command line, of the JSON `--config`, and of the
//! JSON file `--configPath`. An argument has the same name in all of them, and only one of them
//! can set it: there is no precedence between them.
//!
//! ```
//! use adapter_cli::Config;
//!
//! let config = Config::parse([
//!     "extractor_cigarfinder",
//!     "--kind=extractor",
//!     "--name=cigarfinder",
//!     "--gitSha=e19b57c",
//!     "--config",
//!     r#"{"ccLimit": 5}"#,
//! ])?;
//! assert_eq!(config.cc_limit.get(), 5);
//! assert_eq!(config.db_path, "cigarfinder.rl");
//! # Ok::<(), adapter_cli::Error>(())
//! ```

mod arguments;
mod config;
mod error;

pub use config::{Config, Kind, LogLevel};
pub use error::{Conflict, Error, Origin};
