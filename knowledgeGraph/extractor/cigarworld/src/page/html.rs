//! Reading of the elements of a page with CSS selectors.

use scraper::{ElementRef, Html, Selector};

use super::{Link, PageError, url};

/// Elements that start a new line of a text.
const BLOCKS: [&str; 16] = [
    "br",
    "div",
    "figcaption",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "li",
    "p",
    "table",
    "tr",
    "ul",
];

/// Classes of the navigation of a description: its table of contents, and the link "Weiterlesen"
/// to it.
const NAVIGATION: [&str; 2] = ["tableofcontents", "contentpage__more"];

/// A parsed page.
pub(super) struct Document(Html);

impl Document {
    pub(super) fn new(bytes: &[u8]) -> Result<Self, PageError> {
        Ok(Self(Html::parse_document(std::str::from_utf8(bytes)?)))
    }

    pub(super) fn root(&self) -> ElementRef<'_> {
        self.0.root_element()
    }

    /// The url that the page gives itself, which has to be one of the site.
    pub(super) fn canonical(&self) -> Result<String, PageError> {
        first(self.root(), "link[rel=canonical]")?
            .and_then(|link| url::page(&attribute(link, "href")?))
            .ok_or(PageError::Missing("canonical link"))
    }

    /// The links of the breadcrumbs of the page.
    pub(super) fn breadcrumbs(&self) -> Result<Vec<(String, Option<String>)>, PageError> {
        Ok(all(self.root(), ".breadcrumbs a[href]")?
            .into_iter()
            .filter_map(|a| Some((attribute(a, "href")?, text(a))))
            .collect())
    }

    /// The name that the breadcrumbs give to the page itself, whose url is `canonical`: they end
    /// with it. It is the name of a series without its brand, or of a cigar without its series.
    pub(super) fn own_name(&self, canonical: &str) -> Result<Option<String>, PageError> {
        Ok(self
            .breadcrumbs()?
            .pop()
            .filter(|(href, _)| url::absolute(href) == canonical)
            .and_then(|(_, name)| name))
    }

    /// The country that the breadcrumbs name: `/zigarren/<country>`.
    pub(super) fn country(&self) -> Result<Option<String>, PageError> {
        Ok(self
            .breadcrumbs()?
            .into_iter()
            .find(|(href, _)| {
                // a series, which may be without a country, ends with its number
                href.strip_prefix("/zigarren/").is_some_and(|country| {
                    !country.contains('/') && !country.ends_with(|c: char| c.is_ascii_digit())
                })
            })
            .and_then(|(_, name)| name))
    }
}

fn selector(css: &'static str) -> Result<Selector, PageError> {
    Selector::parse(css).map_err(|_| PageError::Selector(css))
}

/// The elements under `element` that match, in the order of the page.
pub(super) fn all<'a>(
    element: ElementRef<'a>,
    css: &'static str,
) -> Result<Vec<ElementRef<'a>>, PageError> {
    let selector = selector(css)?;
    Ok(element.select(&selector).collect())
}

pub(super) fn first<'a>(
    element: ElementRef<'a>,
    css: &'static str,
) -> Result<Option<ElementRef<'a>>, PageError> {
    let selector = selector(css)?;
    Ok(element.select(&selector).next())
}

/// The value of an attribute, unless it is blank.
pub(super) fn attribute(element: ElementRef<'_>, name: &str) -> Option<String> {
    non_blank(element.value().attr(name)?)
}

pub(super) fn non_blank(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The text of the element on one line, unless it is blank.
pub(super) fn text(element: ElementRef<'_>) -> Option<String> {
    non_blank(&lines(element).join(" "))
}

/// The text of the element with one line per paragraph, unless it is blank.
pub(super) fn paragraphs(element: ElementRef<'_>) -> Option<String> {
    non_blank(&lines(element).join("\n"))
}

pub(super) fn first_text(
    element: ElementRef<'_>,
    css: &'static str,
) -> Result<Option<String>, PageError> {
    Ok(first(element, css)?.and_then(text))
}

pub(super) fn first_attribute(
    element: ElementRef<'_>,
    css: &'static str,
    name: &str,
) -> Result<Option<String>, PageError> {
    Ok(first(element, css)?.and_then(|found| attribute(found, name)))
}

/// A link with the attribute `title` as the name.
pub(super) fn titled_link(element: ElementRef<'_>, url: String) -> Link {
    Link {
        url,
        name: attribute(element, "title"),
    }
}

/// The number at the start of a text, e.g. 35 of "35 Artikel gefunden". A dot separates thousands.
pub(super) fn leading_number(text: &str) -> Option<u32> {
    let end = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    text[..end].replace('.', "").parse().ok()
}

fn lines(element: ElementRef<'_>) -> Vec<String> {
    let mut lines = vec![String::new()];
    collect(element, &mut lines);
    lines
        .iter()
        // only the white space of the source is collapsed: a no-break space is a part of the text
        .map(|line| line.split_ascii_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

/// If the element has no text for the reader.
fn is_skipped(element: ElementRef<'_>) -> bool {
    let element = element.value();
    matches!(element.name(), "script" | "style" | "noscript" | "template")
        || element.classes().any(|class| NAVIGATION.contains(&class))
}

fn collect(element: ElementRef<'_>, lines: &mut Vec<String>) {
    for child in element.children() {
        if let Some(text) = child.value().as_text() {
            if let Some(line) = lines.last_mut() {
                line.push_str(text);
            }
        } else if let Some(child) = ElementRef::wrap(child) {
            if is_skipped(child) {
                continue;
            }
            let block = BLOCKS.contains(&child.value().name());
            if block {
                lines.push(String::new());
            }
            collect(child, lines);
            if block {
                lines.push(String::new());
            }
        }
    }
}
