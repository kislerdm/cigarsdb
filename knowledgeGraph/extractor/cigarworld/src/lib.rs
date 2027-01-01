//! Extractor of the data from cigarworld.de.
//!
//! The German pages are read. The paginated listing of the cigars links the series, a series page
//! its cigars and the page of its brand, and every cigar has its own page. The pages are parsed,
//! and the brands, series and cigars converted to graphs, which [`run`] fetches and stores.

mod args;
mod convert;
mod page;
mod report;
mod run;

pub use args::{ArgumentError, arguments};

pub use convert::{
    Conversion, NoGraph, Stamp, UnreadValue, brand_graph, cigar_graph, series_graph,
};

pub use page::{
    Aroma, Attributes, Brand, Cigar, Link, Listing, MagazineRating, Offer, PageError, Rating,
    Score, Series, SeriesCigar, listing_url, parse_brand, parse_cigar, parse_listing, parse_series,
};
pub use run::{Limits, RunError, run};
