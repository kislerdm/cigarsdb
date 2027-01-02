//! Applies the rules to a graph.

#[cfg(test)]
mod tests;

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use adapter_repo_graph::{
    Edge, EdgeType, Graph, Node, NodeType, ValidationError, has_weight, is_edge_allowed, validate,
};

use crate::report::{RawValue, Report};
use crate::rules::{Known, Rules, RulesError};
use crate::tables::EMBEDDED;

/// Normalizes the graphs of a source. Create one, and use it for all graphs.
#[derive(Debug)]
pub struct Transformer {
    rules: Rules,
}

/// The result of [`Transformer::normalize`].
#[derive(Debug, Clone, PartialEq)]
pub struct Normalized {
    /// `None` if no edge is left, e.g. of a `Fact` that has nothing but placeholders: a graph
    /// without edges cannot be written. The edges that the vault has of such a `Fact` stay there.
    pub graph: Option<Graph>,
    pub report: Report,
}

/// The result of [`Transformer::extend`].
#[derive(Debug, Clone, PartialEq)]
pub struct Extended {
    pub graph: Graph,
    pub report: Report,
}

/// A type and the properties of a node as text, and the nodes that own it. Equal ones are the same
/// node of the database.
type Identity = (NodeType, String, BTreeSet<usize>);

impl Transformer {
    /// Reads the embedded tables.
    ///
    /// # Errors
    ///
    /// Returns an error if an embedded table or pattern is invalid. The tests prevent it.
    pub fn new() -> Result<Self, RulesError> {
        Ok(Self {
            rules: Rules::new(&EMBEDDED)?,
        })
    }

    /// The graph for the vault: the nodes that are not `Raw`, and the normalized ones instead of the
    /// `Raw` ones. Equal nodes and edges are merged.
    ///
    /// # Errors
    ///
    /// Same as [`Self::extend`].
    pub fn normalize(&self, graph: &Graph) -> Result<Normalized, ValidationError> {
        let (Extended { graph, report }, types) = self.extend_with_types(graph)?;
        Ok(Normalized {
            graph: without_raw(graph, &types),
            report,
        })
    }

    /// The graph with the normalized nodes and their edges added to it. The nodes and the edges of
    /// the input are unchanged, and keep their indices.
    ///
    /// # Errors
    ///
    /// Returns an error if the graph does not follow the data model, or if a node of it contradicts a
    /// normalized one, e.g. a `Price` and a `PriceRaw` of one `Fact` with different `lastCheckedAt`.
    /// The index of the normalized node is the one that it would have in the result.
    pub fn extend(&self, graph: &Graph) -> Result<Extended, ValidationError> {
        let (extended, _) = self.extend_with_types(graph)?;
        Ok(extended)
    }

    /// The extended graph, and the types of its nodes.
    fn extend_with_types(
        &self,
        graph: &Graph,
    ) -> Result<(Extended, Vec<NodeType>), ValidationError> {
        let types = node_types(graph)?;
        let mut extension = Extension::new(graph, &types);
        let mut incoming: HashMap<usize, Vec<&Edge>> = HashMap::new();
        for edge in &graph.edges {
            incoming.entry(edge.to).or_default().push(edge);
        }
        let mut report = Report::default();
        for (i, (node, &raw_type)) in graph.nodes.iter().zip(&types).enumerate() {
            if is_raw(raw_type) {
                let edges = incoming.get(&i).map_or(&[][..], Vec::as_slice);
                self.add_normalized(&mut extension, &mut report, node, raw_type, edges);
            }
        }
        let graph = extension.graph;
        let types = node_types(&graph)?;
        Ok((Extended { graph, report }, types))
    }

    /// Adds the normalized nodes of the `Raw` node with the edges that end at it.
    fn add_normalized(
        &self,
        extension: &mut Extension<'_>,
        report: &mut Report,
        raw: &Node,
        raw_type: NodeType,
        edges: &[&Edge],
    ) {
        let reading = self.rules.read(raw_type, raw);
        if reading.nodes.is_empty() {
            report.left_out.insert(value(raw_type, raw));
        }
        match reading.known {
            Known::Yes => {}
            Known::Partly => {
                report.partly_known.insert(value(raw_type, raw));
            }
            Known::No => {
                report.unknown.insert(value(raw_type, raw));
            }
        }
        for node in reading.nodes {
            // the rules only return the types of the data model
            let Ok(node_type) = node.r#type.parse::<NodeType>() else {
                continue;
            };
            let found: Vec<_> = edges
                .iter()
                .filter_map(|edge| {
                    let edge_type = edge_type(extension.types[edge.from], edge, node_type)?;
                    Some((edge_type, extension.first[edge.from], edge.weight))
                })
                .collect();
            if found.len() < edges.len() {
                report.without_edge.insert(value(node_type, &node));
            }
            if found.is_empty() && !edges.is_empty() {
                continue;
            }
            let starts = found.iter().map(|&(_, from, _)| from).collect();
            let to = extension.add_node(node, node_type, starts);
            for (edge_type, from, weight) in found {
                extension.add_edge(edge_type, from, to, weight);
            }
        }
    }
}

/// The input, and what is added to it.
struct Extension<'a> {
    graph: Graph,
    /// The types of the nodes of the input.
    types: &'a [NodeType],
    /// The first equal node for every node of the input.
    first: Vec<usize>,
    nodes: HashMap<Identity, usize>,
    /// The index of every edge, by its type and the first equal nodes.
    edges: HashMap<(EdgeType, usize, usize), usize>,
    /// The number of edges of the input.
    given: usize,
}

impl<'a> Extension<'a> {
    fn new(graph: &Graph, types: &'a [NodeType]) -> Self {
        let (first, nodes) = first_equal_nodes(graph, types);
        let mut edges = HashMap::new();
        for (i, edge) in graph.edges.iter().enumerate() {
            if let Ok(edge_type) = edge.r#type.parse() {
                edges
                    .entry((edge_type, first[edge.from], first[edge.to]))
                    .or_insert(i);
            }
        }
        Self {
            graph: graph.clone(),
            types,
            first,
            nodes,
            edges,
            given: graph.edges.len(),
        }
    }

    /// The index of the node, or of the equal one that the graph has. `starts` are the nodes that
    /// are connected to it.
    fn add_node(&mut self, node: Node, node_type: NodeType, starts: BTreeSet<usize>) -> usize {
        let index = self.graph.nodes.len();
        match self.nodes.entry(identity(&node, node_type, starts)) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => {
                entry.insert(index);
                self.graph.nodes.push(node);
                index
            }
        }
    }

    /// Adds the edge, if the graph does not have it. Several raw values of one node, e.g. the
    /// flavours "Earth" and "Earthy", can have different weights: the highest one is kept, unless
    /// the input has the edge already.
    fn add_edge(&mut self, edge_type: EdgeType, from: usize, to: usize, weight: Option<f64>) {
        let weight = weight.filter(|_| has_weight(edge_type));
        let index = *self
            .edges
            .entry((edge_type, from, to))
            .or_insert(self.graph.edges.len());
        if let Some(edge) = self.graph.edges.get_mut(index) {
            if index >= self.given && weight > edge.weight {
                edge.weight = weight;
            }
        } else {
            let mut edge = Edge::new(edge_type, from, to);
            edge.weight = weight;
            self.graph.edges.push(edge);
        }
    }
}

/// The type of the edge from the start node to the normalized node: the one of the `Raw` node, or the
/// only one that the data model defines between both types, e.g. `manufacturing` for a
/// `CigarShortfiller` of a `filler`. `None` if there is none, or several.
fn edge_type(from: NodeType, edge: &Edge, to: NodeType) -> Option<EdgeType> {
    let same = edge.r#type.parse().ok()?;
    if is_edge_allowed(from, same, to) {
        return Some(same);
    }
    let mut allowed = EdgeType::ALL
        .iter()
        .filter(|&&edge_type| is_edge_allowed(from, edge_type, to));
    match (allowed.next(), allowed.next()) {
        (Some(&only), None) => Some(only),
        _ => None,
    }
}

/// Validates the graph, and returns the types of its nodes.
fn node_types(graph: &Graph) -> Result<Vec<NodeType>, ValidationError> {
    validate(std::slice::from_ref(graph))?;
    // all types are valid: none is skipped
    let types = graph.nodes.iter();
    Ok(types.filter_map(|node| node.r#type.parse().ok()).collect())
}

fn is_raw(node_type: NodeType) -> bool {
    node_type.without_raw() != node_type
}

fn identity(node: &Node, node_type: NodeType, starts: BTreeSet<usize>) -> Identity {
    let owners = if node_type.depends_on_fact() {
        starts
    } else {
        BTreeSet::new()
    };
    (node_type, format!("{:?}", node.properties), owners)
}

/// For every node, the index of the first one that is the same node of the database, and the index
/// of the nodes by their identity.
fn first_equal_nodes(graph: &Graph, types: &[NodeType]) -> (Vec<usize>, HashMap<Identity, usize>) {
    let mut first: Vec<usize> = (0..graph.nodes.len()).collect();
    let mut nodes = HashMap::new();
    let mut starts: HashMap<usize, BTreeSet<usize>> = HashMap::new();
    // the nodes that depend on a `Fact` need the first equal `Fact`
    for dependent in [false, true] {
        for (i, (node, &node_type)) in graph.nodes.iter().zip(types).enumerate() {
            if node_type.depends_on_fact() == dependent {
                let starts = starts.remove(&i).unwrap_or_default();
                let identity = identity(node, node_type, starts);
                first[i] = *nodes.entry(identity).or_insert(i);
            }
        }
        if !dependent {
            for edge in &graph.edges {
                if types[edge.to].depends_on_fact() {
                    starts.entry(edge.to).or_default().insert(first[edge.from]);
                }
            }
        }
    }
    (first, nodes)
}

/// The graph without the `Raw` nodes, and without duplicates. `None` if no edge is left.
fn without_raw(graph: Graph, types: &[NodeType]) -> Option<Graph> {
    let (first, _) = first_equal_nodes(&graph, types);
    let mut kept = Graph::default();
    let mut indices = vec![None; types.len()];
    for (i, (node, &node_type)) in graph.nodes.into_iter().zip(types).enumerate() {
        if !is_raw(node_type) {
            indices[i] = match first[i] {
                same if same == i => Some(kept.add_node(node)),
                earlier => indices[earlier],
            };
        }
    }
    let mut edges = HashSet::new();
    for edge in graph.edges {
        let (Some(from), Some(to)) = (indices[edge.from], indices[edge.to]) else {
            continue;
        };
        // the edges that differ in their weight only are rejected by the validation
        if edges.insert((edge.r#type.clone(), from, to)) {
            kept.edges.push(Edge { from, to, ..edge });
        }
    }
    (!kept.edges.is_empty()).then_some(kept)
}

fn value(node_type: NodeType, node: &Node) -> RawValue {
    RawValue {
        node_type,
        v: node.properties.get("v").map_or_default(ToString::to_string),
    }
}
