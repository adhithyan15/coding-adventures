//! # Bounding the depth of a DOM tree
//!
//! Much of this crate, and most of what consumes it, walks the tree by
//! recursion: one stack frame per level. That is safe only if the number of
//! levels is bounded, and a stack overflow is not a panic but an abort
//! (CWE-674). This module is the bound.
//!
//! An element at the limit keeps its text and comments. Its *element* children
//! are moved up to follow it, in document order:
//!
//! ```text
//!   limit 3:   a                 a
//!              └─ b              └─ b
//!                 └─ c      =>      ├─ c ── "x"
//!                    ├─ "x"         └─ d
//!                    └─ d
//! ```
//!
//! Text stays with its element so that the contents of a `<script>` or
//! `<style>` can never become visible text. Both functions here use a heap
//! stack, so they are safe on a tree of any depth.
//!
//! The one exception is a `<template>` or `<datalist>` at the limit. What it
//! holds is inert (never rendered, never submitted) only because of where it
//! is, so moving its element children up would make them live. They are
//! dropped instead.

use std::borrow::Cow;
use std::collections::VecDeque;

use dom_core::{Document, Element, Node};

use crate::limits::MAX_TREE_DEPTH;

/// Whether what `element` holds is inert because it is inside it.
///
/// By name alone, whatever the namespace: that is how the projections decide
/// what a form submits, and this must protect everything they rely on.
pub(crate) fn is_inert_holder(element: &Element) -> bool {
    matches!(element.name.as_str(), "template" | "datalist")
}

/// Whether any element below `nodes` is deeper than `max` (top level is 1).
pub(crate) fn exceeds_depth(nodes: &[Node], max: usize) -> bool {
    let mut stack = vec![(nodes.iter(), 1usize)];
    while let Some((siblings, depth)) = stack.last_mut() {
        let depth = *depth;
        match siblings.next() {
            None => {
                stack.pop();
            }
            Some(Node::Element(element)) => {
                if depth > max {
                    return true;
                }
                stack.push((element.children.iter(), depth.saturating_add(1)));
            }
            Some(_) => {}
        }
    }
    false
}

/// One element being rebuilt: the children still to place, and those placed.
struct Frame {
    element: Option<Element>,
    pending: VecDeque<Node>,
    placed: Vec<Node>,
}

/// Flatten `nodes` so that no element is deeper than `max`. Returns whether
/// anything moved.
pub(crate) fn flatten(nodes: &mut Vec<Node>, max: usize) -> bool {
    if !exceeds_depth(nodes, max) {
        return false;
    }
    let mut stack = vec![Frame {
        element: None,
        pending: std::mem::take(nodes).into(),
        placed: Vec::new(),
    }];
    while let Some(mut frame) = stack.pop() {
        // Children of this frame sit at depth `stack.len() + 1`.
        let depth = stack.len().saturating_add(1);
        match frame.pending.pop_front() {
            Some(Node::Element(mut element)) if depth < max => {
                let pending = std::mem::take(&mut element.children).into();
                stack.push(frame);
                stack.push(Frame {
                    element: Some(element),
                    pending,
                    placed: Vec::new(),
                });
            }
            Some(Node::Element(mut element)) => {
                // At the limit: keep the leaves, hoist the elements - or, out
                // of an inert holder, drop them.
                let (mut hoisted, leaves): (Vec<Node>, Vec<Node>) =
                    std::mem::take(&mut element.children)
                        .into_iter()
                        .partition(|child| matches!(child, Node::Element(_)));
                element.children = leaves;
                if is_inert_holder(&element) {
                    hoisted.clear();
                }
                frame.placed.push(Node::Element(element));
                for child in hoisted.into_iter().rev() {
                    frame.pending.push_front(child);
                }
                stack.push(frame);
            }
            Some(leaf) => {
                frame.placed.push(leaf);
                stack.push(frame);
            }
            None => match (frame.element, stack.last_mut()) {
                (Some(mut element), Some(parent)) => {
                    element.children = frame.placed;
                    parent.placed.push(Node::Element(element));
                }
                _ => *nodes = frame.placed,
            },
        }
    }
    true
}

/// `nodes` as they are if shallow enough, else a flattened copy. The public
/// extractors take trees the caller built, so they cannot assume the parser's
/// bound.
pub(crate) fn bounded_nodes(nodes: &[Node]) -> Cow<'_, [Node]> {
    if !exceeds_depth(nodes, MAX_TREE_DEPTH) {
        return Cow::Borrowed(nodes);
    }
    let mut copy = nodes.to_vec();
    flatten(&mut copy, MAX_TREE_DEPTH);
    Cow::Owned(copy)
}

/// [`bounded_nodes`] for a whole document.
pub(crate) fn bounded_document(document: &Document) -> Cow<'_, Document> {
    match bounded_nodes(&document.children) {
        Cow::Borrowed(_) => Cow::Borrowed(document),
        Cow::Owned(children) => Cow::Owned(Document { children }),
    }
}
