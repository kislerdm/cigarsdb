//! The page of a single cigar, e.g. `/zigarren/<country>/<name>-<series>_<cigar>`.
//!
//! The section of the user ratings is only read for its averages, never for the reviews.

use std::collections::BTreeSet;

use scraper::ElementRef;
use serde_json::Value;

use super::html::{
    Document, all, attribute, first, first_attribute, first_text, non_blank, paragraphs, text,
    titled_link,
};
use super::{Link, PageError, url};

/// A single cigar.
#[derive(Debug, PartialEq, Eq)]
pub struct Cigar {
    /// Url of the page.
    pub url: String,
    /// Full name, which starts with the names of the brand and of the series.
    pub name: String,
    /// Name within the series, i.e. of the vitola, from the breadcrumbs.
    pub variant: Option<String>,
    /// The brand and its page.
    pub brand: Option<Link>,
    /// The series and its page.
    pub series: Option<Link>,
    /// Country that the breadcrumbs name.
    pub country: Option<String>,
    /// Images of the cigar and of its packages.
    pub images: Vec<String>,
    /// Marks of the site, e.g. "Auslaufartikel", each once.
    pub badges: Vec<String>,
    /// Text about the cigar, one line per paragraph.
    pub description: Option<String>,
    /// The attributes of the tab "Infos und Fakten".
    pub attributes: Attributes,
    /// The prices of the packages.
    pub offers: Vec<Offer>,
    /// The average of the ratings of the users.
    pub rating: Option<Rating>,
    /// The averages of the ratings of the users per criterion.
    pub scores: Vec<Score>,
    /// The average of the ratings of the flavours.
    pub aroma: Option<Aroma>,
    /// The ratings of magazines.
    pub magazine_ratings: Vec<MagazineRating>,
    /// The importer to Germany.
    pub importer: Option<String>,
    /// Names of the attributes that are not read.
    pub unread: BTreeSet<String>,
}

/// The attributes of a [`Cigar`], each as written.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Attributes {
    /// "Artikelnummer (SKU)".
    pub sku: Option<String>,
    /// "Im Sortiment seit".
    pub listed_since: Option<String>,
    /// "Marke".
    pub brand: Option<String>,
    /// "Herstellungsart", e.g. "TAM" for made entirely by hand.
    pub manufacture: Option<String>,
    /// Title of the image of "Herstellungsart", which spells it out and names the filler, e.g.
    /// "Herstellungsart Totalmente a mano - (longfiller)".
    pub manufacture_name: Option<String>,
    /// "Länge" in both units, e.g. "5.625 inches / 14.29 cm".
    pub length: Option<String>,
    /// "Format".
    pub format: Option<String>,
    /// "Aromatisiert".
    pub flavoured: Option<String>,
    /// "Ringmaß / Durchmesser", e.g. "43 / 1.71 cm".
    pub ring_gauge: Option<String>,
    /// "Deckblatt Land".
    pub wrapper_country: Option<String>,
    /// "Deckblatt Sorte".
    pub wrapper_leaf: Option<String>,
    /// "Deckblatt Eigenschaft".
    pub wrapper_property: Option<String>,
    /// "Umblatt Land".
    pub binder_country: Option<String>,
    /// "Umblatt Sorte".
    pub binder_leaf: Option<String>,
    /// "Einlage Land".
    pub filler_country: Option<String>,
    /// "Einlage Sorte".
    pub filler_leaf: Option<String>,
    /// "Boxpressed".
    pub box_pressed: Option<String>,
    /// "Tabacalera".
    pub factory: Option<String>,
}

impl Attributes {
    /// The field of the attribute with the label of the page.
    fn field(&mut self, label: &str) -> Option<&mut Option<String>> {
        Some(match label {
            "Artikelnummer (SKU)" => &mut self.sku,
            "Im Sortiment seit" => &mut self.listed_since,
            "Marke" => &mut self.brand,
            "Herstellungsart" => &mut self.manufacture,
            "Länge" => &mut self.length,
            "Format" => &mut self.format,
            "Aromatisiert" => &mut self.flavoured,
            "Ringmaß / Durchmesser" => &mut self.ring_gauge,
            "Deckblatt Land" => &mut self.wrapper_country,
            "Deckblatt Sorte" => &mut self.wrapper_leaf,
            "Deckblatt Eigenschaft" => &mut self.wrapper_property,
            "Umblatt Land" => &mut self.binder_country,
            "Umblatt Sorte" => &mut self.binder_leaf,
            "Einlage Land" => &mut self.filler_country,
            "Einlage Sorte" => &mut self.filler_leaf,
            "Boxpressed" => &mut self.box_pressed,
            "Tabacalera" => &mut self.factory,
            _ => return None,
        })
    }
}

/// The price of a package.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Offer {
    /// Price of the package, e.g. "21.40".
    pub price: Option<String>,
    /// Currency of the price.
    pub currency: Option<String>,
    /// Number of cigars of the package.
    pub quantity: Option<String>,
    /// Availability as a url of schema.org.
    pub availability: Option<String>,
    /// Bar codes, which the site may list together.
    pub gtin: Option<String>,
}

/// The average of the ratings of the users.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Rating {
    /// The average.
    pub value: Option<String>,
    /// The best possible rating.
    pub best: Option<String>,
    /// The worst possible rating.
    pub worst: Option<String>,
    /// Number of ratings.
    pub count: Option<String>,
}

/// The average of the ratings of one criterion.
#[derive(Debug, PartialEq, Eq)]
pub struct Score {
    /// The criterion, e.g. "Stärke".
    pub label: String,
    /// The average, of 8.
    pub value: Option<String>,
    /// Number of ratings, e.g. "49 Bewertungen".
    pub count: Option<String>,
}

/// The average of the charts of the flavours that the users rated. The page draws it with a script,
/// and does not name the values. The charts of the single reviews are not read.
#[derive(Debug, PartialEq, Eq)]
pub struct Aroma {
    /// Title of the chart, which names the number of ratings.
    pub heading: Option<String>,
    /// The attribute `data-content` of the chart: a digit per flavour.
    pub content: Option<String>,
    /// The attribute `data-props` of the chart.
    pub props: Option<String>,
}

/// The rating of a magazine.
#[derive(Debug, PartialEq, Eq)]
pub struct MagazineRating {
    /// Name of the magazine.
    pub magazine: Option<String>,
    /// The points, e.g. "95" of "Punkte: 95".
    pub points: Option<String>,
    /// The other ratings, e.g. "Stärke: 3/5".
    pub lines: Vec<String>,
    /// The issue, e.g. "01/2015" of "Ausgabe: 01/2015".
    pub issue: Option<String>,
    /// The review of the magazine.
    pub text: Option<String>,
}

/// Reads the page of a cigar.
///
/// # Errors
///
/// [`PageError`] if the bytes are not the page of a cigar.
pub fn parse_cigar(bytes: &[u8]) -> Result<Cigar, PageError> {
    let document = Document::new(bytes)?;
    let root = document.root();
    let name =
        first_text(root, ".VariantTitle h1")?.ok_or(PageError::Missing("name of the cigar"))?;
    if first(root, ".VariantInfo")?.is_none() {
        return Err(PageError::Missing("attributes of the cigar"));
    }
    let canonical = document.canonical()?;
    let breadcrumbs = document.breadcrumbs()?;

    let brand = first(root, "a.VariantTitle-titlebrand[href]")?.and_then(|a| {
        let url = url::brand(&attribute(a, "href")?)?;
        Some(titled_link(a, url))
    });
    let series = first_attribute(root, ".SeriesProducts-more a[href]", "href")?.and_then(|href| {
        Some(Link {
            url: url::cigar(&href)?,
            name: breadcrumbs
                .iter()
                .find(|(crumb, _)| *crumb == href)
                .and_then(|(_, name)| name.clone()),
        })
    });
    let variant = document.own_name(&canonical)?;

    let mut images = Vec::new();
    for image in all(root, ".variant__gallery-full img[src]")? {
        push_new(
            &mut images,
            attribute(image, "src").map(|src| url::absolute(&src)),
        );
    }
    let mut badges = Vec::new();
    for badge in all(root, ".variant__gallery .product-badge")? {
        push_new(&mut badges, text(badge));
    }
    let (attributes, unread) = attributes(root)?;
    let (offers, rating) = product(root)?;

    Ok(Cigar {
        url: canonical,
        name,
        variant,
        brand,
        series,
        country: document.country()?,
        images,
        badges,
        description: first(root, "#tab-pane-description")?.and_then(paragraphs),
        attributes,
        offers,
        rating,
        scores: scores(root)?,
        aroma: aroma(root)?,
        magazine_ratings: magazine_ratings(root)?,
        importer: importer(root)?,
        unread,
    })
}

fn push_new(values: &mut Vec<String>, value: Option<String>) {
    if let Some(value) = value
        && !values.contains(&value)
    {
        values.push(value);
    }
}

/// The attributes, and the labels of the ones that are not read.
fn attributes(root: ElementRef<'_>) -> Result<(Attributes, BTreeSet<String>), PageError> {
    let mut attributes = Attributes::default();
    let mut unread = BTreeSet::new();
    for item in all(root, ".VariantInfo-item")? {
        let Some(label) = first_text(item, ".VariantInfo-itemName")? else {
            continue;
        };
        let value = first_text(item, ".VariantInfo-itemValue")?;
        if let Some(name) = first_attribute(item, "img.herstellungsart", "title")? {
            attributes.manufacture_name.get_or_insert(name);
        }
        match attributes.field(&label) {
            Some(field) if field.is_none() => *field = value,
            // unknown, or stated twice: only the first value is kept
            _ => {
                unread.insert(label);
            }
        }
    }
    Ok((attributes, unread))
}

/// The offers and the rating of the structured data `Product` of the page.
fn product(root: ElementRef<'_>) -> Result<(Vec<Offer>, Option<Rating>), PageError> {
    for script in all(root, "script[type='application/ld+json']")? {
        let data: Value = serde_json::from_str(&script.text().collect::<String>())?;
        let Some(product) = items(&data).find(|item| item["@type"] == "Product") else {
            continue;
        };
        let offers = items(&product["offers"])
            .filter(|offer| offer.is_object())
            .map(|offer| Offer {
                price: value(&offer["price"]),
                currency: value(&offer["priceCurrency"]),
                quantity: value(&offer["priceSpecification"]["eligibleQuantity"]),
                availability: value(&offer["availability"]),
                gtin: value(&offer["gtin13"]),
            })
            .collect();
        let rating = &product["aggregateRating"];
        let rating = rating.is_object().then(|| Rating {
            value: value(&rating["ratingValue"]),
            best: value(&rating["bestRating"]),
            worst: value(&rating["worstRating"]),
            count: value(&rating["ratingCount"]),
        });
        return Ok((offers, rating));
    }
    Ok((Vec::new(), None))
}

/// The entries of a list, or the value itself if it is not one.
fn items(data: &Value) -> impl Iterator<Item = &Value> {
    match data {
        Value::Array(items) => items.as_slice(),
        item => std::slice::from_ref(item),
    }
    .iter()
}

/// A text or a number as written.
fn value(data: &Value) -> Option<String> {
    match data {
        Value::String(text) => non_blank(text),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn scores(root: ElementRef<'_>) -> Result<Vec<Score>, PageError> {
    let mut scores = Vec::new();
    for criterion in all(root, ".bewertungverteilung")? {
        let Some(label) = first_text(criterion, "h3")? else {
            continue;
        };
        scores.push(Score {
            label,
            value: first_text(criterion, ".averageRating .number")?,
            count: first_text(criterion, ".averageRating .count")?,
        });
    }
    Ok(scores)
}

fn aroma(root: ElementRef<'_>) -> Result<Option<Aroma>, PageError> {
    let Some(chart) = first(root, "#tab-pane-tasting canvas.aromaimg")? else {
        return Ok(None);
    };
    Ok(Some(Aroma {
        heading: first_text(root, "#tab-pane-tasting p")?,
        content: attribute(chart, "data-content"),
        props: attribute(chart, "data-props"),
    }))
}

fn magazine_ratings(root: ElementRef<'_>) -> Result<Vec<MagazineRating>, PageError> {
    let modals = all(root, "div.modal[id]")?;
    let mut ratings = Vec::new();
    for rating in all(root, "div.magazinbewertung")? {
        // the review is in a window that the rating opens
        let target = first_attribute(rating, "[data-target]", "data-target")?;
        let modal = target.as_deref().and_then(|target| {
            let id = target.strip_prefix('#')?;
            modals.iter().find(|modal| modal.value().id() == Some(id))
        });
        let mut points = None;
        let mut lines = Vec::new();
        for line in all(rating, ".magazinbewertung__rating li")? {
            let Some(line) = text(line) else {
                continue;
            };
            match line.strip_prefix("Punkte:").and_then(non_blank) {
                Some(value) if points.is_none() => points = Some(value),
                _ => lines.push(line),
            }
        }
        ratings.push(MagazineRating {
            magazine: first_attribute(rating, ".magazinbewertung__logo img", "alt")?,
            points,
            lines,
            issue: first_text(rating, ".magazinbewertung__ausgabe")?
                .and_then(|issue| non_blank(issue.strip_prefix("Ausgabe:").unwrap_or(&issue))),
            text: match modal {
                Some(modal) => first(*modal, ".description")?.and_then(paragraphs),
                None => None,
            },
        });
    }
    Ok(ratings)
}

/// The text of the tab "Pflichtangaben" without its heading "Importeur".
fn importer(root: ElementRef<'_>) -> Result<Option<String>, PageError> {
    let Some(tab) = first(root, "#tab-pane-pflichtangaben")? else {
        return Ok(None);
    };
    Ok(paragraphs(tab).and_then(|text| {
        let importer = text.strip_prefix("Importeur")?;
        non_blank(importer)
    }))
}
