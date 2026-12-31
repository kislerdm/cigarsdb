//! Extractor of the data from cigarfinder.com.
//!
//! [`run`] fetches the listing of the cigars, converts the records to graphs and stores them.

mod convert;
mod page;
mod report;
mod run;
mod values;

pub use convert::{Conversion, NoGraph, Stamp, UnreadValue, to_graph};
pub use page::{Page, PageError, Product, RecordError, Specifications, parse_page};
pub use run::{RunError, run};
