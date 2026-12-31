//! The conversion of a [`Product`] to a graph of the data model.

use adapter_repo_graph::{EdgeType, Graph, Node, NodeType, ValidationError, validate};
use uuid::Uuid;

use crate::page::Product;
use crate::values::{self, is_placeholder};

/// The address of a product at the API, without its `id`.
const PRODUCT_URL: &str = "https://cigarfinder.com/api/v1/products/";
/// The unit of the prices of the API.
const CURRENCY: &str = "US cents";
/// The categories of cigars: "Cigars", and "Machine Made Cigars".
pub(crate) const CIGAR_CATEGORIES: [u64; 2] = [1, 3];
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
    /// The values that are left out of the graph, because they cannot be read with certainty, or
    /// the record states another value that is preferred.
    pub unread_values: Vec<UnreadValue>,
}

/// A value of a product that is left out of its graph.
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

/// Converts a product to the graph of its `Fact`. Texts are written exactly as sent. A missing
/// attribute, or a placeholder such as "Various", gives no edge.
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

/// The value of the field, unless it is missing, or a placeholder.
fn stated<'a>(&(name, value): &Field<'a>) -> Option<(&'static str, &'a str)> {
    let value = value.as_deref()?;
    (!is_placeholder(value)).then_some((name, value))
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

    /// Reads the first of the fields that states a value, they are given in the order of their
    /// precedence. The values that cannot be read, or differ from the first one, are recorded.
    fn read<'a, T: PartialEq>(
        &mut self,
        fields: &[Field<'a>],
        parse: impl Fn(&'a str) -> Option<T>,
    ) -> Option<T> {
        let stated: Vec<_> = fields.iter().filter_map(stated).collect();
        let (_, first) = stated.first()?;
        let parsed = parse(first);
        for (field, value) in stated {
            if parsed.is_none() || parse(value) != parsed {
                self.leave_out(field, value);
            }
        }
        parsed
    }

    /// Adds the text of the fields as sent.
    fn add_text(&mut self, edge_type: EdgeType, node_type: NodeType, fields: &[Field]) {
        if let Some(text) = self.read(fields, Some) {
            self.add_value(edge_type, node_type, text);
        }
    }

    /// Name, brand and description.
    fn identity(&mut self, product: &Product) {
        self.add_text(
            EdgeType::Id,
            NodeType::CigarName,
            &[("name", &product.name)],
        );
        let brand = self.read(&[("brand_name", &product.brand_name)], |brand| {
            let is_brand = !NOT_BRANDS.contains(&brand.trim().to_lowercase().as_str());
            is_brand.then_some(brand)
        });
        if let Some(brand) = brand {
            self.add_value(EdgeType::Id, NodeType::CigarBrand, brand);
        }
        self.add_text(
            EdgeType::TextInfo,
            NodeType::Description,
            &[("description", &product.description)],
        );
    }

    /// The price, checked at the time of the latest update of the offer: an unchanged price gives
    /// the same node, and a changed one adds to the price history.
    fn price(&mut self, product: &Product) {
        let time = self.read(
            &[("refreshed_at", &product.refreshed_at)],
            values::unix_time,
        );
        let specifications = &product.specifications;
        let pack_sizes = [
            ("quantity", &product.quantity),
            ("specifications.quantity", &specifications.quantity),
            ("specifications.type", &specifications.kind),
        ];
        // a wrong pack size makes a wrong price, so the record must not state two of them
        let is_clear = |unit: &u32| {
            let mut stated = pack_sizes.iter().filter_map(stated);
            stated.all(|(_, size)| values::cigar_count(size).is_none_or(|count| count == *unit))
        };
        let unit = self.read(&pack_sizes, values::cigar_count).filter(is_clear);
        let seller = self.read(&[("seller", &product.seller)], Some);

        let Some(price) = product.price.filter(|&price| price > 0) else {
            return;
        };
        match (u32::try_from(price), time, unit, seller) {
            (Ok(amount), Some(time), Some(unit), Some(seller)) => {
                let price = Node::new(NodeType::Price)
                    .with("v", f64::from(amount))
                    .with("originalCurrency", CURRENCY)
                    .with("lastCheckedAt", time)
                    .with("shopName", seller)
                    .with("unit", i64::from(unit));
                self.add(EdgeType::Price, price);
            }
            _ => self.leave_out("price", price.to_string()),
        }
    }

    /// Ring gauge, length and vitola.
    fn shape(&mut self, product: &Product) {
        let specifications = &product.specifications;
        let ring = self.read(
            &[
                ("ring", &product.ring),
                ("specifications.ring", &specifications.ring),
            ],
            values::ring_gauge,
        );
        if let Some(ring) = ring {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::RingGauge).with("v", ring),
            );
        }

        let unit = ("specifications.length_unit", &specifications.length_unit);
        let per_unit = if stated(&unit).is_some() {
            self.read(&[unit], values::millimetres_per)
        } else {
            Some(values::INCH)
        };
        let millimetres = self.read(
            &[
                ("length", &product.length),
                ("specifications.length", &specifications.length),
            ],
            |length| values::millimetres(length, per_unit?),
        );
        if let Some(millimetres) = millimetres {
            self.add(
                EdgeType::Shape,
                Node::new(NodeType::Length).with("mm", millimetres),
            );
        }

        self.add_text(
            EdgeType::Shape,
            NodeType::Vitola,
            &[
                ("shape", &product.shape),
                ("specifications.shape", &specifications.shape),
            ],
        );
    }

    /// The country where the cigar is made.
    fn origin(&mut self, product: &Product) {
        let specifications = &product.specifications;
        self.add_text(
            EdgeType::Manufacturing,
            NodeType::Country,
            &[
                ("country", &product.country),
                ("specifications.country", &specifications.country),
                ("specifications.origin", &specifications.origin),
            ],
        );
    }

    /// Wrapper, binder and filler: the countries if the text names nothing else, otherwise the
    /// whole text as one leaf type, and the countries that it names.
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
            let Some(text) = self.read(fields, Some) else {
                continue;
            };
            let countries = values::countries(text).unwrap_or_else(|| {
                self.add_value(edge_type, NodeType::CigarTobaccoLeafType, text);
                values::named_countries(text)
            });
            for country in countries {
                self.add_value(edge_type, NodeType::Country, country);
            }
        }
        self.add_text(
            EdgeType::Wrapper,
            NodeType::CigarTobaccoProperty,
            &[(
                "specifications.wrapper_shade",
                &specifications.wrapper_shade,
            )],
        );
    }

    /// Strength and flavours.
    fn experience(&mut self, product: &Product) {
        let specifications = &product.specifications;
        self.add_text(
            EdgeType::Experience,
            NodeType::CigarStrength,
            &[
                ("strength", &product.strength),
                ("specifications.strength", &specifications.strength),
            ],
        );

        let flavours = specifications.flavor.iter();
        for flavour in flavours.flat_map(|text| text.split([',', ';'])) {
            if !is_placeholder(flavour) {
                self.add_value(EdgeType::Experience, NodeType::Flavor, flavour.trim());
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
            if is_placeholder(url) {
                continue;
            }
            let image = Node::new(NodeType::Image).with("url", url.as_str());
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
