//! # The public API, claim by claim
//!
//! BR04 §4.1 asks every audit to list what a component claims and check each
//! claim with a test that a deliberate mutation of the code makes fail. These
//! are `dom-core`'s claims, from its README, crate documentation and doc
//! comments, with the test that checks each:
//!
//! | claim | where | test |
//! |---|---|---|
//! | holds doctype, element, text, comment and processing-instruction nodes | README, crate docs | `every_node_kind_round_trips_through_its_constructor` |
//! | preserves names, attributes and data as given | crate docs ("preserves") | `strings_are_stored_verbatim`, `attribute_order_is_preserved` |
//! | `Node::element` is HTML namespace (`None`), `namespaced_element` is not | constructors | `constructors_set_the_namespace` |
//! | only an element has children | `children` doc table | `only_elements_have_children` |
//! | `attribute` returns the first exact, case-sensitive match | `Element::attribute` doc | `attribute_lookup_*` |
//! | `Document::new` is empty, `push_child` appends in order | `Document` docs | `document_starts_empty_and_appends_in_order` |
//! | clone is deep and independent | `Clone` impl doc | `clone_is_deep_and_independent` |
//! | equality compares everything, including child order | `PartialEq` impl doc | `equality_*` |
//! | `{:?}` matches the derived format for shallow trees | `MAX_DEBUG_DEPTH` doc | `debug_matches_the_derived_format` |
//! | `{:?}` escapes every stored string | `Debug` impl doc | `debug_escapes_control_and_bidi_characters` |
//!
//! The claims about depth (no recursion, bounded stack) are checked in
//! `deep_tree_test.rs`.

use dom_core::{
    Attribute, Comment, Document, DocumentType, Element, Node, ProcessingInstruction, Text,
};

fn attr(name: &str, value: &str) -> Attribute {
    Attribute {
        name: name.to_string(),
        value: value.to_string(),
    }
}

fn element_of(node: &Node) -> &Element {
    match node {
        Node::Element(element) => element,
        other => panic!("expected an element, got {other:?}"),
    }
}

#[test]
fn every_node_kind_round_trips_through_its_constructor() {
    assert_eq!(
        Node::text("hi"),
        Node::Text(Text {
            data: "hi".to_string()
        })
    );
    assert_eq!(
        Node::comment("note"),
        Node::Comment(Comment {
            data: "note".to_string()
        })
    );
    assert_eq!(
        Node::processing_instruction("xml-stylesheet", "href=a.css"),
        Node::ProcessingInstruction(ProcessingInstruction {
            target: "xml-stylesheet".to_string(),
            data: "href=a.css".to_string(),
        })
    );
    let doctype = DocumentType {
        name: Some("html".to_string()),
        public_identifier: None,
        system_identifier: Some("about:legacy-compat".to_string()),
        force_quirks: false,
    };
    let node = Node::DocumentType(doctype.clone());
    assert_eq!(node, Node::DocumentType(doctype));
    // Negative control: the oracle above must be able to fail.
    assert_ne!(Node::text("hi"), Node::comment("hi"));
    assert_ne!(Node::text("hi"), Node::text("ho"));
}

#[test]
fn constructors_set_the_namespace() {
    let html = Node::element("svg", vec![]);
    let svg = Node::namespaced_element("http://www.w3.org/2000/svg", "svg", vec![]);
    assert_eq!(element_of(&html).namespace, None);
    assert_eq!(
        element_of(&svg).namespace.as_deref(),
        Some("http://www.w3.org/2000/svg")
    );
    assert_eq!(element_of(&svg).name, "svg");
    assert!(element_of(&svg).children.is_empty());
    // Same name, different namespace: not the same element.
    assert_ne!(html, svg);
}

#[test]
fn strings_are_stored_verbatim() {
    // dom-core neither validates nor escapes. It is a container: validation
    // is the tokenizer's job and escaping the serializer's (BR04 §7). Hostile
    // strings (CWE-79/116 payloads, NUL, bidi controls, non-characters) must
    // come back byte for byte, so a later layer sees exactly what arrived.
    let hostile = [
        "<script>alert(1)</script>",
        "\" onerror=\"alert(1)",
        "{{{title}}}",
        "\u{0}",
        "\u{202E}gnp.exe",
        "\u{FFFD}\u{FFFF}\u{10FFFF}",
        "",
    ];
    for value in hostile {
        let node = Node::element(value, vec![attr(value, value)]);
        let element = element_of(&node);
        assert_eq!(element.name, value);
        assert_eq!(element.attribute(value), Some(value));
        assert_eq!(Node::text(value), Node::Text(Text { data: value.into() }));
        assert_eq!(
            Node::comment(value),
            Node::Comment(Comment { data: value.into() })
        );
    }
}

#[test]
fn attribute_order_is_preserved() {
    let node = Node::element("a", vec![attr("z", "1"), attr("a", "2"), attr("m", "3")]);
    let names: Vec<&str> = element_of(&node)
        .attributes
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, ["z", "a", "m"]);
}

#[test]
fn only_elements_have_children() {
    let mut nodes = vec![
        Node::text("t"),
        Node::comment("c"),
        Node::processing_instruction("p", "d"),
        Node::DocumentType(DocumentType {
            name: None,
            public_identifier: None,
            system_identifier: None,
            force_quirks: true,
        }),
    ];
    for node in &mut nodes {
        assert!(node.children().is_none(), "{node:?} has no children");
        assert!(node.children_mut().is_none(), "{node:?} has no children");
    }

    let mut element = Node::element("ul", vec![]);
    assert_eq!(element.children().map(<[Node]>::len), Some(0));
    element
        .children_mut()
        .expect("an element has children")
        .push(Node::element("li", vec![]));
    assert_eq!(element.children().map(<[Node]>::len), Some(1));
    assert_eq!(
        element_of(&element).children[0],
        Node::element("li", vec![])
    );
}

#[test]
fn attribute_lookup_finds_the_first_exact_match() {
    let node = Node::element(
        "input",
        vec![
            attr("type", "text"),
            attr("TYPE", "upper"),
            attr("type", "second"),
        ],
    );
    let element = element_of(&node);
    assert_eq!(element.attribute("type"), Some("text"), "first match wins");
    assert_eq!(element.attribute("TYPE"), Some("upper"), "case-sensitive");
    assert_eq!(element.attribute("Type"), None);
    assert_eq!(element.attribute("typ"), None, "no prefix match");
    assert_eq!(element.attribute(""), None);
}

#[test]
fn attribute_lookup_on_an_element_without_attributes() {
    assert_eq!(
        element_of(&Node::element("br", vec![])).attribute("x"),
        None
    );
}

#[test]
fn document_starts_empty_and_appends_in_order() {
    let mut document = Document::new();
    assert!(document.children.is_empty());
    assert_eq!(document, Document::default());
    document.push_child(Node::comment("1"));
    document.push_child(Node::comment("2"));
    assert_eq!(document.children, [Node::comment("1"), Node::comment("2")]);
    assert_ne!(document, Document::default());
}

/// One named change to a tree, used as a negative control for `==`.
type Mutation = (&'static str, Box<dyn Fn(&mut Node)>);

fn sample_tree() -> Node {
    let mut root = Node::element("div", vec![attr("id", "root")]);
    let mut list = Node::element("ul", vec![]);
    for index in 0..3 {
        let mut item = Node::element("li", vec![attr("data-i", &index.to_string())]);
        item.children_mut()
            .unwrap()
            .push(Node::text(format!("item {index}")));
        list.children_mut().unwrap().push(item);
    }
    let children = root.children_mut().unwrap();
    children.push(Node::comment("before"));
    children.push(list);
    children.push(Node::processing_instruction("pi", "x"));
    root
}

#[test]
fn clone_is_deep_and_independent() {
    let original = sample_tree();
    let mut copy = original.clone();
    assert_eq!(copy, original);

    // Change something three levels down in the copy only.
    let list = copy.children_mut().unwrap()[1].children_mut().unwrap();
    list[2].children_mut().unwrap()[0] = Node::text("changed");
    assert_ne!(copy, original, "the copy changed");
    let original_text = &element_of(&element_of(&original).children[1]).children[2];
    assert_eq!(
        element_of(original_text).children[0],
        Node::text("item 2"),
        "the original did not"
    );

    // Element::clone directly, not only through Node.
    let element = element_of(&original);
    assert_eq!(&element.clone(), element);
}

#[test]
fn clone_of_a_childless_element_keeps_its_fields() {
    let node = Node::namespaced_element("ns", "x", vec![attr("a", "b")]);
    let copy = element_of(&node).clone();
    assert_eq!(copy.namespace.as_deref(), Some("ns"));
    assert_eq!(copy.name, "x");
    assert_eq!(copy.attributes, [attr("a", "b")]);
    assert!(copy.children.is_empty());
}

#[test]
fn equality_compares_every_field() {
    let base = sample_tree();
    assert_eq!(base, sample_tree());

    // Each mutation below changes exactly one thing; each must break
    // equality. Together they are the negative controls for `==`.
    let mutations: Vec<Mutation> = vec![
        (
            "root name",
            Box::new(|n: &mut Node| {
                if let Node::Element(e) = n {
                    e.name = "span".into()
                }
            }),
        ),
        (
            "root namespace",
            Box::new(|n: &mut Node| {
                if let Node::Element(e) = n {
                    e.namespace = Some("ns".into())
                }
            }),
        ),
        (
            "root attribute value",
            Box::new(|n: &mut Node| {
                if let Node::Element(e) = n {
                    e.attributes[0].value = "other".into()
                }
            }),
        ),
        (
            "extra attribute",
            Box::new(|n: &mut Node| {
                if let Node::Element(e) = n {
                    e.attributes.push(attr("x", "y"))
                }
            }),
        ),
        (
            "extra child at the end",
            Box::new(|n: &mut Node| n.children_mut().unwrap().push(Node::text(""))),
        ),
        (
            "child removed",
            Box::new(|n: &mut Node| {
                n.children_mut().unwrap().pop();
            }),
        ),
        (
            "children reordered",
            Box::new(|n: &mut Node| n.children_mut().unwrap().swap(0, 2)),
        ),
        (
            "leaf kind changed",
            Box::new(|n: &mut Node| n.children_mut().unwrap()[0] = Node::text("before")),
        ),
        (
            "deep text changed",
            Box::new(|n: &mut Node| {
                let list = n.children_mut().unwrap()[1].children_mut().unwrap();
                list[1].children_mut().unwrap()[0] = Node::text("item X");
            }),
        ),
        (
            "deep attribute changed",
            Box::new(|n: &mut Node| {
                let list = n.children_mut().unwrap()[1].children_mut().unwrap();
                if let Node::Element(e) = &mut list[0] {
                    e.attributes[0].value = "9".into()
                }
            }),
        ),
        (
            "element replaced by a leaf",
            Box::new(|n: &mut Node| n.children_mut().unwrap()[1] = Node::comment("ul")),
        ),
    ];
    for (what, mutate) in mutations {
        let mut changed = sample_tree();
        mutate(&mut changed);
        assert_ne!(changed, base, "{what}: must not compare equal");
        assert_ne!(base, changed, "{what}: equality must be symmetric");
    }
}

#[test]
fn debug_matches_the_derived_format() {
    // What `#[derive(Debug)]` printed for this tree before Element's Debug was
    // written by hand. The two formats must agree for shallow trees, so that
    // test failure messages read the same as before.
    let mut node = Node::element("p", vec![attr("class", "x")]);
    node.children_mut().unwrap().push(Node::text("hi"));
    assert_eq!(
        format!("{node:?}"),
        "Element(Element { namespace: None, name: \"p\", attributes: \
         [Attribute { name: \"class\", value: \"x\" }], children: \
         [Text(Text { data: \"hi\" })] })"
    );
    let pretty = format!("{node:#?}");
    assert!(pretty.contains("children: [\n"), "{pretty}");
    assert!(pretty.contains("Text {\n"), "{pretty}");
}

#[test]
fn debug_escapes_control_and_bidi_characters() {
    // `{:?}` of a hostile tree ends up in logs and terminals (CWE-117). Each
    // stored string must come out escaped: no raw line break to forge a log
    // line, no raw ESC to drive a terminal, no raw bidi override to reorder
    // what a reader sees.
    const DANGEROUS: [char; 6] = ['\n', '\r', '\u{1B}', '\u{202E}', '\u{2028}', '\u{0}'];
    let hostile: String = DANGEROUS.iter().collect();
    // Negative control: the input really holds what the output must not.
    assert!(DANGEROUS.iter().all(|c| hostile.contains(*c)));

    let h = hostile.as_str();
    let mut element = Node::namespaced_element(h, h, vec![attr(h, h)]);
    element.children_mut().unwrap().extend([
        Node::text(h),
        Node::comment(h),
        Node::processing_instruction(h, h),
        Node::DocumentType(DocumentType {
            name: Some(h.into()),
            public_identifier: Some(h.into()),
            system_identifier: Some(h.into()),
            force_quirks: false,
        }),
    ]);
    let compact = format!("{element:?}");
    for c in DANGEROUS {
        assert!(!compact.contains(c), "raw {c:?} in {compact:?}");
    }
    // Pretty printing adds its own line breaks, so compare those apart.
    let pretty = format!("{element:#?}");
    for c in DANGEROUS.into_iter().filter(|c| *c != '\n') {
        assert!(!pretty.contains(c), "raw {c:?} in {pretty:?}");
    }
    // A raw newline inside a string would leave a line that is only part of a
    // value; escaped, all eleven strings stay on their own lines.
    let escaped = format!("{h:?}");
    assert_eq!(compact.matches(&escaped).count(), 11);
    assert_eq!(pretty.matches(&escaped).count(), 11);
}
