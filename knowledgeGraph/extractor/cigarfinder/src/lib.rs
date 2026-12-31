//! Extractor of the data from cigarfinder.com.

mod convert;
mod normalize;
mod page;

pub use convert::{Conversion, NoGraph, Stamp, UnreadValue, to_graph};
pub use page::{Page, PageError, Product, RecordError, Specifications, parse_page};
