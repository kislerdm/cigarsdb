//! Extractor of the data from humidordb.com.
//!
//! The API is read in four steps: the list of the brands, the lines of a brand, the sizes of a
//! line, and a single cigar. Only the single cigar holds its own attributes: the ones of a line are
//! the ones of one of its sizes.
//!
//! [`run`] reads the brands one after another, and stores the graph of every single cigar.

mod convert;
mod id;
mod page;
mod report;
mod run;

pub use convert::{Conversion, NoGraph, Stamp, UnreadValue, to_graph};
pub use id::{CigarId, CigarKind, IdError};
pub use page::{
    Brand, BrandLines, Brands, Cigar, FieldError, Line, Problem, RecordError, ResponseError, Sizes,
    parse_brand, parse_brands, parse_cigar, parse_sizes,
};
pub use run::{RunError, run};
