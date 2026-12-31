//! The conversion of a [`Product`] to a graph of the data model.

use adapter_repo_graph::{EdgeType, Graph, Node, NodeType, ValidationError, validate};
use uuid::Uuid;

use crate::normalize::{self, Tobacco, collapse, is_placeholder};
use crate::page::Product;

/// The address of a product at the API, without its `id`.
const PRODUCT_URL: &str = "https://cigarfinder.com/api/v1/products/";
/// The unit of the prices of the API.
const CURRENCY: &str = "US cents";
/// The categories of cigars: "Cigars", and "Machine Made Cigars".
const CIGAR_CATEGORIES: [u64; 2] = [1, 3];
/// The values of `brand_name` that name a category, not a brand.
const NOT_BRANDS: [&str; 4] = [
    "accessories",
    "cigars",
    "flavored cigars",
    "machine made cigars",
];
/// The index of the `Fact` in the graph.
const FACT: usize = 0;

/// The values of a `Fact` that are set by the run of the extractor.
#[derive(Debug, Clone)]
pub struct Stamp {
    /// `uuid` of the `Fact`, version 7.
    pub uuid: Uuid,
    /// Time of the creation, Unix epoch.
    pub created_at: i64,
    /// Git SHA of the extractor.
    pub git_sha: String,
}

/// The graph of a product.
#[derive(Debug, PartialEq)]
pub struct Conversion {
    /// The graph, with the `Fact` as the first node. It follows the data model.
    pub graph: Graph,
    /// The values that are left out of the graph, because they cannot be read with certainty.
    pub unread_values: Vec<UnreadValue>,
}

/// A value of a product that cannot be read with certainty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadValue {
    /// Name of the field, e.g. `specifications.length_unit`.
    pub field: &'static str,
    /// The value.
    pub value: String,
}

/// Why a product gives no graph.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum NoGraph {
    /// The product is not a cigar, e.g. an accessory.
    #[error("not a cigar: category {category_id:?}")]
    NotACigar {
        /// [`Product::category_id`].
        category_id: Option<u64>,
    },
    /// The product has no [`Product::id`], hence no `url` of its `Fact`.
    #[error("the product has no id")]
    NoId,
    /// None of the attributes can be read.
    #[error("the product has no attribute to store")]
    NoAttributes,
    /// The graph does not follow the data model.
    #[error("the graph breaks the data model: {0}")]
    Invalid(#[from] ValidationError),
}

/// A field of a product, with its name.
type Field<'a> = (&'static str, &'a Option<String>);

/// Converts a product to the graph of its `Fact`. A missing attribute, or a placeholder such as
/// "Various", gives no edge.
///
/// # Errors
///
/// [`NoGraph`] tells why the product gives no graph.
pub fn to_graph(product: &Product, stamp: &Stamp) -> Result<Conversion, NoGraph> {
    let category_id = product.category_id;
    if !category_id.is_some_and(|category| CIGAR_CATEGORIES.contains(&category)) {
        return Err(NoGraph::NotACigar { category_id });
    }
    let id = product.id.ok_or(NoGraph::NoId)?;

    let mut builder = Builder::default();
    builder.graph.add_node(
        Node::new(NodeType::Fact)
            .with("uuid", stamp.uuid.to_string())
            .with("url", format!("{PRODUCT_URL}{id}"))
            .with("createdAt", stamp.created_at)
            .with("gitSha", stamp.git_sha.as_str()),
    );
    builder.identity(product);
    builder.price(product);
    builder.shape(product);
    builder.origin(product);
    builder.tobaccos(product);
    builder.experience(product);
    builder.images(product);

    let Builder {
        graph,
        unread_values,
    } = builder;
    if graph.edges.is_empty() {
        return Err(NoGraph::NoAttributes);
    }
    validate(std::slice::from_ref(&graph))?;
    Ok(Conversion {
        graph,
        unread_values,
    })
}

/// The first value of the fields that is neither missing, nor a placeholder, with its whitespace
/// collapsed. The fields are given in the order of their precedence.
fn first(fields: &[Field]) -> Option<(&'static str, String)> {
    fields.iter().find_map(|&(name, value)| {
        let value = collapse(value.as_deref()?);
        (!is_placeholder(&value)).then_some((name, value))
    })
}

/// The name without the pack size at its end, e.g. "Toro (Box of 20)", if the record states that
/// pack size.
fn without_pack_size<'a>(name: &'a str, product: &Product) -> &'a str {
    let specifications = &product.specifications;
    [
        &product.quantity,
        &specifications.quantity,
        &specifications.kind,
    ]
    .into_iter()
    .flatten()
    .map(|size| collapse(size))
    // a bare number may be a part of the name
    .filter(|size| size.chars().any(char::is_alphabetic) && normalize::cigar_count(size).is_some())
    .find_map(|size| {
        strip_last_words(name, &format!("({size})")).or_else(|| strip_last_words(name, &size))
    })
    .map_or(name, |rest| rest.trim_end_matches([' ', '|', '-', ',']))
}

/// Removes the words at the end of the text, ignoring the case.
fn strip_last_words<'a>(text: &'a str, words: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(words.len())?;
    let (rest, end) = (text.get(..at)?, text.get(at..)?);
    let is_separated = rest.is_empty() || rest.ends_with([' ', '|', '-', ',']);
    (is_separated && end.eq_ignore_ascii_case(words)).then_some(rest)
}

#[derive(Default)]
struct Builder {
    graph: Graph,
    unread_values: Vec<UnreadValue>,
}

impl Builder {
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

    fn leave_out(&mut self, field: &'static str, value: impl Into<String>) {
        self.unread_values.push(UnreadValue {
            field,
            value: value.into(),
        });
    }

    /// Parses the value, and records it if it cannot be read.
    fn read<T>(
        &mut self,
        (field, value): (&'static str, String),
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Option<T> {
        let parsed = parse(&value);
        if parsed.is_none() {
            self.leave_out(field, value);
        }
        parsed
    }

    /// Name, brand and description.
    fn identity(&mut self, product: &Product) {
        if let Some((_, name)) = first(&[("name", &product.name)]) {
            let name = without_pack_size(&name, product);
            if !name.is_empty() {
                self.add_value(EdgeType::Id, NodeType::CigarName, name);
            }
        }
        if let Some((field, brand)) = first(&[("brand_name", &product.brand_name)]) {
            if NOT_BRANDS.contains(&brand.to_lowercase().as_str()) {
                self.leave_out(field, brand);
            } else {
                self.add_value(EdgeType::Id, NodeType::CigarBrand, brand);
            }
        }
        if let Some((_, description)) = first(&[("description", &product.description)]) {
            self.add_value(EdgeType::TextInfo, NodeType::Description, description);
        }
    }

    /// The price, dated by the latest update of the offer: repeated runs give the same node, and
    /// every update adds to the price history.
    fn price(&mut self, product: &Product) {
        let amount = product.price.filter(|&price| price > 0).and_then(|price| {
            let amount = u32::try_from(price).ok().map(f64::from);
            if amount.is_none() {
                self.leave_out("price", price.to_string());
            }
            amount
        });
        let time = first(&[("refreshed_at", &product.refreshed_at)])
            .and_then(|time| self.read(time, normalize::unix_time));
        let specifications = &product.specifications;
        let unit = first(&[
            ("quantity", &product.quantity),
            ("specifications.quantity", &specifications.quantity),
            ("specifications.type", &specifications.kind),
        ])
        .and_then(|size| self.read(size, normalize::cigar_count));
        let seller = first(&[("seller", &product.seller)]);

        if let (Some(amount), Some(time), Some(unit), Some((_, seller))) =
            (amount, time, unit, seller)
        {
            let price = Node::new(NodeType::Price)
                .with("v", amount)
                .with("originalCurrency", CURRENCY)
                .with("createdAt", time)
                .with("shopName", seller)
                .with("unit", i64::from(unit));
            self.add(EdgeType::Price, price);
        }
    }

    /// Ring gauge, length and vitola.
    fn shape(&mut self, product: &Product) {
        let specifications = &product.specifications;
        let ring = first(&[
            ("ring", &product.ring),
            ("specifications.ring", &specifications.ring),
        ])
        .and_then(|ring| self.read(ring, normalize::ring_gauge));
        if let Some(ring) = ring {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::RingGauge).with("v", ring),
            );
        }

        if let Some(length) = first(&[
            ("length", &product.length),
            ("specifications.length", &specifications.length),
        ]) {
            let per_unit =
                match first(&[("specifications.length_unit", &specifications.length_unit)]) {
                    Some(unit) => self.read(unit, normalize::millimetres_per),
                    None => Some(normalize::INCH),
                };
            let millimetres = per_unit.and_then(|per_unit| {
                self.read(length, |length| normalize::millimetres(length, per_unit))
            });
            if let Some(millimetres) = millimetres {
                self.add(
                    EdgeType::Shape,
                    Node::new(NodeType::Length).with("mm", millimetres),
                );
            }
        }

        if let Some((_, vitola)) = first(&[
            ("shape", &product.shape),
            ("specifications.shape", &specifications.shape),
        ]) {
            let vitola = normalize::capitalize(&vitola);
            self.add_value(EdgeType::Shape, NodeType::Vitola, vitola);
        }
    }

    /// The country where the cigar is made.
    fn origin(&mut self, product: &Product) {
        let specifications = &product.specifications;
        let countries = first(&[
            ("country", &product.country),
            ("specifications.country", &specifications.country),
            ("specifications.origin", &specifications.origin),
        ])
        .and_then(|country| self.read(country, normalize::countries));
        for country in countries.into_iter().flatten() {
            self.add_value(EdgeType::Manufacturing, NodeType::Country, country);
        }
    }

    /// Wrapper, binder and filler.
    fn tobaccos(&mut self, product: &Product) {
        let specifications = &product.specifications;
        let wrapper = [
            ("wrapper", &product.wrapper),
            ("specifications.wrapper", &specifications.wrapper),
        ];
        let binder = [("specifications.binder", &specifications.binder)];
        let filler = [
            ("filler", &product.filler),
            ("specifications.filler", &specifications.filler),
            ("specifications.fillers", &specifications.fillers),
        ];
        for (edge_type, fields) in [
            (EdgeType::Wrapper, &wrapper[..]),
            (EdgeType::Binder, &binder[..]),
            (EdgeType::Filler, &filler[..]),
        ] {
            let Some((_, text)) = first(fields) else {
                continue;
            };
            for tobacco in normalize::tobaccos(&text) {
                match tobacco {
                    Tobacco::Country(country) => {
                        self.add_value(edge_type, NodeType::Country, country);
                    }
                    Tobacco::LeafType(leaf) => {
                        let leaf = normalize::capitalize(&leaf);
                        self.add_value(edge_type, NodeType::CigarTobaccoLeafType, leaf);
                    }
                }
            }
        }
        if let Some((_, shade)) = first(&[(
            "specifications.wrapper_shade",
            &specifications.wrapper_shade,
        )]) {
            let shade = normalize::capitalize(&shade);
            self.add_value(EdgeType::Wrapper, NodeType::CigarTobaccoProperty, shade);
        }
    }

    /// Strength and flavours.
    fn experience(&mut self, product: &Product) {
        let specifications = &product.specifications;
        let strength = first(&[
            ("strength", &product.strength),
            ("specifications.strength", &specifications.strength),
        ])
        .and_then(|strength| self.read(strength, normalize::strength));
        if let Some(strength) = strength {
            self.add_value(EdgeType::Experience, NodeType::CigarStrength, strength);
        }

        let flavours = specifications.flavor.iter();
        for flavour in flavours.flat_map(|text| text.split([',', ';'])) {
            let flavour = collapse(flavour);
            if !is_placeholder(&flavour) {
                let flavour = normalize::capitalize(&flavour);
                self.add_value(EdgeType::Experience, NodeType::Flavor, flavour);
            }
        }
    }

    /// The images of cigarfinder.com, and of the seller.
    fn images(&mut self, product: &Product) {
        let seller_images = product.specifications.image_urls.iter();
        let images = [
            ("image_url", product.image_url.as_ref()),
            ("link_to_image", product.link_to_image.as_ref()),
        ]
        .into_iter()
        .filter_map(|(field, url)| Some((field, url?)))
        .chain(seller_images.map(|url| ("specifications.image_urls", url)));

        for (field, url) in images {
            let url = url.trim();
            if is_placeholder(url) {
                continue;
            }
            let image = Node::new(NodeType::Image).with("url", url);
            if self.is_valid_media(&image) {
                self.add(EdgeType::Media, image);
            } else {
                self.leave_out(field, url);
            }
        }
    }

    /// Whether the data model accepts the `url` of the node.
    fn is_valid_media(&self, node: &Node) -> bool {
        let mut probe = Graph::default();
        let fact = probe.add_node(self.graph.nodes[FACT].clone());
        let media = probe.add_node(node.clone());
        probe.add_edge(EdgeType::Media, fact, media);
        validate(&[probe]).is_ok()
    }
}
