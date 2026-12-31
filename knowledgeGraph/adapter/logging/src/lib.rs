//! Structured jsonl logging.

mod config;
mod error;
mod logger;

pub use config::Config;
pub use error::Error;
pub use logger::{Attrs, Logger};
pub use serde_json::Value;
