//! The sitemap to the pages of the cigars and of the series.

#![allow(clippy::unwrap_used)]

use extractor_cigarworld::{Sitemap, SitemapError, parse_sitemap};

/// An excerpt of real entries of `sitemap_de.xml`: the whole file has 10 MB.
const EXCERPT: &[u8] = include_bytes!("fixtures/sitemap_de.xml");

fn urls(paths: &[&str]) -> Vec<String> {
    paths
        .iter()
        .map(|path| format!("https://www.cigarworld.de/zigarren/{path}"))
        .collect()
}

fn sitemap(locs: &[&str]) -> Sitemap {
    let entries: Vec<String> = locs
        .iter()
        .map(|loc| format!("<url><loc>{loc}</loc></url>"))
        .collect();
    let entries = entries.concat();
    parse_sitemap(format!("<urlset>{entries}</urlset>").as_bytes()).unwrap()
}

#[test]
fn the_pages_of_the_cigars_and_series_are_read_in_the_order_of_the_sitemap() {
    let sitemap = parse_sitemap(EXCERPT).unwrap();

    assert_eq!(
        sitemap.cigars,
        urls(&[
            "dominikanische-republik/blanco-prelude-01103_190",
            "dominikanische-republik/davidoff-grand-cru-no-2-01180031_4682",
            "dominikanische-republik/davidoff-grand-cru-no-5-01180031_4685",
            "nicaragua/drew-estate-acid-mega-frueher-war-dies-die-kuba-kuba-aus-der-blue-line-01314001_4224",
            "nicaragua/diesel-barrel-aged-robusto-90016192_48511",
            "rocky-patel-black-rhino-bundle-colorado-robusto-90016644_55326",
            "sampler/kuba/partagas-sampler-maestra-3-zigarren-90017354_57090",
            "kuba/regulares/bolivar-royal-coronas-01001_3",
            "dominikanische-republik/principle-cigars-archive-collection-money-to-burn-$-1-000-the-new-york-central-90017447_34266",
        ])
    );
    assert_eq!(
        sitemap.series,
        urls(&[
            "dominikanische-republik/blanco-01103",
            "nicaragua/drew-estate-acid-01314001",
            "sampler/gurkha-sampler-90013508",
            "nicaragua/diesel-barrel-aged-90016192",
            "les-privatiers-limited-edition-90017597",
        ])
    );
    assert_eq!(sitemap.unknown, Vec::<String>::new());
}

#[test]
fn a_url_of_another_shape_under_the_cigars_is_unknown_and_not_requested() {
    let locs = urls(&[
        "",
        "nicaragua",
        "nicaragua/acid-01314001/",
        "nicaragua//acid-01314001",
        "nicaragua/davidoff-signature-2000",
        "nicaragua/acid_4224",
        "nicaragua/acid-01314001_",
        "nicaragua/-01314001",
        "nicaragua/acid-01314001?mySMKategorie=2",
        "nicaragua/acid-01314001#top",
        "nicaragua/a&amp;b-01314001",
        "nicaragua/a%2e-01314001",
        "nicaragua/a b-01314001",
        "../shop/suche-01314001",
        "./acid-01314001",
    ]);
    let locs: Vec<&str> = locs.iter().map(String::as_str).collect();

    let sitemap = sitemap(&locs);

    assert_eq!(sitemap.cigars, Vec::<String>::new());
    assert_eq!(sitemap.series, Vec::<String>::new());
    assert_eq!(sitemap.unknown, locs);
}

#[test]
fn the_pages_outside_of_the_cigars_are_left_out() {
    let sitemap = sitemap(&[
        "https://www.cigarworld.de/zigarren",
        "https://www.cigarworld.de/en/zigarren/nicaragua/acid-01314001_4224",
        "https://www.cigarworld.de/zigarrenzubehoer/medien/rainer-klis-90012944",
        "https://www.cigarworld.de/zigarillos/niederlande/de-olifant-classic-30001650",
        "https://example.com/zigarren/nicaragua/acid-01314001_4224",
    ]);

    assert_eq!(sitemap, Sitemap::default());
}

#[test]
fn a_url_listed_twice_is_read_once() {
    let cigar = "https://www.cigarworld.de/zigarren/nicaragua/acid-01314001_4224";
    let series = "https://www.cigarworld.de/zigarren/nicaragua/acid-01314001";
    let other = "https://www.cigarworld.de/zigarren/nicaragua";

    // the file is indented, hence a url can be surrounded by white space
    let sitemap = sitemap(&[
        cigar,
        series,
        other,
        &format!("\n  {cigar}\n  "),
        series,
        other,
    ]);

    assert_eq!(sitemap.cigars, [cigar]);
    assert_eq!(sitemap.series, [series]);
    assert_eq!(sitemap.unknown, [other]);
}

#[test]
fn an_index_of_sitemaps_and_a_page_are_not_a_sitemap() {
    for bytes in [
        "",
        "<!DOCTYPE html><html></html>",
        "<sitemapindex><sitemap><loc>https://www.cigarworld.de/sitemap_de.xml</loc></sitemap></sitemapindex>",
    ] {
        assert!(
            matches!(
                parse_sitemap(bytes.as_bytes()),
                Err(SitemapError::NotASitemap)
            ),
            "{bytes}"
        );
    }
}

#[test]
fn a_sitemap_that_breaks_off_fails_as_a_whole() {
    let cut = &EXCERPT[..EXCERPT.len() / 2];

    assert!(matches!(parse_sitemap(cut), Err(SitemapError::Truncated)));
    assert!(matches!(
        parse_sitemap(b"<urlset><url><loc>https://www.cigarworld.de</urlset>"),
        Err(SitemapError::Truncated)
    ));
}

#[test]
fn bytes_that_are_not_utf_8_fail() {
    assert!(matches!(
        parse_sitemap(b"<urlset>\xff</urlset>"),
        Err(SitemapError::Encoding(_))
    ));
}
