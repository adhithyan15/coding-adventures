//! # Remembering the document shell
//!
//! Tree construction keeps asking the same questions about the top of the
//! tree. Is there an `<html>` element? Has a `<body>` been made? Does the body
//! hold anything yet? Each was answered by searching the document, once or
//! more per token, so a page of `n` tokens cost `n²` visits (CWE-407,
//! issue #23739).
//!
//! Two facts make the answers cheap.
//!
//! **Some things are never taken out again.** Once parsing has put a `body`
//! element or a top-level `html` element in the tree, it stays: the tree
//! surgery of the adoption agency and foster parenting moves and copies
//! formatting and block elements, never these. So two flags, set where the
//! elements are put in, answer "is there one?".
//!
//! **Most nodes can never become interesting.** The search for body content
//! looks at text and at `body` elements. A comment stays a comment and no
//! element changes its name, so a search that skips them can remember how far
//! it got:
//!
//! ```text
//!   html.children:  head  <!---->  <p>  <!---->  " x"
//!                   └──────── already skipped ──┘  ^ resume here
//! ```
//!
//! Text is the exception. It is extended when it is the last child, or, by
//! foster parenting, when a `<table>` follows it; so whitespace is skipped
//! only once something else follows it. The tree surgery can also put text
//! into, or take a node out of, the middle of a list: it then reports the
//! index to [`ShellIndex::disturbed`], which backs the cursors up to it. The
//! parser's tests compare each answer with a full search after every token of
//! a random corpus.
//!
//! Repeated `<html>` and `<body>` start tags need the same help. Each adds the
//! attributes its element lacks, and finding that out by scanning the element
//! costs `tags × attributes`. So the names are kept in a set that grows with
//! the element.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use dom_core::{Attribute, Element, Node};

/// The attribute names of the element at `path`, as of its first `indexed`
/// attributes.
#[derive(Debug, Clone, Default)]
struct IndexedNames {
    path: Vec<usize>,
    indexed: usize,
    names: HashSet<String>,
}

/// What the parser remembers about the top of its tree.
#[derive(Debug, Clone, Default)]
pub(crate) struct ShellIndex {
    /// An `html` element is a child of the document.
    html: bool,
    /// A `body` element is somewhere in the document.
    body: bool,
    /// Where the `html` element was last found.
    html_position: Cell<usize>,
    /// Leading comments and processing instructions of the document.
    leading_misc: Cell<usize>,
    /// Leading children of the document that are not body content.
    document_boring: Cell<usize>,
    /// Leading children of `html` that are not body content.
    html_boring: Cell<usize>,
    /// The path at which a `frameset` element was last found.
    frameset_path: RefCell<Vec<usize>>,
    /// One index for `html` and one for the `body` being merged into.
    merged: [IndexedNames; 2],
}

impl ShellIndex {
    /// Call for every element as it is put in the tree. `top_level` says
    /// whether it is a child of the document itself.
    pub(crate) fn note(&mut self, node: &Node, top_level: bool) {
        if let Node::Element(element) = node {
            self.body |= element.name == "body";
            self.html |= top_level && element.name == "html";
            // A new element may end up where an indexed one was.
            if matches!(element.name.as_str(), "html" | "body") {
                self.merged = Default::default();
            }
        }
    }

    /// Give `element`, found at `path`, every one of `attributes` whose name
    /// it does not have yet. Attributes are only ever added to these two
    /// elements, so the index only needs the ones past what it has seen.
    pub(crate) fn add_missing_attributes(
        &mut self,
        element: &mut Element,
        path: &[usize],
        attributes: &[Attribute],
    ) {
        let cache = &mut self.merged[usize::from(element.name == "body")];
        if cache.path != path || cache.indexed > element.attributes.len() {
            *cache = IndexedNames {
                path: path.to_vec(),
                ..IndexedNames::default()
            };
        }
        for attribute in &element.attributes[cache.indexed..] {
            work(1);
            cache.names.insert(attribute.name.clone());
        }
        for attribute in attributes {
            if cache.names.insert(attribute.name.clone()) {
                element.attributes.push(attribute.clone());
            }
        }
        cache.indexed = element.attributes.len();
    }

    pub(crate) fn has_body(&self) -> bool {
        self.body
    }

    /// Call when a node is put into or taken out of the middle of the
    /// document's or `html`'s children, at `index`. It does not matter which
    /// of the two: backing both up only repeats a little work.
    pub(crate) fn disturbed(&mut self, index: usize) {
        // One further back: the node before now has a new neighbour.
        let resume = index.saturating_sub(1);
        for cursor in [&self.document_boring, &self.html_boring] {
            cursor.set(cursor.get().min(resume));
        }
    }

    /// The index of the `html` element among the document's children. It only
    /// moves when something is inserted or removed before it, so the last
    /// answer is usually still right.
    pub(crate) fn html_position(&self, children: &[Node]) -> Option<usize> {
        if !self.html {
            return None;
        }
        let is_html =
            |node: &Node| matches!(node, Node::Element(element) if element.name == "html");
        let cached = self.html_position.get();
        if children.get(cached).is_some_and(is_html) {
            return Some(cached);
        }
        let found = children.iter().position(is_html)?;
        work(found);
        self.html_position.set(found);
        Some(found)
    }

    /// Whether there is an HTML `frameset` element anywhere. A search finds
    /// it behind whatever `head` holds, so its path is remembered.
    pub(crate) fn has_frameset(&self, children: &[Node]) -> bool {
        if is_frameset(node_at(children, &self.frameset_path.borrow())) {
            return true;
        }
        let mut stack = vec![(children.iter().enumerate(), Vec::new())];
        while let Some((siblings, path)) = stack.last_mut() {
            let Some((index, node)) = siblings.next() else {
                stack.pop();
                continue;
            };
            work(1);
            let mut here = path.clone();
            here.push(index);
            if is_frameset(Some(node)) {
                *self.frameset_path.borrow_mut() = here;
                return true;
            }
            if let Node::Element(element) = node {
                stack.push((element.children.iter().enumerate(), here));
            }
        }
        false
    }

    /// The index of the first child of the document that is not a comment or a
    /// processing instruction, or the number of children if all are.
    pub(crate) fn content_start(&self, children: &[Node]) -> usize {
        advance(&self.leading_misc, children, |node, _| is_misc(node))
    }

    /// The node at [`Self::content_start`].
    pub(crate) fn first_content<'a>(&self, children: &'a [Node]) -> Option<&'a Node> {
        children.get(self.content_start(children))
    }

    /// The document's children from the first that could be, or could hold,
    /// body content.
    pub(crate) fn document_tail_start(&self, children: &[Node]) -> usize {
        advance(&self.document_boring, children, never_body_content)
    }

    /// The same for the children of the `html` element.
    pub(crate) fn html_tail_start(&self, children: &[Node]) -> usize {
        advance(&self.html_boring, children, never_body_content)
    }
}

fn node_at<'a>(children: &'a [Node], path: &[usize]) -> Option<&'a Node> {
    let (&first, rest) = path.split_first()?;
    rest.iter()
        .try_fold(children.get(first)?, |node, &index| match node {
            Node::Element(element) => element.children.get(index),
            _ => None,
        })
}

fn is_table(node: &Node) -> bool {
    matches!(node, Node::Element(element) if element.name == "table")
}

fn is_frameset(node: Option<&Node>) -> bool {
    matches!(node, Some(Node::Element(element))
        if element.namespace.is_none() && element.name == "frameset")
}

fn is_misc(node: &Node) -> bool {
    matches!(node, Node::Comment(_) | Node::ProcessingInstruction(_))
}

/// Whether `node`, followed by `next`, is not body content now and cannot
/// become it.
fn never_body_content(node: &Node, next: Option<&Node>) -> bool {
    match node {
        Node::Comment(_) | Node::ProcessingInstruction(_) | Node::DocumentType(_) => true,
        // The document's `html` element is looked into separately.
        Node::Element(element) => element.name != "body",
        Node::Text(text) => {
            next.is_some_and(|next| !is_table(next))
                && text.data.chars().all(crate::is_html_whitespace)
        }
    }
}

/// Move `cursor` past every further node that `skip` accepts.
fn advance(
    cursor: &Cell<usize>,
    children: &[Node],
    skip: fn(&Node, Option<&Node>) -> bool,
) -> usize {
    let mut index = cursor.get().min(children.len());
    while let Some(node) = children.get(index) {
        work(1);
        if !skip(node, children.get(index + 1)) {
            break;
        }
        index += 1;
    }
    cursor.set(index);
    index
}

/// Count tree nodes visited, in unit tests.
fn work(_units: usize) {
    #[cfg(test)]
    crate::open_stack::work::add(_units);
}
