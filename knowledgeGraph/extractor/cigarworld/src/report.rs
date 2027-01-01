//! What a run reads, stores and leaves out, and the log messages about it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use adapter_logging::{Attrs, Logger, Value};
use serde_json::json;

use crate::convert::UnreadValue;
use crate::run::RunError;

/// The number of the entries of a list of a log message at most: values and links can differ in
/// every page.
const MAX_ENTRIES: usize = 100;

/// The kind of the page of a graph.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PageKind {
    Brand,
    Series,
    Cigar,
}

/// The counts that a page of the listing has its part of.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Counts {
    /// Brand pages that were requested.
    pub brands: u64,
    /// Series pages that were requested.
    pub series: u64,
    /// Cigar pages that were requested.
    pub cigars: u64,
    pub stored_brands: u64,
    pub stored_series: u64,
    pub stored_cigars: u64,
    /// Failed requests, and series that list none of their cigars.
    pub lost: u64,
    /// Pages without any attribute to store.
    pub without_attributes: u64,
    /// Links that name a page again.
    pub duplicates: u64,
}

impl Counts {
    /// Graphs that are written.
    pub(crate) fn stored(self) -> u64 {
        self.stored_brands + self.stored_series + self.stored_cigars
    }

    pub(crate) fn add_stored(&mut self, kind: PageKind) {
        *match kind {
            PageKind::Brand => &mut self.stored_brands,
            PageKind::Series => &mut self.stored_series,
            PageKind::Cigar => &mut self.stored_cigars,
        } += 1;
    }
}

/// The counts of a run.
#[derive(Default)]
pub(crate) struct Report {
    /// Pages of the listing, as the page that was read last states them.
    pub pages: u32,
    /// Pages of the listing whose series and cigars were all requested.
    pub done_pages: u32,
    pub counts: Counts,
    /// Links of the listing and of the series to articles that are not followed, each once.
    pub left_out: BTreeSet<String>,
    /// Number of the pages by the field and the start of its value that is left out of the graph.
    unread_values: BTreeMap<&'static str, BTreeMap<String, u64>>,
    /// Number of the cigar pages by the name of the attribute that is not read.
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
            *self.unread_attributes.entry(shorten(&name)).or_default() += 1;
        }
    }

    /// Logs the unread data and the links that are left out, and the end of the run with its counts.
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
        if !self.left_out.is_empty() {
            let links = self.left_out.iter().take(MAX_ENTRIES);
            let links: Vec<String> = links.map(|link| shorten(link)).collect();
            let line = attrs([
                ("count", json!(self.left_out.len())),
                ("links", json!(links)),
            ]);
            logger.info("links left out", Some(&line));
        }

        let counts = self.counts;
        let mut line = attrs([
            ("pages", json!(self.pages)),
            ("donePages", json!(self.done_pages)),
            ("brands", json!(counts.brands)),
            ("series", json!(counts.series)),
            ("cigars", json!(counts.cigars)),
            ("storedBrands", json!(counts.stored_brands)),
            ("storedSeries", json!(counts.stored_series)),
            ("storedCigars", json!(counts.stored_cigars)),
            ("lost", json!(counts.lost)),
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

/// The start of a text of a page, which can be of any length.
fn shorten(text: &str) -> String {
    const MAX_CHARS: usize = 100;
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// The entries with the largest counts.
fn most_frequent(counts: &BTreeMap<String, u64>) -> BTreeMap<&str, u64> {
    let mut entries: Vec<(&str, u64)> = counts.iter().map(|(k, &n)| (k.as_str(), n)).collect();
    entries.sort_by_key(|&(_, count)| Reverse(count));
    entries.truncate(MAX_ENTRIES);
    entries.into_iter().collect()
}
