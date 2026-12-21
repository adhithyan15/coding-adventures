//! # The comparison stage: `cmp(C, Q, L, R)` facts (ADJ110 6.4a)
//!
//! The rulebook needs "troponin above the upper limit of normal". The
//! extractor never compares (spec 3.4), and Adj-Lang rule bodies cannot
//! compare numbers yet. So this stage does the one comparison the rules need,
//! and nothing else:
//!
//! ```text
//!   for each  limit_of  edge  L ──▶ Q   (L a reference_limit, Q a result_value)
//!       if unit(L) == unit(Q):   R = gt | eq | lt   comparing value(Q) with value(L)
//!       else:                    no fact (refused; mg/dL is never compared with ng/mL)
//! ```
//!
//! ## Exact decimal comparison without floats
//!
//! Magnitudes are decimal strings `int[.frac]` with no leading zeros in the
//! integer part (the reader enforces `(0|[1-9][0-9]{0,11})(\.[0-9]{1,12})?`).
//! Two such numbers compare exactly by:
//!
//! 1. the integer parts, as numbers: a longer digit string is bigger; equal
//!    lengths compare digit by digit (bytewise);
//! 2. then the fraction parts, padded on the right with zeros to equal length,
//!    compared bytewise.
//!
//! ```text
//!   a        b         integer parts   fractions (padded)   result
//!   -------  --------  --------------  -------------------  ------
//!   0.04     0.040     0 = 0           "040" = "040"        eq
//!   0.0401   0.04      0 = 0           "0401" > "0400"      gt
//!   9.9      10        9 < 10          (not needed)         lt
//! ```
//!
//! No float ever touches a troponin value. The output is identical to the
//! Python reference's `compare.py` (which uses `decimal.Decimal`).

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::lower::{atom, node_id, AtomError};
use crate::model::{is_decimal, Node, Value};
use crate::verify::Verified;

/// The outcome of one comparison, written `gt`, `eq` or `lt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    /// The result is above the limit.
    Gt,
    /// Equal (as numbers: `0.04` equals `0.040`).
    Eq,
    /// Below the limit.
    Lt,
}

impl Relation {
    /// The Adj-Lang atom.
    pub fn atom(self) -> &'static str {
        match self {
            Relation::Gt => "gt",
            Relation::Eq => "eq",
            Relation::Lt => "lt",
        }
    }
}

/// One `cmp` fact: result node `q`, limit node `l`, and how they compare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmp {
    /// The result value's node id.
    pub result: String,
    /// The reference limit's node id.
    pub limit: String,
    /// `value(result)` compared with `value(limit)`.
    pub relation: Relation,
}

/// Compare two exact decimal strings. `None` unless both are decimals.
pub fn compare_decimal(a: &str, b: &str) -> Option<Ordering> {
    if !is_decimal(a) || !is_decimal(b) {
        return None;
    }
    let (ai, af) = a.split_once('.').unwrap_or((a, ""));
    let (bi, bf) = b.split_once('.').unwrap_or((b, ""));
    let by_int = ai.len().cmp(&bi.len()).then_with(|| ai.cmp(bi));
    if by_int != Ordering::Equal {
        return Some(by_int);
    }
    let width = af.len().max(bf.len());
    let pad = |f: &str| format!("{f:0<width$}");
    Some(pad(af).cmp(&pad(bf)))
}

/// `cmp` facts for each comparable `limit_of` edge of a verified graph, in
/// edge (id) order.
pub fn compare(v: &Verified) -> Vec<Cmp> {
    let g = v.graph();
    // Ids are unique in a verified graph (V3), so this map loses nothing.
    let by_id: HashMap<&str, &Node> = g.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let node = |id: &str| by_id.get(id).copied();
    let edges = crate::json::sorted_edges(&g.edges).expect("a verified graph has numbered ids");
    let mut out = Vec::new();
    for e in edges.into_iter().filter(|e| e.rel == "limit_of") {
        let (Some(lim), Some(res)) = (
            node(&e.from).and_then(|n| n.value.as_ref()),
            node(&e.to).and_then(|n| n.value.as_ref()),
        ) else {
            continue;
        };
        let (
            Value::Quantity {
                mag: lmag,
                unit: lunit,
            },
            Value::Quantity {
                mag: rmag,
                unit: runit,
            },
        ) = (lim, res)
        else {
            continue;
        };
        if lunit != runit {
            continue;
        }
        let Some(order) = compare_decimal(rmag, lmag) else {
            continue; // cannot happen: the reader checked both magnitudes
        };
        let relation = match order {
            Ordering::Greater => Relation::Gt,
            Ordering::Equal => Relation::Eq,
            Ordering::Less => Relation::Lt,
        };
        out.push(Cmp {
            result: e.to.clone(),
            limit: e.from.clone(),
            relation,
        });
    }
    out
}

/// The `relate cmp(...)` lines. The document atom is checked as [`crate::lower::lower`] checks it.
pub fn lower_cmp(doc_atom: &str, facts: &[Cmp]) -> Result<Vec<String>, AtomError> {
    let d = atom(doc_atom, "document atom")?;
    // The ids are checked again here, as `lower` checks its tokens: program
    // text never relies on the verifier alone (the relation is a fixed atom).
    facts
        .iter()
        .map(|c| {
            Ok(format!(
                "relate cmp({d}, {}, {}, {})",
                node_id(&c.result, "result id")?,
                node_id(&c.limit, "limit id")?,
                c.relation.atom()
            ))
        })
        .collect()
}
