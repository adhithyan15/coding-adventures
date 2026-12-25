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
//! **And lowering checks every token again itself.** Program text is the one
//! place where a token that slipped through would become an injection, so
//! lowering does not rely on the verifier for it (defence in depth; the PG-3
//! security review). A build with a check switched off (the test-only
//! `control-skip-v5`), or a future verifier bug, must not be able to write
//! `relate node(c0, n1, x), evil(y, ...)`. Each token is checked against the
//! whitelist for its slot just before it is written:
//!
//! | slot | whitelist |
//! |------|-----------|
//! | document atom, type, task relation, unit | a lowercase atom `[a-z][a-z0-9_]{0,63}` |
//! | node id, edge id | `n<k>`, `e<k>` |
//! | polarity, modality | the closed PG enums, then snake_case (re-checked as an atom) |
//! | origin | `extracted`, `structural`, `inferred` |
//! | IR relation | the PG relation set, then snake_case (re-checked as an atom) |
//! | magnitude, duration count | an exact decimal string |
//!
//! A token that fails is an [`AtomError`] naming its slot, and nothing is
//! written. On a verified graph from the default build no check here can
//! fail, so the output is unchanged.
//!
//! The output is identical, line for line, to the Python reference's
//! `lower.lower`; the PG-3 cross-check compares them.

use std::fmt;

use crate::json::{sorted_edges, sorted_nodes};
use crate::model::{is_decimal, is_id, is_origin, is_word, snake, Span, Value, Vocabulary};
use crate::verify::Verified;

/// A token that may not be written into program text: it is not on the
/// whitelist for its slot (see the table above).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtomError {
    /// What the token was for (`document atom`, `unit`, `node type`, ...).
    pub what: &'static str,
    /// The token.
    pub name: String,
    /// The whitelist it failed (`a lowercase Adj-Lang atom`, ...).
    pub expected: &'static str,
}

impl fmt::Display for AtomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:?} is not {}", self.what, self.name, self.expected)
    }
}

impl std::error::Error for AtomError {}

/// `name` if `ok`, else the error for its slot.
fn token<'a>(
    ok: bool,
    name: &'a str,
    what: &'static str,
    expected: &'static str,
) -> Result<&'a str, AtomError> {
    if ok {
        Ok(name)
    } else {
        Err(AtomError {
            what,
            name: name.to_string(),
            expected,
        })
    }
}

/// `name` if it is a lowercase Adj-Lang atom (`[a-z][a-z0-9_]{0,63}`).
pub fn atom<'a>(name: &'a str, what: &'static str) -> Result<&'a str, AtomError> {
    token(is_word(name), name, what, "a lowercase Adj-Lang atom")
}

/// `id` if it is a node id `n<k>`.
pub fn node_id<'a>(id: &'a str, what: &'static str) -> Result<&'a str, AtomError> {
    token(is_id(id, b'n'), id, what, "a node id n<k>")
}

/// `id` if it is an edge id `e<k>`.
fn edge_id(id: &str) -> Result<&str, AtomError> {
    token(is_id(id, b'e'), id, "edge id", "an edge id e<k>")
}

/// A closed-enum name (`Affirmed`, `RuledOut`) as its snake_case atom
/// (`affirmed`, `ruled_out`), if `known` says it is in the enum.
fn enum_atom(name: &str, known: bool, what: &'static str) -> Result<String, AtomError> {
    token(known, name, what, "in its closed PG enum")?;
    let lowered = snake(name);
    atom(&lowered, what)?; // snake() of a known name is always an atom; checked anyway
    Ok(lowered)
}

/// `o` if it is one of the three PG origins.
fn origin(o: &str) -> Result<&str, AtomError> {
    token(is_origin(o), o, "origin", "a PG origin")
}

/// IR relations become snake_case atoms (`SameAs` → `same_as`); task
/// relations are already snake_case and must be atoms. The schema forbids a
/// task relation that would collide with a lowered IR name.
pub fn lower_rel(rel: &str) -> Result<String, AtomError> {
    if Vocabulary::get().is_ir_relation(rel) {
        enum_atom(rel, true, "relation")
    } else {
        Ok(atom(rel, "relation")?.to_string())
    }
}

/// `quantity(0.04, ng_per_ml)`, `date(2021, 5, 3)` or `duration(2, days)`.
/// The unit must be an atom and a magnitude or count an exact decimal; the
/// date fields are integers.
pub fn lower_value(v: &Value) -> Result<String, AtomError> {
    let decimal = |s| token(is_decimal(s), s, "magnitude", "an exact decimal");
    Ok(match v {
        Value::Quantity { mag, unit } => {
            format!("quantity({}, {})", decimal(mag)?, atom(unit, "unit")?)
        }
        Value::Date { y, m, d } => format!("date({y}, {m}, {d})"),
        Value::Duration { n, unit } => {
            format!("duration({}, {})", decimal(n)?, atom(unit, "unit")?)
        }
    })
}

/// The `relate` lines for one verified graph, in canonical node then edge order.
pub fn lower(v: &Verified, doc_atom: &str) -> Result<Vec<String>, AtomError> {
    let d = atom(doc_atom, "document atom")?;
    let g = v.graph();
    // Ids first: a checked id has a number, so the canonical order exists
    // (the sorts below cannot fail, even on a graph the verifier mishandled).
    for n in &g.nodes {
        node_id(&n.id, "node id")?;
    }
    for e in &g.edges {
        edge_id(&e.id)?;
    }
    let nodes = sorted_nodes(&g.nodes).expect("checked ids are numbered");
    let edges = sorted_edges(&g.edges).expect("checked ids are numbered");
    let vocab = Vocabulary::get();
    let mut lines = Vec::with_capacity(nodes.len() * 2 + edges.len());
    for n in nodes {
        let id = node_id(&n.id, "node id")?;
        lines.push(format!(
            "relate node({d}, {id}, {}, {}, {}, {})",
            atom(&n.ty, "node type")?,
            enum_atom(&n.polarity, vocab.is_polarity(&n.polarity), "polarity")?,
            enum_atom(&n.modality, vocab.is_modality(&n.modality), "modality")?,
            origin(&n.origin)?
        ));
        if let Some(value) = &n.value {
            lines.push(format!("relate value({d}, {id}, {})", lower_value(value)?));
        }
    }
    for e in edges {
        lines.push(format!(
            "relate edge({d}, {}, {}, {}, {}, {})",
            edge_id(&e.id)?,
            lower_rel(&e.rel)?,
            node_id(&e.from, "edge endpoint")?,
            node_id(&e.to, "edge endpoint")?,
            origin(&e.origin)?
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
