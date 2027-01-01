//! The conversion of a [`Brand`], a [`Series`] and a [`Cigar`] to a graph of the data model each,
//! with the `Fact` of its page.
//!
//! Texts are written exactly as the page states them. Only numbers are parsed, the length is
//! converted to millimetres, and a tobacco follows the rule of all extractors, see
//! [`extractor_values::tobacco`]. A missing value, or a placeholder, gives no edge.
//!
//! All edges of a graph start at its `Fact`, whose `url` is the one of the page. Hence the graphs of
//! different pages share their value nodes, e.g. the `CigarBrand`, and can be written in any
//! batches. The graph of a page must be written whole, and only once in a run.

use adapter_repo_graph::{EdgeType, Graph, Node, NodeType, validate};
use extractor_values::{Tobacco, is_placeholder};

use crate::page::{Attributes, Brand, Cigar, Offer, Series};

/// The name of the shop whose prices the cigar pages state, as the site names itself.
const SHOP: &str = "Cigarworld";
/// The mark of the site of a cigar that is not made anymore.
const DISCONTINUED_BADGE: &str = "Auslaufartikel";
/// The availability of a package that is not sold anymore: its price is not a current one.
const DISCONTINUED_PACKAGE: &str = "http://schema.org/Discontinued";
/// The index of the `Fact` in the graph.
const FACT: usize = 0;

/// The values of a `Fact` that are set by the run of the extractor.
#[derive(Debug, Clone)]
pub struct Stamp {
    /// Time of the creation, Unix epoch. It is when the prices of the page were checked.
    pub created_at: i64,
}

/// The graph of a page.
#[derive(Debug, PartialEq)]
pub struct Conversion {
    /// The graph, with the `Fact` as the first node. It follows the data model.
    pub graph: Graph,
    /// The values that are left out of the graph, because they cannot be read.
    pub unread_values: Vec<UnreadValue>,
}

/// A value of a page that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadValue {
    /// Name of the field of the record, e.g. `attributes.length`.
    pub field: &'static str,
    /// The value, whole: it can be of any length.
    pub value: String,
}

/// The page has no value to store.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the page has no attribute to store")]
pub struct NoGraph {
    /// The values that cannot be read.
    pub unread_values: Vec<UnreadValue>,
}

/// Converts a brand to the graph of the `Fact` of its page: the name, the logo, and the text below
/// the articles, or else the introduction above them.
///
/// # Errors
///
/// [`NoGraph`] if the page states nothing to store.
pub fn brand_graph(brand: &Brand, stamp: &Stamp) -> Result<Conversion, NoGraph> {
    let mut builder = Builder::new(&brand.url, stamp);
    builder.add_text(EdgeType::Id, NodeType::CigarBrand, Some(&brand.name));
    builder.add_text(
        EdgeType::TextInfo,
        NodeType::Description,
        stated(brand.description.as_deref()).or(brand.teaser.as_deref()),
    );
    builder.image("logo", brand.logo.as_deref());
    builder.finish()
}

/// Converts a series to the graph of the `Fact` of its page. The series is named without its brand,
/// as its cigars name it.
///
/// # Errors
///
/// [`NoGraph`] if the page states nothing to store.
pub fn series_graph(series: &Series, stamp: &Stamp) -> Result<Conversion, NoGraph> {
    let mut builder = Builder::new(&series.url, stamp);
    builder.add_text(
        EdgeType::Id,
        NodeType::CigarSeries,
        stated(series.short_name.as_deref()).or(Some(&series.name)),
    );
    builder.add_text(
        EdgeType::Id,
        NodeType::CigarBrand,
        series
            .brand
            .as_ref()
            .and_then(|brand| brand.name.as_deref()),
    );
    builder.add_text(
        EdgeType::Manufacturing,
        NodeType::Country,
        series.country.as_deref(),
    );
    builder.add_text(
        EdgeType::TextInfo,
        NodeType::Description,
        series.description.as_deref(),
    );
    builder.image("image", series.image.as_deref());
    builder.finish()
}

/// Converts a cigar to the graph of the `Fact` of its page. The prices of the packages that are
/// discontinued are left out, and so are the ratings, as the data model cannot hold them.
///
/// # Errors
///
/// [`NoGraph`] if the page states nothing to store.
pub fn cigar_graph(cigar: &Cigar, stamp: &Stamp) -> Result<Conversion, NoGraph> {
    let mut builder = Builder::new(&cigar.url, stamp);
    builder.identity(cigar);
    builder.origin(cigar);
    builder.tobaccos(&cigar.attributes);
    builder.shape(&cigar.attributes);
    for offer in &cigar.offers {
        builder.price(offer, stamp);
    }
    for url in &cigar.images {
        builder.image("images", Some(url));
    }
    builder.finish()
}

/// The value, unless it is missing, or a placeholder.
fn stated(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !is_placeholder(value))
}

/// The length in millimetres of "5.625 inches / 14.29 cm": of the first of the two that can be
/// read, i.e. of the inches, as the centimetres are rounded.
fn length(text: &str) -> Option<f64> {
    text.split(" / ").find_map(|part| {
        let (number, unit) = part.trim().rsplit_once(' ')?;
        extractor_values::millimetres(number, extractor_values::millimetres_per(unit)?)
    })
}

/// A positive number written with digits only.
fn count(text: &str) -> Option<i64> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|&count| digits && count > 0)
}

/// A positive price written with digits and a decimal point, e.g. "21.40".
fn amount(text: &str) -> Option<f64> {
    let digits = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    text.parse()
        .ok()
        .filter(|&amount: &f64| digits && amount > 0.0 && amount.is_finite())
}

struct Builder {
    graph: Graph,
    unread_values: Vec<UnreadValue>,
}

impl Builder {
    fn new(url: &str, stamp: &Stamp) -> Self {
        let mut graph = Graph::default();
        graph.add_node(
            Node::new(NodeType::Fact)
                .with("url", url)
                .with("createdAt", stamp.created_at),
        );
        Self {
            graph,
            unread_values: Vec::new(),
        }
    }

    fn finish(self) -> Result<Conversion, NoGraph> {
        let Self {
            graph,
            unread_values,
        } = self;
        if graph.edges.is_empty() {
            return Err(NoGraph { unread_values });
        }
        Ok(Conversion {
            graph,
            unread_values,
        })
    }

    /// Connects the node to the `Fact`. Equal nodes and edges are added once.
    fn add(&mut self, edge_type: EdgeType, node: Node) {
        let index = self
            .graph
            .nodes
            .iter()
            .position(|existing| *existing == node)
            .unwrap_or_else(|| self.graph.add_node(node));
        let is_added = self
            .graph
            .edges
            .iter()
            .any(|edge| edge.to == index && edge.r#type == edge_type.as_str());
        if !is_added {
            self.graph.add_edge(edge_type, FACT, index);
        }
    }

    fn add_value(&mut self, edge_type: EdgeType, node_type: NodeType, value: impl Into<String>) {
        self.add(edge_type, Node::new(node_type).with("v", value.into()));
    }

    /// Adds the text as stated.
    fn add_text(&mut self, edge_type: EdgeType, node_type: NodeType, value: Option<&str>) {
        if let Some(text) = stated(value) {
            self.add_value(edge_type, node_type, text);
        }
    }

    fn leave_out(&mut self, field: &'static str, value: impl Into<String>) {
        self.unread_values.push(UnreadValue {
            field,
            value: value.into(),
        });
    }

    /// Reads the attribute. A value that is stated, but cannot be read, is recorded.
    fn read<T>(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Option<T> {
        let value = stated(value)?;
        let parsed = parse(value);
        if parsed.is_none() {
            self.leave_out(field, value);
        }
        parsed
    }

    /// Adds the node without properties if the attribute is "Ja".
    fn flag(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        edge_type: EdgeType,
        node_type: NodeType,
    ) {
        let is_set = self.read(field, value, |value| match value {
            "Ja" => Some(true),
            "Nein" => Some(false),
            _ => None,
        });
        if is_set == Some(true) {
            self.add(edge_type, Node::new(node_type));
        }
    }

    /// Adds an image, unless the data model does not accept its url.
    fn image(&mut self, field: &'static str, url: Option<&str>) {
        let Some(url) = stated(url) else {
            return;
        };
        let image = Node::new(NodeType::Image).with("url", url);
        let mut probe = Graph::default();
        let fact = probe.add_node(self.graph.nodes[FACT].clone());
        let media = probe.add_node(image.clone());
        probe.add_edge(EdgeType::Media, fact, media);
        if validate(&[probe]).is_ok() {
            self.add(EdgeType::Media, image);
        } else {
            self.leave_out(field, url);
        }
    }

    /// Name, series, brand and description.
    fn identity(&mut self, cigar: &Cigar) {
        self.add_text(
            EdgeType::Id,
            NodeType::CigarName,
            stated(cigar.variant.as_deref()).or(Some(&cigar.name)),
        );
        self.add_text(
            EdgeType::Id,
            NodeType::CigarSeries,
            cigar
                .series
                .as_ref()
                .and_then(|series| series.name.as_deref()),
        );
        let linked = cigar.brand.as_ref().and_then(|brand| brand.name.as_deref());
        self.add_text(
            EdgeType::Id,
            NodeType::CigarBrand,
            stated(cigar.attributes.brand.as_deref()).or(linked),
        );
        self.add_text(
            EdgeType::TextInfo,
            NodeType::Description,
            cigar.description.as_deref(),
        );
    }

    /// Where, by whom and how the cigar is made, and whether it still is.
    fn origin(&mut self, cigar: &Cigar) {
        let attributes = &cigar.attributes;
        self.add_text(
            EdgeType::Manufacturing,
            NodeType::Country,
            cigar.country.as_deref(),
        );
        self.add_text(
            EdgeType::Manufacturing,
            NodeType::CigarManufacturer,
            attributes.factory.as_deref(),
        );
        self.flag(
            "attributes.flavoured",
            attributes.flavoured.as_deref(),
            EdgeType::Manufacturing,
            NodeType::Flavored,
        );
        let manufacture = attributes.manufacture_name.as_deref();
        if manufacture.is_some_and(|name| name.to_lowercase().contains("shortfiller")) {
            self.add(
                EdgeType::Manufacturing,
                Node::new(NodeType::CigarShortfiller),
            );
        }
        if cigar.badges.iter().any(|badge| badge == DISCONTINUED_BADGE) {
            self.add(EdgeType::Manufacturing, Node::new(NodeType::Discontinued));
        }
    }

    /// Wrapper, binder and filler: the leaf type and the countries that
    /// [`extractor_values::tobacco`] reads from the texts of the country and of the sort.
    fn tobaccos(&mut self, attributes: &Attributes) {
        for (edge_type, texts) in [
            (
                EdgeType::Wrapper,
                [&attributes.wrapper_country, &attributes.wrapper_leaf],
            ),
            (
                EdgeType::Binder,
                [&attributes.binder_country, &attributes.binder_leaf],
            ),
            (
                EdgeType::Filler,
                [&attributes.filler_country, &attributes.filler_leaf],
            ),
        ] {
            for text in texts.into_iter().flatten() {
                let Tobacco {
                    leaf_type,
                    countries,
                } = extractor_values::tobacco(text);
                if let Some(leaf_type) = leaf_type {
                    self.add_value(edge_type, NodeType::CigarTobaccoLeafType, leaf_type);
                }
                for country in countries {
                    self.add_value(edge_type, NodeType::Country, country);
                }
            }
        }
        self.add_text(
            EdgeType::Wrapper,
            NodeType::CigarTobaccoProperty,
            attributes.wrapper_property.as_deref(),
        );
    }

    /// Length, ring gauge, format and box press.
    fn shape(&mut self, attributes: &Attributes) {
        let millimetres = self.read("attributes.length", attributes.length.as_deref(), length);
        if let Some(millimetres) = millimetres {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::Length).with("mm", millimetres),
            );
        }
        // "43 / 1.71 cm": the ring gauge and the diameter
        let ring = self.read(
            "attributes.ring_gauge",
            attributes.ring_gauge.as_deref(),
            |text| {
                let ring = text.split_once(" / ").map_or(text, |(ring, _)| ring);
                extractor_values::ring_gauge(ring)
            },
        );
        if let Some(ring) = ring {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::RingGauge).with("v", ring),
            );
        }
        self.add_text(
            EdgeType::Shape,
            NodeType::Vitola,
            attributes.format.as_deref(),
        );
        self.flag(
            "attributes.box_pressed",
            attributes.box_pressed.as_deref(),
            EdgeType::Shape,
            NodeType::CigarBoxpressed,
        );
    }

    /// The price of a package, checked at the time of the extraction.
    fn price(&mut self, offer: &Offer, stamp: &Stamp) {
        if offer.availability.as_deref() == Some(DISCONTINUED_PACKAGE) {
            return;
        }
        let v = offer.price.as_deref().and_then(amount);
        let currency = stated(offer.currency.as_deref());
        let unit = offer.quantity.as_deref().and_then(count);
        let (Some(v), Some(currency), Some(unit)) = (v, currency, unit) else {
            let [price, currency, quantity] = [&offer.price, &offer.currency, &offer.quantity]
                .map(|value| value.as_deref().unwrap_or_default());
            self.leave_out(
                "offers",
                format!("price={price} currency={currency} quantity={quantity}"),
            );
            return;
        };
        let price = Node::new(NodeType::Price)
            .with("v", v)
            .with("originalCurrency", currency)
            .with("lastCheckedAt", stamp.created_at)
            .with("shopName", SHOP)
            .with("unit", unit);
        self.add(EdgeType::Price, price);
    }
}
