//! The list of the brands of cigars, `/shop/marken/Zigarren`.

use std::collections::HashSet;

use super::html::{Document, all, attribute, first, leading_number, text};
use super::{PageError, url};

/// The list of the brands.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct BrandList {
    /// Number of brands that the page states.
    pub count: Option<u32>,
    /// The brands, each once.
    pub brands: Vec<BrandEntry>,
    /// Links of the list that are not followed, as written.
    pub left_out: Vec<String>,
}

/// A brand as the list names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrandEntry {
    /// Url of the brand page.
    pub url: String,
    /// Name of the brand.
    pub name: Option<String>,
    /// Number of products of the brand.
    pub products: Option<u32>,
    /// Image of the brand.
    pub image: Option<String>,
}

/// Reads the brand list.
///
/// # Errors
///
/// [`PageError`] if the bytes are not a brand list.
pub fn parse_brands(bytes: &[u8]) -> Result<BrandList, PageError> {
    let document = Document::new(bytes)?;
    let entries = all(document.root(), ".markenListe a.markeContainer[href]")?;
    if entries.is_empty() {
        return Err(PageError::Missing("list of brands"));
    }

    let mut list = BrandList {
        count: all(document.root(), "main p")?
            .into_iter()
            .filter_map(text)
            .find(|line| line.contains(" Marken "))
            .and_then(|line| leading_number(&line)),
        ..BrandList::default()
    };
    let mut seen = HashSet::new();
    for entry in entries {
        let Some(href) = attribute(entry, "href") else {
            continue;
        };
        let Some(url) = url::brand(&href) else {
            list.left_out.push(href);
            continue;
        };
        if !seen.insert(url.clone()) {
            continue;
        }
        let image = first(entry, "img")?;
        list.brands.push(BrandEntry {
            url,
            name: first(entry, ".markeTextSpan")?.and_then(text),
            // "<brand> mit 40 Produkten."
            products: image
                .and_then(|image| attribute(image, "title"))
                .and_then(|title| {
                    let (_, count) = title.rsplit_once(" mit ")?;
                    leading_number(count)
                }),
            image: image
                .and_then(|image| attribute(image, "data-src"))
                .map(|src| url::absolute(&src)),
        });
    }
    Ok(list)
}
