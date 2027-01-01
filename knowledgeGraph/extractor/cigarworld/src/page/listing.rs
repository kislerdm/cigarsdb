//! A page of the listing of the cigars, `/zigarren?von=<offset>`.

use std::collections::HashSet;

use super::html::{Document, all, attribute, leading_number, text, titled_link};
use super::url::{self, Target};
use super::{Link, PageError};

/// A page of the listing with its series.
#[derive(Debug, PartialEq, Eq)]
pub struct Listing {
    /// Number of pages of the whole listing.
    pub pages: u32,
    /// The series that the page links, each once.
    pub series: Vec<Link>,
    /// Links of the page to articles that are not series, as written: single cigars, e.g. the
    /// bestsellers, samplers and the like.
    pub left_out: Vec<String>,
}

/// Reads a page of the listing.
///
/// # Errors
///
/// [`PageError`] if the bytes are not a page of the listing.
pub fn parse_listing(bytes: &[u8]) -> Result<Listing, PageError> {
    let document = Document::new(bytes)?;
    let root = document.root();
    // the last option of the choice of the page
    let pages = all(root, "select#pagination_select option")?
        .pop()
        .and_then(text)
        .and_then(|page| leading_number(&page))
        .ok_or(PageError::Missing("number of pages"))?;
    let articles = all(root, "a.search-result-item-inner[href]")?;
    if articles.is_empty() {
        return Err(PageError::Missing("list of articles"));
    }

    let mut listing = Listing {
        pages,
        series: Vec::new(),
        left_out: Vec::new(),
    };
    let mut seen = HashSet::new();
    for article in articles {
        let Some(href) = attribute(article, "href") else {
            continue;
        };
        if !seen.insert(href.clone()) {
            continue;
        }
        match url::target(&href) {
            Target::Series(url) => listing.series.push(titled_link(article, url)),
            Target::Cigar(_) | Target::Other => listing.left_out.push(href),
        }
    }
    Ok(listing)
}
