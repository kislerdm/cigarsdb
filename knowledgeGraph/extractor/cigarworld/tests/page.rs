//! The saved pages of cigarworld.de, as records.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use extractor_cigarworld::{
    Aroma, Attributes, Brand, BrandEntry, Link, MagazineRating, Offer, PageError, Rating, Score,
    SeriesCigar, parse_brand, parse_brands, parse_cigar, parse_series,
};

const SITE: &str = "https://www.cigarworld.de";

const BRANDS: &[u8] = include_bytes!("fixtures/brands.html");
const DAVIDOFF: &[u8] = include_bytes!("fixtures/brand-davidoff.html");
const DIESEL: &[u8] = include_bytes!("fixtures/brand-diesel.html");
const GRAND_CRU: &[u8] = include_bytes!("fixtures/series-davidoff-grand-cru.html");
const NO_2: &[u8] = include_bytes!("fixtures/cigar-davidoff-grand-cru-no-2.html");
const ROBUSTO: &[u8] = include_bytes!("fixtures/cigar-diesel.html");
const BLONDIE: &[u8] = include_bytes!("fixtures/cigar-drew-estate-acid-blondie.html");

fn url(path: &str) -> String {
    format!("{SITE}{path}")
}

// the expected values of the optional fields
#[allow(clippy::unnecessary_wraps)]
fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

fn link(path: &str, name: &str) -> Link {
    Link {
        url: url(path),
        name: some(name),
    }
}

fn names(links: &[Link]) -> Vec<&str> {
    links.iter().filter_map(|l| l.name.as_deref()).collect()
}

#[test]
fn the_brand_list_links_every_brand() {
    let list = parse_brands(BRANDS).unwrap();

    assert_eq!(list.count, Some(373));
    assert_eq!(list.brands.len(), 373);
    assert_eq!(list.left_out, Vec::<String>::new());
    assert_eq!(
        list.brands[0],
        BrandEntry {
            url: url("/1502"),
            name: some("1502"),
            products: Some(40),
            image: some("https://www.cigarworld.de/bilder/brands/1502_250.jpg"),
        }
    );
    assert!(list.brands.iter().any(|b| b.url == url("/davidoff")));
    assert!(list.brands.iter().any(|b| b.url == url("/Colon_Angebote")));
}

#[test]
fn a_brand_has_its_information_and_series() {
    let brand = parse_brand(DIESEL).unwrap();

    let teaser = brand.teaser.as_deref().unwrap();
    assert!(teaser.starts_with("Die Marke Diesel ist eine Eigenmarke von Cigars International,"));
    assert!(
        teaser.ends_with("3.000 Kisten limitierten Crucible Zigarren."),
        "{teaser}"
    );
    let description = brand.description.as_deref().unwrap();
    assert!(description.starts_with("Diesel Zigarren: Aus der Hand echter Experten\n"));
    assert!(description.ends_with("Wenn das keine Einladung für Genießer ist!"));
    assert!(!description.contains("Inhalt:"));
    assert_eq!(
        Brand {
            teaser: None,
            description: None,
            ..brand
        },
        Brand {
            url: url("/diesel"),
            name: "Diesel".to_owned(),
            title: some("Diesel – Zigarren"),
            logo: some("https://www.cigarworld.de/bilder/brands/diesel_100.jpeg"),
            teaser: None,
            description: None,
            articles: Some(2),
            pages: 1,
            series: vec![
                link(
                    "/zigarren/nicaragua/diesel-barrel-aged-90016192",
                    "Diesel Barrel Aged"
                ),
                link(
                    "/zigarren/nicaragua/diesel-cask-aged-90016191",
                    "Diesel Cask Aged"
                ),
            ],
            cigars: vec![],
            left_out: vec![],
        }
    );
}

#[test]
fn a_brand_page_lists_only_the_first_of_its_articles() {
    let brand = parse_brand(DAVIDOFF).unwrap();

    assert_eq!(brand.url, url("/davidoff"));
    assert_eq!(brand.name, "Davidoff");
    assert_eq!((brand.articles, brand.pages), (Some(35), 2));
    assert_eq!(
        names(&brand.series),
        [
            "Davidoff Signature",
            "Davidoff Grand Cru",
            "Davidoff Nicaragua",
            "Davidoff Limited Editions",
            "Davidoff Winston Churchill",
            "Davidoff Aniversario",
            "Davidoff Escurio",
            "Davidoff Millennium",
            "Davidoff Winston Churchill The Late Hour",
            "Davidoff Yamasa",
            "Davidoff Oro Blanco",
            "Davidoff Maduro",
            "Davidoff Royal",
            "Davidoff Puro Dominicano",
            "Davidoff Year Of The",
        ]
    );
    // a cigar that the brand lists itself, besides its series
    assert_eq!(
        brand.cigars,
        [link(
            "/zigarren/dominikanische-republik/davidoff-winston-churchill-limited-edition-2025-churchill-90014346_59393",
            "Davidoff Winston Churchill Limited Edition 2025 (Churchill)"
        )]
    );
    // cigarillos, tobacco, accessories and samplers
    assert_eq!(brand.left_out.len(), 14);
    for left_out in [
        "/zigarillos/dominikanische-republik/davidoff-90006257",
        "/tabak/pfeifentabak/davidoff-pfeifentabak-90002039",
        "/zigarren/sampler/davidoff-90003534",
        "/zigarrenzubehoer/schneider/davidoff-schere-02012093",
    ] {
        assert!(brand.left_out.iter().any(|l| l == left_out), "{left_out}");
    }
    assert!(brand.description.is_some());
}

#[test]
fn a_series_has_its_information_and_every_cigar_also_the_sold_out_ones() {
    let series = parse_series(GRAND_CRU).unwrap();

    assert_eq!(
        series.url,
        url("/zigarren/dominikanische-republik/davidoff-grand-cru-01180031")
    );
    assert_eq!(series.name, "Davidoff Grand Cru");
    assert_eq!(series.brand, Some(link("/davidoff", "Davidoff")));
    assert_eq!(series.country, some("Dominikanische Republik"));
    let description = series.description.as_deref().unwrap();
    assert!(description.starts_with("Die ursprünglich fünf Formate (No. 1 bis No. 5)"));
    assert_eq!(
        series.image,
        some("https://www.cigarworld.de/bilder/1625_0_166411.jpg")
    );
    assert_eq!(series.articles, Some(8));
    assert_eq!(series.ratings, Some(231));
    assert_eq!(series.listed_since, some("18.01.2005"));
    let cigar = |slug: &str, name: &str, sold_out| SeriesCigar {
        url: url(&format!(
            "/zigarren/dominikanische-republik/davidoff-grand-cru-{slug}"
        )),
        name: some(name),
        sold_out,
    };
    assert_eq!(
        series.cigars,
        [
            cigar("no-2-01180031_4682", "No. 2", false),
            cigar("no-5-01180031_4685", "No. 5", false),
            cigar("robusto-01180031_34727", "Robusto", false),
            cigar("toro-01180031_34728", "Toro", false),
            cigar("no-1-01180031_4681", "No. 1", true),
            cigar("no-3-01180031_4683", "No. 3", true),
            cigar(
                "no-3-rudi-assauer-edition-01180031_39399",
                "No. 3 Rudi Assauer Edition",
                true
            ),
            cigar("no-4-01180031_4684", "No. 4", true),
        ]
    );
    assert_eq!(series.left_out, Vec::<String>::new());
}

#[test]
#[allow(clippy::too_many_lines)] // one assertion per field
fn a_cigar_has_every_information_of_its_page() {
    let cigar = parse_cigar(NO_2).unwrap();

    assert_eq!(
        cigar.url,
        url("/zigarren/dominikanische-republik/davidoff-grand-cru-no-2-01180031_4682")
    );
    assert_eq!(cigar.name, "Davidoff Grand Cru No. 2");
    assert_eq!(cigar.variant, some("No. 2"));
    assert_eq!(cigar.brand, Some(link("/davidoff", "Davidoff")));
    assert_eq!(
        cigar.series,
        Some(link(
            "/zigarren/dominikanische-republik/davidoff-grand-cru-01180031",
            "Grand Cru"
        ))
    );
    assert_eq!(cigar.country, some("Dominikanische Republik"));
    assert_eq!(
        cigar.images,
        ["40293", "71111", "39525", "39529", "39533"]
            .map(|id| url(&format!("/bilder/detail/big2048/1625_4682_{id}.jpg")))
    );
    assert_eq!(cigar.badges, Vec::<String>::new());
    assert_eq!(cigar.description, None);
    assert_eq!(
        cigar.attributes,
        Attributes {
            sku: some("01147002"),
            listed_since: some("21.03.2005"),
            brand: some("Davidoff"),
            manufacture: some("TAM"),
            length: some("5.625 inches / 14.29 cm"),
            format: None,
            flavoured: some("Nein"),
            ring_gauge: some("43 / 1.71 cm"),
            wrapper_country: some("Ecuador"),
            wrapper_leaf: some("Connecticut"),
            wrapper_property: some("Shade"),
            binder_country: some("Dominikanische Republik"),
            binder_leaf: some("Piloto"),
            filler_country: some("Dominikanische Republik"),
            filler_leaf: None,
            box_pressed: some("Nein"),
            factory: some("Tabadom (Davidoff)"),
        }
    );
    let offer = |price: &str, quantity: &str| Offer {
        price: some(price),
        currency: some("EUR"),
        quantity: some(quantity),
        availability: some("http://schema.org/InStock"),
        gtin: some("7623500673395 / 7623500673388"),
    };
    assert_eq!(
        cigar.offers,
        [
            offer("21.40", "1"),
            offer("103.79", "5"),
            offer("518.95", "25")
        ]
    );
    assert_eq!(
        cigar.rating,
        Some(Rating {
            value: some("7"),
            best: some("8"),
            worst: some("1"),
            count: some("49"),
        })
    );
    let score = |label: &str, value: &str| Score {
        label: label.to_owned(),
        value: some(value),
        count: some("49 Bewertungen"),
    };
    assert_eq!(
        cigar.scores,
        [
            score("Preis/Leistung", "4"),
            score("Qualität", "7"),
            score("Stärke", "4")
        ]
    );
    assert_eq!(
        cigar.aroma,
        Some(Aroma {
            heading: some("Durchschnittliche Aromabewertung (49)"),
            content: some("634263423344"),
            props: some("47466766"),
        })
    );
    assert_eq!(cigar.magazine_ratings.len(), 4);
    assert_eq!(
        cigar.magazine_ratings[0],
        MagazineRating {
            magazine: some("CigarClan"),
            lines: ["Aroma: 3", "Stärke: 2", "Rauchdauer: 40-60"]
                .map(str::to_owned)
                .to_vec(),
            issue: some("Ausgabe: 01/2015"),
            text: None,
        }
    );
    let text = cigar.magazine_ratings[2].text.as_deref().unwrap();
    assert!(text.starts_with("Colorado Claro, glänzend,"), "{text}");
    assert!(text.ends_with("Geschmack: Ausgewogene Aromenstruktur mit Bittertönen."));
    assert!(
        cigar
            .importer
            .unwrap()
            .starts_with("Davidoff Deutschland GmbH, Wendenstr. 377, 20537 Hamburg,")
    );
    assert_eq!(cigar.unread, BTreeSet::new());
}

#[test]
fn a_cigar_has_its_format_and_filler_leaf_if_the_page_names_them() {
    let cigar = parse_cigar(ROBUSTO).unwrap();

    assert_eq!(cigar.name, "Diesel Barrel Aged Robusto");
    assert_eq!(cigar.country, some("Nicaragua"));
    assert_eq!(cigar.attributes.format, some("Robusto"));
    assert_eq!(cigar.attributes.binder_country, some("Mexiko"));
    assert_eq!(cigar.attributes.binder_leaf, some("San Andrés"));
    assert_eq!(
        cigar.attributes.filler_leaf,
        some("Condega, Jalapa, Ometepe")
    );
    assert_eq!(cigar.attributes.wrapper_leaf, None);
    // the badges of the other cigars of the page are not the ones of this one
    assert_eq!(cigar.badges, Vec::<String>::new());
    assert_eq!(cigar.magazine_ratings[0].magazine, some("Cigar Journal"));
    assert_eq!(cigar.unread, BTreeSet::new());
}

#[test]
fn a_cigar_that_is_not_made_anymore_keeps_its_offers_and_badges() {
    let cigar = parse_cigar(BLONDIE).unwrap();

    assert_eq!(cigar.variant, some("Blondie (Blue Line)"));
    assert_eq!(cigar.badges, ["Restbestand", "Auslaufartikel"]);
    assert_eq!(cigar.attributes.flavoured, some("Ja"));
    assert_eq!(cigar.attributes.factory, None);
    assert_eq!(cigar.attributes.wrapper_country, None);
    let offers: Vec<_> = cigar
        .offers
        .iter()
        .map(|o| (o.quantity.as_deref(), o.availability.as_deref(), &o.gtin))
        .collect();
    assert_eq!(
        offers,
        [
            (Some("1"), Some("http://schema.org/OutOfStock"), &None),
            (Some("40"), Some("http://schema.org/Discontinued"), &None),
        ]
    );
    assert_eq!(cigar.magazine_ratings, []);
    let description = cigar.description.unwrap();
    assert!(description.starts_with("Drew Estate hat sich im Laufe der Jahre"));
    assert!(description.contains("\nDie Drew Estate Acid Blondie ist eine gewagte Zigarre"));
}

/// The user reviews, and with them the names of the members, are not read.
#[test]
fn the_user_reviews_are_not_read() {
    let page = std::str::from_utf8(NO_2).unwrap();
    let (before, rest) = page.split_once("class=\"pheintragliste\"").unwrap();
    let (reviews, after) = rest.split_once("id=\"tab-pane-magazinrating\"").unwrap();
    // every element of the reviews gets a text that no record may hold
    let page = format!(
        "{before}class=\"pheintragliste\"{}id=\"tab-pane-magazinrating\"{after}",
        reviews.replace("</", "MEMBER</")
    );

    let cigar = parse_cigar(page.as_bytes()).unwrap();

    assert!(!format!("{cigar:?}").contains("MEMBER"));
    assert_eq!(cigar, parse_cigar(NO_2).unwrap());
}

#[test]
fn an_unknown_attribute_is_reported() {
    let page = String::from_utf8(NO_2.to_vec())
        .unwrap()
        .replace(">Boxpressed<", ">Reifung<");

    let cigar = parse_cigar(page.as_bytes()).unwrap();

    assert_eq!(cigar.unread, BTreeSet::from(["Reifung".to_owned()]));
    assert_eq!(cigar.attributes.box_pressed, None);
}

#[test]
fn a_page_of_another_kind_is_an_error() {
    for page in [BRANDS, DIESEL, GRAND_CRU] {
        assert!(matches!(parse_cigar(page), Err(PageError::Missing(_))));
    }
    for page in [BRANDS, DIESEL, NO_2] {
        assert!(matches!(parse_series(page), Err(PageError::Missing(_))));
    }
    for page in [BRANDS, GRAND_CRU, NO_2] {
        assert!(matches!(parse_brand(page), Err(PageError::Missing(_))));
    }
    for page in [DIESEL, GRAND_CRU, NO_2] {
        assert!(matches!(parse_brands(page), Err(PageError::Missing(_))));
    }
}

#[test]
fn bytes_that_are_not_text_are_an_error() {
    assert!(matches!(
        parse_cigar(&[0xff, 0xfe]),
        Err(PageError::Encoding(_))
    ));
}

#[test]
fn malformed_structured_data_of_a_cigar_is_an_error() {
    let page = String::from_utf8(NO_2.to_vec())
        .unwrap()
        .replace("\"@type\": \"Product\"", "\"@type\": ");

    assert!(matches!(
        parse_cigar(page.as_bytes()),
        Err(PageError::Data(_))
    ));
}

/// Only the title and the canonical link make a page the one of a cigar: whatever else is missing
/// gives no value.
#[test]
fn a_cigar_page_without_information_gives_no_values() {
    let page = format!(
        r#"<link rel="canonical" href="{SITE}/zigarren/kuba/a-01001_1">
        <div class="VariantTitle"><h1> A </h1></div>
        <div class="VariantInfo">
          <div class="VariantInfo-item">
            <div class="VariantInfo-itemName">Format</div>
            <div class="VariantInfo-itemValue"> </div>
          </div>
        </div>"#
    );

    let cigar = parse_cigar(page.as_bytes()).unwrap();

    assert_eq!(cigar.name, "A");
    assert_eq!(cigar.attributes, Attributes::default());
    assert_eq!(
        (cigar.brand, cigar.series, cigar.country),
        (None, None, None)
    );
    assert_eq!((cigar.variant, cigar.description), (None, None));
    assert_eq!(
        (cigar.rating, cigar.aroma, cigar.importer),
        (None, None, None)
    );
    assert!(cigar.offers.is_empty() && cigar.images.is_empty() && cigar.scores.is_empty());
}
