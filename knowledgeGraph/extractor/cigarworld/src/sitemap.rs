//! The sitemap `sitemap_de.xml` of cigarworld.de, which lists the German pages of the site.
//!
//! Only the urls are read, hence the file is not parsed as XML.

use std::collections::HashSet;

/// Start of the urls of the pages of the cigars, of one and of several pieces. The cigarillos and
/// the accessories are listed elsewhere.
const CIGARS: &str = "https://www.cigarworld.de/zigarren/";

/// The shortest number of a series that the urls hold. It tells a series apart from a name that
/// ends with a number, e.g. "Signature 2000".
const SERIES_DIGITS: usize = 5;

/// The pages of the cigars that the sitemap lists.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Sitemap {
    /// Pages of single cigars.
    pub cigars: Vec<String>,
    /// Pages of series.
    pub series: Vec<String>,
    /// Urls under the cigars that are neither, e.g. with a query. They must not be requested.
    pub unknown: Vec<String>,
}

/// The bytes are not a sitemap.
#[derive(Debug, thiserror::Error)]
pub enum SitemapError {
    /// The bytes are not a text.
    #[error("malformed sitemap: {0}")]
    Encoding(#[from] std::str::Utf8Error),
    /// The text is not a list of urls, e.g. an index of sitemaps.
    #[error("malformed sitemap: it has no `<urlset>`")]
    NotASitemap,
    /// The list, or one of its urls, is not closed.
    #[error("malformed sitemap: it breaks off")]
    Truncated,
}

/// Reads the urls of the pages of the cigars and of the series. The other pages of the site are left
/// out. Every url is returned once.
///
/// # Errors
///
/// [`SitemapError`] if the bytes are not a whole sitemap.
pub fn parse_sitemap(bytes: &[u8]) -> Result<Sitemap, SitemapError> {
    let text = std::str::from_utf8(bytes)?.trim();
    if !text.contains("<urlset") {
        return Err(SitemapError::NotASitemap);
    }
    // a file that breaks off would pass for a shorter list of pages
    if !text.ends_with("</urlset>") {
        return Err(SitemapError::Truncated);
    }

    let mut sitemap = Sitemap::default();
    let mut seen = HashSet::new();
    for entry in text.split("<loc>").skip(1) {
        let (loc, _) = entry.split_once("</loc>").ok_or(SitemapError::Truncated)?;
        let url = loc.trim();
        let Some(path) = url.strip_prefix(CIGARS) else {
            continue;
        };
        if !seen.insert(url) {
            continue;
        }
        let pages = match kind(path) {
            Some(Kind::Cigar) => &mut sitemap.cigars,
            Some(Kind::Series) => &mut sitemap.series,
            None => &mut sitemap.unknown,
        };
        pages.push(url.to_owned());
    }
    Ok(sitemap)
}

enum Kind {
    Cigar,
    Series,
}

/// A cigar ends with `-<series>_<cigar>`, and a series with `-<series>`, e.g.
/// `davidoff-grand-cru-no-2-01180031_4682` and `davidoff-grand-cru-01180031`.
fn kind(path: &str) -> Option<Kind> {
    // a query, a fragment, an encoded text, or a segment that leads elsewhere could name a page
    // that `robots.txt` disallows
    let plain = !path.contains(|c: char| "?#&%<\\".contains(c) || c.is_whitespace())
        && path
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."));
    if !plain {
        return None;
    }
    let slug = path.rsplit('/').next()?;
    match slug.rsplit_once('_') {
        Some((series, cigar)) => (is_number(cigar) && is_series(series)).then_some(Kind::Cigar),
        None => is_series(slug).then_some(Kind::Series),
    }
}

/// If the slug is a name followed by the number of a series.
fn is_series(slug: &str) -> bool {
    slug.rsplit_once('-').is_some_and(|(name, number)| {
        !name.is_empty() && number.len() >= SERIES_DIGITS && is_number(number)
    })
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}
