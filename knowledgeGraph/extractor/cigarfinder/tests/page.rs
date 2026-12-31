//! The parsing of one page of products of the cigarfinder.com API.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use extractor_cigarfinder::{Page, PageError, Product, RecordError, Specifications, parse_page};

const PAGE: &[u8] = include_bytes!("fixtures/products.json");

fn fixture() -> Page {
    parse_page(PAGE).unwrap()
}

fn product(id: u64) -> Product {
    fixture()
        .products
        .into_iter()
        .find(|product| product.id == Some(id))
        .unwrap()
}

/// Parses a page that holds the given records.
fn parse_records(records: &str) -> Page {
    let page = format!(r#"{{"products": {records}, "count": 7}}"#);
    parse_page(page.as_bytes()).unwrap()
}

#[allow(clippy::unnecessary_wraps)] // shortens the expected records
fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

fn names(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

#[test]
fn parses_every_record_of_the_fixture() {
    let page = fixture();

    assert_eq!(page.count, 108_062);
    assert_eq!(page.products.len(), 15);
    assert!(page.rejected.is_empty(), "{:?}", page.rejected);
}

/// Guards against a misspelled field name: all the fields are optional, so it would go unnoticed.
#[test]
fn reads_every_field_as_often_as_the_fixture_holds_it() {
    let products = fixture().products;
    let count =
        |held: fn(&Product) -> bool| products.iter().filter(|product| held(product)).count();

    assert_eq!(count(|p| p.id.is_some()), 15);
    assert_eq!(count(|p| p.link.is_some()), 15);
    assert_eq!(count(|p| p.name.is_some()), 15);
    assert_eq!(count(|p| p.title.is_some()), 15);
    assert_eq!(count(|p| p.brand_name.is_some()), 15);
    assert_eq!(count(|p| p.description.is_some()), 15);
    assert_eq!(count(|p| p.price.is_some()), 15);
    assert_eq!(count(|p| p.seller.is_some()), 15);
    assert_eq!(count(|p| p.quantity.is_some()), 8);
    assert_eq!(count(|p| p.refreshed_at.is_some()), 15);
    assert_eq!(count(|p| p.ring.is_some()), 8);
    assert_eq!(count(|p| p.length.is_some()), 8);
    assert_eq!(count(|p| p.shape.is_some()), 12);
    assert_eq!(count(|p| p.country.is_some()), 7);
    assert_eq!(count(|p| p.wrapper.is_some()), 7);
    assert_eq!(count(|p| p.filler.is_some()), 7);
    assert_eq!(count(|p| p.strength.is_some()), 12);
    assert_eq!(count(|p| p.image_url.is_some()), 15);
    assert_eq!(count(|p| p.link_to_image.is_some()), 1);
    assert_eq!(count(|p| p.category_id.is_some()), 15);
    assert_eq!(count(|p| p.category_title.is_some()), 15);

    assert_eq!(count(|p| p.specifications.quantity.is_some()), 5);
    assert_eq!(count(|p| p.specifications.kind.is_some()), 14);
    assert_eq!(count(|p| p.specifications.packaging.is_some()), 1);
    assert_eq!(
        count(|p| p.specifications.quantity_per_packaging.is_some()),
        1
    );
    assert_eq!(count(|p| p.specifications.ring.is_some()), 12);
    assert_eq!(count(|p| p.specifications.length.is_some()), 12);
    assert_eq!(count(|p| p.specifications.length_unit.is_some()), 1);
    assert_eq!(count(|p| p.specifications.shape.is_some()), 14);
    assert_eq!(count(|p| p.specifications.country.is_some()), 7);
    assert_eq!(count(|p| p.specifications.origin.is_some()), 5);
    assert_eq!(count(|p| p.specifications.wrapper.is_some()), 12);
    assert_eq!(count(|p| p.specifications.wrapper_shade.is_some()), 4);
    assert_eq!(count(|p| p.specifications.binder.is_some()), 10);
    assert_eq!(count(|p| p.specifications.filler.is_some()), 7);
    assert_eq!(count(|p| p.specifications.fillers.is_some()), 4);
    assert_eq!(count(|p| p.specifications.strength.is_some()), 12);
    assert_eq!(count(|p| p.specifications.flavor.is_some()), 1);
    assert_eq!(count(|p| !p.specifications.image_urls.is_empty()), 1);
}

#[test]
fn reads_a_cigar_field_by_field() {
    let images = [
        "ld1-25-opened",
        "bondrobertssingle",
        "bondroberslineadno1box",
        "linea-d-no-1-box-10-closed",
        "linea-d-no-1-opened",
    ]
    .map(|file| {
        format!("https://iheartcigars.com/cdn/shop/files/{file}.png?v=1759176202&width=2000")
    });
    let actual = product(566_223);
    let description = actual.description.clone().unwrap();

    assert!(description.starts_with("Bond Roberts took their auction-house cred"));
    assert_eq!(
        actual,
        Product {
            id: Some(566_223),
            link: text(
                "https://iheartcigars.com/collections/all/products/linea-d-no-01?aff=2#5-pack"
            ),
            name: text("Linea D No. 01 109"),
            title: text("Linea D No. 01 109 5 Pack"),
            brand_name: text("Bond Roberts"),
            description: Some(description),
            price: Some(10_500),
            seller: text("I Heart Cigars"),
            quantity: text("5"),
            refreshed_at: text("2026-12-29T00:02:39.526Z"),
            ring: text("50"),
            length: text("7.25"),
            shape: text("Petit 109"),
            country: text("nicaragua"),
            wrapper: text("Honduran"),
            filler: text("Nicaragua"),
            strength: text("Medium"),
            image_url: text(
                "https://cigar-dev.s3.amazonaws.com/uploads/attachment/2577743/bondroberslineadno1box.webp"
            ),
            link_to_image: Some(images[0].clone()),
            category_id: Some(1),
            category_title: text("Cigars"),
            specifications: Specifications {
                quantity: None,
                kind: text("5 Pack"),
                packaging: text("Box of 25"),
                quantity_per_packaging: None,
                ring: text("50"),
                length: text("7.25"),
                length_unit: text("Inches"),
                shape: text("Petit 109"),
                country: text("nicaragua"),
                origin: None,
                wrapper: text("Honduran"),
                wrapper_shade: None,
                binder: text("Nicaragua"),
                filler: text("Nicaragua"),
                fillers: None,
                strength: text("Medium"),
                flavor: text("Creamy Spices, Cocoa, Wood, Espresso"),
                image_urls: images.to_vec(),
                unread: names(&[
                    "available",
                    "country_fltr",
                    "filler_fltr",
                    "length_fltr",
                    "ring_fltr",
                    "strength_fltr",
                    "vitola_fltr",
                    "wrapper_fltr",
                ]),
            },
        }
    );
}

#[test]
fn reads_an_accessory_field_by_field() {
    assert_eq!(
        product(545_572),
        Product {
            id: Some(545_572),
            link: text(
                "https://www.bestcigarprices.com/cigar-directory/bcp-smoke-odor-eliminator-candles-brand/bcp-smoke-odor-eliminator-8-oz-candle-~-vanilla-scented-222826/#box-of-20"
            ),
            name: text("Bcp Smoke Odor Eliminator 8 Oz Candle - Vanilla Scented"),
            title: text("Bcp Smoke Odor Eliminator 8 Oz Candle - Vanilla Scented"),
            brand_name: text("Bcp Smoke Odor Eliminator Candles"),
            description: text("Vanilla scented - 30 hour burn time"),
            price: Some(999),
            seller: text("Best Cigar Prices"),
            refreshed_at: text("2026-12-25T19:01:17.248Z"),
            image_url: text(
                "https://cigar-dev.s3.amazonaws.com/uploads/attachment/2534700/image20250816-167158-19fm6lj.jpg"
            ),
            category_id: Some(8),
            category_title: text("Accessories"),
            specifications: Specifications {
                kind: text("Candle"),
                shape: text("Toro"),
                unread: names(&["accessory_type", "burn_time", "item_#", "scent", "wicks"]),
                ..Specifications::default()
            },
            ..Product::default()
        }
    );
}

#[test]
fn keeps_the_values_as_sent() {
    let page = parse_records(r#"[{"name": " Two  spaces ", "length": "5.0\""}]"#);

    assert_eq!(page.products[0].name, text(" Two  spaces "));
    assert_eq!(page.products[0].length, text("5.0\""));
}

#[test]
fn accepts_absent_fields() {
    let page = parse_records("[{}]");

    assert_eq!(page.products, [Product::default()]);
    assert!(page.rejected.is_empty(), "{:?}", page.rejected);
}

#[test]
fn accepts_null_fields() {
    let page = parse_records(
        r#"[{"id": null, "name": null, "price": null, "category_id": null, "specifications": null},
            {"specifications": {"ring": null, "image_urls": null}}]"#,
    );

    assert_eq!(page.products, [Product::default(), Product::default()]);
    assert!(page.rejected.is_empty(), "{:?}", page.rejected);
}

#[test]
fn reads_blank_text_as_absent() {
    let page = parse_records(
        r#"[{"name": "", "ring": "  ", "specifications": {"binder": "", "image_urls": [""]}}]"#,
    );

    assert_eq!(page.products, [Product::default()]);
}

/// A field that the graph has no place for must not cost the record, whatever its type is.
#[test]
fn ignores_unknown_fields() {
    let page = parse_records(r#"[{"id": 1, "new": {"nested": [1]}, "rating": true}]"#);

    assert_eq!(
        page.products,
        [Product {
            id: Some(1),
            ..Product::default()
        }]
    );
    assert!(page.rejected.is_empty(), "{:?}", page.rejected);
}

/// The sellers name the attributes freely: one that is not read must not go unnoticed.
#[test]
fn names_the_specifications_that_are_not_read() {
    let page = parse_records(
        r#"[{"specifications": {"ring": "50", "body": "Full", "box_pressed": true, "notes": [1]}}]"#,
    );

    let specifications = &page.products[0].specifications;
    assert_eq!(specifications.ring, text("50"));
    assert_eq!(
        specifications.unread,
        names(&["body", "box_pressed", "notes"])
    );
    assert!(page.rejected.is_empty(), "{:?}", page.rejected);
}

#[test]
fn reads_a_number_where_a_text_is_expected() {
    let page = parse_records(r#"[{"ring": 52, "specifications": {"length": 6.5}}]"#);

    assert_eq!(page.products[0].ring, text("52"));
    assert_eq!(page.products[0].specifications.length, text("6.5"));
}

#[test]
fn reads_a_single_image_url_as_a_list() {
    let page = parse_records(r#"[{"specifications": {"image_urls": "https://example.com/a"}}]"#);

    assert_eq!(
        page.products[0].specifications.image_urls,
        ["https://example.com/a"]
    );
}

#[test]
fn returns_a_malformed_record_next_to_the_good_ones() {
    let page = parse_records(r#"[{"id": 1}, {"id": 2, "price": "ten"}, {"id": 3}]"#);

    let ids: Vec<_> = page.products.iter().map(|product| product.id).collect();
    assert_eq!(ids, [Some(1), Some(3)]);
    assert_eq!(page.rejected.len(), 1);
    let message = page.rejected[0].to_string();
    assert!(
        message.starts_with("record 1 (id 2): field `price`: "),
        "{message}"
    );
}

#[test]
fn names_the_faulty_specification() {
    let page = parse_records(r#"[{"specifications": {"ring": [52]}}]"#);

    let message = page.rejected[0].to_string();
    assert!(
        message.starts_with("record 0 (id unknown): field `specifications`: "),
        "{message}"
    );
    assert!(message.contains("`ring`"), "{message}");
}

#[test]
fn rejects_wrong_types() {
    for record in [
        r#"{"id": "1"}"#,
        r#"{"price": 9.99}"#,
        r#"{"price": -1}"#,
        r#"{"name": {}}"#,
        r#"{"name": true}"#,
        r#"{"specifications": []}"#,
        r#"{"specifications": "none"}"#,
        r#"{"specifications": {"image_urls": [true]}}"#,
        r#"{"specifications": {"image_urls": {}}}"#,
    ] {
        let page = parse_records(&format!("[{record}]"));

        assert!(page.products.is_empty(), "{record}: {:?}", page.products);
        assert!(
            matches!(page.rejected[..], [RecordError::Field { index: 0, .. }]),
            "{record}"
        );
    }
}

/// An array must not be read as a record with the fields in the order of the declaration.
#[test]
fn rejects_a_record_that_is_not_an_object() {
    for record in [
        "[]",
        r#"[1, "https://example.com"]"#,
        "null",
        "1",
        r#""text""#,
    ] {
        let page = parse_records(&format!("[{record}]"));

        assert!(page.products.is_empty(), "{record}: {:?}", page.products);
        assert!(
            matches!(
                page.rejected[..],
                [RecordError::NotAnObject { index: 0, .. }]
            ),
            "{record}"
        );
    }
}

#[test]
fn fails_on_a_malformed_page() {
    for page in [
        "",
        "<html></html>",
        "[]",
        r"[[], 1]",
        r#"{"products": []}"#,
        r#"{"count": 1}"#,
        r#"{"products": {}, "count": 1}"#,
        r#"{"products": [], "count": "1"}"#,
        r#"{"products": [{}], "count": 1"#,
    ] {
        let error = parse_page(page.as_bytes()).expect_err(page);

        assert!(matches!(error, PageError::Malformed(_)), "{page}: {error}");
        assert!(
            error
                .to_string()
                .starts_with("malformed page of products: "),
            "{error}"
        );
    }
}
