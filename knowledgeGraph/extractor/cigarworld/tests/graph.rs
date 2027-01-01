//! The conversion of the records of cigarworld.de to graphs of the data model.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use std::fmt::Write as _;
use std::fs;

use adapter_repo_graph::{Client, Graph, GraphRepository, Value, validate};
use extractor_cigarworld::{
    Aroma, Brand, Cigar, Conversion, MagazineRating, NoGraph, Offer, Series, Stamp, UnreadValue,
    brand_graph, cigar_graph, parse_brand, parse_cigar, parse_series, series_graph,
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

/// Every edge of the first node, the `Fact` of the page, as `<edge type> <end node>`, sorted. Every
/// node that is not a `Fact` is the end of an edge. The text of a `Description`, the time of a
/// `Price` and the weights are left out.
fn edges(graph: &Graph) -> Vec<String> {
    assert_eq!(graph.nodes[0].r#type, "Fact");
    for (index, node) in graph.nodes.iter().enumerate() {
        assert!(
            node.r#type == "Fact" || graph.edges.iter().any(|edge| edge.to == index),
            "node {index} is not connected"
        );
    }
    let mut edges: Vec<String> = graph
        .edges
        .iter()
        .filter(|edge| edge.from == 0)
        .map(|edge| {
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

/// The flavours of the `Fact` of the page with their weights.
fn flavours(graph: &Graph) -> Vec<(String, f64)> {
    let edges = graph.edges.iter();
    edges
        .filter(|edge| graph.nodes[edge.to].r#type == "Flavor")
        .map(|edge| {
            assert_eq!((edge.from, edge.r#type.as_str()), (0, "experience"));
            let flavour = graph.nodes[edge.to].properties["v"].to_string();
            (flavour, edge.weight.unwrap())
        })
        .collect()
}

/// A `Review` with its own `Fact` and the nodes that it reviews.
#[derive(Debug, PartialEq)]
struct Reviewed {
    /// The fragment of the `url` of the `Fact`, which starts with the one of the page.
    fragment: String,
    source: String,
    score: Option<String>,
    date: Option<String>,
    of: Vec<String>,
}

/// The reviews of the graph, without their texts.
fn reviews(graph: &Graph) -> Vec<Reviewed> {
    let page = graph.nodes[0].properties["url"].to_string();
    let nodes = graph.nodes.iter().enumerate().skip(1);
    let facts = nodes.filter(|(_, node)| node.r#type == "Fact");
    facts
        .map(|(fact, node)| {
            assert_eq!(
                node.properties["createdAt"].to_string(),
                CREATED_AT.to_string()
            );
            let of_fact: Vec<_> = graph.edges.iter().filter(|e| e.from == fact).collect();
            assert_eq!(of_fact.len(), 1);
            assert_eq!(of_fact[0].r#type, "textInfo");
            let review = &graph.nodes[of_fact[0].to];
            assert_eq!(review.r#type, "Review");
            let property = |name: &str| {
                review.properties.get(name).map(|value| {
                    assert!(matches!(value, Value::String(_)), "{name}: {value:?}");
                    value.to_string()
                })
            };
            let of = graph.edges.iter().filter(|e| e.from == of_fact[0].to);
            Reviewed {
                fragment: node.properties["url"]
                    .to_string()
                    .strip_prefix(&format!("{page}#"))
                    .unwrap()
                    .to_owned(),
                source: property("source").unwrap(),
                score: property("score"),
                date: property("date"),
                of: of
                    .map(|edge| {
                        assert_eq!(edge.r#type, "reviews");
                        let node = &graph.nodes[edge.to];
                        format!("{} {}", node.r#type, node.properties["v"])
                    })
                    .collect(),
            }
        })
        .collect()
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
        graph.nodes[0].properties["url"].to_string(),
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
    let flavours = FLAVOURS.map(|flavour| format!("experience Flavor v={flavour}"));
    let others = images.iter().chain(&prices).chain(&flavours);
    expected.extend(others.map(String::as_str));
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

/// The flavours in the order of the digits of the wheel.
const FLAVOURS: [&str; 12] = [
    "Holz",
    "Pfeffer",
    "Gras",
    "Frucht",
    "Creme",
    "Süß",
    "Nuss",
    "Schokolade",
    "Kaffee",
    "Toast",
    "Leder",
    "Erde",
];

fn with_wheel(content: &str) -> Conversion {
    let mut record = cigar(NO_2);
    record.aroma = Some(Aroma {
        heading: None,
        content: Some(content.to_owned()),
        props: None,
    });
    converted(&record)
}

#[test]
fn the_weight_of_a_flavour_is_its_share_in_the_sum_of_the_scores() {
    // the wheel of the page is 634263423344, whose sum is 44
    let conversion = converted(&cigar(NO_2));

    let scores = [6, 3, 4, 2, 6, 3, 4, 2, 3, 3, 4, 4];
    let expected: Vec<_> = FLAVOURS
        .iter()
        .zip(scores)
        .map(|(flavour, score)| ((*flavour).to_owned(), f64::from(score) / 44.0))
        .collect();
    let got = flavours(&conversion.graph);
    assert_eq!(got, expected);
    assert!((got[0].1 - 0.136).abs() < 0.001, "{got:?}");
    let sum: f64 = got.iter().map(|(_, weight)| weight).sum();
    assert!((sum - 1.0).abs() < 1e-12, "{sum}");
}

#[test]
fn a_score_of_0_is_no_flavour() {
    let conversion = with_wheel("123200000000");

    let expected = [
        ("Holz", 0.125),
        ("Pfeffer", 0.25),
        ("Gras", 0.375),
        ("Frucht", 0.25),
    ]
    .map(|(flavour, weight)| (flavour.to_owned(), weight));
    assert_eq!(flavours(&conversion.graph), expected);
    assert_eq!(conversion.unread_values, []);

    let conversion = with_wheel("000000000000");
    assert_eq!(flavours(&conversion.graph), []);
    assert_eq!(conversion.unread_values, []);
}

/// Without a digit per flavour, it is unknown which digit belongs to which flavour.
#[test]
fn a_wheel_without_a_digit_per_flavour_is_reported() {
    for content in ["1232", "6342634233441", "63426342334x", "63426342334٣"] {
        let conversion = with_wheel(content);

        assert_eq!(flavours(&conversion.graph), [], "{content}");
        assert_eq!(
            conversion.unread_values,
            [unread("aroma.content", content)],
            "{content}"
        );
    }
}

fn review(fragment: &str, source: &str, score: Option<&str>, date: Option<&str>) -> Reviewed {
    Reviewed {
        fragment: fragment.to_owned(),
        source: source.to_owned(),
        score: score.map(str::to_owned),
        date: date.map(str::to_owned),
        of: [
            "CigarName No. 2",
            "CigarSeries Grand Cru",
            "CigarBrand Davidoff",
        ]
        .map(str::to_owned)
        .to_vec(),
    }
}

/// The page has four ratings, and two of them have no text.
#[test]
fn a_magazine_rating_with_a_text_is_a_review_with_its_own_fact() {
    let record = cigar(NO_2);
    assert_eq!(record.magazine_ratings.len(), 4);

    let conversion = converted(&record);

    let graph = &conversion.graph;
    assert_eq!(
        reviews(graph),
        [
            review(
                "magazinbewertung-cigar-01-2009",
                "CIGAR",
                None,
                Some("01/2009")
            ),
            review(
                "magazinbewertung-finest-tabacco-02-2009",
                "Finest Tabacco",
                Some("95"),
                Some("02/2009")
            ),
        ]
    );
    let nodes = graph.nodes.iter().filter(|node| node.r#type == "Review");
    let texts: Vec<_> = nodes.map(|node| node.properties["v"].to_string()).collect();
    let expected = record.magazine_ratings.into_iter().filter_map(|r| r.text);
    assert_eq!(texts, expected.collect::<Vec<_>>());
    assert!(texts[1].starts_with("Ganz großer Cigarrenadel.\n"));
    assert_eq!(conversion.unread_values, []);
}

fn with_ratings(ratings: Vec<MagazineRating>) -> Conversion {
    let mut record = cigar(NO_2);
    record.magazine_ratings = ratings;
    converted(&record)
}

fn rating(text: Option<&str>) -> MagazineRating {
    MagazineRating {
        magazine: Some("Cigar Journal".to_owned()),
        points: Some("92.5".to_owned()),
        lines: vec![],
        issue: Some("Frühjahr 2009".to_owned()),
        text: text.map(str::to_owned),
    }
}

#[test]
fn a_magazine_rating_without_a_text_gives_no_fact() {
    for text in [None, Some("N/A"), Some("unbekannt")] {
        let conversion = with_ratings(vec![rating(text)]);

        assert_eq!(reviews(&conversion.graph), [], "{text:?}");
        let nodes = conversion.graph.nodes.iter();
        assert_eq!(nodes.filter(|node| node.r#type == "Fact").count(), 1);
        assert_eq!(conversion.unread_values, []);
    }
}

#[test]
fn a_magazine_rating_may_lack_its_points_and_issue() {
    let conversion = with_ratings(vec![MagazineRating {
        points: None,
        issue: None,
        ..rating(Some("Gut."))
    }]);

    assert_eq!(
        reviews(&conversion.graph),
        [review(
            "magazinbewertung-cigar-journal",
            "Cigar Journal",
            None,
            None
        )]
    );
    assert_eq!(conversion.unread_values, []);
}

/// The points are not parsed: a number keeps its spelling, and any other text is stored as well.
#[test]
fn the_points_of_a_magazine_rating_are_stored_as_stated() {
    for (points, score) in [
        ("95", Some("95")),
        ("92.50", Some("92.50")),
        ("95/100", Some("95/100")),
        ("N/A", None),
        ("unbekannt", None),
    ] {
        let conversion = with_ratings(vec![MagazineRating {
            points: Some(points.to_owned()),
            ..rating(Some("Gut."))
        }]);

        assert_eq!(
            reviews(&conversion.graph),
            [review(
                "magazinbewertung-cigar-journal-frühjahr-2009",
                "Cigar Journal",
                score,
                Some("Frühjahr 2009")
            )]
        );
        assert_eq!(conversion.unread_values, [], "{points}");
    }
}

#[test]
fn a_magazine_rating_without_the_name_of_the_magazine_is_reported() {
    let conversion = with_ratings(vec![MagazineRating {
        magazine: None,
        ..rating(Some("Sehr gut."))
    }]);

    assert_eq!(reviews(&conversion.graph), []);
    assert_eq!(
        conversion.unread_values,
        [unread("magazine_ratings.text", "Sehr gut.")]
    );
}

/// Even equal ratings of one issue: two `Fact`s with the same url would fail the whole write.
#[test]
fn every_magazine_rating_has_another_url() {
    let same = || rating(Some("Gut."));
    let conversion = with_ratings(vec![same(), same(), rating(Some("Besser."))]);

    let fragments: Vec<_> = reviews(&conversion.graph)
        .into_iter()
        .map(|review| review.fragment)
        .collect();
    assert_eq!(
        fragments,
        ["", "-2", "-3"]
            .map(|number| format!("magazinbewertung-cigar-journal-frühjahr-2009{number}"))
    );
}

/// A rating that is added before the other ones does not turn them into other `Fact`s.
#[test]
fn the_url_of_a_magazine_rating_does_not_depend_on_its_position() {
    let mut record = cigar(NO_2);
    let before: BTreeSet<_> = reviews(&converted(&record).graph)
        .into_iter()
        .map(|review| (review.fragment, review.source))
        .collect();
    record
        .magazine_ratings
        .insert(0, rating(Some("Neu, und gut.")));

    let after: BTreeSet<_> = reviews(&converted(&record).graph)
        .into_iter()
        .map(|review| (review.fragment, review.source))
        .collect();

    assert_eq!(after.len(), 3);
    assert!(after.is_superset(&before), "{after:?}");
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
    for placeholder in ["unbekannt / geheim", "Geheim - Proprietary", "nein", "ohne"] {
        let mut record = cigar(NO_2);
        let attributes = &mut record.attributes;
        for field in [
            &mut attributes.wrapper_country,
            &mut attributes.wrapper_leaf,
            &mut attributes.wrapper_property,
            &mut attributes.binder_country,
            &mut attributes.binder_leaf,
            &mut attributes.filler_country,
            &mut attributes.factory,
        ] {
            *field = Some(placeholder.to_owned());
        }

        let conversion = converted(&record);

        let edges = edges(&conversion.graph);
        assert!(
            !edges.iter().any(|e| e.contains(placeholder)
                || e.starts_with("wrapper ")
                || e.starts_with("binder ")
                || e.starts_with("filler ")
                || e.contains("CigarManufacturer")),
            "{edges:?}"
        );
        assert_eq!(conversion.unread_values, []);
    }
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
