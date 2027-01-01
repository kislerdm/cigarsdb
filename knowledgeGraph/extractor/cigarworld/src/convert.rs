//! The conversion of a [`Brand`], a [`Series`] and a [`Cigar`] to a graph of the data model each,
//! with the `Fact` of its page.
//!
//! Texts are written exactly as the page states them, also the points of a magazine rating. Only
//! the values that the data model defines as numbers are parsed, the length is converted to
//! millimetres, and a tobacco follows the rule of all extractors, see
//! [`extractor_values::tobacco`]. A missing value, or a placeholder, gives no edge.
//!
//! The edges of a graph start at its `Fact`, whose `url` is the one of the page, and for a cigar also
//! at the `Fact` and the `Review` of each magazine rating, whose `url` has a fragment in addition.
//! Hence the graphs of different pages share their value nodes only, e.g. the `CigarBrand`, and can
//! be written in any batches. The graph of a page must be written whole, and only once in a run.

use std::collections::HashSet;

use adapter_repo_graph::{Edge, EdgeType, Graph, Node, NodeType, validate};
use extractor_values::{Tobacco, is_german_placeholder, is_placeholder};

use crate::page::{Aroma, Attributes, Brand, Cigar, MagazineRating, Offer, Series};

/// The name of the shop whose prices the cigar pages state, as the site names itself.
const SHOP: &str = "Cigarworld";
/// The mark of the site of a cigar that is not made anymore.
const DISCONTINUED_BADGE: &str = "Auslaufartikel";
/// The availability of a package that is not sold anymore: its price is not a current one.
const DISCONTINUED_PACKAGE: &str = "http://schema.org/Discontinued";
/// The flavours in the order of the digits of an aroma wheel.
const FLAVOURS: [&str; 12] = [
    "Holz",
    "Pfeffer",
    "Gras",
    "Frucht",
    "Creme",
    "Süß",
    "Nuss",
    "Schokolade",
    "Kaffee",
    "Toast",
    "Leder",
    "Erde",
];
/// The start of the fragment of the url of a magazine rating.
const MAGAZINE_RATING: &str = "magazinbewertung";
/// The index of the `Fact` of the page in the graph.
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
    /// The graph, with the `Fact` of the page as the first node. It follows the data model.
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

/// Converts a cigar to the graph of the `Fact` of its page, and of one more `Fact` per magazine
/// rating with a text. The prices of the packages that are discontinued are left out, and so are the
/// ratings of the users, except for the average of their aroma wheels.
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
    builder.aroma(cigar.aroma.as_ref());
    for offer in &cigar.offers {
        builder.price(offer, stamp);
    }
    for url in &cigar.images {
        builder.image("images", Some(url));
    }
    builder.magazine_ratings(cigar, stamp);
    builder.finish()
}

/// The value, unless it is missing, or a placeholder.
fn stated(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !is_placeholder(value) && !is_german_placeholder(value))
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

/// A number written with digits and a decimal point, e.g. "21.40".
fn decimal(text: &str) -> Option<f64> {
    let digits = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    text.parse()
        .ok()
        .filter(|number: &f64| digits && number.is_finite())
}

/// The scores of an aroma wheel, a digit per flavour in the order of [`FLAVOURS`].
fn flavour_scores(digits: &str) -> Option<[i8; FLAVOURS.len()]> {
    let scores: Option<Vec<i8>> = digits
        .chars()
        .map(|digit| i8::try_from(digit.to_digit(10)?).ok())
        .collect();
    scores?.try_into().ok()
}

/// The fragment that tells a magazine rating apart from the other ones of the page, e.g.
/// "magazinbewertung-finest-tabacco-02-2009". It does not depend on the position of the rating: one
/// that is added before it must not turn it into another `Fact`.
fn fragment(magazine: &str, issue: Option<&str>) -> String {
    let text = format!("{MAGAZINE_RATING} {magazine} {}", issue.unwrap_or_default()).to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join("-")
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

    /// Adds the node without properties if the attribute is "Ja". "Nein" is a placeholder.
    fn flag(
        &mut self,
        field: &'static str,
        value: Option<&str>,
        edge_type: EdgeType,
        node_type: NodeType,
    ) {
        let is_set = self.read(field, value, |value| (value == "Ja").then_some(()));
        if is_set.is_some() {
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
            for text in texts.into_iter().filter_map(|text| stated(text.as_deref())) {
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

    /// The flavours with their shares in the sum of all scores. A score of 0 is no flavour.
    fn aroma(&mut self, aroma: Option<&Aroma>) {
        let content = aroma.and_then(|aroma| aroma.content.as_deref());
        let Some(scores) = self.read("aroma.content", content, flavour_scores) else {
            return;
        };
        let sum: f64 = scores.into_iter().map(f64::from).sum();
        for (flavour, score) in FLAVOURS.into_iter().zip(scores) {
            if score > 0 {
                let node = Node::new(NodeType::Flavor).with("v", flavour);
                let flavour = self.graph.add_node(node);
                let edge = Edge::new(EdgeType::Experience, FACT, flavour);
                self.graph
                    .edges
                    .push(edge.with_weight(f64::from(score) / sum));
            }
        }
    }

    /// The magazine ratings that have a text, each with its own `Fact`. They review what the `Fact`
    /// of the page identifies: the name, the series and the brand.
    fn magazine_ratings(&mut self, cigar: &Cigar, stamp: &Stamp) {
        let edges = self.graph.edges.iter();
        let reviewed: Vec<usize> = edges
            .filter(|edge| edge.r#type == EdgeType::Id.as_str())
            .map(|edge| edge.to)
            .collect();
        let mut fragments = HashSet::new();
        for rating in &cigar.magazine_ratings {
            let Some((review, fragment)) = self.review(rating) else {
                continue;
            };
            // the second rating of an issue
            let mut unique = fragment.clone();
            let mut number = 1;
            while !fragments.insert(unique.clone()) {
                number += 1;
                unique = format!("{fragment}-{number}");
            }
            let fact = self.graph.add_node(
                Node::new(NodeType::Fact)
                    .with("url", format!("{}#{unique}", cigar.url))
                    .with("createdAt", stamp.created_at),
            );
            // equal reviews stay apart: each belongs to its own `Fact`
            let review = self.graph.add_node(review);
            self.graph.add_edge(EdgeType::TextInfo, fact, review);
            for &node in &reviewed {
                self.graph.add_edge(EdgeType::Reviews, review, node);
            }
        }
    }

    /// The `Review` of a magazine rating, and the fragment of its `Fact`. A rating without a text is
    /// none, and one without the name of the magazine is recorded.
    fn review(&mut self, rating: &MagazineRating) -> Option<(Node, String)> {
        let text = stated(rating.text.as_deref())?;
        let Some(magazine) = stated(rating.magazine.as_deref()) else {
            self.leave_out("magazine_ratings.text", text);
            return None;
        };
        let issue = stated(rating.issue.as_deref());
        let mut review = Node::new(NodeType::Review)
            .with("v", text)
            .with("source", magazine);
        if let Some(points) = stated(rating.points.as_deref()) {
            review = review.with("score", points);
        }
        if let Some(issue) = issue {
            review = review.with("date", issue);
        }
        Some((review, fragment(magazine, issue)))
    }

    /// The price of a package, checked at the time of the extraction.
    fn price(&mut self, offer: &Offer, stamp: &Stamp) {
        if offer.availability.as_deref() == Some(DISCONTINUED_PACKAGE) {
            return;
        }
        let price = offer.price.as_deref();
        let v = price.and_then(decimal).filter(|&price| price > 0.0);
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
