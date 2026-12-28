//! # A budget for copying what the page wrote once
//!
//! The HTML standard repairs misnested formatting by *copying* elements. In
//! `<p><b class=x>one</p><p>two` the second paragraph gets a new `<b>` with
//! the same attributes. The adoption agency and table foster parenting copy
//! elements the same way.
//!
//! ```text
//!   source:  <p><b class=x>one</p><p>two
//!
//!   body ─┬─ p ── b(class=x) ── "one"
//!         └─ p ── b(class=x) ── "two"     <- a copy the page never wrote
//! ```
//!
//! A copy costs as much heap as the original, and every block that closes the
//! `<b>` earns another. So a page can ask for `attribute bytes × blocks` of
//! memory while sending only `attribute bytes + blocks` (CWE-776). A ceiling
//! on the *number* of pending elements does not help: it says nothing about
//! their size.
//!
//! The same arithmetic applies to `<selectedcontent>`, which shows a copy of
//! the selected `<option>`'s children: one option and many `<selectedcontent>`
//! elements multiply.
//!
//! [`CopyBudget`] is one per parse. Every place that copies an existing
//! element asks it first and is charged for what the copy will hold: the node
//! itself, its name, and each attribute. The first request that does not fit
//! closes the budget for the rest of the parse, and the parser reports that
//! once. What happens then depends on the caller:
//!
//! | the copy is | past the budget |
//! |---|---|
//! | a repair that can simply not happen | [`CopyBudget::element`] is `None`; nothing is reopened |
//! | a node the tree surgery needs in place | [`CopyBudget::attributes`] is empty; a bare element is made |
//! | the contents of a `<selectedcontent>` | [`CopyBudget::charge`] is `false`; it is left as written |

use std::cell::Cell;
use std::mem::size_of;

use dom_core::{Attribute, Element, Node};

/// What one parse may still spend on copies. The counters are [`Cell`]s so
/// that a copy can be charged while the document is borrowed.
#[derive(Debug, Clone)]
pub(crate) struct CopyBudget {
    remaining: Cell<usize>,
    exhausted: Cell<bool>,
    unreported: Cell<bool>,
}

impl CopyBudget {
    pub(crate) fn new(bytes: usize) -> Self {
        Self {
            remaining: Cell::new(bytes),
            exhausted: Cell::new(false),
            unreported: Cell::new(false),
        }
    }

    /// Charge `bytes`. `false` means the budget is closed.
    pub(crate) fn charge(&self, bytes: usize) -> bool {
        if self.exhausted.get() {
            return false;
        }
        match self.remaining.get().checked_sub(bytes) {
            Some(rest) => {
                self.remaining.set(rest);
                true
            }
            None => {
                self.exhausted.set(true);
                self.unreported.set(true);
                false
            }
        }
    }

    /// What `copies` copies of one element with these parts would hold.
    fn cost(name: &str, attributes: &[Attribute], copies: usize) -> usize {
        attributes
            .iter()
            .fold(size_of::<Node>() + name.len(), |total, attribute| {
                total.saturating_add(
                    size_of::<Attribute>() + attribute.name.len() + attribute.value.len(),
                )
            })
            .saturating_mul(copies)
    }

    /// What one copy of `nodes` and everything under them would hold. A heap
    /// stack, so that the depth of the tree does not matter.
    pub(crate) fn subtree_cost(nodes: &[Node]) -> usize {
        let mut total: usize = 0;
        let mut stack: Vec<&Node> = nodes.iter().collect();
        while let Some(node) = stack.pop() {
            let cost = match node {
                Node::Element(element) => {
                    stack.extend(element.children.iter());
                    Self::cost(&element.name, &element.attributes, 1)
                }
                Node::Text(text) => size_of::<Node>() + text.data.len(),
                Node::Comment(comment) => size_of::<Node>() + comment.data.len(),
                Node::ProcessingInstruction(instruction) => {
                    size_of::<Node>() + instruction.target.len() + instruction.data.len()
                }
                Node::DocumentType(_) => size_of::<Node>(),
            };
            total = total.saturating_add(cost);
        }
        total
    }

    /// What one copy of `element` itself and everything under it would hold.
    pub(crate) fn element_subtree_cost(element: &Element) -> usize {
        Self::cost(&element.name, &element.attributes, 1)
            .saturating_add(Self::subtree_cost(&element.children))
    }

    /// The name and attributes of `element`, to build a copy from later, or
    /// `None` when that would not fit.
    pub(crate) fn element(&self, element: &Element) -> Option<(String, Vec<Attribute>)> {
        self.charge(Self::cost(&element.name, &element.attributes, 1))
            .then(|| (element.name.clone(), element.attributes.clone()))
    }

    /// The attributes of `element`, for a node that will be made either way
    /// and written `copies` times. Empty when they would not fit.
    pub(crate) fn attributes(&self, element: &Element, copies: usize) -> Vec<Attribute> {
        if self.charge(Self::cost(&element.name, &element.attributes, copies)) {
            element.attributes.clone()
        } else {
            Vec::new()
        }
    }

    /// Whether one copy of each of `entries` fits; if so it is charged.
    pub(crate) fn affords(&self, entries: &[(String, Vec<Attribute>)]) -> bool {
        self.charge(entries.iter().fold(0, |total: usize, (name, attributes)| {
            total.saturating_add(Self::cost(name, attributes, 1))
        }))
    }

    /// `true` once, after the budget first refused a copy.
    pub(crate) fn take_report(&self) -> bool {
        self.unreported.replace(false)
    }
}
