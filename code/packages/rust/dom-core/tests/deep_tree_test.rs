//! # Hostile shapes: depth, width and size (BR04 §4.2, issue #22451)
//!
//! Every case names the CWE class it is evidence for. Each runs on a thread
//! with a deliberately small stack, [`SMALL_STACK`], so the result does not
//! depend on the default test-thread stack (2 MiB, or `RUST_MIN_STACK`).
//!
//! A stack overflow aborts the whole test binary rather than failing one
//! test, so these cases cannot "fail politely". Before the fix, running this
//! file ended with `thread '…' has overflowed its stack` and SIGABRT; that
//! is the failing-first evidence recorded in the commit that added it.
//!
//! | case | CWE | what it proves |
//! |---|---|---|
//! | `deep_chain_drops_on_a_small_stack` | 674 | `Drop` does not recurse per level |
//! | `deep_document_drops_on_a_small_stack` | 674 | nor through `Document`'s `Vec<Node>` |
//! | `deep_chain_clones_and_compares_on_a_small_stack` | 674 | `Clone` and `==` do not recurse |
//! | `deep_difference_at_the_bottom_is_found` | 674, negative control | iterative `==` still looks all the way down |
//! | `deep_debug_is_bounded_and_says_what_it_elided` | 674, 400 | `{:?}` stops at `MAX_DEBUG_DEPTH` |
//! | `wide_and_deep_mixtures` | 674, 770 | mixed shapes, every node visited exactly once |
//! | `large_strings_and_many_attributes` | 400, 770 | big payloads are carried, not copied quadratically |
//! | `debug_at_the_limit_needs_little_stack` | 674 | `{:?}` keeps its place on the heap, not the call stack |
//! | `debug_empty_element_at_the_limit_has_no_marker` | 674 | the marker appears only when something was elided |
//!
//! Scaling with size is checked in `scaling_test.rs`.

use dom_core::{Attribute, Document, Element, Node, MAX_DEBUG_DEPTH};

/// 256 KiB. A recursive drop of the chains below needs tens of megabytes.
const SMALL_STACK: usize = 256 * 1024;

/// Deep enough that one native frame per level overflows even an 8 MiB main
/// thread (measured: a 200,000-level chain aborts `drop` and `clone` there).
const DEEP: usize = 200_000;

fn on_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(work)
        .expect("spawn a small-stack thread")
        .join()
        .expect("the work finished without panicking")
}

/// `<div><div>…<div>{leaf}</div>…</div></div>`, `depth` elements deep,
/// built iteratively from the inside out.
fn chain(depth: usize, leaf: Node) -> Node {
    let mut node = Node::element("div", vec![]);
    node.children_mut().unwrap().push(leaf);
    for _ in 1..depth {
        let mut parent = Node::element("div", vec![]);
        parent.children_mut().unwrap().push(node);
        node = parent;
    }
    node
}

/// Count every node and the maximum element depth, iteratively.
fn measure(root: &Node) -> (usize, usize) {
    let mut count = 0;
    let mut max_depth = 0;
    let mut pending = vec![(root, 1usize)];
    while let Some((node, depth)) = pending.pop() {
        count += 1;
        if let Node::Element(element) = node {
            max_depth = max_depth.max(depth);
            pending.extend(element.children.iter().map(|child| (child, depth + 1)));
        }
    }
    (count, max_depth)
}

#[test]
fn deep_chain_drops_on_a_small_stack() {
    on_small_stack(|| {
        let tree = chain(DEEP, Node::text("bottom"));
        assert_eq!(measure(&tree), (DEEP + 1, DEEP));
        drop(tree);
    });
}

#[test]
fn deep_document_drops_on_a_small_stack() {
    on_small_stack(|| {
        let mut document = Document::new();
        document.push_child(chain(DEEP, Node::comment("bottom")));
        document.push_child(chain(DEEP / 2, Node::text("second")));
        drop(document);
    });
}

#[test]
fn deep_chain_clones_and_compares_on_a_small_stack() {
    on_small_stack(|| {
        let tree = chain(DEEP, Node::text("bottom"));
        let copy = tree.clone();
        assert_eq!(measure(&copy), (DEEP + 1, DEEP));
        assert!(copy == tree);
        let document = Document {
            children: vec![tree],
        };
        assert!(document.clone() == document);
    });
}

#[test]
fn deep_difference_at_the_bottom_is_found() {
    // The negative control for iterative `==`: an implementation that gave up
    // early (or compared only the top N levels) would call these equal.
    on_small_stack(|| {
        let left = chain(DEEP, Node::text("bottom"));
        let right = chain(DEEP, Node::text("BOTTOM"));
        assert!(left != right);

        let mut attributed = chain(DEEP, Node::text("bottom"));
        // Walk to the deepest element and give it an attribute.
        let mut cursor = &mut attributed;
        loop {
            let Node::Element(element) = cursor else {
                unreachable!()
            };
            if matches!(element.children.first(), Some(Node::Element(_))) {
                cursor = &mut element.children[0];
            } else {
                element.attributes.push(Attribute {
                    name: "x".into(),
                    value: "y".into(),
                });
                break;
            }
        }
        assert!(attributed != left);
        assert!(left != attributed);

        // One level shorter: different shape, not equal.
        let shorter = chain(DEEP - 1, Node::text("bottom"));
        assert!(shorter != left);
    });
}

#[test]
fn deep_debug_is_bounded_and_says_what_it_elided() {
    on_small_stack(|| {
        let tree = chain(DEEP, Node::text("bottom"));
        let printed = format!("{tree:?}");
        let marker = format!("[… 1 children elided at depth {MAX_DEBUG_DEPTH}]");
        assert!(printed.contains(&marker), "elision marker present");
        assert_eq!(printed.matches("Element { ").count(), MAX_DEBUG_DEPTH);
        assert!(
            !printed.contains("bottom"),
            "nothing below the limit is printed"
        );

        let pretty = format!("{tree:#?}");
        assert!(pretty.contains(&marker));

        // Negative control: a tree one level shallower than the limit prints
        // in full, with no marker.
        let shallow = chain(MAX_DEBUG_DEPTH - 1, Node::text("bottom"));
        let printed = format!("{shallow:?}");
        assert!(!printed.contains("elided"), "{printed}");
        assert!(printed.contains("bottom"));
        // And one exactly at the limit elides only the leaf below it.
        let at_limit = chain(MAX_DEBUG_DEPTH, Node::text("bottom"));
        assert!(format!("{at_limit:?}").contains(&marker));
    });
}

#[test]
fn debug_empty_element_at_the_limit_has_no_marker() {
    // The elision marker says children were left out. An element at the limit
    // with no children left none out, so it prints `[]`.
    on_small_stack(|| {
        let mut node = Node::element("div", vec![]);
        for _ in 1..MAX_DEBUG_DEPTH {
            let mut parent = Node::element("div", vec![]);
            parent.children_mut().unwrap().push(node);
            node = parent;
        }
        assert_eq!(measure(&node), (MAX_DEBUG_DEPTH, MAX_DEBUG_DEPTH));
        let printed = format!("{node:?}");
        assert!(!printed.contains("elided"), "{printed}");
        assert!(printed.contains("children: [] }"), "{printed}");
        // Negative control: give that same innermost position a child.
        let at_limit = chain(MAX_DEBUG_DEPTH, Node::text("bottom"));
        assert!(format!("{at_limit:?}").contains("elided"));
    });
}

#[test]
fn debug_at_the_limit_needs_little_stack() {
    // Printing 128 levels must not cost 128 rounds of stack frames. 64 KiB is
    // enough for the standard library's string formatting and not for a
    // formatter that recurses through several frames per level.
    let tree = chain(MAX_DEBUG_DEPTH, Node::text("bottom"));
    std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || {
            assert!(format!("{tree:?}").contains("elided"));
            assert!(format!("{tree:#?}").contains("elided"));
        })
        .expect("spawn a small-stack thread")
        .join()
        .expect("the work finished without panicking");
}

#[test]
fn wide_and_deep_mixtures() {
    on_small_stack(|| {
        // A comb: a deep spine where every level also has two leaf siblings
        // and a small subtree, so Drop's pending stack holds a mix of kinds.
        let depth = 50_000;
        let mut node = Node::text("bottom");
        for level in 0..depth {
            let mut parent = Node::element("section", vec![]);
            let mut side = Node::element("aside", vec![]);
            side.children_mut()
                .unwrap()
                .push(Node::text(format!("{level}")));
            let children = parent.children_mut().unwrap();
            children.push(Node::comment("c"));
            children.push(node);
            children.push(side);
            children.push(Node::processing_instruction("pi", ""));
            node = parent;
        }
        // Per level: the element, a comment, the aside, its text, the PI.
        assert_eq!(measure(&node), (5 * depth + 1, depth + 1));
        let copy = node.clone();
        assert_eq!(measure(&copy), measure(&node));
        assert!(copy == node);

        // A flat element with 200,000 children.
        let mut wide = Node::element("ul", vec![]);
        wide.children_mut()
            .unwrap()
            .extend((0..200_000).map(|_| Node::element("li", vec![])));
        let wide_copy = wide.clone();
        assert_eq!(measure(&wide_copy).0, 200_001);
        assert!(wide_copy == wide);
        drop((node, copy, wide, wide_copy));
    });
}

#[test]
fn large_strings_and_many_attributes() {
    on_small_stack(|| {
        let big = "x".repeat(8 * 1024 * 1024);
        let attributes: Vec<Attribute> = (0..100_000)
            .map(|i| Attribute {
                name: format!("data-{i}"),
                value: String::new(),
            })
            .collect();
        let mut node = Node::element("div", attributes);
        node.children_mut().unwrap().push(Node::text(big.clone()));
        let copy = node.clone();
        assert!(copy == node);
        let Node::Element(element) = &copy else {
            unreachable!()
        };
        assert_eq!(element.attributes.len(), 100_000);
        assert_eq!(element.attribute("data-99999"), Some(""));
        assert_eq!(element.children[0], Node::text(big));
    });
}

/// `Element` is usable as a value on its own, not only inside a `Node`.
#[test]
fn deep_bare_element_drops_and_clones() {
    on_small_stack(|| {
        let Node::Element(element) = chain(DEEP, Node::text("bottom")) else {
            unreachable!()
        };
        let copy: Element = element.clone();
        assert!(copy == element);
        drop(element);
        drop(copy);
    });
}
