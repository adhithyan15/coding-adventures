//! # The stack of open elements, resolved in one pass
//!
//! `HtmlParser` names an open element by its *path*: the child index to take at
//! each level, starting at the document. So the element at depth `d` costs `d`
//! hops to reach, and a question asked of the whole stack ("is a `<p>` open?")
//! used to cost `1 + 2 + … + d = d²/2` hops. Parsing asks dozens of such
//! questions per token, which made nested input cubic (CWE-407, issue #23705).
//!
//! The stack is almost always a chain: each entry is its predecessor's path
//! plus one index.
//!
//! ```text
//!   [0]            html
//!   [0, 1]         body        = previous + [1]   one hop from html
//!   [0, 1, 0]      div         = previous + [0]   one hop from body
//! ```
//!
//! [`OpenElementStack`] remembers which entries are such links, and
//! [`OpenElementStack::resolve`] then reaches every element with one hop each:
//! `d` hops in all. An entry that is not a link (foster parenting and the
//! adoption agency create them) is walked from the root, as before.
//!
//! The links are derived from the paths, so they are recomputed after any
//! mutable access: the only way to mutate the stack is `DerefMut`, which drops
//! them.

use std::cell::OnceCell;
use std::ops::{Deref, DerefMut};

use dom_core::{Document, Element, Node};

/// Tree nodes visited, counted only in this crate's unit tests so that they can
/// assert how parse cost grows without timing anything.
#[cfg(test)]
pub(crate) mod work {
    use std::cell::Cell;

    thread_local! {
        static UNITS: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn add(units: usize) {
        UNITS.with(|total| total.set(total.get().saturating_add(units)));
    }

    /// The units spent since the last call, on this thread.
    pub(crate) fn take() -> usize {
        UNITS.with(Cell::take)
    }
}

/// The paths of the open elements, bottom (`html`) first.
#[derive(Debug, Clone, Default)]
pub(crate) struct OpenElementStack {
    paths: Vec<Vec<usize>>,
    links: OnceCell<Vec<bool>>,
}

// Two stacks are equal when their paths are; the cache is not part of the value.
impl PartialEq for OpenElementStack {
    fn eq(&self, other: &Self) -> bool {
        self.paths == other.paths
    }
}

impl Eq for OpenElementStack {}

impl From<Vec<Vec<usize>>> for OpenElementStack {
    fn from(paths: Vec<Vec<usize>>) -> Self {
        Self {
            paths,
            links: OnceCell::new(),
        }
    }
}

impl Deref for OpenElementStack {
    type Target = Vec<Vec<usize>>;

    fn deref(&self) -> &Self::Target {
        &self.paths
    }
}

impl DerefMut for OpenElementStack {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.links.take();
        &mut self.paths
    }
}

/// One open element: its path, and the element the path reaches (`None` for a
/// stale path).
#[derive(Debug, Clone, Copy)]
pub(crate) struct OpenRef<'a> {
    pub(crate) path: &'a Vec<usize>,
    pub(crate) element: Option<&'a Element>,
}

impl<'a> OpenRef<'a> {
    pub(crate) fn name(&self) -> Option<&'a str> {
        self.element.map(|element| element.name.as_str())
    }
}

impl OpenElementStack {
    /// Every open element, in stack order.
    pub(crate) fn resolve<'a>(&'a self, document: &'a Document) -> Vec<OpenRef<'a>> {
        let links = self.links.get_or_init(|| {
            let mut links = Vec::with_capacity(self.paths.len());
            let mut previous: &[usize] = &[];
            for path in &self.paths {
                links.push(
                    path.split_last()
                        .is_some_and(|(_, parent)| parent == previous),
                );
                previous = path;
            }
            links
        });
        // A plain loop: this is the parser's hottest path, and iterator
        // adapters cost several times as much in a debug build.
        let mut open = Vec::with_capacity(self.paths.len());
        let mut previous: Option<&'a Element> = None;
        let mut index = 0;
        while index < self.paths.len() {
            let path = &self.paths[index];
            let element = match (links[index], previous, path.last()) {
                (true, Some(parent), Some(&child)) => match parent.children.get(child) {
                    Some(Node::Element(element)) => Some(element),
                    _ => None,
                },
                _ => crate::element_ref_at_path(document, path),
            };
            #[cfg(test)]
            work::add(1);
            previous = element;
            open.push(OpenRef { path, element });
            index += 1;
        }
        open
    }
}
