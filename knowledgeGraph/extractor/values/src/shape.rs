//! The geometry of a cigar: its length and ring gauge.

use std::ops::RangeInclusive;

use crate::key;

/// Millimetres in an inch, for a source that gives lengths in inches without telling the unit.
pub const INCH: f64 = 25.4;
/// The lengths of cigars, in millimetres. Any other length is given in another unit than told.
const LENGTHS: RangeInclusive<f64> = 50.0..=300.0;

/// The number of millimetres in the unit of a length: "in", "inch", "inches", "cm" or "mm", in any
/// case. Any other unit, or none, gives no value.
#[must_use]
pub fn millimetres_per(unit: &str) -> Option<f64> {
    match key(unit).as_str() {
        "in" | "inch" | "inches" => Some(INCH),
        "cm" => Some(10.0),
        "mm" => Some(1.0),
        _ => None,
    }
}

/// Reads the length of a cigar as a decimal number, and converts it to millimetres. `per_unit` is
/// the number of millimetres in its unit: [`INCH`], or what [`millimetres_per`] gives. A length in
/// inches may be followed by `"`.
///
/// The result is rounded to 0.001 mm, so that equal lengths give equal numbers: `6 * 25.4` is not
/// `152.4`. A result out of 50 to 300 mm gives no value: the unit is another one than told.
#[must_use]
pub fn millimetres(text: &str, per_unit: f64) -> Option<f64> {
    let text = text.trim();
    #[allow(clippy::float_cmp)] // the constant itself
    let number = match text.strip_suffix('"') {
        Some(number) if per_unit == INCH => number.trim_end(),
        _ => text,
    };
    if !number.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let millimetres = (number.parse::<f64>().ok()? * per_unit * 1000.0).round() / 1000.0;
    LENGTHS.contains(&millimetres).then_some(millimetres)
}

/// Reads a ring gauge: a positive integer written with digits only.
#[must_use]
pub fn ring_gauge(text: &str) -> Option<i64> {
    let text = text.trim();
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|&ring| ring > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_units_of_a_length() {
        for (unit, expected) in [
            ("in", Some(INCH)),
            (" Inch ", Some(INCH)),
            ("INCHES", Some(INCH)),
            ("cm", Some(10.0)),
            ("mm", Some(1.0)),
            ("", None),
            ("ft", None),
        ] {
            assert_eq!(millimetres_per(unit), expected, "{unit}");
        }
    }

    #[test]
    fn converts_a_length_to_millimetres() {
        for (text, per_unit, expected) in [
            ("5.50", INCH, Some(139.7)),
            ("6", INCH, Some(152.4)),
            (" 7.00\" ", INCH, Some(177.8)),
            ("7 \"", INCH, Some(177.8)),
            ("5.123", INCH, Some(130.124)), // 130.1242 mm
            ("15.2", 10.0, Some(152.0)),
            ("50", 1.0, Some(50.0)),
            ("300", 1.0, Some(300.0)),
            ("49.999", 1.0, None),
            ("300.001", 1.0, None),
            ("152", INCH, None),
            ("15.2\"", 10.0, None),
            ("5 1/2", INCH, None),
            ("5,5", INCH, None),
            ("+6", INCH, None),
            ("1e2", 1.0, None),
            ("", INCH, None),
        ] {
            assert_eq!(millimetres(text, per_unit), expected, "{text} {per_unit}");
        }
    }

    #[test]
    fn reads_a_ring_gauge() {
        for (text, expected) in [
            ("52", Some(52)),
            (" 50 ", Some(50)),
            ("0", None),
            ("-50", None),
            ("+50", None),
            ("50.5", None),
            ("", None),
        ] {
            assert_eq!(ring_gauge(text), expected, "{text}");
        }
    }
}
