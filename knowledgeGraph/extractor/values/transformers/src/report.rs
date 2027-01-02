//! What the transformation could not take over as it is.

use std::collections::BTreeSet;

use adapter_repo_graph::NodeType;

/// A value of a node.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RawValue {
    /// The type of the node. It is a `Raw` one, except in [`Report::without_edge`].
    pub node_type: NodeType,
    /// The value as text. Empty for the types without a value, e.g. `Flavored`.
    pub v: String,
}

/// The values of a graph to check, each once. They are no errors.
///
/// A value can be in several sets, e.g. `CigarStrengthRaw` "Rich" is unknown, and left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The values that give no normalized node: placeholders, values that the tables exclude, e.g.
    /// a `CigarBrandRaw` that is no brand, implausible numbers, and unknown values of the types
    /// whose values are all in the tables.
    pub left_out: BTreeSet<RawValue>,
    /// The values that are not in the tables. Brands, vitolas and flavours are taken over with
    /// another spacing and case only.
    pub unknown: BTreeSet<RawValue>,
    /// The values that are taken over in part only: some of their words are not in the tables, or a
    /// rule leaves them out, e.g. the country of a "Nicaraguan Cuban Seed", or the second vitola of
    /// "Toro / Churchill". What is no part of the value is not reported, i.e. the packaging of a name,
    /// and the size, the box-pressing and the tube of a vitola.
    pub partly_known: BTreeSet<RawValue>,
    /// The normalized nodes that are left out, because the data model defines no edge for them.
    pub without_edge: BTreeSet<RawValue>,
}
