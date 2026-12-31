//! One page of the products listing of the cigarfinder.com API.
//!
//! The catalogue is filled by many sellers, hence every field of a record is optional, and the
//! values are kept as sent. A blank text is read as an absent one. Unknown fields are ignored, but
//! the ones of the specifications are listed in [`Specifications::unread`].

use std::collections::BTreeSet;

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

type Fields = Map<String, Value>;

/// A page of the products listing.
#[derive(Debug)]
pub struct Page {
    /// Number of products in the whole catalogue, not only on this page.
    pub count: u64,
    /// The records of the page that could be read.
    pub products: Vec<Product>,
    /// The records of the page that could not be read.
    pub rejected: Vec<RecordError>,
}

/// A product offered by a seller: a cigar, or an accessory, see [`Product::category_id`].
#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Product {
    /// Identifier of the product at cigarfinder.com.
    pub id: Option<u64>,
    /// Address of the product at the seller.
    #[serde(deserialize_with = "text")]
    pub link: Option<String>,
    /// Name, which may include the vitola and the pack size.
    #[serde(deserialize_with = "text")]
    pub name: Option<String>,
    /// Another name, which may include another brand and the pack size.
    #[serde(deserialize_with = "text")]
    pub title: Option<String>,
    /// Brand, series, or category.
    #[serde(deserialize_with = "text")]
    pub brand_name: Option<String>,
    /// Free text description.
    #[serde(deserialize_with = "text")]
    pub description: Option<String>,
    /// Price in the minor unit of a currency that the API does not name.
    pub price: Option<u64>,
    /// Name of the shop.
    #[serde(deserialize_with = "text")]
    pub seller: Option<String>,
    /// Pack size, e.g. "Box of 20".
    #[serde(deserialize_with = "text")]
    pub quantity: Option<String>,
    /// Time of the latest update of the offer, RFC 3339.
    #[serde(deserialize_with = "text")]
    pub refreshed_at: Option<String>,
    /// Ring gauge.
    #[serde(deserialize_with = "text")]
    pub ring: Option<String>,
    /// Length in inches, unless [`Specifications::length_unit`] names another unit.
    #[serde(deserialize_with = "text")]
    pub length: Option<String>,
    /// Vitola.
    #[serde(deserialize_with = "text")]
    pub shape: Option<String>,
    /// Country.
    #[serde(deserialize_with = "text")]
    pub country: Option<String>,
    /// Wrapper tobacco.
    #[serde(deserialize_with = "text")]
    pub wrapper: Option<String>,
    /// Filler tobacco.
    #[serde(deserialize_with = "text")]
    pub filler: Option<String>,
    /// Strength, or body.
    #[serde(deserialize_with = "text")]
    pub strength: Option<String>,
    /// Image stored by cigarfinder.com.
    #[serde(deserialize_with = "text")]
    pub image_url: Option<String>,
    /// Image at the seller.
    #[serde(deserialize_with = "text")]
    pub link_to_image: Option<String>,
    /// Identifier of the category.
    pub category_id: Option<u64>,
    /// Name of the category, e.g. "Cigars", or "Accessories".
    #[serde(deserialize_with = "text")]
    pub category_title: Option<String>,
    /// Attributes as the seller names them.
    #[serde(deserialize_with = "specifications")]
    pub specifications: Specifications,
}

/// Attributes of a [`Product`] as its seller names them. The sellers use different names for the
/// same attribute, and their values may differ from the ones of the product.
#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Specifications {
    /// Pack size.
    #[serde(deserialize_with = "text")]
    pub quantity: Option<String>,
    /// The field `type`: the pack size, or the kind of an accessory.
    #[serde(rename = "type", deserialize_with = "text")]
    pub kind: Option<String>,
    /// Pack size.
    #[serde(deserialize_with = "text")]
    pub packaging: Option<String>,
    /// Pack size.
    #[serde(deserialize_with = "text")]
    pub quantity_per_packaging: Option<String>,
    /// Ring gauge.
    #[serde(deserialize_with = "text")]
    pub ring: Option<String>,
    /// Length in inches, possibly followed by `"`, unless `length_unit` names another unit.
    #[serde(deserialize_with = "text")]
    pub length: Option<String>,
    /// Unit of the length, e.g. "Inches".
    #[serde(deserialize_with = "text")]
    pub length_unit: Option<String>,
    /// Vitola.
    #[serde(deserialize_with = "text")]
    pub shape: Option<String>,
    /// Country.
    #[serde(deserialize_with = "text")]
    pub country: Option<String>,
    /// Another name of the country.
    #[serde(deserialize_with = "text")]
    pub origin: Option<String>,
    /// Wrapper tobacco.
    #[serde(deserialize_with = "text")]
    pub wrapper: Option<String>,
    /// Shade of the wrapper.
    #[serde(deserialize_with = "text")]
    pub wrapper_shade: Option<String>,
    /// Binder tobacco.
    #[serde(deserialize_with = "text")]
    pub binder: Option<String>,
    /// Filler tobacco.
    #[serde(deserialize_with = "text")]
    pub filler: Option<String>,
    /// Another name of the filler tobacco.
    #[serde(deserialize_with = "text")]
    pub fillers: Option<String>,
    /// Strength, or body.
    #[serde(deserialize_with = "text")]
    pub strength: Option<String>,
    /// Comma separated flavours.
    #[serde(deserialize_with = "text")]
    pub flavor: Option<String>,
    /// Images at the seller.
    #[serde(deserialize_with = "texts")]
    pub image_urls: Vec<String>,
    /// Names of the attributes that are not read. The sellers name them freely, hence they show
    /// which data are missed.
    #[serde(flatten, deserialize_with = "names")]
    pub unread: BTreeSet<String>,
}

/// The bytes are not a page of products.
#[derive(Debug, thiserror::Error)]
pub enum PageError {
    /// The bytes are not a JSON object with the list `products` and the number `count`.
    #[error("malformed page of products: {0}")]
    Malformed(#[from] serde_json::Error),
}

/// A record of a page that could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// The record is not a JSON object.
    #[error("record {index} is not a JSON object")]
    NotAnObject {
        /// Position of the record on the page.
        index: usize,
    },
    /// A field of the record has an unexpected type.
    #[error(
        "record {index} (id {}): field `{field}`: {source}",
        .id.map_or_else(|| "unknown".to_owned(), |id| id.to_string())
    )]
    Field {
        /// Position of the record on the page.
        index: usize,
        /// [`Product::id`], if it could be read.
        id: Option<u64>,
        /// Name of the field.
        field: String,
        /// What is wrong with the value.
        source: serde_json::Error,
    },
}

#[derive(Deserialize)]
struct Envelope {
    products: Vec<Value>,
    count: u64,
}

/// Reads one page of the products listing. A malformed record does not fail the page: it is
/// returned in [`Page::rejected`].
///
/// # Errors
///
/// [`PageError::Malformed`] if the bytes are not a page of products.
pub fn parse_page(bytes: &[u8]) -> Result<Page, PageError> {
    // read as a map first: serde would also read an array as a struct, field by field
    let envelope: Fields = serde_json::from_slice(bytes)?;
    let Envelope { products, count } = Envelope::deserialize(Value::Object(envelope))?;

    let mut page = Page {
        count,
        products: Vec::new(),
        rejected: Vec::new(),
    };
    for (index, record) in products.iter().enumerate() {
        match parse_record(index, record) {
            Ok(product) => page.products.push(product),
            Err(error) => page.rejected.push(error),
        }
    }
    Ok(page)
}

fn parse_record(index: usize, record: &Value) -> Result<Product, RecordError> {
    // as in `parse_page`: an array must not be read as a struct
    let Some(fields) = record.as_object() else {
        return Err(RecordError::NotAnObject { index });
    };
    Product::deserialize(record).map_err(|source| RecordError::Field {
        index,
        id: fields.get("id").and_then(Value::as_u64),
        field: faulty_field::<Product>(fields),
        source,
    })
}

/// serde does not say which field failed. All fields are optional, hence each can be read alone.
fn faulty_field<T: DeserializeOwned>(fields: &Fields) -> String {
    fields
        .iter()
        .find(|&(name, value)| {
            let alone = Fields::from_iter([(name.clone(), value.clone())]);
            T::deserialize(Value::Object(alone)).is_err()
        })
        .map_or_else(|| "unknown".to_owned(), |(name, _)| name.clone())
}

fn specifications<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Specifications, D::Error> {
    let Some(fields) = Option::<Fields>::deserialize(deserializer)? else {
        return Ok(Specifications::default());
    };
    Specifications::deserialize(Value::Object(fields.clone())).map_err(|error| {
        D::Error::custom(format!(
            "`{}`: {error}",
            faulty_field::<Specifications>(&fields)
        ))
    })
}

fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    into_text(Value::deserialize(deserializer)?).map_err(D::Error::custom)
}

/// Reads a list of texts. A single text is a list of one.
fn texts<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let values = match Value::deserialize(deserializer)? {
        Value::Array(values) => values,
        value => vec![value],
    };
    values
        .into_iter()
        .filter_map(|value| into_text(value).transpose())
        .collect::<Result<_, _>>()
        .map_err(D::Error::custom)
}

fn names<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeSet<String>, D::Error> {
    let fields = Fields::deserialize(deserializer)?;
    Ok(fields.into_iter().map(|(name, _)| name).collect())
}

fn into_text(value: Value) -> Result<Option<String>, &'static str> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text).filter(|text| !text.trim().is_empty())),
        Value::Number(number) => Ok(Some(number.to_string())),
        Value::Bool(_) | Value::Array(_) | Value::Object(_) => Err("expected a text or a number"),
    }
}
