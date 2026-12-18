//! # A verified graph becomes Adj-Lang ground facts (spec 6.1)
//!
//! ```text
//!   node(Doc, Id, Type, Polarity, Modality, Origin).
//!   value(Doc, Id, quantity(Mag, Unit)).         % or date(Y, M, D), duration(N, Unit)
//!   edge(Doc, EdgeId, Rel, From, To, Origin).
//! ```
//!
//! For example, a troponin graph lowers to:
//!
//! ```text
//!   relate node(c7, n2, troponin_test, affirmed, present, extracted)
//!   relate node(c7, n3, result_value, affirmed, present, extracted)
//!   relate value(c7, n3, quantity(0.04, ng_per_ml))
//!   relate edge(c7, e4, result_of, n3, n2, extracted)
//! ```
//!
//! Spans stay with the reader; ids are the key back to them. A derivation
//! names node and edge ids, and the reader turns those into byte spans.
//!
//! ## Why this is safe to splice into a program
//!
//! Every token written here has already passed a whitelist: ids match
//! `n<k>`/`e<k>` (V3), types and relations are schema words (V5), enums are
//! closed (V5), a magnitude is a decimal string (V8) and a unit came from the
//! unit table (V7). [`lower`] accepts only a [`Verified`] graph, so no text
//! from the document or from an untrusted graph producer can reach program
//! text as anything but one of those tokens. The document atom is checked too.
//!
//! The output is identical, line for line, to the Python reference's
//! `lower.lower`; the PG-3 cross-check compares them.

use std::fmt;

use crate::json::{sorted_edges, sorted_nodes};
use crate::model::{is_word, snake, Span, Value, Vocabulary};
use crate::verify::Verified;

/// A token that is not a lowercase Adj-Lang atom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtomError {
    /// What the token was for (`document atom`, `unit`).
    pub what: &'static str,
    /// The token.
    pub name: String,
}

impl fmt::Display for AtomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {:?} is not a lowercase Adj-Lang atom",
            self.what, self.name
        )
    }
}

impl std::error::Error for AtomError {}

/// `name` if it is a lowercase Adj-Lang atom (`[a-z][a-z0-9_]{0,63}`).
pub fn atom<'a>(name: &'a str, what: &'static str) -> Result<&'a str, AtomError> {
    if is_word(name) {
        Ok(name)
    } else {
        Err(AtomError {
            what,
            name: name.to_string(),
        })
    }
}

/// IR relations become snake_case atoms (`SameAs` → `same_as`); task
/// relations are already snake_case. The schema forbids a task relation that
/// would collide with a lowered IR name.
pub fn lower_rel(rel: &str) -> String {
    if Vocabulary::get().is_ir_relation(rel) {
        snake(rel)
    } else {
        rel.to_string()
    }
}

/// `quantity(0.04, ng_per_ml)`, `date(2021, 5, 3)` or `duration(2, days)`.
pub fn lower_value(v: &Value) -> Result<String, AtomError> {
    Ok(match v {
        Value::Quantity { mag, unit } => format!("quantity({mag}, {})", atom(unit, "unit")?),
        Value::Date { y, m, d } => format!("date({y}, {m}, {d})"),
        Value::Duration { n, unit } => format!("duration({n}, {})", atom(unit, "unit")?),
    })
}

/// The `relate` lines for one verified graph, in canonical node then edge order.
pub fn lower(v: &Verified, doc_atom: &str) -> Result<Vec<String>, AtomError> {
    let d = atom(doc_atom, "document atom")?;
    let g = v.graph();
    // A verified graph has canonical ids, so it always has a canonical order.
    let nodes = sorted_nodes(&g.nodes).expect("a verified graph has numbered ids");
    let edges = sorted_edges(&g.edges).expect("a verified graph has numbered ids");
    let mut lines = Vec::with_capacity(nodes.len() * 2 + edges.len());
    for n in nodes {
        lines.push(format!(
            "relate node({d}, {}, {}, {}, {}, {})",
            n.id,
            n.ty,
            snake(&n.polarity),
            snake(&n.modality),
            n.origin
        ));
        if let Some(value) = &n.value {
            lines.push(format!(
                "relate value({d}, {}, {})",
                n.id,
                lower_value(value)?
            ));
        }
    }
    for e in edges {
        lines.push(format!(
            "relate edge({d}, {}, {}, {}, {}, {})",
            e.id,
            lower_rel(&e.rel),
            e.from,
            e.to,
            e.origin
        ));
    }
    Ok(lines)
}

/// An id and its spans (`None` if the graph has no such id).
pub type Citation = (String, Option<Vec<Span>>);

/// Ids from a derivation → their byte spans (a node's spans, an edge's cue
/// spans), in the order asked. `None` for an id the graph does not have.
pub fn cite(v: &Verified, ids: &[&str]) -> Vec<Citation> {
    let g = v.graph();
    ids.iter()
        .map(|id| {
            let spans = g
                .nodes
                .iter()
                .find(|n| n.id == *id)
                .map(|n| n.spans.clone())
                .or_else(|| {
                    g.edges
                        .iter()
                        .find(|e| e.id == *id)
                        .map(|e| e.cue_spans.clone())
                });
            (id.to_string(), spans)
        })
        .collect()
}
