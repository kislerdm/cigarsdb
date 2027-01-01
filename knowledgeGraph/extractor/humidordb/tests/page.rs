//! The parsing of the four responses of the humidordb.com API.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use extractor_humidordb::{
    Brand, BrandLines, Brands, Cigar, CigarId, CigarKind, Line, ResponseError, Sizes, parse_brand,
    parse_brands, parse_cigar, parse_sizes,
};
use serde_json::{Value, json};

const BRANDS: &[u8] = include_bytes!("fixtures/brands.json");
const BRAND: &[u8] = include_bytes!("fixtures/brand-tatuaje.json");
const SIZES_4370: &[u8] = include_bytes!("fixtures/sizes-added-4370.json");
const SIZES_4935: &[u8] = include_bytes!("fixtures/sizes-added-4935.json");
const CIGAR_4374: &[u8] = include_bytes!("fixtures/cigar-4374.json");
const CIGAR_4935: &[u8] = include_bytes!("fixtures/cigar-4935.json");
const CIGAR_5033: &[u8] = include_bytes!("fixtures/cigar-5033.json");
const CIGAR_45085: &[u8] = include_bytes!("fixtures/cigar-45085.json");

fn raw(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[allow(clippy::unnecessary_wraps)] // shortens the expected records
fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

fn text_of(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn names(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

fn added(number: u64) -> CigarId {
    CigarId {
        kind: CigarKind::Added,
        number,
    }
}

fn line(number: u64, size_count: u64) -> Line {
    Line {
        id: added(number),
        size_count: Some(size_count),
    }
}

/// The messages of the rejected entries.
fn messages(rejected: &[extractor_humidordb::RecordError]) -> Vec<String> {
    rejected.iter().map(ToString::to_string).collect()
}

fn brands(entries: &Value) -> Brands {
    parse_brands(&bytes(&json!({ "brands": entries }))).unwrap()
}

fn lines(families: &Value) -> BrandLines {
    parse_brand(&bytes(&json!({ "brand": { "families": families } }))).unwrap()
}

fn sizes(entries: &Value) -> Sizes {
    parse_sizes(&bytes(&json!({ "sizes": entries }))).unwrap()
}

/// The fixture of the cigar 4935 with the attribute set to the value.
fn cigar_with(name: &str, value: Value) -> Vec<u8> {
    let mut response = raw(CIGAR_4935);
    response["cigar"][name] = value;
    bytes(&response)
}

/// The attributes of a cigar, without its id.
const ATTRIBUTES: [&str; 12] = [
    "brand",
    "line",
    "vitola",
    "wrapper",
    "country",
    "strength",
    "lengthInches",
    "ringGauge",
    "description",
    "discontinued",
    "hidden",
    "familyName",
];
/// The ones of them that are true or false.
const FLAGS: [&str; 2] = ["discontinued", "hidden"];

#[test]
fn reads_every_brand_of_the_fixture() {
    let read = parse_brands(BRANDS).unwrap();

    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    assert!(read.unread.is_empty(), "{:?}", read.unread);
    assert_eq!(read.brands.len(), 3333);
    let lines: u64 = read.brands.iter().filter_map(|brand| brand.count).sum();
    assert_eq!(lines, 19_301);
    assert_eq!(
        read.brands[0],
        Brand {
            slug: "100-dominican".to_owned(),
            count: Some(1),
        }
    );
    assert!(read.brands.contains(&Brand {
        slug: "tatuaje".to_owned(),
        count: Some(107),
    }));
    for (brand, sent) in read
        .brands
        .iter()
        .zip(raw(BRANDS)["brands"].as_array().unwrap())
    {
        assert_eq!(Some(brand.slug.as_str()), sent["slug"].as_str());
        assert_eq!(brand.count, sent["count"].as_u64());
    }
}

/// The attributes of a line are those of one of its sizes only, hence they are left out.
#[test]
fn reads_every_line_of_the_brand_fixture() {
    let read = parse_brand(BRAND).unwrap();

    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    assert!(read.unread.is_empty(), "{:?}", read.unread);
    assert_eq!(read.lines.len(), 107);
    assert_eq!(read.lines[..2], [line(5332, 9), line(42314, 1)]);
    assert!(read.lines.contains(&line(4935, 4)));
    let sizes: u64 = read.lines.iter().filter_map(|line| line.size_count).sum();
    assert_eq!(sizes, 253);
    for (line, sent) in read
        .lines
        .iter()
        .zip(raw(BRAND)["brand"]["families"].as_array().unwrap())
    {
        assert_eq!(Some(line.id.to_string().as_str()), sent["id"].as_str());
        assert_eq!(line.size_count, sent["sizeCount"].as_u64());
    }
}

#[test]
fn reads_every_size_of_the_fixtures() {
    let read = parse_sizes(SIZES_4935).unwrap();

    assert_eq!(
        read.cigars,
        [added(4935), added(4938), added(4936), added(4937)]
    );
    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    assert!(read.unread.is_empty(), "{:?}", read.unread);

    let read = parse_sizes(SIZES_4370).unwrap();

    assert!(read.rejected.is_empty(), "{:?}", read.rejected);
    assert!(read.unread.is_empty(), "{:?}", read.unread);
    assert_eq!(read.cigars.len(), 85);
    assert_eq!(read.cigars[..3], [added(5459), added(4412), added(4672)]);
    let ids: Vec<String> = read.cigars.iter().map(ToString::to_string).collect();
    let sent: Vec<String> = raw(SIZES_4370)["sizes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|size| text_of(&size["id"]))
        .collect();
    assert_eq!(ids, sent);
}

/// The description is compared with the fixture itself: it is a long text.
fn description(response: &[u8], start: &str) -> Option<String> {
    let description = text_of(&raw(response)["cigar"]["description"]);
    assert!(
        description.as_deref().unwrap().starts_with(start),
        "{description:?}"
    );
    description
}

#[test]
fn reads_every_cigar_of_the_fixtures() {
    assert_eq!(
        parse_cigar(CIGAR_4374).unwrap(),
        Cigar {
            id: 4374,
            brand: text("Cigar Luxury"),
            line: text("Super Premium SP2 Full"),
            family_name: None,
            vitola: text("Robusto Connecticut (Cellophane)"),
            wrapper: text("Connecticut"),
            country: text("Nicaragua"),
            strength: text("Full"),
            length_inches: text("5.00"),
            ring_gauge: text("50"),
            description: description(CIGAR_4374, "SP2 is the full-bodied blend"),
            discontinued: Some(false),
            hidden: Some(false),
            unread: BTreeSet::new(),
        }
    );
    assert_eq!(
        parse_cigar(CIGAR_4935).unwrap(),
        Cigar {
            id: 4935,
            brand: text("Tatuaje"),
            line: text("Tattoo"),
            family_name: None,
            vitola: text("Caballero"),
            wrapper: text("Habano, Ecuador"),
            country: text("Nicaragua"),
            strength: text("Medium-Full"),
            length_inches: text("5.00"),
            ring_gauge: text("50"),
            description: description(CIGAR_4935, "Tatuaje Tattoo is the first"),
            discontinued: Some(false),
            hidden: Some(false),
            unread: BTreeSet::new(),
        }
    );
    assert_eq!(
        parse_cigar(CIGAR_5033).unwrap(),
        Cigar {
            id: 5033,
            brand: text("Yaxel Ortiz"),
            line: text("El Glorioso"),
            family_name: None,
            vitola: text("Robusto"),
            wrapper: text("Habano"),
            country: text("Nicaragua"),
            strength: None,
            length_inches: text("5.00"),
            ring_gauge: text("52"),
            description: description(CIGAR_5033, "Yaxel Ortiz El Glorioso is a cigar"),
            discontinued: Some(false),
            hidden: Some(false),
            unread: BTreeSet::new(),
        }
    );
    assert_eq!(
        parse_cigar(CIGAR_45085).unwrap(),
        Cigar {
            id: 45085,
            brand: text("La Gloria Cubana"),
            line: text("Classic Maduro"),
            family_name: None,
            vitola: text("Charlemagne"),
            wrapper: text("Connecticut Broadleaf, United States of America"),
            country: text("Dominican Republic"),
            strength: text("Medium"),
            length_inches: text("7.25"),
            ring_gauge: text("54"),
            description: description(CIGAR_45085, "The Classic La Gloria Cubana blend"),
            discontinued: Some(false),
            hidden: Some(false),
            unread: BTreeSet::new(),
        }
    );
}

#[test]
fn reads_missing_null_and_blank_attributes_of_a_cigar_as_absent() {
    let absent = |id| Cigar {
        id,
        ..Cigar::default()
    };
    let mut nulls = json!({ "cigar": { "id": 7 } });
    let mut blanks = nulls.clone();
    for name in ATTRIBUTES {
        nulls["cigar"][name] = Value::Null;
        if !FLAGS.contains(&name) {
            blanks["cigar"][name] = json!(" \u{a0}\n");
        }
    }

    assert_eq!(parse_cigar(br#"{"cigar": {"id": 7}}"#).unwrap(), absent(7));
    assert_eq!(parse_cigar(&bytes(&nulls)).unwrap(), absent(7));
    assert_eq!(parse_cigar(&bytes(&blanks)).unwrap(), absent(7));
}

/// The fixtures have no cigar that is hidden or discontinued.
#[test]
fn reads_the_attributes_that_are_not_set_in_the_fixtures() {
    let discontinued = parse_cigar(br#"{"cigar": {"id": 7, "discontinued": true}}"#).unwrap();
    let hidden = parse_cigar(br#"{"cigar": {"id": 7, "hidden": true}}"#).unwrap();

    assert_eq!(
        (discontinued.discontinued, discontinued.hidden),
        (Some(true), None)
    );
    assert_eq!((hidden.discontinued, hidden.hidden), (None, Some(true)));
}

/// Values are kept as sent, also a number where a text is expected, and the other way around.
#[test]
fn keeps_the_values_as_sent() {
    let spaced = parse_cigar(&cigar_with("wrapper", json!(" Habano,  Ecuador "))).unwrap();
    let number = parse_cigar(&cigar_with("lengthInches", json!(6.13))).unwrap();
    let whole = parse_cigar(&cigar_with("lengthInches", json!(5))).unwrap();
    let digits = parse_cigar(&cigar_with("ringGauge", json!("50"))).unwrap();
    let fraction = parse_cigar(&cigar_with("ringGauge", json!("52.5"))).unwrap();

    assert_eq!(spaced.wrapper, text(" Habano,  Ecuador "));
    assert_eq!(number.length_inches, text("6.13"));
    assert_eq!(whole.length_inches, text("5"));
    assert_eq!(digits.ring_gauge, text("50"));
    assert_eq!(fraction.ring_gauge, text("52.5"));
}

#[test]
fn names_the_attribute_of_a_cigar_with_a_wrong_type() {
    // `familyName` is only read without a line, see below
    for name in ATTRIBUTES.into_iter().filter(|&name| name != "familyName") {
        let (value, expected) = if FLAGS.contains(&name) {
            (json!("yes"), "true or false")
        } else {
            (json!(["secret"]), "a text or a number")
        };

        let error = parse_cigar(&cigar_with(name, value)).unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("malformed cigar: field `{name}`: expected {expected}")
        );
    }
}

/// It decides whether the cigar may be stored: it is not guessed.
#[test]
fn fails_a_cigar_with_a_hidden_that_is_neither_true_nor_false() {
    for value in [
        json!(1),
        json!(0),
        json!("true"),
        json!("false"),
        json!(""),
        json!([true]),
        json!({}),
    ] {
        let error = parse_cigar(&cigar_with("hidden", value.clone())).unwrap_err();

        assert_eq!(
            error.to_string(),
            "malformed cigar: field `hidden`: expected true or false",
            "{value}"
        );
    }
}

/// It only stands in for a missing line: next to a line it is not looked at, whatever its value.
#[test]
fn ignores_the_family_name_next_to_a_line() {
    let expected = parse_cigar(CIGAR_4935).unwrap();
    for value in [
        json!("Tattoo Series"),
        json!({ "name": "Tattoo" }),
        Value::Null,
    ] {
        let cigar = parse_cigar(&cigar_with("familyName", value)).unwrap();

        assert_eq!(cigar, expected);
    }
}

#[test]
fn reads_the_family_name_without_a_line() {
    for line in [Value::Null, json!("  "), json!("N/A")] {
        let mut response = raw(CIGAR_4935);
        response["cigar"]["line"] = line.clone();

        let cigar = parse_cigar(&bytes(&response)).unwrap();

        assert_eq!(cigar.family_name, text("Tattoo"), "{line}");
        assert!(cigar.unread.is_empty(), "{:?}", cigar.unread);

        // it is the series then: without it the stored one would be marked as deleted
        response["cigar"]["familyName"] = json!({ "name": "Tattoo" });

        let error = parse_cigar(&bytes(&response)).unwrap_err();

        assert_eq!(
            error.to_string(),
            "malformed cigar: field `familyName`: expected a text or a number",
            "{line}"
        );
    }
}

/// They are ignored: neither read, nor listed as unread, whatever their value.
#[test]
fn ignores_the_shape_and_the_cigar_type() {
    let expected = parse_cigar(CIGAR_4935).unwrap();
    for name in ["shape", "cigarType"] {
        for value in [json!("Torpedo"), json!({ "name": "Torpedo" }), Value::Null] {
            let cigar = parse_cigar(&cigar_with(name, value)).unwrap();

            assert_eq!(cigar, expected, "{name}");
        }
    }
}

#[test]
fn fails_a_cigar_without_a_usable_id() {
    for (response, problem) in [
        (json!({ "cigar": {} }), "missing"),
        (json!({ "cigar": { "id": null } }), "missing"),
        (
            json!({ "cigar": { "id": "4935" } }),
            "expected a whole number of 0 or more",
        ),
        (
            json!({ "cigar": { "id": -1 } }),
            "expected a whole number of 0 or more",
        ),
        (
            json!({ "cigar": { "id": 4935.5 } }),
            "expected a whole number of 0 or more",
        ),
    ] {
        let error = parse_cigar(&bytes(&response)).unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("malformed cigar: field `id`: {problem}")
        );
    }
}

/// The ID of a member of the site: its name is not reported, and its value is not looked at.
#[test]
fn never_reads_the_member_id() {
    for value in [json!("member-7f3a"), json!({ "name": "member-7f3a" })] {
        let mut response = raw(CIGAR_4935);
        response["cigar"]["userId"] = value;

        let cigar = parse_cigar(&bytes(&response)).unwrap();

        assert!(cigar.unread.is_empty(), "{:?}", cigar.unread);
        assert!(!format!("{cigar:?}").contains("member-"), "{cigar:?}");

        response["cigar"]["hidden"] = json!(1);

        let error = parse_cigar(&bytes(&response)).unwrap_err();

        assert!(!format!("{error} {error:?}").contains("member-"), "{error}");
    }
}

#[test]
fn keeps_the_good_brands_next_to_the_malformed_ones() {
    let read = brands(&json!([
        { "slug": "good", "name": "Good", "count": 2 },
        "tatuaje",
        { "name": "No slug" },
        { "slug": null },
        { "slug": 7 },
        { "slug": "a/b" },
        { "slug": "bare" },
        { "slug": "nulls", "name": null, "count": null },
    ]));

    let kept: Vec<&str> = read
        .brands
        .iter()
        .map(|brand| brand.slug.as_str())
        .collect();
    assert_eq!(kept, ["good", "bare", "nulls"]);
    let counts: Vec<Option<u64>> = read.brands.iter().map(|brand| brand.count).collect();
    assert_eq!(counts, [Some(2), None, None]);
    assert!(read.unread.is_empty(), "{:?}", read.unread);
    assert_eq!(
        messages(&read.rejected),
        [
            "entry 1 of `brands` is not a JSON object",
            "entry 2 of `brands`: field `slug`: missing",
            "entry 3 of `brands`: field `slug`: missing",
            "entry 4 of `brands`: field `slug`: expected a text",
            r#"entry 5 of `brands` ("a/b"): field `slug`: not a segment of a url path: "a/b""#,
        ]
    );
}

/// A count only tells what to expect: it must not cost the cigars of a whole brand or line.
#[test]
fn keeps_an_entry_whose_count_cannot_be_read_and_names_the_count() {
    for count in [json!("107"), json!(-1), json!(1.5), json!([1])] {
        let brands = brands(&json!([{ "slug": "tatuaje", "count": count }]));
        let lines = lines(&json!([{ "id": "added-5", "sizeCount": count }]));

        assert!(brands.rejected.is_empty(), "{:?}", brands.rejected);
        assert_eq!(brands.brands[0].count, None, "{count}");
        assert_eq!(brands.unread, names(&["brands.count"]));
        assert!(lines.rejected.is_empty(), "{:?}", lines.rejected);
        assert_eq!(lines.lines[0].size_count, None, "{count}");
        assert_eq!(lines.unread, names(&["brand.families.sizeCount"]));
    }
}

/// The names are left out: only the ones of the single cigars are stored.
#[test]
fn does_not_look_at_the_names_of_a_brand_and_a_line() {
    let brands = brands(&json!([{ "slug": "tatuaje", "name": ["Tatuaje"] }]));
    let lines = lines(&json!([{ "id": "added-5", "name": {} }]));

    assert_eq!((brands.brands.len(), lines.lines.len()), (1, 1));
    assert!(brands.unread.is_empty(), "{:?}", brands.unread);
    assert!(lines.unread.is_empty(), "{:?}", lines.unread);
}

/// The slug becomes a part of the url of the brand: it must not lead to another path.
#[test]
fn rejects_a_slug_that_would_change_the_path_of_the_request() {
    let slugs = [
        "", ".", "..", "a/b", "a\\b", "a?b", "a#b", "%2e%2e", "a b", "a\n", "a\0",
    ];
    let entries: Vec<Value> = slugs.iter().map(|slug| json!({ "slug": slug })).collect();

    let read = brands(&Value::Array(entries));

    assert!(read.brands.is_empty(), "{:?}", read.brands);
    assert_eq!(read.rejected.len(), slugs.len());
}

/// The texts come from the site: a long one must not fill the log, nor a control character
/// change the terminal.
#[test]
fn cuts_and_escapes_the_texts_that_it_quotes() {
    let long = format!("\u{1b}/{}", "é".repeat(10_000));

    let brands = brands(&json!([{ "slug": long }, { "slug": "a", long.as_str(): 1 }]));
    let lines = lines(&json!([{ "id": long }]));

    let quoted = format!(r#""\u{{1b}}/{}...""#, "é".repeat(98));
    assert_eq!(
        messages(&brands.rejected),
        [format!(
            "entry 0 of `brands` ({quoted}): field `slug`: not a segment of a url path: {quoted}"
        )]
    );
    assert_eq!(
        messages(&lines.rejected),
        [format!(
            "entry 0 of `families` ({quoted}): field `id`: unknown form of a cigar id: {quoted}"
        )]
    );
    let unread: Vec<usize> = brands
        .unread
        .iter()
        .map(|name| name.chars().count())
        .collect();
    assert_eq!(unread, ["brands.".len() + 100 + "...".len()]);
    let debug = format!("{brands:?} {lines:?}");
    assert!(debug.chars().count() < 2_000, "{}", debug.chars().count());
}

#[test]
fn keeps_the_good_lines_next_to_the_malformed_ones() {
    let read = lines(&json!([
        { "id": "added-1", "name": "Good", "sizeCount": 2 },
        null,
        { "name": "No id" },
        { "id": 3 },
        { "id": "house-4", "name": "Unknown" },
        { "id": "community-7" },
        { "id": "added-8", "name": null, "sizeCount": null },
    ]));

    let bare = |id| Line {
        id,
        size_count: None,
    };
    let community = CigarId {
        kind: CigarKind::Community,
        number: 7,
    };
    assert_eq!(read.lines, [line(1, 2), bare(community), bare(added(8))]);
    assert_eq!(
        messages(&read.rejected),
        [
            "entry 1 of `families` is not a JSON object",
            "entry 2 of `families`: field `id`: missing",
            "entry 3 of `families`: field `id`: expected a text",
            r#"entry 4 of `families` ("house-4"): field `id`: unknown form of a cigar id: "house-4""#,
        ]
    );
}

#[test]
fn keeps_the_good_sizes_next_to_the_malformed_ones() {
    let read = sizes(&json!([
        { "id": "added-1" },
        [],
        {},
        { "id": null },
        { "id": "added-x" },
        { "id": "community-2" },
    ]));

    let community = CigarId {
        kind: CigarKind::Community,
        number: 2,
    };
    assert_eq!(read.cigars, [added(1), community]);
    assert_eq!(
        messages(&read.rejected),
        [
            "entry 1 of `sizes` is not a JSON object",
            "entry 2 of `sizes`: field `id`: missing",
            "entry 3 of `sizes`: field `id`: missing",
            r#"entry 4 of `sizes` ("added-x"): field `id`: unknown form of a cigar id: "added-x""#,
        ]
    );
}

#[test]
fn reads_empty_lists() {
    let read = brands(&json!([]));
    assert!(read.brands.is_empty() && read.rejected.is_empty());

    // a brand without lines
    let read = lines(&json!([]));
    assert!(read.lines.is_empty() && read.rejected.is_empty());

    let read = sizes(&json!([]));
    assert!(read.cigars.is_empty() && read.rejected.is_empty());
}

/// The same cigar can be listed by several lines and brands, hence only the run can leave out the
/// repeated ones.
#[test]
fn keeps_repeated_entries() {
    let brands = brands(&json!([{ "slug": "a" }, { "slug": "a" }]));
    let lines = lines(&json!([{ "id": "added-1" }, { "id": "added-1" }]));
    let sizes = sizes(&json!([{ "id": "added-1" }, { "id": "added-1" }]));

    assert_eq!(brands.brands.len(), 2);
    assert_eq!(lines.lines.len(), 2);
    assert_eq!(sizes.cigars, [added(1), added(1)]);
}

/// The sizes are what the site lists, `sizeCount` is only what the brand tells: both are kept.
#[test]
fn reads_a_size_count_that_differs_from_the_number_of_sizes() {
    let mut brand = raw(BRAND);
    brand["brand"]["families"] = json!([{ "id": "added-4935", "sizeCount": 9 }]);

    let read = parse_brand(&bytes(&brand)).unwrap();
    let listed = parse_sizes(SIZES_4935).unwrap();

    assert_eq!(read.lines[0].size_count, Some(9));
    assert_eq!(listed.cigars.len(), 4);
}

#[test]
fn names_the_attributes_that_are_not_read() {
    let brand_list = parse_brands(
        br#"{"total": 1, "brands": [{"slug": "a", "logo": "l"}, {"slug": "b", "logo": "m"}]}"#,
    )
    .unwrap();
    let brand = parse_brand(
        br#"{"total": 1, "brand": {"country": "x", "families": [{"id": "added-1", "msrp": 9}]}}"#,
    )
    .unwrap();
    let listed = parse_sizes(br#"{"total": 1, "sizes": [{"id": "added-1", "msrp": 9}]}"#).unwrap();
    let cigar = parse_cigar(&cigar_with("binder", json!("Habano"))).unwrap();
    let envelope = parse_cigar(br#"{"cigar": {"id": 1}, "photos": []}"#).unwrap();

    assert_eq!(brand_list.unread, names(&["brands.logo", "total"]));
    assert_eq!(
        brand.unread,
        names(&["brand.country", "brand.families.msrp", "total"])
    );
    assert_eq!(listed.unread, names(&["sizes.msrp", "total"]));
    assert_eq!(cigar.unread, names(&["cigar.binder"]));
    assert_eq!(envelope.unread, names(&["photos"]));
}

/// The message of the failure of each of the four parsers.
fn failures(response: &[u8]) -> [String; 4] {
    fn message<T: std::fmt::Debug>(result: Result<T, ResponseError>) -> String {
        result.unwrap_err().to_string()
    }
    [
        message(parse_brands(response)),
        message(parse_brand(response)),
        message(parse_sizes(response)),
        message(parse_cigar(response)),
    ]
}

#[test]
fn fails_on_bytes_that_are_not_json() {
    for response in [
        b"".as_slice(),
        b"Too Many Requests",
        b"<!DOCTYPE html><html><body>502 Bad Gateway</body></html>",
        br#"{"brands": [{"slug": "a"}"#,
    ] {
        let [brands, brand, sizes, cigar] = failures(response);

        for (message, start) in [
            (brands, "malformed list of brands: "),
            (brand, "malformed brand: "),
            (sizes, "malformed list of sizes: "),
            (cigar, "malformed cigar: "),
        ] {
            assert!(message.starts_with(start), "{message}");
            assert!(!message.contains("Gateway"), "{message}");
        }
    }
}

#[test]
fn fails_on_json_of_another_shape() {
    assert_eq!(
        failures(br#"[{"brands": []}]"#),
        [
            "malformed list of brands: not a JSON object",
            "malformed brand: not a JSON object",
            "malformed list of sizes: not a JSON object",
            "malformed cigar: not a JSON object",
        ]
    );
    assert_eq!(
        failures(br#"{"error": "Not found"}"#),
        [
            "malformed list of brands: field `brands`: missing",
            "malformed brand: field `brand`: missing",
            "malformed list of sizes: field `sizes`: missing",
            "malformed cigar: field `cigar`: missing",
        ]
    );
    assert_eq!(
        failures(br#"{"brands": {}, "brand": [], "sizes": "none", "cigar": 1}"#),
        [
            "malformed list of brands: field `brands`: expected a list",
            "malformed brand: field `brand`: expected an object",
            "malformed list of sizes: field `sizes`: expected a list",
            "malformed cigar: field `cigar`: expected an object",
        ]
    );
    let error = parse_brand(br#"{"brand": {"slug": "tatuaje"}}"#).unwrap_err();
    assert_eq!(
        error.to_string(),
        "malformed brand: field `families`: missing"
    );
}
