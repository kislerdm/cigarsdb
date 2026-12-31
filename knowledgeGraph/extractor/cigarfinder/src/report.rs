//! What a run reads, stores and leaves out, and the log messages about it.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use adapter_logging::{Attrs, Logger, Value};
use serde_json::json;

use crate::run::RunError;

/// The listing of one category.
#[derive(Default)]
pub(crate) struct Listing {
    /// Number of records that the latest batch told.
    pub count: u64,
    /// Number of the different `id`s of its records.
    pub distinct: u64,
}

/// The counts of a run.
#[derive(Default)]
pub(crate) struct Report {
    /// Pages that were requested.
    pub pages: u64,
    /// Pages that could not be extracted, also the ones that were not listed anymore.
    pub failed_pages: u64,
    /// Records of the pages, with the duplicates.
    pub records: u64,
    /// Graphs that are written.
    pub stored: u64,
    pub duplicates: u64,
    pub malformed: u64,
    pub without_graph: u64,
    pub categories: BTreeMap<u64, Listing>,
    /// Number of the records that are not cigars by `category_title`.
    pub skipped: BTreeMap<String, u64>,
    /// Number of the records by the field and its value that is left out of the graph.
    pub unread_values: BTreeMap<&'static str, BTreeMap<String, u64>>,
    /// Number of the records by the name of the specification that is not read.
    pub unread_specifications: BTreeMap<String, u64>,
}

impl Report {
    /// Logs the unread data, and the end of the run with its counts.
    pub(crate) fn log(&self, logger: &Logger, failure: Option<&RunError>) {
        for (field, values) in &self.unread_values {
            let line = attrs([
                ("field", json!(field)),
                ("count", json!(values.values().sum::<u64>())),
                ("distinct", json!(values.len())),
                ("values", json!(most_frequent(values))),
            ]);
            logger.info("unread values", Some(&line));
        }
        if !self.unread_specifications.is_empty() {
            let line = attrs([
                ("distinct", json!(self.unread_specifications.len())),
                ("names", json!(most_frequent(&self.unread_specifications))),
            ]);
            logger.info("unread specifications", Some(&line));
        }

        let categories: BTreeMap<u64, Value> = self
            .categories
            .iter()
            .map(|(&category, listing)| {
                let difference = i128::from(listing.count) - i128::from(listing.distinct);
                let listing = json!({
                    "count": listing.count,
                    "distinct": listing.distinct,
                    "difference": difference,
                });
                (category, listing)
            })
            .collect();
        let mut line = attrs([
            ("pages", json!(self.pages)),
            ("failedPages", json!(self.failed_pages)),
            ("records", json!(self.records)),
            ("stored", json!(self.stored)),
            ("duplicates", json!(self.duplicates)),
            ("malformed", json!(self.malformed)),
            ("withoutGraph", json!(self.without_graph)),
            ("skipped", json!(most_frequent(&self.skipped))),
            ("categories", json!(categories)),
        ]);
        match failure {
            None => logger.info("extraction finished", Some(&line)),
            Some(error) => {
                line.insert("error".to_owned(), json!(error.to_string()));
                logger.error("extraction failed", Some(&line));
            }
        }
    }
}

/// The attributes of a log message.
pub(crate) fn attrs<const N: usize>(entries: [(&str, Value); N]) -> Attrs {
    entries
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

/// The entries with the largest counts: a value can differ in every record of the listing.
fn most_frequent(counts: &BTreeMap<String, u64>) -> BTreeMap<&str, u64> {
    const MAX_ENTRIES: usize = 100;
    let mut entries: Vec<(&str, u64)> = counts.iter().map(|(k, &n)| (k.as_str(), n)).collect();
    entries.sort_by_key(|&(_, count)| Reverse(count));
    entries.truncate(MAX_ENTRIES);
    entries.into_iter().collect()
}

/// Errors and values can quote a whole response: the log gets their start only.
pub(crate) fn shorten(text: &str) -> String {
    const MAX_CHARS: usize = 200;
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}
