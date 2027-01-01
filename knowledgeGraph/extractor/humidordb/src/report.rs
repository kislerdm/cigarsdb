//! What a run reads, stores and leaves out, and the log messages about it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use adapter_logging::{Attrs, Logger, Value};
use serde_json::json;

use crate::convert::UnreadValue;
use crate::id::shorten;
use crate::run::RunError;

/// The counts that a brand has its part of.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Counts {
    /// Lines of the brands.
    pub lines: u64,
    /// Cigars that were requested.
    pub cigars: u64,
    /// Graphs that are written.
    pub stored: u64,
    /// Failed requests, and malformed entries of the lists.
    pub lost: u64,
    /// Cigars that the site hides.
    pub hidden: u64,
    /// Cigars without any attribute to store.
    pub without_attributes: u64,
    /// Ids that were named again.
    pub duplicates: u64,
}

/// The counts of a run.
#[derive(Default)]
pub(crate) struct Report {
    /// Brands of the list.
    pub brands: u64,
    /// Brands whose lines were read, and whose cigars were all requested.
    pub done_brands: u64,
    pub counts: Counts,
    /// Number of the cigars by the field and the start of its value that is left out of the graph.
    unread_values: BTreeMap<&'static str, BTreeMap<String, u64>>,
    /// Number of the responses by the name of the attribute that is not read.
    unread_attributes: BTreeMap<String, u64>,
}

impl Report {
    pub(crate) fn unread_values(&mut self, unread: &[UnreadValue]) {
        for value in unread {
            let values = self.unread_values.entry(value.field).or_default();
            *values.entry(shorten(&value.value)).or_default() += 1;
        }
    }

    pub(crate) fn unread_attributes(&mut self, names: BTreeSet<String>) {
        for name in names {
            *self.unread_attributes.entry(name).or_default() += 1;
        }
    }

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
        if !self.unread_attributes.is_empty() {
            let line = attrs([
                ("distinct", json!(self.unread_attributes.len())),
                ("names", json!(most_frequent(&self.unread_attributes))),
            ]);
            logger.info("unread attributes", Some(&line));
        }

        let counts = self.counts;
        let mut line = attrs([
            ("brands", json!(self.brands)),
            ("doneBrands", json!(self.done_brands)),
            ("lines", json!(counts.lines)),
            ("cigars", json!(counts.cigars)),
            ("stored", json!(counts.stored)),
            ("lost", json!(counts.lost)),
            ("hidden", json!(counts.hidden)),
            ("withoutAttributes", json!(counts.without_attributes)),
            ("duplicates", json!(counts.duplicates)),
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

/// The entries with the largest counts: a value can differ in every cigar.
fn most_frequent(counts: &BTreeMap<String, u64>) -> BTreeMap<&str, u64> {
    const MAX_ENTRIES: usize = 100;
    let mut entries: Vec<(&str, u64)> = counts.iter().map(|(k, &n)| (k.as_str(), n)).collect();
    entries.sort_by_key(|&(_, count)| Reverse(count));
    entries.truncate(MAX_ENTRIES);
    entries.into_iter().collect()
}
