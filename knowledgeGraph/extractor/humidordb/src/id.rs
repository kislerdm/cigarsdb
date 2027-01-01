//! The id of a single cigar.

use std::fmt;
use std::str::FromStr;

/// The root of the API of the site.
pub(crate) const API: &str = "https://humidordb.com/api";

/// Where the site keeps a cigar: it decides the endpoint that serves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CigarKind {
    /// Ids of the form `added-<number>`.
    Added,
    /// Ids of the form `community-<number>`, which the script of the site reads from another
    /// endpoint.
    Community,
}

impl CigarKind {
    const fn prefix(self) -> &'static str {
        match self {
            Self::Added => "added-",
            Self::Community => "community-",
        }
    }
}

/// The id of a single cigar, e.g. `added-4935`. A line has the id of one of its cigars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CigarId {
    /// Which endpoint serves the cigar.
    pub kind: CigarKind,
    /// The number of the cigar, unique within its kind.
    pub number: u64,
}

impl CigarId {
    /// The url of the cigar in the API.
    #[must_use]
    pub fn url(self) -> String {
        let endpoint = match self.kind {
            CigarKind::Added => "user-submitted-cigars",
            CigarKind::Community => "community-cigars",
        };
        format!("{API}/{endpoint}/{}", self.number)
    }
}

impl fmt::Display for CigarId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}{}", self.kind.prefix(), self.number)
    }
}

/// A text is not the id of a cigar. Only its start is kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown form of a cigar id: {0:?}")]
pub struct IdError(String);

impl FromStr for CigarId {
    type Err = IdError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        [CigarKind::Added, CigarKind::Community]
            .into_iter()
            .find_map(|kind| {
                let digits = text.strip_prefix(kind.prefix())?;
                let number: u64 = digits.parse().ok()?;
                // another spelling of the number, e.g. "+5" or "05", is another form
                (number.to_string() == digits).then_some(Self { kind, number })
            })
            .ok_or_else(|| IdError(shorten(text)))
    }
}

/// The start of a text of the site, to quote it: it can be of any length.
pub(crate) fn shorten(text: &str) -> String {
    const MAX_CHARS: usize = 100;
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}
