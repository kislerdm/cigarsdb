//! The conversion of the records of cigarworld.de to graphs of the data model.

#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;
use std::fs;

use adapter_repo_graph::{Client, Graph, GraphRepository, validate};
use extractor_cigarworld::{
    Brand, Cigar, Conversion, NoGraph, Offer, Series, Stamp, UnreadValue, brand_graph, cigar_graph,
    parse_brand, parse_cigar, parse_series, series_graph,
};

const DAVIDOFF: &[u8] = include_bytes!("fixtures/brand-davidoff.html");
const DIESEL: &[u8] = include_bytes!("fixtures/brand-diesel.html");
const GRAND_CRU: &[u8] = include_bytes!("fixtures/series-davidoff-grand-cru.html");
const NO_2: &[u8] = include_bytes!("fixtures/cigar-davidoff-grand-cru-no-2.html");
const ROBUSTO: &[u8] = include_bytes!("fixtures/cigar-diesel.html");
const BLONDIE: &[u8] = include_bytes!("fixtures/cigar-drew-estate-acid-blondie.html");

const SITE: &str = "https://www.cigarworld.de";
const CREATED_AT: i64 = 1_798_700_000;

fn stamp() -> Stamp {
    Stamp {
        created_at: CREATED_AT,
    }
}

fn brand(bytes: &[u8]) -> Brand {
    parse_brand(bytes).unwrap()
}

fn series() -> Series {
    parse_series(GRAND_CRU).unwrap()
}

fn cigar(bytes: &[u8]) -> Cigar {
    parse_cigar(bytes).unwrap()
}

/// The conversion, whose graph follows the data model.
fn valid(conversion: Result<Conversion, NoGraph>) -> Conversion {
    let conversion = conversion.unwrap();
    validate(std::slice::from_ref(&conversion.graph)).unwrap();
    conversion
}

fn converted(record: &Cigar) -> Conversion {
    valid(cigar_graph(record, &stamp()))
}

/// Every edge as `<edge type> <end node>`, sorted. All edges start at the `Fact`, the first node,
/// and every other node is the end of an edge. The text of a `Description` and the time of a
/// `Price` are left out.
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
            let mut text = format!("{} {}", edge.r#type, node.r#type);
            if node.r#type != "Description" {
                for (name, value) in &node.properties {
                    if name != "lastCheckedAt" {
                        write!(text, " {name}={value}").unwrap();
                    }
                }
            }
            text
        })
        .collect();
    edges.sort();
    edges
}

fn sorted(edges: &[&str]) -> Vec<String> {
    let mut edges: Vec<String> = edges.iter().map(|edge| (*edge).to_owned()).collect();
    edges.sort();
    edges
}

/// The value of a property of the only node of the type.
fn property(graph: &Graph, node_type: &str, name: &str) -> String {
    let mut nodes = graph.nodes.iter().filter(|node| node.r#type == node_type);
    let node = nodes.next().unwrap();
    assert!(nodes.next().is_none(), "several {node_type}");
    node.properties[name].to_string()
}

fn image(path: &str) -> String {
    format!("media Image url={SITE}{path}")
}

fn price(amount: &str, unit: u32) -> String {
    format!("price Price originalCurrency=EUR shopName=Cigarworld unit={unit} v={amount}")
}

fn unread(field: &'static str, value: &str) -> UnreadValue {
    UnreadValue {
        field,
        value: value.to_owned(),
    }
}

#[test]
fn a_brand_is_its_name_description_and_logo() {
    let record = brand(DIESEL);

    let conversion = valid(brand_graph(&record, &stamp()));

    let graph = &conversion.graph;
    assert_eq!(property(graph, "Fact", "url"), format!("{SITE}/diesel"));
    assert_eq!(property(graph, "Fact", "createdAt"), CREATED_AT.to_string());
    assert_eq!(
        edges(graph),
        sorted(&[
            "id CigarBrand v=Diesel",
            &image("/bilder/brands/diesel_100.jpeg"),
            "textInfo Description",
        ])
    );
    assert_eq!(
        property(graph, "Description", "v"),
        record.description.unwrap()
    );
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn the_teaser_describes_a_brand_without_description() {
    let mut record = brand(DAVIDOFF);
    record.teaser = Some("Teaser".to_owned());
    record.description = None;

    let conversion = valid(brand_graph(&record, &stamp()));

    assert_eq!(property(&conversion.graph, "Description", "v"), "Teaser");
}

#[test]
fn a_series_is_its_names_description_country_and_image() {
    let record = series();

    let conversion = valid(series_graph(&record, &stamp()));

    let graph = &conversion.graph;
    assert_eq!(
        property(graph, "Fact", "url"),
        format!("{SITE}/zigarren/dominikanische-republik/davidoff-grand-cru-01180031")
    );
    assert_eq!(
        edges(graph),
        sorted(&[
            "id CigarBrand v=Davidoff",
            "id CigarSeries v=Grand Cru",
            "manufacturing Country v=Dominikanische Republik",
            &image("/bilder/1625_0_166411.jpg"),
            "textInfo Description",
        ])
    );
    assert_eq!(
        property(graph, "Description", "v"),
        record.description.unwrap()
    );
}

#[test]
fn the_full_name_is_the_series_of_a_page_without_breadcrumbs() {
    let mut record = series();
    record.short_name = None;

    let conversion = valid(series_graph(&record, &stamp()));

    assert_eq!(
        property(&conversion.graph, "CigarSeries", "v"),
        "Davidoff Grand Cru"
    );
}

#[test]
fn a_cigar_is_its_attributes_prices_and_images() {
    let conversion = converted(&cigar(NO_2));

    let graph = &conversion.graph;
    assert_eq!(
        property(graph, "Fact", "url"),
        format!("{SITE}/zigarren/dominikanische-republik/davidoff-grand-cru-no-2-01180031_4682")
    );
    let images = ["40293", "71111", "39525", "39529", "39533"]
        .map(|id| image(&format!("/bilder/detail/big2048/1625_4682_{id}.jpg")));
    let prices = [price("21.4", 1), price("103.79", 5), price("518.95", 25)];
    let mut expected = vec![
        "id CigarName v=No. 2",
        "id CigarSeries v=Grand Cru",
        "id CigarBrand v=Davidoff",
        "manufacturing Country v=Dominikanische Republik",
        "manufacturing CigarManufacturer v=Tabadom (Davidoff)",
        "wrapper Country v=Ecuador",
        "wrapper CigarTobaccoLeafType v=Connecticut",
        "wrapper CigarTobaccoProperty v=Shade",
        "binder Country v=Dominikanische Republik",
        "binder CigarTobaccoLeafType v=Piloto",
        "filler Country v=Dominikanische Republik",
        "shape Length mm=142.875",
        "shape RingGauge v=43",
    ];
    expected.extend(images.iter().chain(&prices).map(String::as_str));
    assert_eq!(edges(graph), sorted(&expected));
    assert!(
        graph
            .nodes
            .iter()
            .filter(|node| node.r#type == "Price")
            .all(|node| node.properties["lastCheckedAt"].to_string() == CREATED_AT.to_string())
    );
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn a_cigar_has_its_format_and_the_filler_leaf_as_one_text() {
    let conversion = converted(&cigar(ROBUSTO));

    let edges = edges(&conversion.graph);
    for edge in [
        "id CigarName v=Robusto",
        "id CigarSeries v=Barrel Aged",
        "shape Vitola v=Robusto",
        "shape Length mm=139.7",
        "binder Country v=Mexiko",
        "binder CigarTobaccoLeafType v=San Andrés",
        "filler CigarTobaccoLeafType v=Condega, Jalapa, Ometepe",
        &price("10.3", 1),
        &price("249.78", 25),
    ] {
        assert!(edges.iter().any(|e| e == edge), "{edge}: {edges:?}");
    }
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn a_flavoured_and_discontinued_cigar_has_no_price_of_a_discontinued_package() {
    let conversion = converted(&cigar(BLONDIE));

    let edges = edges(&conversion.graph);
    for edge in [
        "id CigarName v=Blondie (Blue Line)",
        "id CigarSeries v=Acid",
        "id CigarBrand v=Drew Estate",
        "manufacturing Flavored",
        "manufacturing Discontinued",
        "wrapper CigarTobaccoLeafType v=Connecticut",
        "textInfo Description",
    ] {
        assert!(edges.iter().any(|e| e == edge), "{edge}: {edges:?}");
    }
    let prices: Vec<_> = edges.iter().filter(|e| e.starts_with("price ")).collect();
    assert_eq!(prices, [&price("6.2", 1)]);
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn a_box_pressed_shortfiller_has_its_flags() {
    let mut record = cigar(NO_2);
    record.attributes.box_pressed = Some("Ja".to_owned());
    record.attributes.manufacture_name =
        Some("Herstellungsart Maschinell hergestellt (Shortfiller)".to_owned());

    let conversion = converted(&record);

    let edges = edges(&conversion.graph);
    for edge in ["shape CigarBoxpressed", "manufacturing CigarShortfiller"] {
        assert!(edges.iter().any(|e| e == edge), "{edge}: {edges:?}");
    }
}

#[test]
fn a_german_placeholder_gives_no_edge() {
    let mut record = cigar(NO_2);
    let attributes = &mut record.attributes;
    for field in [
        &mut attributes.wrapper_country,
        &mut attributes.wrapper_leaf,
        &mut attributes.wrapper_property,
        &mut attributes.binder_country,
        &mut attributes.binder_leaf,
        &mut attributes.filler_country,
    ] {
        *field = Some("unbekannt / geheim".to_owned());
    }
    attributes.factory = Some("unbekannt".to_owned());

    let conversion = converted(&record);

    let edges = edges(&conversion.graph);
    assert!(
        !edges.iter().any(|e| e.contains("geheim")
            || e.starts_with("wrapper ")
            || e.starts_with("binder ")
            || e.starts_with("filler ")
            || e.contains("CigarManufacturer")),
        "{edges:?}"
    );
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn several_german_countries_are_several_nodes() {
    let mut record = cigar(NO_2);
    record.attributes.filler_country = Some("Dominikanische Republik, Kuba".to_owned());

    let conversion = converted(&record);

    let edges = edges(&conversion.graph);
    let filler: Vec<_> = edges.iter().filter(|e| e.starts_with("filler ")).collect();
    assert_eq!(
        filler,
        [
            "filler Country v=Dominikanische Republik",
            "filler Country v=Kuba"
        ]
    );
}

#[test]
fn a_value_that_cannot_be_read_is_reported() {
    let mut record = cigar(NO_2);
    let attributes = &mut record.attributes;
    attributes.length = Some("5 5/8 inches".to_owned());
    attributes.ring_gauge = Some("43,5 / 1.71 cm".to_owned());
    attributes.flavoured = Some("Teilweise".to_owned());
    attributes.box_pressed = Some("Teilweise".to_owned());
    record.images = vec!["data:image/png".to_owned()];
    record.offers = vec![Offer {
        price: Some("21,40".to_owned()),
        currency: Some("EUR".to_owned()),
        quantity: Some("1".to_owned()),
        ..Offer::default()
    }];

    let conversion = converted(&record);

    let edges = edges(&conversion.graph);
    assert!(
        !edges.iter().any(|e| e.starts_with("shape ")
            || e.starts_with("price ")
            || e.starts_with("media ")
            || e.contains("Flavored")),
        "{edges:?}"
    );
    let mut values = conversion.unread_values;
    values.sort_by_key(|value| value.field);
    assert_eq!(
        values,
        [
            unread("attributes.box_pressed", "Teilweise"),
            unread("attributes.flavoured", "Teilweise"),
            unread("attributes.length", "5 5/8 inches"),
            unread("attributes.ring_gauge", "43,5 / 1.71 cm"),
            unread("images", "data:image/png"),
            unread("offers", "price=21,40 currency=EUR quantity=1"),
        ]
    );
}

#[test]
fn the_length_is_read_in_centimetres_if_the_inches_cannot_be_read() {
    let mut record = cigar(NO_2);
    record.attributes.length = Some("5 5/8 inches / 14.29 cm".to_owned());

    let conversion = converted(&record);

    let edges = edges(&conversion.graph);
    assert!(
        edges.contains(&"shape Length mm=142.9".to_owned()),
        "{edges:?}"
    );
    assert_eq!(conversion.unread_values, []);
}

#[test]
fn a_record_without_information_gives_no_graph() {
    let mut record = brand(DIESEL);
    record.name = "unbekannt".to_owned();
    record.logo = None;
    record.teaser = None;
    record.description = None;

    assert_eq!(
        brand_graph(&record, &stamp()),
        Err(NoGraph {
            unread_values: vec![]
        })
    );
}

/// The graphs of every fixture, as one run writes them.
fn graphs() -> Vec<Graph> {
    let mut conversions = vec![
        brand_graph(&brand(DAVIDOFF), &stamp()),
        brand_graph(&brand(DIESEL), &stamp()),
        series_graph(&series(), &stamp()),
    ];
    conversions.extend([NO_2, ROBUSTO, BLONDIE].map(|page| cigar_graph(&cigar(page), &stamp())));
    conversions
        .into_iter()
        .map(|conversion| valid(conversion).graph)
        .collect()
}

/// A series and its cigars name the series and the brand alike, hence they share the nodes.
#[test]
fn a_series_and_its_cigar_have_the_same_series_and_brand_nodes() {
    let series = valid(series_graph(&series(), &stamp())).graph;
    let cigar = converted(&cigar(NO_2)).graph;

    for node_type in ["CigarSeries", "CigarBrand"] {
        assert_eq!(
            property(&series, node_type, "v"),
            property(&cigar, node_type, "v")
        );
    }
}

/// A database in memory cannot be read yet, hence the file of one shows whether a write changed it.
#[test]
fn the_second_write_of_the_graphs_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cigarworld.rl");
    let database = Client::open(path.to_str().unwrap(), "run-1", "e19b57c").unwrap();
    let graphs = graphs();
    validate(&graphs).unwrap();

    database.write(&graphs).unwrap();
    let first = fs::read(&path).unwrap();
    database.write(&graphs).unwrap();

    assert_eq!(fs::read(&path).unwrap(), first);
}
