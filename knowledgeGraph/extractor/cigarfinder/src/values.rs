//! Reading of the pack sizes and times of cigarfinder.com.
//!
//! What other sources need as well is in `extractor_values`.

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Reads a positive integer written with digits only.
fn positive<T: std::str::FromStr + Default + PartialOrd>(text: &str) -> Option<T> {
    let text = text.trim();
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|number| *number > T::default())
}

/// Reads the number of cigars of a pack size, e.g. "Box of 20".
pub(crate) fn cigar_count(text: &str) -> Option<u32> {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    match words[..] {
        [count] | [count, "cigars" | "pack"] | ["box" | "pack", "of", count] => positive(count),
        [packs, "packs", "of", size, total, "total)"] => {
            let total: u32 = positive(total.strip_prefix('(')?)?;
            let product = positive::<u32>(packs)?.checked_mul(positive(size)?)?;
            (product == total).then_some(total)
        }
        _ => None,
    }
}

/// Reads an RFC 3339 time as Unix epoch.
pub(crate) fn unix_time(text: &str) -> Option<i64> {
    OffsetDateTime::parse(text.trim(), &Rfc3339)
        .ok()
        .map(OffsetDateTime::unix_timestamp)
}
