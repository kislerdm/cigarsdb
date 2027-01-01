//! The four responses of the API.
//!
//! The values are kept as sent: a number where a text is expected becomes its text, and a blank
//! text is read as an absent one. A malformed entry of a list does not fail the response, and a
//! repeated one is kept. The names of the attributes that are not read are listed in `unread`,
//! except the ones that are left out on purpose. The error messages quote nothing of a response but
//! the start of slugs and ids.
//!
//! A malformed count, or attribute of a cigar that is not stored or only stands in for a missing
//! one, does not fail what has it: it is read as absent, and its name is listed in `unread`.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use crate::id::{CigarId, IdError, shorten};

/// The name of a brand, which its cigars have as well.
const BRANDS_LEFT_OUT: &[&str] = &["name"];
/// Attributes of the brand that are known already, and the other brands.
const BRAND_LEFT_OUT: &[&str] = &["slug", "name", "related"];
/// Attributes of a line: its name, which its cigars have as well, the ones of one of its sizes only,
/// and links within the site.
const LINE_LEFT_OUT: &[&str] = &[
    "slug", "name", "wrapper", "country", "strength", "newestId", "linePath",
];
/// What the response with the sizes tells about their line.
const SIZES_LEFT_OUT: &[&str] = &[
    "stem",
    "brand",
    "canonicalId",
    "canonicalSlug",
    "canonicalKind",
    "linePath",
    "lineMainRef",
];
/// Attributes of a size, which the single cigar has as well.
const SIZE_LEFT_OUT: &[&str] = &[
    "label",
    "vitola",
    "dimensions",
    "sortableLength",
    "sortableRing",
    "discontinued",
];
/// `userId` is the ID of a member of the site: it must never be read. `shape` and `cigarType` are
/// ignored by the decision of the project. The others are kept by the site for itself.
const CIGAR_LEFT_OUT: &[&str] = &[
    "userId",
    "shape",
    "cigarType",
    "familyKey",
    "slug",
    "createdAt",
    "updatedAt",
];

/// The list of the brands.
#[derive(Debug)]
pub struct Brands {
    /// The entries that could be read.
    pub brands: Vec<Brand>,
    /// The entries that could not be read.
    pub rejected: Vec<RecordError>,
    /// Names of the attributes that are not read, e.g. `brands.logo`, or of a malformed count.
    pub unread: BTreeSet<String>,
}

/// A brand of the list.
#[derive(Debug, PartialEq, Eq)]
pub struct Brand {
    /// Names the brand in the url of its lines. It is a single segment of a url path.
    pub slug: String,
    /// Number of the lines of the brand. Absent, if it is malformed.
    pub count: Option<u64>,
}

/// The lines of one brand.
#[derive(Debug)]
pub struct BrandLines {
    /// The lines that could be read.
    pub lines: Vec<Line>,
    /// The entries that could not be read.
    pub rejected: Vec<RecordError>,
    /// Names of the attributes that are not read, e.g. `brand.families.msrp`, or of a malformed
    /// count.
    pub unread: BTreeSet<String>,
}

/// A line of a brand: cigars of one name in several sizes.
#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    /// Id of one cigar of the line. It lists the sizes of the line.
    pub id: CigarId,
    /// Number of the sizes. With 1, [`Line::id`] is the only cigar of the line. Absent, if it is
    /// malformed.
    pub size_count: Option<u64>,
}

/// The sizes of one line.
#[derive(Debug)]
pub struct Sizes {
    /// The ids of the single cigars of the line.
    pub cigars: Vec<CigarId>,
    /// The entries that could not be read.
    pub rejected: Vec<RecordError>,
    /// Names of the attributes that are not read, e.g. `sizes.msrp`.
    pub unread: BTreeSet<String>,
}

/// A single cigar. Every attribute but the number may be absent.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cigar {
    /// The number of its [`CigarId`]; the response does not tell the kind. The caller has to check
    /// that it is the requested one.
    pub id: u64,
    /// Brand.
    pub brand: Option<String>,
    /// Line, or series.
    pub line: Option<String>,
    /// The attribute `familyName`: the name of the line, if [`Cigar::line`] is absent.
    pub family_name: Option<String>,
    /// Name of the size.
    pub vitola: Option<String>,
    /// Wrapper tobacco.
    pub wrapper: Option<String>,
    /// Country.
    pub country: Option<String>,
    /// Strength.
    pub strength: Option<String>,
    /// Length in inches, e.g. "5.00".
    pub length_inches: Option<String>,
    /// Ring gauge.
    pub ring_gauge: Option<String>,
    /// Free text description.
    pub description: Option<String>,
    /// Whether the cigar is not made anymore.
    pub discontinued: Option<bool>,
    /// Whether the site hides the cigar.
    pub hidden: Option<bool>,
    /// Names of the attributes that are not read, e.g. `cigar.binder`, or of a malformed one that
    /// does not cost the cigar, e.g. `cigar.hidden`.
    pub unread: BTreeSet<String>,
}

/// The bytes are not the expected response.
#[derive(Debug, thiserror::Error)]
pub enum ResponseError {
    /// The bytes are not JSON, e.g. an HTML error page.
    #[error("malformed {response}: {source}")]
    NotJson {
        /// What was expected.
        response: &'static str,
        /// Where the bytes stop being JSON.
        source: serde_json::Error,
    },
    /// The JSON is not an object.
    #[error("malformed {response}: not a JSON object")]
    NotAnObject {
        /// What was expected.
        response: &'static str,
    },
    /// An attribute that the response cannot be read without is missing or unexpected. A single
    /// cigar is a response of its own, hence an unexpected attribute of it that is stored is one of
    /// these.
    #[error("malformed {response}: {source}")]
    Field {
        /// What was expected.
        response: &'static str,
        /// The attribute.
        source: FieldError,
    },
}

/// An entry of a list that could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// The entry is not a JSON object.
    #[error("entry {index} of `{list}` is not a JSON object")]
    NotAnObject {
        /// Name of the list.
        list: &'static str,
        /// Position of the entry in the list.
        index: usize,
    },
    /// An attribute of the entry is missing or unexpected.
    #[error(
        "entry {index} of `{list}`{}: {source}",
        .key.as_ref().map_or_else(String::new, |key| format!(" ({key:?})"))
    )]
    Field {
        /// Name of the list.
        list: &'static str,
        /// Position of the entry in the list.
        index: usize,
        /// The start of the `slug` or `id` of the entry, if it is a text.
        key: Option<String>,
        /// The attribute.
        source: FieldError,
    },
}

/// An attribute that cannot be read.
#[derive(Debug, thiserror::Error)]
#[error("field `{field}`: {problem}")]
pub struct FieldError {
    /// Name of the attribute.
    pub field: &'static str,
    /// What is wrong with it.
    pub problem: Problem,
}

/// What is wrong with an attribute.
#[derive(Debug, thiserror::Error)]
pub enum Problem {
    /// The attribute is required, and it is absent or null.
    #[error("missing")]
    Missing,
    /// The value has another type.
    #[error("expected {0}")]
    Expected(&'static str),
    /// The value is not the id of a cigar.
    #[error(transparent)]
    Id(#[from] IdError),
    /// The slug cannot be a part of a url. Only its start is kept.
    #[error("not a segment of a url path: {0:?}")]
    Slug(String),
}

/// Reads the list of the brands.
///
/// # Errors
///
/// [`ResponseError`] if the bytes are not a list of brands.
pub fn parse_brands(bytes: &[u8]) -> Result<Brands, ResponseError> {
    const RESPONSE: &str = "list of brands";
    let mut envelope = Object::parse(bytes, RESPONSE)?;
    let entries = envelope
        .required("brands", list)
        .map_err(in_response(RESPONSE))?;
    let mut unread = BTreeSet::new();
    envelope.unread("", &[], &mut unread);

    let (brands, rejected) = read_entries(entries, "brands", "slug", |mut entry| {
        let brand = Brand {
            slug: entry.required("slug", slug)?,
            count: entry.count("count"),
        };
        entry.unread("brands.", BRANDS_LEFT_OUT, &mut unread);
        Ok(brand)
    });
    Ok(Brands {
        brands,
        rejected,
        unread,
    })
}

/// Reads the lines of one brand.
///
/// # Errors
///
/// [`ResponseError`] if the bytes are not a brand with its lines.
pub fn parse_brand(bytes: &[u8]) -> Result<BrandLines, ResponseError> {
    const RESPONSE: &str = "brand";
    let mut envelope = Object::parse(bytes, RESPONSE)?;
    let mut brand = envelope
        .required("brand", object)
        .map_err(in_response(RESPONSE))?;
    let entries = brand
        .required("families", list)
        .map_err(in_response(RESPONSE))?;
    let mut unread = BTreeSet::new();
    envelope.unread("", &[], &mut unread);
    brand.unread("brand.", BRAND_LEFT_OUT, &mut unread);

    let (lines, rejected) = read_entries(entries, "families", "id", |mut entry| {
        let line = Line {
            id: entry.required("id", id)?,
            size_count: entry.count("sizeCount"),
        };
        entry.unread("brand.families.", LINE_LEFT_OUT, &mut unread);
        Ok(line)
    });
    Ok(BrandLines {
        lines,
        rejected,
        unread,
    })
}

/// Reads the sizes of one line.
///
/// # Errors
///
/// [`ResponseError`] if the bytes are not a list of sizes.
pub fn parse_sizes(bytes: &[u8]) -> Result<Sizes, ResponseError> {
    const RESPONSE: &str = "list of sizes";
    let mut envelope = Object::parse(bytes, RESPONSE)?;
    let entries = envelope
        .required("sizes", list)
        .map_err(in_response(RESPONSE))?;
    let mut unread = BTreeSet::new();
    envelope.unread("", SIZES_LEFT_OUT, &mut unread);

    let (cigars, rejected) = read_entries(entries, "sizes", "id", |mut entry| {
        let cigar = entry.required("id", id)?;
        entry.unread("sizes.", SIZE_LEFT_OUT, &mut unread);
        Ok(cigar)
    });
    Ok(Sizes {
        cigars,
        rejected,
        unread,
    })
}

/// Reads a single cigar.
///
/// # Errors
///
/// [`ResponseError`] if the bytes are not a cigar, or one of its attributes is unexpected.
pub fn parse_cigar(bytes: &[u8]) -> Result<Cigar, ResponseError> {
    const RESPONSE: &str = "cigar";
    let mut envelope = Object::parse(bytes, RESPONSE)?;
    let fields = envelope
        .required("cigar", object)
        .map_err(in_response(RESPONSE))?;
    let mut cigar = read_cigar(fields).map_err(in_response(RESPONSE))?;
    envelope.unread("", &[], &mut cigar.unread);
    Ok(cigar)
}

fn read_cigar(mut fields: Object) -> Result<Cigar, FieldError> {
    let mut cigar = Cigar {
        id: fields.required("id", number)?,
        brand: fields.text("brand")?,
        line: fields.text("line")?,
        family_name: fields.tolerated_text("familyName"),
        vitola: fields.text("vitola")?,
        wrapper: fields.text("wrapper")?,
        country: fields.text("country")?,
        strength: fields.text("strength")?,
        length_inches: fields.text("lengthInches")?,
        ring_gauge: fields.text("ringGauge")?,
        description: fields.text("description")?,
        discontinued: fields.optional("discontinued", flag)?,
        hidden: fields.tolerated("hidden", Value::as_bool),
        unread: BTreeSet::new(),
    };
    fields.unread("cigar.", CIGAR_LEFT_OUT, &mut cigar.unread);
    Ok(cigar)
}

fn in_response(response: &'static str) -> impl Fn(FieldError) -> ResponseError {
    move |source| ResponseError::Field { response, source }
}

/// Reads every entry of a list on its own. `key` is the attribute that names an entry.
fn read_entries<T>(
    entries: Vec<Value>,
    list: &'static str,
    key: &str,
    mut read: impl FnMut(Object) -> Result<T, FieldError>,
) -> (Vec<T>, Vec<RecordError>) {
    let mut records = Vec::new();
    let mut rejected = Vec::new();
    for (index, entry) in entries.into_iter().enumerate() {
        let Value::Object(fields) = entry else {
            rejected.push(RecordError::NotAnObject { list, index });
            continue;
        };
        let key = fields.get(key).and_then(Value::as_str).map(shorten);
        match read(Object(fields)) {
            Ok(record) => records.push(record),
            Err(source) => rejected.push(RecordError::Field {
                list,
                index,
                key,
                source,
            }),
        }
    }
    (records, rejected)
}

/// A JSON object whose attributes are taken as they are read, so that the unread ones remain.
struct Object(Map<String, Value>);

impl Object {
    fn parse(bytes: &[u8], response: &'static str) -> Result<Self, ResponseError> {
        let value = serde_json::from_slice(bytes)
            .map_err(|source| ResponseError::NotJson { response, source })?;
        match value {
            Value::Object(fields) => Ok(Self(fields)),
            _ => Err(ResponseError::NotAnObject { response }),
        }
    }

    /// Takes an attribute that may be absent or null.
    fn optional<T>(
        &mut self,
        field: &'static str,
        read: impl FnOnce(Value) -> Result<T, Problem>,
    ) -> Result<Option<T>, FieldError> {
        self.0
            .remove(field)
            .filter(|value| !value.is_null())
            .map(read)
            .transpose()
            .map_err(|problem| FieldError { field, problem })
    }

    fn required<T>(
        &mut self,
        field: &'static str,
        read: impl FnOnce(Value) -> Result<T, Problem>,
    ) -> Result<T, FieldError> {
        self.optional(field, read)?.ok_or(FieldError {
            field,
            problem: Problem::Missing,
        })
    }

    /// Takes a text that may be absent, null, or blank.
    fn text(&mut self, field: &'static str) -> Result<Option<String>, FieldError> {
        Ok(self
            .optional(field, text)?
            .filter(|text| !text.trim().is_empty()))
    }

    /// Takes a count, which only tells what to expect.
    fn count(&mut self, field: &str) -> Option<u64> {
        self.tolerated(field, Value::as_u64)
    }

    /// Takes a text that the cigar is not lost for, and that may be absent, null, or blank.
    fn tolerated_text(&mut self, field: &str) -> Option<String> {
        self.tolerated(field, |value| text(value.clone()).ok())
            .filter(|text| !text.trim().is_empty())
    }

    /// Takes an attribute that may be absent or null. A malformed one fails nothing, but remains as
    /// an unread attribute.
    fn tolerated<T>(&mut self, field: &str, read: impl FnOnce(&Value) -> Option<T>) -> Option<T> {
        let value = self.0.get(field)?;
        let read = read(value);
        if read.is_some() || value.is_null() {
            self.0.remove(field);
        }
        read
    }

    /// Adds the names of the attributes that were neither read nor left out on purpose.
    fn unread(self, path: &str, left_out: &[&str], names: &mut BTreeSet<String>) {
        names.extend(
            self.0
                .keys()
                .filter(|name| !left_out.contains(&name.as_str()))
                .map(|name| format!("{path}{}", shorten(name))),
        );
    }
}

fn text(value: Value) -> Result<String, Problem> {
    match value {
        Value::String(text) => Ok(text),
        Value::Number(number) => Ok(number.to_string()),
        _ => Err(Problem::Expected("a text or a number")),
    }
}

fn number(value: Value) -> Result<u64, Problem> {
    match value {
        Value::Number(number) => number.as_u64(),
        _ => None,
    }
    .ok_or(Problem::Expected("a whole number of 0 or more"))
}

#[allow(clippy::needless_pass_by_value)] // the signature of all the readers
fn flag(value: Value) -> Result<bool, Problem> {
    value.as_bool().ok_or(Problem::Expected("true or false"))
}

fn list(value: Value) -> Result<Vec<Value>, Problem> {
    match value {
        Value::Array(entries) => Ok(entries),
        _ => Err(Problem::Expected("a list")),
    }
}

fn object(value: Value) -> Result<Object, Problem> {
    match value {
        Value::Object(fields) => Ok(Object(fields)),
        _ => Err(Problem::Expected("an object")),
    }
}

fn id(value: Value) -> Result<CigarId, Problem> {
    let Value::String(text) = value else {
        return Err(Problem::Expected("a text"));
    };
    Ok(text.parse()?)
}

/// The slug is put into a url as is: a slash, a query or `..` would lead to another one.
fn slug(value: Value) -> Result<String, Problem> {
    let Value::String(slug) = value else {
        return Err(Problem::Expected("a text"));
    };
    let unsafe_in_a_path = |character: char| {
        matches!(character, '/' | '\\' | '?' | '#' | '%')
            || character.is_whitespace()
            || character.is_control()
    };
    if ["", ".", ".."].contains(&slug.as_str()) || slug.contains(unsafe_in_a_path) {
        return Err(Problem::Slug(shorten(&slug)));
    }
    Ok(slug)
}
