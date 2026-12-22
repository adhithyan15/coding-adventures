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
//! | `{:?}` | `#[derive(Debug)]`, recursive | [`Element`]'s `Debug` writes the derived format from a heap stack to [`MAX_DEBUG_DEPTH`], then elides |
//!
//! The leaf types and [`Node`] keep their derived impls: a derived impl on
//! `Node` only forwards to the `Element` impl for the element case. The
//! `Element` impls never call `Node`'s: each matches the variants itself and
//! works on the leaf struct inside. So there is no cycle in the call graph
//! either, not even one that a call-graph check would see but that never
//! runs. (`Drop` is the exception in kind: Rust's drop glue for `Element`
//! reaches `Drop` again through its own child list, which is empty by then.)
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
// An `as` cast can drop high bits, lose a sign or round, silently. None is
// needed here; these lints make `cargo clippy -- -D warnings` (and a plain
// `cargo clippy`) reject one.
#![deny(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_lossless
)]

use std::fmt;

/// The capability witness generated from `required_capabilities.json` (no
/// capabilities: the library is pure). It is a public unit type that
/// carries no authority: anyone can build one, and it has no methods.
pub mod capabilities;

/// How many levels of elements `{:?}` prints before eliding the rest.
///
/// The formatter does not recurse, so the limit is not about the call stack.
/// It bounds the *indentation*: pretty printing indents each level further,
/// so a chain `n` deep would otherwise print on the order of `n²` characters.
/// Below the limit, an element's children are replaced by a marker that says
/// how many there were. A tree shallower than this prints exactly what
/// `#[derive(Debug)]` would have printed.
///
/// It does not bound the output's total size. Output stays linear in the
/// number of nodes, but `{:#?}` writes up to 4 × 128 spaces of indent per
/// line: 10,000 empty comments 127 levels deep (about 71 KB of HTML) print
/// 77.6 MB pretty and about 4× their size compact, as derived `Debug` would.
/// Do not pretty-print an untrusted tree into a log.
///
/// 128 levels are deeper than any tree a human reads in a failed assertion.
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
///   current: (source element, copy under construction, next child index)
///   parents: the same, for every element above it, on the heap
///
///   current has another child?
///     element child → park current on parents; the child becomes current
///     leaf child    → clone it straight into current's copy
///   current finished?
///     take the parent back as current and push the finished copy into it
///     (or return the finished copy, if it was the root)
/// ```
///
/// `parents` grows to the tree's depth. Because the element being worked on is
/// a plain variable, not "the last entry of a stack", there is no empty-stack
/// case to rule out and nothing here can panic on one.
impl Clone for Element {
    fn clone(&self) -> Self {
        struct Frame<'a> {
            source: &'a Element,
            copy: Element,
            next_child: usize,
        }

        impl<'a> Frame<'a> {
            fn new(source: &'a Element) -> Self {
                Frame {
                    source,
                    copy: source.shallow_copy(),
                    next_child: 0,
                }
            }
        }

        let mut current = Frame::new(self);
        let mut parents: Vec<Frame<'_>> = Vec::new();

        loop {
            if let Some(child) = current.source.children.get(current.next_child) {
                // Bounded by the list's length, so it never saturates.
                current.next_child = current.next_child.saturating_add(1);
                match child {
                    Node::Element(element) => {
                        parents.push(std::mem::replace(&mut current, Frame::new(element)));
                    }
                    // Each leaf struct is cloned directly, not through
                    // `Node::clone`, which calls back into this function.
                    Node::DocumentType(leaf) => {
                        current.copy.children.push(Node::DocumentType(leaf.clone()))
                    }
                    Node::Text(leaf) => current.copy.children.push(Node::Text(leaf.clone())),
                    Node::Comment(leaf) => current.copy.children.push(Node::Comment(leaf.clone())),
                    Node::ProcessingInstruction(leaf) => current
                        .copy
                        .children
                        .push(Node::ProcessingInstruction(leaf.clone())),
                }
                continue;
            }

            let Some(parent) = parents.pop() else {
                return current.copy;
            };
            let finished = std::mem::replace(&mut current, parent);
            current.copy.children.push(Node::Element(finished.copy));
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
                // Leaf structs are compared directly, not through
                // `Node::eq`, which calls back into this function. The last
                // arm names every variant, so a new one cannot fall into it
                // unnoticed.
                let same = match (a, b) {
                    (Node::Element(a), Node::Element(b)) => {
                        pending.push((a, b));
                        true
                    }
                    (Node::DocumentType(a), Node::DocumentType(b)) => a == b,
                    (Node::Text(a), Node::Text(b)) => a == b,
                    (Node::Comment(a), Node::Comment(b)) => a == b,
                    (Node::ProcessingInstruction(a), Node::ProcessingInstruction(b)) => a == b,
                    (
                        Node::Element(_)
                        | Node::DocumentType(_)
                        | Node::Text(_)
                        | Node::Comment(_)
                        | Node::ProcessingInstruction(_),
                        _,
                    ) => false,
                };
                if !same {
                    return false;
                }
            }
        }
        true
    }
}

/// `{:?}` for an element: the derived format, to [`MAX_DEBUG_DEPTH`], written
/// without recursion.
///
/// Every string and flag is still printed by its own `Debug`, on the caller's
/// formatter, so escaping and formatter flags behave as derived code would.
/// Only the structure around them (names, brackets, commas, indentation) is
/// written here. Each `write_*` function below takes its struct apart with a
/// pattern that names every field, so adding a field without printing it is a
/// compile error.
///
/// The elements being printed wait on a heap stack, one entry per open level:
///
/// ```text
///   open: [ children of <ul>, children of <li> ]
///
///   the top list has another child?
///     leaf    → write it
///     element → write its head, push its children
///   none left → close the list and its element, pop
/// ```
///
/// `tests/debug_mirror_test.rs` compares the result with the derived format.
impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = Writer { f, indent: 0 };
        let mut open: Vec<OpenList<'_>> = Vec::new();
        out.element_head(self, &mut open)?;
        while let Some(list) = open.last_mut() {
            match list.rest.next() {
                Some(Node::Element(element)) => {
                    let first = std::mem::replace(&mut list.empty, false);
                    out.entry(first)?;
                    // `Node::Element(` … `)`, closed when its list is popped.
                    out.open("Element(")?;
                    out.entry(true)?;
                    out.element_head(element, &mut open)?;
                }
                Some(leaf) => {
                    let first = std::mem::replace(&mut list.empty, false);
                    out.entry(first)?;
                    out.leaf(leaf)?;
                    out.end_entry()?;
                }
                None => {
                    let empty = list.empty;
                    open.pop();
                    out.close(if empty { None } else { Some("]") }, "]")?;
                    out.end_entry()?; // the `children` field
                    out.close(Some(" }"), "}")?; // the `Element` struct
                    if !open.is_empty() {
                        // It was a child: close the tuple around it.
                        out.end_entry()?;
                        out.close(Some(")"), ")")?;
                        out.end_entry()?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// A child list that has been opened and not yet closed.
struct OpenList<'a> {
    /// The children still to print.
    rest: std::slice::Iter<'a, Node>,
    /// No child printed yet, which decides where separators go.
    empty: bool,
}

/// Writes the structural parts of the derived `Debug` format.
///
/// The derived format has three kinds of bracket, and two layouts:
///
/// | | compact `{:?}` | pretty `{:#?}` |
/// |---|---|---|
/// | struct | `Name { a: 1, b: 2 }` | one field per line, each ending `,` |
/// | tuple | `Name(1)` | the same |
/// | list | `[1, 2]`, or `[]` | the same, and still `[]` when empty |
struct Writer<'a, 'b> {
    f: &'a mut fmt::Formatter<'b>,
    /// Open brackets around the current position; pretty layout indents by it.
    indent: usize,
}

impl Writer<'_, '_> {
    /// Writes an opening bracket (with its name). In the compact layout a
    /// struct's brace is followed by a space.
    fn open(&mut self, bracket: &str) -> fmt::Result {
        self.indent = self.indent.saturating_add(1);
        self.f.write_str(bracket)?;
        if bracket.ends_with('{') {
            self.f
                .write_str(if self.f.alternate() { "\n" } else { " " })?;
        }
        // A list's newline is [`Writer::open_list`]'s job: `[]` stays closed up.
        if bracket.ends_with('(') && self.f.alternate() {
            self.f.write_str("\n")?;
        }
        Ok(())
    }

    /// Writes what comes before a field or entry; `first` says whether it is
    /// the first inside its bracket.
    fn entry(&mut self, first: bool) -> fmt::Result {
        if self.f.alternate() {
            for _ in 0..self.indent {
                self.f.write_str("    ")?;
            }
            Ok(())
        } else if first {
            Ok(())
        } else {
            self.f.write_str(", ")
        }
    }

    /// Writes what comes after a field or entry.
    fn end_entry(&mut self) -> fmt::Result {
        if self.f.alternate() {
            self.f.write_str(",\n")?;
        }
        Ok(())
    }

    /// Closes a bracket: `compact` (if any) as written, or `pretty` on its own
    /// indented line. `compact` is `None` for an empty list, whose `]` follows
    /// its `[` directly in both layouts.
    fn close(&mut self, compact: Option<&str>, pretty: &str) -> fmt::Result {
        self.indent = self.indent.saturating_sub(1);
        match compact {
            None => self.f.write_str(pretty),
            Some(compact) if !self.f.alternate() => self.f.write_str(compact),
            Some(_) => {
                for _ in 0..self.indent {
                    self.f.write_str("    ")?;
                }
                self.f.write_str(pretty)
            }
        }
    }

    /// Opens a list. In the pretty layout a list with entries starts them on
    /// a new line; an empty one stays `[]`.
    fn open_list(&mut self, empty: bool) -> fmt::Result {
        self.open("[")?;
        if !empty && self.f.alternate() {
            self.f.write_str("\n")?;
        }
        Ok(())
    }

    /// `name: value,` for a value that prints itself on one line.
    fn field(&mut self, first: bool, name: &str, value: &dyn fmt::Debug) -> fmt::Result {
        self.label(first, name)?;
        fmt::Debug::fmt(value, self.f)?;
        self.end_entry()
    }

    /// The `name: ` that starts a struct field.
    fn label(&mut self, first: bool, name: &str) -> fmt::Result {
        self.entry(first)?;
        self.f.write_str(name)?;
        self.f.write_str(": ")
    }

    /// `name: None,` or `name: Some(value),`.
    fn optional(&mut self, first: bool, name: &str, value: &Option<String>) -> fmt::Result {
        self.label(first, name)?;
        match value {
            None => self.f.write_str("None")?,
            Some(value) => {
                self.open("Some(")?;
                self.entry(true)?;
                fmt::Debug::fmt(value, self.f)?;
                self.end_entry()?;
                self.close(Some(")"), ")")?;
            }
        }
        self.end_entry()
    }

    /// An element up to and including the start of its children. A list that
    /// will be printed is left open and pushed; an elided one is finished
    /// here, along with the element (and the tuple around it, for a child).
    fn element_head<'n>(
        &mut self,
        element: &'n Element,
        open: &mut Vec<OpenList<'n>>,
    ) -> fmt::Result {
        let Element {
            namespace,
            name,
            attributes,
            children,
        } = element;
        // How many elements lie above this one.
        let depth = open.len();
        self.open("Element {")?;
        self.optional(true, "namespace", namespace)?;
        self.field(false, "name", name)?;
        self.label(false, "attributes")?;
        self.attributes(attributes)?;
        self.end_entry()?;
        self.label(false, "children")?;
        let next = depth.saturating_add(1);
        if next >= MAX_DEBUG_DEPTH && !children.is_empty() {
            write!(
                self.f,
                "[… {} children elided at depth {next}]",
                children.len()
            )?;
            self.end_entry()?;
            self.close(Some(" }"), "}")?;
            if depth > 0 {
                self.end_entry()?;
                self.close(Some(")"), ")")?;
                self.end_entry()?;
            }
            return Ok(());
        }
        self.open_list(children.is_empty())?;
        open.push(OpenList {
            rest: children.iter(),
            empty: true,
        });
        Ok(())
    }

    fn attributes(&mut self, attributes: &[Attribute]) -> fmt::Result {
        self.open_list(attributes.is_empty())?;
        for (index, Attribute { name, value }) in attributes.iter().enumerate() {
            self.entry(index == 0)?;
            self.open("Attribute {")?;
            self.field(true, "name", name)?;
            self.field(false, "value", value)?;
            self.close(Some(" }"), "}")?;
            self.end_entry()?;
        }
        self.close((!attributes.is_empty()).then_some("]"), "]")
    }

    /// A node that is not an element, as `#[derive(Debug)]` prints a `Node`:
    /// a tuple variant around the leaf's struct.
    fn leaf(&mut self, node: &Node) -> fmt::Result {
        match node {
            // Elements are handled by the loop in `Element::fmt`, which never
            // passes one here.
            Node::Element(_) => Err(fmt::Error),
            Node::DocumentType(DocumentType {
                name,
                public_identifier,
                system_identifier,
                force_quirks,
            }) => {
                self.variant("DocumentType(", "DocumentType {")?;
                self.optional(true, "name", name)?;
                self.optional(false, "public_identifier", public_identifier)?;
                self.optional(false, "system_identifier", system_identifier)?;
                self.field(false, "force_quirks", force_quirks)?;
                self.end_variant()
            }
            Node::Text(Text { data }) => {
                self.variant("Text(", "Text {")?;
                self.field(true, "data", data)?;
                self.end_variant()
            }
            Node::Comment(Comment { data }) => {
                self.variant("Comment(", "Comment {")?;
                self.field(true, "data", data)?;
                self.end_variant()
            }
            Node::ProcessingInstruction(ProcessingInstruction { target, data }) => {
                self.variant("ProcessingInstruction(", "ProcessingInstruction {")?;
                self.field(true, "target", target)?;
                self.field(false, "data", data)?;
                self.end_variant()
            }
        }
    }

    /// `Variant(Struct {`
    fn variant(&mut self, tuple: &str, record: &str) -> fmt::Result {
        self.open(tuple)?;
        self.entry(true)?;
        self.open(record)
    }

    /// `})`
    fn end_variant(&mut self) -> fmt::Result {
        self.close(Some(" }"), "}")?;
        self.end_entry()?;
        self.close(Some(")"), ")")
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
