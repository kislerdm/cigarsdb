//! The conversion of a product of the cigarfinder.com API to a graph of the data model.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;

use adapter_repo_graph::{Graph, Node, ValidationError, Value, validate};
use extractor_cigarfinder::{
    Conversion, NoGraph, Product, Specifications, Stamp, UnreadValue, parse_page, to_graph,
};
use uuid::Uuid;

const PAGE: &[u8] = include_bytes!("fixtures/products.json");

const UUID: &str = "019b7a2c-5d1e-7c3a-9f00-0123456789ab";

fn stamp() -> Stamp {
    Stamp {
        uuid: Uuid::parse_str(UUID).unwrap(),
        created_at: 1_798_700_000,
        git_sha: "c208419".to_owned(),
    }
}

fn products() -> Vec<Product> {
    parse_page(PAGE).unwrap().products
}

fn product(id: u64) -> Product {
    products()
        .into_iter()
        .find(|product| product.id == Some(id))
        .unwrap()
}

fn convert(product: &Product) -> Conversion {
    to_graph(product, &stamp()).unwrap()
}

#[allow(clippy::unnecessary_wraps)] // shortens the records
fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

/// A cigar with everything that a price requires, to be changed by the test.
fn cigar() -> Product {
    Product {
        id: Some(1),
        category_id: Some(1),
        name: text("No. 2"),
        price: Some(1050),
        seller: text("Shop"),
        quantity: text("Box of 25"),
        refreshed_at: text("2026-12-27T18:53:02.170Z"),
        ..Product::default()
    }
}

fn properties(node: &Node) -> String {
    let mut text = String::new();
    for (name, value) in &node.properties {
        write!(text, " {name}={value}").unwrap();
    }
    text
}

/// Every edge as `<edge type> <end node>`, sorted. All edges start at the `Fact`, the first node,
/// and every other node is the end of an edge. The text of a `Description` is left out.
fn edges(graph: &Graph) -> Vec<String> {
    assert_eq!(graph.nodes[0].r#type, "Fact");
    for index in 1..graph.nodes.len() {
        assert!(
            graph.edges.iter().any(|edge| edge.to == index),
            "node {index} is not connected"
        );
    }
    let mut edges: Vec<String> = graph
        .edges
        .iter()
        .map(|edge| {
            assert_eq!(edge.from, 0);
            let node = &graph.nodes[edge.to];
            let properties = if node.r#type == "Description" {
                String::new()
            } else {
                properties(node)
            };
            format!("{} {}{properties}", edge.r#type, node.r#type)
        })
        .collect();
    edges.sort();
    edges
}

fn sorted(edges: &[&str]) -> Vec<String> {
    let mut edges: Vec<String> = edges.iter().map(|&edge| edge.to_owned()).collect();
    edges.sort();
    edges
}

/// The edges of the given type of end node.
fn ends(product: &Product, node_type: &str) -> Vec<String> {
    edges(&convert(product).graph)
        .into_iter()
        .filter(|edge| edge.split(' ').nth(1) == Some(node_type))
        .collect()
}

fn description(graph: &Graph) -> String {
    let node = graph
        .nodes
        .iter()
        .find(|node| node.r#type == "Description")
        .unwrap();
    match &node.properties["v"] {
        Value::String(text) => text.clone(),
        value => panic!("not a text: {value:?}"),
    }
}

fn unread(field: &'static str, value: &str) -> UnreadValue {
    UnreadValue {
        field,
        value: value.to_owned(),
    }
}

#[test]
fn every_cigar_of_the_fixture_gives_a_valid_graph() {
    let mut graphs = Vec::new();
    let mut skipped = Vec::new();
    let mut unread_values = Vec::new();
    for product in products() {
        match to_graph(&product, &stamp()) {
            Ok(conversion) => {
                validate(std::slice::from_ref(&conversion.graph)).unwrap();
                graphs.push(conversion.graph);
                unread_values.extend(conversion.unread_values);
            }
            Err(reason) => skipped.push((product.id.unwrap(), reason)),
        }
    }

    validate(&graphs).unwrap();
    assert_eq!(graphs.len(), 12);
    assert_eq!(unread_values, [unread("brand_name", "Flavored Cigars")]);
    let accessory = NoGraph::NotACigar {
        category_id: Some(8),
    };
    assert_eq!(
        skipped,
        [
            (545_572, accessory.clone()),
            (545_571, accessory.clone()),
            (628_328, accessory),
        ]
    );
}

#[test]
fn every_cigar_of_the_fixture_has_a_price_of_its_pack_size() {
    let units: Vec<(u64, String)> = products()
        .into_iter()
        .filter(|product| product.category_id != Some(8))
        .map(|product| {
            let graph = convert(&product).graph;
            let price = graph.nodes.iter().find(|node| node.r#type == "Price");
            (
                product.id.unwrap(),
                price.unwrap().properties["unit"].to_string(),
            )
        })
        .collect();

    let units: Vec<(u64, &str)> = units.iter().map(|(id, unit)| (*id, &**unit)).collect();
    assert_eq!(
        units,
        [
            (512_925, "20"),
            (645_685, "24"),
            (516_053, "10"),
            (514_799, "20"),
            (448_714, "20"),
            (512_513, "25"),
            (512_296, "100"),
            (446_719, "10"),
            (451_152, "20"),
            (566_223, "5"),
            (447_270, "5"),
            (445_804, "5"),
        ]
    );
}

#[test]
fn converts_the_fact() {
    let graph = convert(&product(512_925)).graph;

    assert_eq!(
        graph.nodes[0],
        Node::new("Fact")
            .with("uuid", UUID)
            .with("url", "https://cigarfinder.com/api/v1/products/512925")
            .with("createdAt", 1_798_700_000_i64)
            .with("gitSha", "c208419")
    );
}

#[test]
fn converts_a_cigar_node_by_node() {
    let product = product(512_925);
    let Conversion {
        graph,
        unread_values,
    } = convert(&product);

    assert_eq!(
        edges(&graph),
        sorted(&[
            "experience CigarStrength v=Full",
            "id CigarBrand v=Inferno Oliva",
            "id CigarName v=Inferno Sixty Dark Natural | Gordo | Box of 20",
            "manufacturing Country v=Nicaragua",
            "media Image url=https://cigar-dev.s3.amazonaws.com/uploads/attachment/3817039/ci-inf-60n-20-box_openjpg.webp",
            "price Price lastCheckedAt=1798397582 originalCurrency=US cents shopName=Famous Smoke unit=20 v=10699",
            "shape Length mm=152.4",
            "shape RingGauge v=60",
            "shape Vitola v=Gordo",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Dark Natural Habano (Nicaraguan)",
        ])
    );
    assert_eq!(graph.nodes.len(), 12);
    let price = graph.nodes.iter().find(|node| node.r#type == "Price");
    assert_eq!(price.unwrap().properties["v"], Value::Float(10_699.0));
    assert_eq!(price.unwrap().properties["unit"], Value::Int(20));
    assert!(description(&graph).starts_with("Whoa baby! This Inferno Sixty cigar is loaded"));
    assert_eq!(unread_values, []);
}

#[test]
fn leaves_out_the_placeholders_of_a_seller() {
    // the binder is "Manufacturers Secret", and the filler "Manufacturer’s Secret"
    let Conversion {
        graph,
        unread_values,
    } = convert(&product(645_685));

    assert_eq!(
        edges(&graph),
        sorted(&[
            "experience CigarStrength v=Medium - Full",
            "id CigarBrand v=Drew Estate",
            "id CigarName v=Drew Estate Cigars | Sweet Jane / 5 x 46",
            "manufacturing Country v=Nicaragua",
            "media Image url=https://cigar-dev.s3.amazonaws.com/uploads/attachment/2836738/--DWSJ.png",
            "price Price lastCheckedAt=1798724002 originalCurrency=US cents shopName=Cigars.com unit=24 v=20699",
            "shape Length mm=127",
            "shape RingGauge v=46",
            "shape Vitola v=Sweet Jane",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Maduro (Maduro)",
        ])
    );
    assert_eq!(unread_values, []);
}

#[test]
fn reads_the_attributes_that_only_the_specifications_hold() {
    assert_eq!(
        edges(&convert(&product(448_714)).graph),
        sorted(&[
            "binder Country v=Nicaraguan",
            "experience CigarStrength v=Medium-Full",
            "filler Country v=Honduran",
            "id CigarBrand v=Rocky Patel Decade",
            "id CigarName v=Rocky Patel Decade - Torpedo (Box of 20)",
            "manufacturing Country v=Honduras",
            "media Image url=https://cigar-dev.s3.amazonaws.com/uploads/attachment/2332661/ilb-pmbx0205050-01_cu.jpg",
            "price Price lastCheckedAt=1798565465 originalCurrency=US cents shopName=Cigora unit=20 v=26899",
            "shape Length mm=165.1",
            "shape RingGauge v=52",
            "shape Vitola v=Torpedo",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Sumatra",
        ])
    );
}

#[test]
fn reads_flavours_and_images() {
    let image = |file: &str| {
        format!(
            "media Image url=https://iheartcigars.com/cdn/shop/files/{file}.png?v=1759176202&width=2000"
        )
    };
    let images = [
        image("ld1-25-opened"),
        image("bondrobertssingle"),
        image("bondroberslineadno1box"),
        image("linea-d-no-1-box-10-closed"),
        image("linea-d-no-1-opened"),
    ];
    let mut expected = vec![
        "binder Country v=Nicaragua",
        "experience CigarStrength v=Medium",
        "experience Flavor v=Cocoa",
        "experience Flavor v=Creamy Spices",
        "experience Flavor v=Espresso",
        "experience Flavor v=Wood",
        "filler Country v=Nicaragua",
        "id CigarBrand v=Bond Roberts",
        "id CigarName v=Linea D No. 01 109",
        "manufacturing Country v=nicaragua",
        "media Image url=https://cigar-dev.s3.amazonaws.com/uploads/attachment/2577743/bondroberslineadno1box.webp",
        "price Price lastCheckedAt=1798502559 originalCurrency=US cents shopName=I Heart Cigars unit=5 v=10500",
        "shape Length mm=184.15",
        "shape RingGauge v=50",
        "shape Vitola v=Petit 109",
        "textInfo Description",
        "wrapper Country v=Honduran",
    ];
    expected.extend(images.iter().map(String::as_str));

    assert_eq!(edges(&convert(&product(566_223)).graph), sorted(&expected));
}

#[test]
fn does_not_take_a_category_for_a_brand() {
    let Conversion {
        graph,
        unread_values,
    } = convert(&product(512_513));

    assert_eq!(
        edges(&graph),
        sorted(&[
            "binder Country v=Mexico",
            "experience CigarStrength v=Medium",
            "filler Country v=Honduras",
            "id CigarName v=Baccarat Barber Pole | Toro | Box of 25",
            "manufacturing Country v=Honduras",
            "media Image url=https://cigar-dev.s3.amazonaws.com/uploads/attachment/2463309/BCTBP5.jpg",
            "price Price lastCheckedAt=1798651708 originalCurrency=US cents shopName=JR Cigar unit=25 v=13599",
            "shape Length mm=152.4",
            "shape RingGauge v=50",
            "shape Vitola v=Toro",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Connecticut Broadleaf / Connecticut Shade",
            "wrapper CigarTobaccoProperty v=EMS",
        ])
    );
    assert_eq!(unread_values, [unread("brand_name", "Flavored Cigars")]);
}

#[test]
fn does_not_take_the_origin_of_a_seed_for_the_origin_of_the_tobacco() {
    assert_eq!(
        edges(&convert(&product(512_296)).graph),
        sorted(&[
            "binder CigarTobaccoLeafType v=Homogenized Tobacco Leaf",
            "experience CigarStrength v=Mellow - Medium",
            "filler CigarTobaccoLeafType v=Caribbean Basin Cuban Seed",
            "id CigarBrand v=Al Capone Cigarillos",
            "id CigarName v=Al Capone Cigarillos | Sweets 3 | 10 Packs of 10 (100 total)",
            "manufacturing Country v=Honduras",
            "media Image url=https://cigar-dev.s3.amazonaws.com/uploads/attachment/2462582/AGAC10_carton_or.jpg",
            "price Price lastCheckedAt=1798685739 originalCurrency=US cents shopName=JR Cigar unit=100 v=7699",
            "shape Length mm=82.55",
            "shape RingGauge v=20",
            "shape Vitola v=Sweets 3",
            "textInfo Description",
            "wrapper CigarTobaccoLeafType v=Natural Tobacco Leaf",
            "wrapper CigarTobaccoProperty v=Natural",
        ])
    );
}

/// The edges of the filler that is described by the text.
fn filler(value: &str) -> Vec<String> {
    let product = Product {
        filler: text(value),
        ..cigar()
    };
    let conversion = convert(&product);
    assert_eq!(conversion.unread_values, [], "{value}");
    edges(&conversion.graph)
        .into_iter()
        .filter_map(|edge| edge.strip_prefix("filler ").map(str::to_owned))
        .collect()
}

#[test]
fn splits_a_tobacco_of_several_countries() {
    assert_eq!(
        ends(&product(514_799), "Country"),
        [
            "filler Country v=Dominican Republic",
            "filler Country v=Nicaragua",
            "manufacturing Country v=Honduras",
            "wrapper Country v=Ecuador",
        ]
    );
    assert_eq!(
        ends(&product(446_719), "Country"),
        [
            "binder Country v=Mexican",
            "filler Country v=Brazilian",
            "filler Country v=Dominican",
            "filler Country v=Nicaraguan",
            "manufacturing Country v=Dominican Republic",
            "wrapper Country v=Ecuador",
        ]
    );
    for value in [
        "Honduran and Nicaraguan",
        "Honduran, Nicaraguan",
        "Honduran & Nicaraguan",
        "Honduran-Nicaraguan",
        " Honduran  Nicaraguan ",
        "Nicaraguan/Honduran/",
    ] {
        assert_eq!(
            filler(value),
            ["Country v=Honduran", "Country v=Nicaraguan"],
            "{value}"
        );
    }
    assert_eq!(
        filler("costa rica, U.S.A."),
        ["Country v=U.S.A.", "Country v=costa rica"]
    );
}

/// A text that names anything but countries is one leaf type, as sent. Adjectives give no country,
/// and neither does a text that names the origin of the seed, or the style.
#[test]
fn keeps_every_other_tobacco_as_one_leaf_type() {
    assert_eq!(
        ends(&product(514_799), "CigarTobaccoLeafType"),
        [
            "binder CigarTobaccoLeafType v=Connecticut Broadleaf",
            "wrapper CigarTobaccoLeafType v=Ecuador Sumatra",
        ]
    );
    assert_eq!(
        ends(&product(451_152), "CigarTobaccoLeafType"),
        ["wrapper CigarTobaccoLeafType v=san andres maduro"]
    );
    for value in [
        "Nicaraguan Cuban Corojo",
        "Cuban-Seed Dominican",
        "Nicaraguan or Honduran",
        "Nicaraguan, Honduran Ligero",
        "Natural (N/A)",
        "Habano  /  Corojo ",
        "and",
        "Costa Rican Corojo",
        "Dominican Rep Piloto",
        "Peruano Ligero",
        "Cuba Seed",
        "Nicaragua Cuban-Seed",
        "Nicaragua / Cuban seed",
        "Pennsylvania Seedleaf, Nicaragua",
        "Honduras SANDWICH",
    ] {
        assert_eq!(
            filler(value),
            [format!("CigarTobaccoLeafType v={value}")],
            "{value}"
        );
    }
    for value in [
        "Ecuador Cameroon",
        "Ecuador / Cameroon",
        "Ecuador (Cameroon).",
    ] {
        assert_eq!(
            filler(value),
            ["Country v=Cameroon", "Country v=Ecuador"],
            "{value}"
        );
    }
}

#[test]
fn names_the_countries_of_a_leaf_type() {
    for (value, countries) in [
        ("Ecuador Habano", &["Ecuador"][..]),
        ("Cameroon Habano", &["Cameroon"]),
        ("ecuador sumatra", &["ecuador"]),
        ("Habano (Nicaragua)", &["Nicaragua"]),
        ("Sumatra, grown in Ecuador.", &["Ecuador"]),
        ("Ecuador-grown Sumatra", &["Ecuador"]),
        ("Nicaragua or Honduras", &["Honduras", "Nicaragua"]),
        ("Nicaragua Ligero, Nicaragua Viso", &["Nicaragua"]),
        ("Nicaraguan Corojo / Peru", &["Peru"]),
        ("Dominican  Republic Piloto", &["Dominican  Republic"]),
        ("Costa Rica Corojo", &["Costa Rica"]),
        ("U.S.A. Broadleaf", &["U.S.A."]),
        ("U.S. Connecticut", &["U.S."]),
        (
            "United States of America Broadleaf",
            &["United States of America"],
        ),
    ] {
        let mut expected = vec![format!("CigarTobaccoLeafType v={value}")];
        expected.extend(
            countries
                .iter()
                .map(|country| format!("Country v={country}")),
        );
        expected.sort();
        assert_eq!(filler(value), expected, "{value}");
    }
}

#[test]
fn connects_the_country_of_a_leaf_type_by_the_edge_of_the_tobacco() {
    let product = Product {
        wrapper: text("Ecuador Habano"),
        specifications: Specifications {
            binder: text("Mexico San Andres"),
            ..Specifications::default()
        },
        ..cigar()
    };

    assert_eq!(
        ends(&product, "Country"),
        ["binder Country v=Mexico", "wrapper Country v=Ecuador"]
    );
}

#[test]
fn writes_texts_exactly_as_sent() {
    let product = Product {
        name: text(" Toro\t(Box of 25) "),
        brand_name: text("ACID  "),
        description: text("  A\r\n\r\ncigar.\u{a0} "),
        shape: text("petit  corona"),
        country: text("Estelí, nicaragua "),
        strength: text("Mild To  medium"),
        specifications: Specifications {
            wrapper_shade: text(" colorado"),
            flavor: text(" cocoa ,Creamy  Spices;, N/A"),
            ..Specifications::default()
        },
        price: None,
        ..cigar()
    };

    let conversion = convert(&product);

    assert_eq!(
        edges(&conversion.graph),
        sorted(&[
            "experience CigarStrength v=Mild To  medium",
            "experience Flavor v=Creamy  Spices",
            "experience Flavor v=cocoa",
            "id CigarBrand v=ACID  ",
            "id CigarName v= Toro\t(Box of 25) ",
            "manufacturing Country v=Estelí, nicaragua ",
            "shape Vitola v=petit  corona",
            "textInfo Description",
            "wrapper CigarTobaccoProperty v= colorado",
        ])
    );
    assert_eq!(description(&conversion.graph), "  A\r\n\r\ncigar.\u{a0} ");
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn a_missing_attribute_gives_no_edge() {
    let product = Product {
        id: Some(1),
        category_id: Some(1),
        name: text("No. 2"),
        ..Product::default()
    };

    let conversion = convert(&product);

    assert_eq!(edges(&conversion.graph), ["id CigarName v=No. 2"]);
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn a_placeholder_gives_no_edge() {
    let product = Product {
        brand_name: text("Unknown"),
        description: text(" - "),
        ring: text("N/A"),
        length: text("Various"),
        shape: text("Assorted"),
        country: text("Not specified"),
        strength: text("n/a"),
        wrapper: text(" Undisclosed "),
        filler: text("Manufacturer's  Secret"),
        image_url: text("N/A"),
        specifications: Specifications {
            binder: text("None"),
            flavor: text("N/A"),
            wrapper_shade: text("Various"),
            ..Specifications::default()
        },
        price: None,
        ..cigar()
    };

    let conversion = convert(&product);

    assert_eq!(edges(&conversion.graph), ["id CigarName v=No. 2"]);
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn a_top_level_value_wins_unless_it_is_a_placeholder() {
    let mut product = Product {
        ring: text("50"),
        country: text("Various"),
        specifications: Specifications {
            ring: text("52"),
            country: text("Cuba"),
            ..Specifications::default()
        },
        ..cigar()
    };
    product.specifications.origin = text("Peru");

    assert_eq!(ends(&product, "RingGauge"), ["shape RingGauge v=50"]);
    assert_eq!(ends(&product, "Country"), ["manufacturing Country v=Cuba"]);
    // the other values are not lost silently
    assert_eq!(
        convert(&product).unread_values,
        [
            unread("specifications.ring", "52"),
            unread("specifications.origin", "Peru"),
        ]
    );
}

#[test]
fn a_record_with_two_pack_sizes_gives_no_price() {
    let mut product = cigar();
    product.specifications.kind = text("25 Pack"); // the same as "Box of 25"
    assert_eq!(ends(&product, "Price").len(), 1);
    assert_eq!(convert(&product).unread_values, []);

    product.specifications.kind = text("Premium"); // not a pack size
    assert_eq!(ends(&product, "Price").len(), 1);
    assert_eq!(
        convert(&product).unread_values,
        [unread("specifications.type", "Premium")]
    );

    product.specifications.kind = text("5 Pack");
    assert_eq!(ends(&product, "Price"), [""; 0]);
    assert_eq!(
        convert(&product).unread_values,
        [
            unread("specifications.type", "5 Pack"),
            unread("price", "1050"),
        ]
    );
}

#[test]
fn a_price_requires_an_amount_a_seller_a_time_and_a_pack_size() {
    let incomplete = [
        Product {
            price: None,
            ..cigar()
        },
        Product {
            price: Some(0),
            ..cigar()
        },
        Product {
            seller: None,
            ..cigar()
        },
        Product {
            refreshed_at: None,
            ..cigar()
        },
        Product {
            quantity: None,
            ..cigar()
        },
    ];

    assert_eq!(ends(&cigar(), "Price").len(), 1);
    for product in incomplete {
        assert_eq!(ends(&product, "Price"), [""; 0], "{product:?}");
        // a price that is not stored is not lost silently
        let lost = product.price.filter(|&price| price > 0);
        let lost: Vec<_> = lost
            .map(|price| unread("price", &price.to_string()))
            .into_iter()
            .collect();
        assert_eq!(convert(&product).unread_values, lost, "{product:?}");
    }
}

#[test]
fn reads_the_number_of_cigars() {
    let unit = |quantity: &str| {
        let product = Product {
            quantity: text(quantity),
            ..cigar()
        };
        let conversion = convert(&product);
        let unit = conversion
            .graph
            .nodes
            .iter()
            .find(|node| node.r#type == "Price")
            .map(|node| node.properties["unit"].to_string());
        (unit, conversion.unread_values)
    };

    for (quantity, expected) in [
        ("Box of 20", "20"),
        ("pack of 5", "5"),
        ("20 Pack", "20"),
        ("20 cigars", "20"),
        (" 5 ", "5"),
        ("10 Packs of 10 (100 total)", "100"),
    ] {
        assert_eq!(unit(quantity), (text(expected), vec![]), "{quantity}");
    }
    for quantity in [
        "Single",
        "Box",
        "Box of 0",
        "Box of -5",
        "Box of 5 Tins",
        "2 Boxes of 20",
        "10 Packs of 10 (90 total)",
        "5-10",
    ] {
        assert_eq!(
            unit(quantity),
            (
                None,
                vec![unread("quantity", quantity), unread("price", "1050")]
            ),
            "{quantity}"
        );
    }
}

#[test]
fn reports_the_time_and_the_amount_that_cannot_be_read() {
    let product = Product {
        refreshed_at: text("2026-12-27 18:53"),
        price: Some(u64::MAX),
        ..cigar()
    };

    assert_eq!(
        convert(&product).unread_values,
        [
            unread("refreshed_at", "2026-12-27 18:53"),
            unread("price", &u64::MAX.to_string()),
        ]
    );
}

#[test]
fn the_time_of_a_price_respects_its_offset() {
    let product = Product {
        refreshed_at: text("2026-12-27T20:53:02+02:00"),
        ..cigar()
    };

    assert_eq!(
        ends(&product, "Price"),
        [
            "price Price lastCheckedAt=1798397582 originalCurrency=US cents shopName=Shop unit=25 v=1050"
        ]
    );
}

#[test]
fn converts_the_length_by_its_unit() {
    let length = |length: &str, unit: Option<&str>| {
        let product = Product {
            length: text(length),
            specifications: Specifications {
                length_unit: unit.map(str::to_owned),
                ..Specifications::default()
            },
            ..cigar()
        };
        let conversion = convert(&product);
        let mm = conversion
            .graph
            .nodes
            .iter()
            .find(|node| node.r#type == "Length")
            .map(|node| node.properties["mm"].clone());
        (mm, conversion.unread_values)
    };
    let mm = |mm: f64| (Some(Value::Float(mm)), vec![]);

    assert_eq!(length("6", None), mm(152.4));
    assert_eq!(length("6.0\"", Some("Inches")), mm(152.4));
    assert_eq!(length("152.4", Some("mm")), mm(152.4));
    assert_eq!(length("15.24", Some("CM")), mm(152.4));
    assert_eq!(
        length("6", Some("gauge")),
        (
            None,
            vec![
                unread("specifications.length_unit", "gauge"),
                unread("length", "6"),
            ]
        )
    );
    // no cigar has these lengths, so the unit is another one than the record tells
    assert_eq!(
        length("7.25", Some("mm")),
        (None, vec![unread("length", "7.25")])
    );
    for value in ["152", "15.2", "6 1/2", "5-6", "0", "-6", "1e3", "inf"] {
        assert_eq!(
            length(value, None),
            (None, vec![unread("length", value)]),
            "{value}"
        );
    }
}

#[test]
fn reports_the_values_that_cannot_be_read() {
    let product = Product {
        ring: text("50-52"),
        image_url: text("/uploads/1.jpg"),
        link_to_image: text(" https://example.com/1.jpg"),
        ..cigar()
    };

    let conversion = convert(&product);

    assert_eq!(
        conversion.unread_values,
        [
            unread("ring", "50-52"),
            unread("image_url", "/uploads/1.jpg"),
            unread("link_to_image", " https://example.com/1.jpg"),
        ]
    );
    assert_eq!(conversion.graph.nodes.len(), 3); // Fact, CigarName, Price
}

#[test]
fn keeps_one_node_and_edge_of_equal_ones() {
    let product = Product {
        image_url: text("https://example.com/1.jpg"),
        link_to_image: text("https://example.com/1.jpg"),
        country: text("Nicaragua"),
        wrapper: text("Nicaragua / Nicaragua"),
        ..cigar()
    };

    let graph = convert(&product).graph;

    assert_eq!(graph.nodes.len(), 5); // Fact, CigarName, Price, Country, Image
    assert_eq!(graph.edges.len(), 5); // `manufacturing`, and one `wrapper`, to the country
}

#[test]
fn keeps_only_cigars() {
    let skipped = |category_id| {
        let product = Product {
            category_id,
            ..cigar()
        };
        to_graph(&product, &stamp()).err()
    };

    assert_eq!(skipped(Some(1)), None);
    assert_eq!(skipped(Some(3)), None);
    for category_id in [None, Some(2), Some(8)] {
        assert_eq!(
            skipped(category_id),
            Some(NoGraph::NotACigar { category_id })
        );
    }
}

#[test]
fn gives_no_graph_without_an_id() {
    let product = Product {
        id: None,
        ..cigar()
    };

    assert_eq!(to_graph(&product, &stamp()), Err(NoGraph::NoId));
}

#[test]
fn gives_no_graph_without_attributes() {
    let product = Product {
        id: Some(1),
        category_id: Some(1),
        ..Product::default()
    };

    assert_eq!(to_graph(&product, &stamp()), Err(NoGraph::NoAttributes));
}

#[test]
fn gives_no_graph_that_breaks_the_data_model() {
    let stamp = Stamp {
        uuid: Uuid::nil(),
        ..stamp()
    };

    assert!(matches!(
        to_graph(&cigar(), &stamp),
        Err(NoGraph::Invalid(ValidationError::Node { .. }))
    ));
}

#[test]
fn the_same_input_gives_the_same_graph() {
    for product in products() {
        assert_eq!(to_graph(&product, &stamp()), to_graph(&product, &stamp()));
    }
}
