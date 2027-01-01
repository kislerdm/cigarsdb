//! Extractor of the data from cigarworld.de.
//!
//! The German pages are read. The sitemap lists the pages of the single cigars, and of their series.
//! The pages themselves are not read yet.

mod sitemap;

pub use sitemap::{Sitemap, SitemapError, parse_sitemap};
