//! Extractor of the data from cigarfinder.com.

mod page;

pub use page::{Page, PageError, Product, RecordError, Specifications, parse_page};
