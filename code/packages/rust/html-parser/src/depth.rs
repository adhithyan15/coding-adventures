//! # Bounding the depth of a DOM tree
//!
//! Much of this crate, and most of what consumes it, walks the tree by
//! recursion: one stack frame per level. That is safe only if the number of
//! levels is bounded, and a stack overflow is not a panic but an abort
//! (CWE-674). This module is the bound.
//!
//! A tree that is too deep is cut short, not rearranged. The first element
//! past the limit, in document order, is removed with everything after it:
//!
//! ```text
//!   limit 3:   a                  a
//!              ├─ b               └─ b
//!              │  └─ c      =>       └─ c
//!              │     └─ d
//!              │  └─ "x"
//!              └─ e
//! ```
//!
//! What is left is a prefix of the document, so every node keeps the
//! ancestors it had, and whatever was inert, disabled or script text because
//! of them still is. The parser ends the document the same way. Both functions
//! here use a heap stack, so they are safe on a tree of any depth.

use std::borrow::Cow;

use dom_core::{Document, Node};

use crate::limits::MAX_TREE_DEPTH;

/// The child indices leading to the first element, in document order, that is
/// deeper than `max` (top level is 1).
fn first_past_depth(nodes: &[Node], max: usize) -> Option<Vec<usize>> {
    // Each level's siblings still to visit; the stack's height is their depth.
    let mut stack = vec![nodes.iter().enumerate()];
    let mut path = Vec::new();
    while let Some(siblings) = stack.last_mut() {
        match siblings.next() {
            None => {
                stack.pop();
                path.pop();
            }
            Some((index, Node::Element(element))) => {
                path.push(index);
                if path.len() > max {
                    return Some(path);
                }
                stack.push(element.children.iter().enumerate());
            }
            Some(_) => {}
        }
    }
    None
}

/// Cut `nodes` short so that no element is deeper than `max`. Returns whether
/// anything was removed.
///
/// Dropping the removed part does not recurse: `dom_core` drops an element's
/// subtree from a heap stack.
pub(crate) fn cut(nodes: &mut Vec<Node>, max: usize) -> bool {
    let Some(path) = first_past_depth(nodes, max) else {
        return false;
    };
    let mut siblings = nodes;
    for (level, &index) in path.iter().enumerate() {
        // Above the offending element, keep the ancestor and drop what follows
        // it; at its own level, drop it too.
        if level + 1 == path.len() {
            siblings.truncate(index);
            break;
        }
        siblings.truncate(index + 1);
        let Some(Node::Element(ancestor)) = siblings.last_mut() else {
            unreachable!("the path leads through elements");
        };
        siblings = &mut ancestor.children;
    }
    true
}

/// `nodes` as they are if shallow enough, else a copy cut short. The public
/// extractors take trees the caller built, so they cannot assume the parser's
/// bound.
pub(crate) fn bounded_nodes(nodes: &[Node]) -> Cow<'_, [Node]> {
    if first_past_depth(nodes, MAX_TREE_DEPTH).is_none() {
        return Cow::Borrowed(nodes);
    }
    let mut copy = nodes.to_vec();
    cut(&mut copy, MAX_TREE_DEPTH);
    Cow::Owned(copy)
}

/// [`bounded_nodes`] for a whole document.
pub(crate) fn bounded_document(document: &Document) -> Cow<'_, Document> {
    match bounded_nodes(&document.children) {
        Cow::Borrowed(_) => Cow::Borrowed(document),
        Cow::Owned(children) => Cow::Owned(Document { children }),
    }
}
