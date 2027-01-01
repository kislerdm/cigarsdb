//! Extractor of the data from cigarworld.de.
//!
//! The German pages are read. The brand list links the brands, a brand page the series of the brand,
//! a series page its cigars, and every cigar has its own page. The pages are only parsed: nothing
//! is requested or stored yet.

mod page;

pub use page::{
    Aroma, Attributes, Brand, BrandEntry, BrandList, Cigar, Link, MagazineRating, Offer, PageError,
    Rating, Score, Series, SeriesCigar, parse_brand, parse_brands, parse_cigar, parse_series,
};
