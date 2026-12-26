//! # `{:?}` against the derived format
//!
//! `Element`'s `Debug` is written by hand, so that it does not recurse. Its
//! promise is that nobody can tell: below `MAX_DEBUG_DEPTH` it prints byte for
//! byte what `#[derive(Debug)]` would print.
//!
//! The oracle is a *mirror*: types with the same names, variants and fields as
//! `dom-core`'s, whose `Debug` really is derived. Each tree is converted to its
//! mirror and both are printed, compact (`{:?}`), pretty (`{:#?}`) and with
//! formatter flags, which derived code hands on to every field.
//!
//! The one place the two are meant to differ is the elision marker, so the
//! mirror's child list knows how to print that too.
//!
//! (The mirror and the conversion recurse. Every tree here is shallow, and the
//! crate under test is the one that must not.)

use std::fmt;

use dom_core::MAX_DEBUG_DEPTH;

mod mirror {
    use super::{fmt, MAX_DEBUG_DEPTH};

    // The fields are only ever read by the derived `Debug`, which the dead
    // code lint does not count.
    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct Document {
        pub children: Vec<Node>,
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    pub enum Node {
        DocumentType(DocumentType),
        Element(Element),
        Text(Text),
        Comment(Comment),
        ProcessingInstruction(ProcessingInstruction),
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct DocumentType {
        pub name: Option<String>,
        pub public_identifier: Option<String>,
        pub system_identifier: Option<String>,
        pub force_quirks: bool,
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct Element {
        pub namespace: Option<String>,
        pub name: String,
        pub attributes: Vec<Attribute>,
        pub children: Children,
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct Attribute {
        pub name: String,
        pub value: String,
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct Text {
        pub data: String,
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct Comment {
        pub data: String,
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct ProcessingInstruction {
        pub target: String,
        pub data: String,
    }

    /// An element's children, or the fact that they were left out.
    pub enum Children {
        Shown(Vec<Node>),
        Elided(usize),
    }

    impl fmt::Debug for Children {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Shown(children) => children.fmt(f),
                Self::Elided(count) => {
                    write!(f, "[… {count} children elided at depth {MAX_DEBUG_DEPTH}]")
                }
            }
        }
    }

    /// The mirror of `node`, which has `depth` elements above it.
    pub fn node(node: &dom_core::Node, depth: usize) -> Node {
        match node {
            dom_core::Node::DocumentType(d) => Node::DocumentType(DocumentType {
                name: d.name.clone(),
                public_identifier: d.public_identifier.clone(),
                system_identifier: d.system_identifier.clone(),
                force_quirks: d.force_quirks,
            }),
            dom_core::Node::Element(e) => Node::Element(element(e, depth)),
            dom_core::Node::Text(t) => Node::Text(Text {
                data: t.data.clone(),
            }),
            dom_core::Node::Comment(c) => Node::Comment(Comment {
                data: c.data.clone(),
            }),
            dom_core::Node::ProcessingInstruction(p) => {
                Node::ProcessingInstruction(ProcessingInstruction {
                    target: p.target.clone(),
                    data: p.data.clone(),
                })
            }
        }
    }

    pub fn element(e: &dom_core::Element, depth: usize) -> Element {
        Element {
            namespace: e.namespace.clone(),
            name: e.name.clone(),
            attributes: e
                .attributes
                .iter()
                .map(|a| Attribute {
                    name: a.name.clone(),
                    value: a.value.clone(),
                })
                .collect(),
            children: if depth + 1 >= MAX_DEBUG_DEPTH && !e.children.is_empty() {
                Children::Elided(e.children.len())
            } else {
                Children::Shown(e.children.iter().map(|c| node(c, depth + 1)).collect())
            },
        }
    }
}

/// A small deterministic generator (xorshift), so a failure reproduces.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }

    fn string(&mut self) -> String {
        const PIECES: [&str; 8] = ["", "a", "div", "\n", "\"", "\\", "é \u{202E}", "{ , }"];
        let pick = self.below(PIECES.len() as u64) as usize;
        PIECES[pick].to_string()
    }

    fn optional(&mut self) -> Option<String> {
        (self.below(2) == 1).then(|| self.string())
    }

    fn node(&mut self, depth: usize) -> dom_core::Node {
        match self.below(if depth < 6 { 8 } else { 4 }) {
            0 => dom_core::Node::text(self.string()),
            1 => dom_core::Node::comment(self.string()),
            2 => dom_core::Node::processing_instruction(self.string(), self.string()),
            3 => dom_core::Node::DocumentType(dom_core::DocumentType {
                name: self.optional(),
                public_identifier: self.optional(),
                system_identifier: self.optional(),
                force_quirks: self.below(2) == 1,
            }),
            _ => {
                let attributes = (0..self.below(3))
                    .map(|_| dom_core::Attribute {
                        name: self.string(),
                        value: self.string(),
                    })
                    .collect();
                let name = self.string();
                let mut node = match self.optional() {
                    Some(ns) => dom_core::Node::namespaced_element(ns, name, attributes),
                    None => dom_core::Node::element(name, attributes),
                };
                for _ in 0..self.below(4) {
                    let child = self.node(depth + 1);
                    node.children_mut().unwrap().push(child);
                }
                node
            }
        }
    }
}

/// Every way of printing `value` this file compares.
fn printings(value: &dyn fmt::Debug) -> [String; 5] {
    [
        format!("{value:?}"),
        format!("{value:#?}"),
        format!("{value:9?}"),
        format!("{value:->#12.2?}"),
        format!("{value:#x?}"),
    ]
}

fn assert_same(node: &dom_core::Node) {
    assert_eq!(printings(node), printings(&mirror::node(node, 0)));
    // The bare element, without `Node`'s wrapper.
    if let dom_core::Node::Element(element) = node {
        assert_eq!(printings(element), printings(&mirror::element(element, 0)));
    }
    // And inside a `Document`, where derived code indents it further.
    let document = dom_core::Document {
        children: vec![node.clone(), node.clone()],
    };
    let mirrored = mirror::Document {
        children: vec![mirror::node(node, 0), mirror::node(node, 0)],
    };
    assert_eq!(printings(&document), printings(&mirrored));
}

/// `depth` nested elements; the innermost holds `leaves`. Every level also
/// has a sibling after the child it descends into, so closing is exercised.
fn chain(depth: usize, leaves: Vec<dom_core::Node>) -> dom_core::Node {
    let mut node = dom_core::Node::element("i", vec![]);
    *node.children_mut().unwrap() = leaves;
    for _ in 1..depth {
        let mut parent = dom_core::Node::element("div", vec![]);
        let children = parent.children_mut().unwrap();
        children.push(node);
        children.push(dom_core::Node::text("after"));
        node = parent;
    }
    node
}

#[test]
fn debug_matches_derived_mirror() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut elements = 0;
    for _ in 0..600 {
        let node = random.node(0);
        elements += usize::from(node.children().is_some_and(|c| !c.is_empty()));
        assert_same(&node);
    }
    assert!(
        elements > 100,
        "the generator built too few trees: {elements}"
    );

    // Edges: one of each node kind, empty lists, and both sides of the limit.
    let leaf = || dom_core::Node::text("bottom");
    assert_same(&dom_core::Node::element("br", vec![]));
    for depth in [
        1,
        2,
        MAX_DEBUG_DEPTH - 1,
        MAX_DEBUG_DEPTH,
        MAX_DEBUG_DEPTH + 3,
    ] {
        for leaves in [vec![], vec![leaf(), leaf()]] {
            // Only the two plain formats here: the standard library's pretty
            // printer costs cubic time in the depth, in the mirror.
            let node = chain(depth, leaves);
            let mirrored = mirror::node(&node, 0);
            assert_eq!(format!("{node:?}"), format!("{mirrored:?}"));
            assert_eq!(format!("{node:#?}"), format!("{mirrored:#?}"));
        }
    }
}

#[test]
fn the_mirror_oracle_can_fail() {
    // Negative control: a mirror that differs by one field name is noticed.
    #[allow(dead_code)]
    #[derive(Debug)]
    struct Text {
        datum: String,
    }
    let real = dom_core::Text { data: "x".into() };
    let wrong = Text { datum: "x".into() };
    for (a, b) in printings(&real).iter().zip(printings(&wrong)) {
        assert_ne!(a, &b);
    }
}
