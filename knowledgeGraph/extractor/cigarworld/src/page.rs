//! The pages of cigarworld.de: [`parse_listing`] reads a page of the listing of the cigars,
//! [`parse_series`] a series page, [`parse_cigar`] the page of a single cigar, and [`parse_brand`]
//! a brand page.
//!
//! The values are kept as written, only white space is collapsed. A value that a page does not state
//! is absent. The user reviews, which name the members of the site, are not read.

mod brand;
mod cigar;
mod html;
mod listing;
mod series;
mod url;

pub use brand::{Brand, parse_brand};
pub use cigar::{Aroma, Attributes, Cigar, MagazineRating, Offer, Rating, Score, parse_cigar};
pub use listing::{Listing, parse_listing};
pub use series::{Series, SeriesCigar, parse_series};
pub use url::listing as listing_url;

/// Whether the bytes are a page of the site, of any kind: it gives itself a url of the site.
pub(crate) fn is_of_site(bytes: &[u8]) -> bool {
    html::Document::new(bytes)
        .and_then(|document| document.canonical())
        .is_ok()
}

/// A link of a page to another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Url of the linked page.
    pub url: String,
    /// Name that the link gives to the page.
    pub name: Option<String>,
}

/// The bytes are not a page of the expected kind.
#[derive(Debug, thiserror::Error)]
pub enum PageError {
    /// The bytes are not a text.
    #[error("malformed page: {0}")]
    Encoding(#[from] std::str::Utf8Error),
    /// A part that every page of the kind has is missing.
    #[error("malformed page: it has no {0}")]
    Missing(&'static str),
    /// The structured data of the page, `application/ld+json`, are not json.
    #[error("malformed structured data of the page: {0}")]
    Data(#[from] serde_json::Error),
    /// A selector of the parser is wrong.
    #[error("invalid selector `{0}`")]
    Selector(&'static str),
}
