//! The id of a single cigar of humidordb.com.

#![allow(clippy::unwrap_used)]

use extractor_humidordb::{CigarId, CigarKind};

#[test]
fn reads_the_kind_and_the_number_and_gives_the_url_of_the_cigar() {
    for (text, kind, number, url) in [
        (
            "added-4935",
            CigarKind::Added,
            4935,
            "https://humidordb.com/api/user-submitted-cigars/4935",
        ),
        (
            "community-12",
            CigarKind::Community,
            12,
            "https://humidordb.com/api/community-cigars/12",
        ),
    ] {
        let id: CigarId = text.parse().unwrap();

        assert_eq!(id, CigarId { kind, number });
        assert_eq!(id.url(), url);
        assert_eq!(id.to_string(), text);
    }
}

/// Another form may name another endpoint, and a number in another spelling another url.
#[test]
fn rejects_an_id_of_an_unknown_form_and_names_it() {
    for text in [
        "",
        "4935",
        "added",
        "added-",
        "added-x",
        "added-+5",
        "added--5",
        "added-05",
        "added-5.0",
        "added-5 ",
        " added-5",
        "added-5/../6",
        "added-18446744073709551616",
        "Added-5",
        "user-5",
        "community-5-6",
    ] {
        let error = text.parse::<CigarId>().unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("unknown form of a cigar id: {text:?}")
        );
    }
}
