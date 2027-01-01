//! Extractor of the data from cigarworld.de.
//!
//! The German pages are read. The paginated listing of the cigars links the series, a series page
//! its cigars and the page of its brand, and every cigar has its own page. The pages are only
//! parsed: nothing is requested or stored yet.

mod page;

pub use page::{
    Aroma, Attributes, Brand, Cigar, Link, Listing, MagazineRating, Offer, PageError, Rating,
    Score, Series, SeriesCigar, listing_url, parse_brand, parse_cigar, parse_listing, parse_series,
};
