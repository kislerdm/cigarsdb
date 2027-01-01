//! The page of a series, e.g. `/zigarren/<country>/<name>-<series>`.

use std::collections::HashSet;

use scraper::ElementRef;

use super::html::{
    Document, all, attribute, first, first_attribute, first_text, leading_number, paragraphs, text,
    titled_link,
};
use super::{Link, PageError, url};

/// A series with its cigars.
#[derive(Debug, PartialEq, Eq)]
pub struct Series {
    /// Url of the page.
    pub url: String,
    /// Name of the series, which starts with the name of the brand.
    pub name: String,
    /// Name without the brand, from the breadcrumbs, as the pages of its cigars name the series.
    pub short_name: Option<String>,
    /// The brand and its page.
    pub brand: Option<Link>,
    /// Country that the breadcrumbs name.
    pub country: Option<String>,
    /// Text about the series, one line per paragraph.
    pub description: Option<String>,
    /// Image of the series.
    pub image: Option<String>,
    /// Number of articles that the page states.
    pub articles: Option<u32>,
    /// Number of ratings that the page states.
    pub ratings: Option<u32>,
    /// Day since when the site sells the series.
    pub listed_since: Option<String>,
    /// The cigars of the series, the available and the sold out ones, each once.
    pub cigars: Vec<SeriesCigar>,
    /// Cigars that are not followed, e.g. samplers: their link, or their name without one.
    pub left_out: Vec<String>,
}

/// A cigar as its series lists it. Its information are on its own page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesCigar {
    /// Url of the page of the cigar.
    pub url: String,
    /// Name within the series, i.e. of the vitola.
    pub name: Option<String>,
    /// If the series lists the cigar as sold out.
    pub sold_out: bool,
}

/// Reads a series page.
///
/// # Errors
///
/// [`PageError`] if the bytes are not a series page.
pub fn parse_series(bytes: &[u8]) -> Result<Series, PageError> {
    let document = Document::new(bytes)?;
    let root = document.root();
    if first(root, "ul.DetailVariant-list")?.is_none() {
        return Err(PageError::Missing("list of cigars"));
    }
    let name = first_text(root, ".DetailInfo-title h1")?
        .ok_or(PageError::Missing("name of the series"))?;

    let brand = first(root, "a.DetailInfo-titlebrand[href]")?.and_then(|a| {
        let url = url::brand(&attribute(a, "href")?)?;
        Some(titled_link(a, url))
    });
    let canonical = document.canonical()?;
    let mut series = Series {
        short_name: document.own_name(&canonical)?,
        url: canonical,
        name,
        brand,
        country: document.country()?,
        description: first(root, ".DetailInfo-descriptionText")?.and_then(paragraphs),
        image: first_attribute(root, ".DetailInfo-logoImageInner img[src]", "src")?
            .map(|src| url::absolute(&src)),
        articles: None,
        ratings: None,
        listed_since: None,
        cigars: Vec::new(),
        left_out: Vec::new(),
    };
    // "8 Artikel", "231 Bewertungen" and "Seit 18.01.2005 im Sortiment"
    for fact in all(root, ".DetailInfo-logoText > div")? {
        let Some(line) = text(fact) else {
            continue;
        };
        if line.ends_with(" Artikel") {
            series.articles = leading_number(&line);
        } else if line.ends_with(" Bewertungen") || line.ends_with(" Bewertung") {
            series.ratings = leading_number(&line);
        } else if line.starts_with("Seit ") {
            series.listed_since = first_text(fact, "b")?;
        }
    }
    cigars(root, &mut series)?;
    Ok(series)
}

fn cigars(root: ElementRef<'_>, series: &mut Series) -> Result<(), PageError> {
    let mut seen = HashSet::new();
    for entry in all(root, "ul.DetailVariant-list > li.DetailVariant")? {
        let link = first(entry, "a.DetailVariant-variantName")?;
        let name = match link {
            Some(link) => text(link),
            None => first_text(entry, ".DetailVariant-dataName")?,
        };
        let href = link.and_then(|link| attribute(link, "href"));
        let Some(url) = href.as_deref().and_then(url::cigar) else {
            series.left_out.extend(href.or(name));
            continue;
        };
        if !seen.insert(url.clone()) {
            continue;
        }
        let sold_out = entry
            .ancestors()
            .filter_map(ElementRef::wrap)
            .any(|element| element.value().id() == Some("tab-pane-soldout"));
        series.cigars.push(SeriesCigar {
            url,
            name,
            sold_out,
        });
    }
    Ok(())
}
