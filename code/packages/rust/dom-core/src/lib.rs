//! # dom-core
//!
//! Small DOM tree model for Venture browser packages.
//!
//! This crate is intentionally lower-level than `document-ast`: it preserves
//! HTML element names, attributes, comments, processing instructions, and
//! doctypes so browser-facing packages can later layer CSS, layout, and
//! scripting semantics on top.
//!
//! ## The shape of the tree
//!
//! ```text
//!   Document
//!   └── children: Vec<Node>
//!         ├── Node::DocumentType(DocumentType)        leaf
//!         ├── Node::Element(Element)                  ── children: Vec<Node>  (the only branch)
//!         ├── Node::Text(Text)                        leaf
//!         ├── Node::Comment(Comment)                  leaf
//!         └── Node::ProcessingInstruction(…)          leaf
//! ```
//!
//! Only an [`Element`] has children, and it *owns* them: a child lives inside
//! its parent's `Vec`. There are no parent links and no node identities. That
//! keeps the model small, and it is enough for a parser's output. A real DOM
//! with identities and mutation is BR02 P4 and BR04 §7.
//!
//! ## Depth is untrusted, so nothing here recurses on it
//!
//! Ownership means every whole-tree operation visits the tree. The obvious
//! way to write those visits is recursion, and the compiler writes it that way
//! too: the drop glue it generates for `Vec<Node>` and the code that
//! `#[derive(Clone, PartialEq, Debug)]` expands to each call themselves once
//! per level of nesting.
//!
//! A tree's depth comes from its input. `<div>` repeated 200,000 times is a
//! few hundred kilobytes of HTML, and a parser that does not cap depth turns
//! it into a chain 200,000 elements deep. One stack frame per level then
//! overflows the native stack (8 MiB on a main thread, 2 MiB on a spawned or
//! test thread). A stack overflow is not a panic: the process aborts, and no
//! caller can catch it. That is CWE-674, uncontrolled recursion.
//!
//! `html-tree-builder` caps the trees it emits at depth 512, but this crate's
//! fields are public, so any producer can build a deeper tree. The fix
//! therefore lives here, where the types are defined:
//!
//! | operation | generated code | here |
//! |---|---|---|
//! | `drop` | recursive drop glue | [`Element`]'s `Drop` moves descendants onto a heap stack (iterative) |
//! | `clone` | `#[derive(Clone)]`, recursive | [`Element`]'s `Clone` builds the copy with an explicit frame stack |
//! | `==` | `#[derive(PartialEq)]`, recursive | [`Element`]'s `PartialEq` compares pairs from a heap stack |
//! | `{:?}` | `#[derive(Debug)]`, recursive | [`Element`]'s `Debug` prints the derived format to [`MAX_DEBUG_DEPTH`], then elides |
//!
//! The leaf types and [`Node`] keep their derived impls: a derived impl on
//! `Node` only forwards to the `Element` impl for the element case, so the
//! recursion is broken in exactly one place.
//!
//! Every operation here uses heap memory proportional to the tree's size and
//! a constant amount of native stack, whatever the tree's shape.
//!
//! ## No `unsafe`, no capabilities
//!
//! The crate is a plain data model, and two independent checks keep it that
//! way (rule 19, defence in depth):
//!
//! 1. `#![forbid(unsafe_code)]` below makes the compiler reject any `unsafe`
//!    block, function or impl in this crate. `forbid`, unlike `deny`, cannot
//!    be switched back on by an inner `#[allow]`.
//! 2. `BUILD` runs the repository's capability analyzer, which reads the
//!    source against `required_capabilities.json` (an empty list: no files,
//!    network, processes, threads, environment or console) and checks that
//!    the generated [`capabilities`] module matches that list.

#![forbid(unsafe_code)]

use std::fmt;

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).
pub mod capabilities;

/// How many levels of elements `{:?}` prints before eliding the rest.
///
/// `Debug` is the one operation that cannot be made iterative without giving
/// up the standard library's formatting helpers (`debug_struct`, `{:#?}`
/// pretty-printing). So it stays recursive, but only to this depth. Below it,
/// an element's children are replaced by a marker that says how many there
/// were. A tree shallower than this prints exactly what `#[derive(Debug)]`
/// would have printed.
///
/// 128 levels use well under 256 KiB of stack in a debug build (the
/// `deep_tree` tests run `{:?}` on a 256 KiB thread), and it is deeper than
/// any tree a human reads in a failed assertion.
pub const MAX_DEBUG_DEPTH: usize = 128;

/// A parsed DOM document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document {
    pub children: Vec<Node>,
}

impl Document {
    /// An empty document: no doctype, no elements.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `node` as the document's last top-level child.
    pub fn push_child(&mut self, node: Node) {
        self.children.push(node);
    }
}

/// A DOM node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    DocumentType(DocumentType),
    Element(Element),
    Text(Text),
    Comment(Comment),
    ProcessingInstruction(ProcessingInstruction),
}

impl Node {
    /// An HTML-namespace element (`namespace: None`) with no children.
    pub fn element(name: impl Into<String>, attributes: Vec<Attribute>) -> Self {
        Self::Element(Element {
            namespace: None,
            name: name.into(),
            attributes,
            children: Vec::new(),
        })
    }

    /// An element in an explicit namespace (SVG, MathML, …) with no children.
    pub fn namespaced_element(
        namespace: impl Into<String>,
        name: impl Into<String>,
        attributes: Vec<Attribute>,
    ) -> Self {
        Self::Element(Element {
            namespace: Some(namespace.into()),
            name: name.into(),
            attributes,
            children: Vec::new(),
        })
    }

    pub fn text(data: impl Into<String>) -> Self {
        Self::Text(Text { data: data.into() })
    }

    pub fn comment(data: impl Into<String>) -> Self {
        Self::Comment(Comment { data: data.into() })
    }

    pub fn processing_instruction(target: impl Into<String>, data: impl Into<String>) -> Self {
        Self::ProcessingInstruction(ProcessingInstruction {
            target: target.into(),
            data: data.into(),
        })
    }

    /// The node's children, if it can have any.
    ///
    /// | node | result |
    /// |---|---|
    /// | `Element` | `Some(children)`, possibly empty |
    /// | every other kind | `None` |
    pub fn children(&self) -> Option<&[Node]> {
        match self {
            Self::Element(element) => Some(&element.children),
            _ => None,
        }
    }

    /// Mutable access to the node's children, with the same table as
    /// [`Node::children`].
    pub fn children_mut(&mut self) -> Option<&mut Vec<Node>> {
        match self {
            Self::Element(element) => Some(&mut element.children),
            _ => None,
        }
    }
}

/// A document type declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentType {
    pub name: Option<String>,
    pub public_identifier: Option<String>,
    pub system_identifier: Option<String>,
    pub force_quirks: bool,
}

/// An element node.
///
/// `Clone`, `PartialEq`, `Debug` and `Drop` are written by hand, not derived,
/// so that none of them recurses once per level of nesting (see the crate
/// documentation). One consequence of implementing `Drop`: a caller cannot
/// move a field out of an owned `Element` by destructuring it. Use
/// `std::mem::take(&mut element.children)` instead.
#[derive(Eq)]
pub struct Element {
    pub namespace: Option<String>,
    pub name: String,
    pub attributes: Vec<Attribute>,
    pub children: Vec<Node>,
}

impl Element {
    /// The value of the **first** attribute whose name equals `name` exactly.
    ///
    /// Comparison is byte-for-byte and case-sensitive: this model stores names
    /// as its producer gave them, and lower-casing HTML attribute names is the
    /// tokenizer's job (WHATWG §13.2.5.33). If a producer stored a name twice,
    /// the first occurrence wins, which matches how the WHATWG tokenizer
    /// treats a duplicate attribute (it drops the later one).
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .map(|attribute| attribute.value.as_str())
    }

    /// A copy of this element with the same namespace, name and attributes,
    /// and no children. The building block of the iterative `Clone`.
    fn shallow_copy(&self) -> Element {
        Element {
            namespace: self.namespace.clone(),
            name: self.name.clone(),
            attributes: self.attributes.clone(),
            children: Vec::with_capacity(self.children.len()),
        }
    }

    /// Do two elements agree on everything except their children's contents?
    /// (Their child *counts* are compared, because two lists of different
    /// length can never be equal and the caller zips them.)
    fn same_shallow(&self, other: &Element) -> bool {
        self.namespace == other.namespace
            && self.name == other.name
            && self.attributes == other.attributes
            && self.children.len() == other.children.len()
    }
}

/// Dropping an element without recursion.
///
/// The compiler's drop glue for `Vec<Node>` drops each child, which drops its
/// `Vec<Node>`, and so on: one native frame per level. Instead, the whole
/// subtree is flattened onto a heap `Vec` first:
///
/// ```text
///   pending: [c1, c2]           take this element's children
///   pop c2 → move c2's children onto pending, then drop c2 (now childless)
///   pop …  → repeat until pending is empty
/// ```
///
/// When a node is finally dropped its `children` is already empty, so its own
/// `Drop` finds nothing to do and the nesting never exceeds one call. Peak
/// heap use is at most the number of nodes in the subtree.
impl Drop for Element {
    fn drop(&mut self) {
        let mut pending: Vec<Node> = std::mem::take(&mut self.children);
        while let Some(mut node) = pending.pop() {
            if let Node::Element(element) = &mut node {
                pending.append(&mut element.children);
            }
            // `node` is dropped here, childless.
        }
    }
}

/// Cloning an element without recursion.
///
/// A recursive clone copies a child's subtree before it can finish the
/// parent. The same order, with the "call stack" made explicit:
///
/// ```text
///   frames: [(source element, copy under construction, next child index)]
///
///   top frame has another child?
///     element child → push a new frame for it (its copy starts empty)
///     leaf child    → clone it straight into the top copy
///   top frame finished?
///     pop it, and push its finished copy into the frame below
///     (or return it, if it was the root)
/// ```
///
/// `frames` grows to the tree's depth, on the heap.
impl Clone for Element {
    fn clone(&self) -> Self {
        struct Frame<'a> {
            source: &'a Element,
            copy: Element,
            next_child: usize,
        }

        let mut frames = vec![Frame {
            source: self,
            copy: self.shallow_copy(),
            next_child: 0,
        }];

        loop {
            let top = frames.last_mut().expect("the root frame is popped last");
            if let Some(child) = top.source.children.get(top.next_child) {
                top.next_child += 1;
                match child {
                    Node::Element(element) => {
                        let copy = element.shallow_copy();
                        frames.push(Frame {
                            source: element,
                            copy,
                            next_child: 0,
                        });
                    }
                    // A leaf's derived `Clone` cannot recurse: leaves have no
                    // children.
                    leaf => top.copy.children.push(leaf.clone()),
                }
                continue;
            }

            let finished = frames.pop().expect("loop runs while frames remain");
            match frames.last_mut() {
                Some(parent) => parent.copy.children.push(Node::Element(finished.copy)),
                None => return finished.copy,
            }
        }
    }
}

/// Comparing two elements without recursion.
///
/// Pairs of elements still to compare wait on a heap stack. Each pair is
/// compared shallowly (namespace, name, attributes, child count); then its
/// children are zipped: element pairs are pushed for later, and every other
/// pair is compared at once. Two different node kinds are unequal, which the
/// derived `Node` comparison reports without looking inside either one.
impl PartialEq for Element {
    fn eq(&self, other: &Self) -> bool {
        let mut pending: Vec<(&Element, &Element)> = vec![(self, other)];
        while let Some((left, right)) = pending.pop() {
            if !left.same_shallow(right) {
                return false;
            }
            for (a, b) in left.children.iter().zip(&right.children) {
                match (a, b) {
                    (Node::Element(a), Node::Element(b)) => pending.push((a, b)),
                    // Not both elements, so `Node`'s derived `==` either
                    // compares two leaves or sees two different variants.
                    // Neither path reaches `Element::eq`.
                    (a, b) => {
                        if a != b {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }
}

/// `{:?}` for an element: the derived format, to [`MAX_DEBUG_DEPTH`].
impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        ElementDebug {
            element: self,
            depth: 0,
        }
        .fmt(f)
    }
}

/// An element being printed, and how many element levels lie above it.
///
/// The formatting recursion goes `ElementDebug → ChildrenDebug →
/// NodeDebug → ElementDebug`, adding one to `depth` on each lap, so it is
/// bounded by [`MAX_DEBUG_DEPTH`] whatever the tree's depth.
struct ElementDebug<'a> {
    element: &'a Element,
    depth: usize,
}

impl fmt::Debug for ElementDebug<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let element = self.element;
        f.debug_struct("Element")
            .field("namespace", &element.namespace)
            .field("name", &element.name)
            .field("attributes", &element.attributes)
            .field(
                "children",
                &ChildrenDebug {
                    children: &element.children,
                    depth: self.depth,
                },
            )
            .finish()
    }
}

/// The children of an element at `depth`: a list, or an elision marker once
/// the next level would pass [`MAX_DEBUG_DEPTH`].
struct ChildrenDebug<'a> {
    children: &'a [Node],
    depth: usize,
}

impl fmt::Debug for ChildrenDebug<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.depth + 1 >= MAX_DEBUG_DEPTH && !self.children.is_empty() {
            return write!(
                f,
                "[… {} children elided at depth {}]",
                self.children.len(),
                self.depth + 1
            );
        }
        f.debug_list()
            .entries(self.children.iter().map(|node| NodeDebug {
                node,
                depth: self.depth + 1,
            }))
            .finish()
    }
}

/// One child node, printed the way `#[derive(Debug)]` prints a `Node`, except
/// that an element child carries its depth.
struct NodeDebug<'a> {
    node: &'a Node,
    depth: usize,
}

impl fmt::Debug for NodeDebug<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.node {
            Node::Element(element) => f
                .debug_tuple("Element")
                .field(&ElementDebug {
                    element,
                    depth: self.depth,
                })
                .finish(),
            // Leaves cannot recurse; their derived format is the right one.
            leaf => leaf.fmt(f),
        }
    }
}

/// An element attribute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub value: String,
}

/// A text node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub data: String,
}

/// A comment node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub data: String,
}

/// A processing instruction node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessingInstruction {
    pub target: String,
    pub data: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_can_hold_browser_facing_node_types() {
        let mut document = Document::new();
        document.push_child(Node::element(
            "p",
            vec![Attribute {
                name: "class".to_string(),
                value: "intro".to_string(),
            }],
        ));
        document.push_child(Node::text("hello"));
        document.push_child(Node::comment("note"));
        document.push_child(Node::processing_instruction(
            "xml-model",
            "href=\"schema.rng\"",
        ));

        assert_eq!(document.children.len(), 4);
        match &document.children[0] {
            Node::Element(element) => {
                assert_eq!(element.name, "p");
                assert_eq!(element.attribute("class"), Some("intro"));
            }
            other => panic!("expected element, got {other:?}"),
        }
        assert_eq!(
            document.children[3],
            Node::ProcessingInstruction(ProcessingInstruction {
                target: "xml-model".to_string(),
                data: "href=\"schema.rng\"".to_string(),
            })
        );
    }
}
