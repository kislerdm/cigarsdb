//! The urls that the pages link, and the ones of the listing.
//!
//! Only links without a query are followed: `robots.txt` disallows the search, e.g. the next pages of
//! the articles of a brand under `/shop/suche`, and the filtered lists. The only query that is
//! requested is the page of the listing, `/zigarren?von=<offset>`, which `robots.txt` allows.

/// The site, whose German pages are read.
const SITE: &str = "https://www.cigarworld.de";

/// The shortest number of a series that the urls hold. It tells a series apart from a name that
/// ends with a number, e.g. "signature-2000".
const SERIES_DIGITS: usize = 5;

/// The number of articles of a page of the listing.
const PAGE_SIZE: u32 = 30;

/// What a link under the cigars leads to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A single cigar: the url ends with `-<series>_<cigar>`.
    Cigar(String),
    /// A series: the url ends with `-<series>`.
    Series(String),
    /// Anything else, e.g. cigarillos, accessories or a sampler, which are not read.
    Other,
}

/// The absolute url of a file of the site, e.g. of an image. Other links stay as written.
pub(super) fn absolute(href: &str) -> String {
    if href.starts_with('/') && !href.starts_with("//") {
        format!("{SITE}{href}")
    } else {
        href.to_owned()
    }
}

/// The absolute url of a page of the site. It identifies the page, hence it has no fragment.
pub(super) fn page(href: &str) -> Option<String> {
    let url = absolute(href);
    let path = url.strip_prefix(SITE)?;
    let valid = path.starts_with('/')
        && !path.contains(|c: char| matches!(c, '#' | '\\') || c.is_whitespace());
    valid.then_some(url)
}

/// The url of a page of the listing of the cigars, counted from 1. Its query `von` is the number
/// of articles on the pages before it.
#[must_use]
pub fn listing(page: u32) -> String {
    let offset = page.saturating_sub(1).saturating_mul(PAGE_SIZE);
    format!("{SITE}/zigarren?von={offset}")
}

/// The path of a page of the site, if the link may be followed.
fn path(href: &str) -> Option<&str> {
    let path = href.strip_prefix(SITE).unwrap_or(href).strip_prefix('/')?;
    // a query, a fragment, an encoded text, or a segment that leads elsewhere could name a page
    // that `robots.txt` disallows
    let plain = !path.contains(|c: char| "?#&=%<\\".contains(c) || c.is_whitespace())
        && path
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."));
    plain.then_some(path)
}

/// The url of a brand page, which is directly under the site, e.g. `/davidoff`.
pub(super) fn brand(href: &str) -> Option<String> {
    path(href)
        .filter(|path| !path.contains('/'))
        .map(|path| format!("{SITE}/{path}"))
}

/// The url of a page of a cigar, whatever its end is. Samplers have none.
pub(super) fn cigar(href: &str) -> Option<String> {
    let path = path(href)?;
    let cigars = path.strip_prefix("zigarren/")?;
    let slug = cigars.rsplit('/').next()?;
    let sampler = cigars.split('/').next() == Some("sampler")
        || slug.split(['-', '_']).any(|word| word == "sampler");
    (!sampler).then(|| format!("{SITE}/{path}"))
}

/// Tells the series apart from the single cigars that a brand page lists.
pub(super) fn target(href: &str) -> Target {
    let Some(url) = cigar(href) else {
        return Target::Other;
    };
    let slug = url.rsplit('/').next().unwrap_or_default();
    match slug.rsplit_once('_') {
        Some((series, cigar)) if is_number(cigar) && is_series(series) => Target::Cigar(url),
        None if is_series(slug) => Target::Series(url),
        _ => Target::Other,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_and_a_cigar_end_with_their_numbers() {
        for (href, path) in [
            ("/zigarren/kuba/regulares/a-01001_3", "a-01001_3"),
            (
                "https://www.cigarworld.de/zigarren/kuba/regulares/a-01001_3",
                "a-01001_3",
            ),
        ] {
            let url = format!("{SITE}/zigarren/kuba/regulares/{path}");
            assert_eq!(target(href), Target::Cigar(url));
        }
        assert_eq!(
            target("/zigarren/kuba/davidoff-signature-2000-01180011"),
            Target::Series(format!(
                "{SITE}/zigarren/kuba/davidoff-signature-2000-01180011"
            ))
        );
        assert_eq!(target("/zigarren/kuba/signature-2000"), Target::Other);
        assert_eq!(target("/zigarillos/kuba/a-90006257"), Target::Other);
    }

    #[test]
    fn a_page_of_the_site_has_an_absolute_url_without_a_fragment() {
        let url = format!("{SITE}/zigarren/kuba/a-01001_3");
        for href in ["/zigarren/kuba/a-01001_3", &url] {
            assert_eq!(page(href), Some(url.clone()), "{href}");
        }
        for href in [
            SITE,
            "https://www.cigarworld.de.example.com/a",
            "https://example.com/zigarren",
            "//example.com/zigarren",
            "zigarren/kuba",
            "/zigarren/kuba#a",
            "/zigarren/ku ba",
        ] {
            assert_eq!(page(href), None, "{href}");
        }
    }

    #[test]
    fn samplers_are_not_followed() {
        for href in [
            "/zigarren/sampler/davidoff-90003534",
            "/zigarren/sampler/kuba/partagas-90017354_57090",
            "/zigarren/nicaragua/horacio-sampler-90015667",
            "/zigarren/mexiko/te-amo-robusto-sampler-90008896_31437",
        ] {
            assert_eq!(cigar(href), None, "{href}");
            assert_eq!(target(href), Target::Other, "{href}");
        }
    }

    #[test]
    fn a_link_that_robots_txt_may_disallow_is_not_followed() {
        for href in [
            "/shop/suche?hersteller=Davidoff&von=30",
            "/zigarren/kuba/a-01001_3?phvon=15",
            "/zigarren?DMvon=10&DMbis=13&mySMKategorie=2",
            "/zigarren/kuba/a-01001_3?mySMKategorie=2",
            "/zigarren/kuba/filterKrit=2/a-01001_3",
            "/zigarren/../shop/suche",
            "/zigarren//a-01001_3",
            "//example.com/zigarren/a-01001_3",
            "https://example.com/zigarren/a-01001_3",
            "zigarren/a-01001_3",
            "#tab-pane-data",
        ] {
            assert_eq!(cigar(href), None, "{href}");
            assert_eq!(brand(href), None, "{href}");
        }
        assert_eq!(brand("/shop/suche"), None);
        assert_eq!(brand("/davidoff"), Some(format!("{SITE}/davidoff")));
    }
}
