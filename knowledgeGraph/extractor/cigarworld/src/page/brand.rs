//! The page of a brand, e.g. `/davidoff`.

use std::collections::HashSet;

use scraper::ElementRef;

use super::html::{
    Document, all, attribute, first, first_attribute, first_text, leading_number, paragraphs, text,
    titled_link,
};
use super::url::{self, Target};
use super::{Link, PageError};

/// A brand with the series of its page.
#[derive(Debug, PartialEq, Eq)]
pub struct Brand {
    /// Url of the page.
    pub url: String,
    /// Name of the brand.
    pub name: String,
    /// Title of the page, which may name the kinds of the articles.
    pub title: Option<String>,
    /// Image of the logo.
    pub logo: Option<String>,
    /// Introduction above the articles.
    pub teaser: Option<String>,
    /// Text below the articles, one line per paragraph.
    pub description: Option<String>,
    /// Number of articles that the page states, of every kind.
    pub articles: Option<u32>,
    /// Number of pages of the articles. Only the first one can be read: `robots.txt` disallows the
    /// other ones.
    pub pages: usize,
    /// The series of cigars that the page lists, each once.
    pub series: Vec<Link>,
    /// The single cigars that the page lists itself, each once.
    pub cigars: Vec<Link>,
    /// Links of the listed articles that are not followed, as written: cigarillos, accessories,
    /// samplers and the like.
    pub left_out: Vec<String>,
}

/// Reads a brand page.
///
/// # Errors
///
/// [`PageError`] if the bytes are not a brand page.
pub fn parse_brand(bytes: &[u8]) -> Result<Brand, PageError> {
    let document = Document::new(bytes)?;
    let root = document.root();
    let list = first(root, "div.search-result")?.ok_or(PageError::Missing("list of articles"))?;
    let url = document.canonical()?;
    let name = name(&document)?.ok_or(PageError::Missing("name of the brand"))?;

    let mut brand = Brand {
        url,
        name,
        title: first_text(root, "main h1")?,
        logo: first_attribute(root, ".wgrbanner__inner .h-alt img[src]", "src")?
            .map(|src| url::absolute(&src)),
        teaser: first(root, "main .contentpage--teaser")?.and_then(paragraphs),
        description: first(root, "main .contentpage__content")?.and_then(paragraphs),
        articles: articles(root)?,
        pages: all(root, "select#pagination_select option")?.len().max(1),
        series: Vec::new(),
        cigars: Vec::new(),
        left_out: Vec::new(),
    };
    let mut seen = HashSet::new();
    for article in all(list, "a.search-result-item-inner[href]")? {
        let Some(href) = attribute(article, "href") else {
            continue;
        };
        if !seen.insert(href.clone()) {
            continue;
        }
        match url::target(&href) {
            Target::Series(url) => brand.series.push(titled_link(article, url)),
            Target::Cigar(url) => brand.cigars.push(titled_link(article, url)),
            Target::Other => brand.left_out.push(href),
        }
    }
    Ok(brand)
}

/// The name of the logo, or of the last breadcrumb "Hersteller <name>" of a brand without one.
fn name(document: &Document) -> Result<Option<String>, PageError> {
    if let Some(name) = first_attribute(
        document.root(),
        ".wgrbanner__inner .h-alt img[title]",
        "title",
    )? {
        return Ok(Some(name));
    }
    Ok(document
        .breadcrumbs()?
        .pop()
        .and_then(|(_, name)| name?.strip_prefix("Hersteller ").map(str::to_owned)))
}

/// The number of "35 Artikel gefunden".
fn articles(root: ElementRef<'_>) -> Result<Option<u32>, PageError> {
    Ok(all(root, ".search-row-info div")?
        .into_iter()
        .filter_map(text)
        .find(|line| line.contains(" Artikel gefunden"))
        .and_then(|line| leading_number(&line)))
}
