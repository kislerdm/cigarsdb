//! Conversions of the values of the data sources that several extractors need.
//!
//! Texts are never changed: they are only recognised, split, or read as a number. A text that
//! cannot be read with certainty gives no value, it is never guessed.

mod placeholder;
mod shape;
mod tobacco;

pub use placeholder::{is_german_placeholder, is_placeholder};
pub use shape::{INCH, millimetres, millimetres_per, ring_gauge};
pub use tobacco::{Tobacco, tobacco};

/// The words of the text in lower case, separated by one space, to compare it.
fn key(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}
