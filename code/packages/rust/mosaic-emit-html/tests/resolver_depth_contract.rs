//! # The resolver's depth budget is safe for this emitter (#22272)
//!
//! `mosaic-package-resolver` refuses composed layouts deeper than
//! `ResolveBudget::DEFAULT.max_depth`. Its limit is a promise to every
//! consumer of the resolved tree: a tree that passes the budget must not
//! overflow the stack downstream. This emitter recurses once per level, at
//! about 8–10 KB per level in an unoptimised build, so it is the hungriest
//! consumer measured.
//!
//! The test emits a tree of exactly the default depth, in project mode
//! (the most work per node), on a thread with a 1 MB stack. That is the
//! Windows main-thread default. A stack overflow aborts the test binary.
//! So if the budget is raised past what this emitter can take, or the
//! emitter's frames grow, this test fails.
//!
//! It does not make the emitter safe for deeper trees from callers that
//! skip the resolver; see #22326.

use mosaic_emit_html::pipeline::{from_pipeline_with_options, EmitOptions};
use mosaic_package_resolver::ResolveBudget;
use moslayout_compiler::{LayoutDef, LayoutNode, LayoutProp, LayoutPropValue};
use mosmodel_compiler::MosmodelComponent;
use mosstyle_compiler::StyleDef;

/// Marks the innermost leaf, so a test can tell the whole chain was emitted.
const LEAF: &str = "deepest-leaf-marker";

/// Every tag the emitter knows, as `hostile_literals.rs` lists them.
const TAGS: &[&str] = &[
    "Box",
    "Row",
    "Column",
    "Col",
    "Stack",
    "Text",
    "Image",
    "Icon",
    "Spacer",
    "Divider",
    "Input",
    "Path",
    "HostButton",
    "HostCheckbox",
    "HostDialog",
    "HostDraggable",
    "HostDropTarget",
    "HostInput",
    "HostLink",
    "HostNavigationSplit",
    "HostNumberInput",
    "HostRadio",
    "HostScroll",
    "HostSlider",
    "HostSurface",
    "HostTable",
    "HostTableBody",
    "HostTableColGroup",
    "HostTableFoot",
    "HostTableHead",
    "HostTooltip",
    "For",
    "If",
];

/// The tags that emit their children, found by [`renders_children`] and
/// pinned, so a tag that starts or stops nesting fails the test and is
/// looked at. `Text`, `Icon` and `Spacer` are here because the emitter does
/// emit children given to them, nested in their own element. Each is driven to the full depth below: `HostTable` was the
/// one that needed it, overflowing 1 MB between 85 and 90 levels where
/// `Column` took more than 96 (#22272 review).
const CONTAINERS: &[&str] = &[
    "Box",
    "Row",
    "Column",
    "Stack",
    "Text",
    "Icon",
    "Spacer",
    "HostButton",
    "HostDialog",
    "HostDraggable",
    "HostDropTarget",
    "HostLink",
    "HostNavigationSplit",
    "HostScroll",
    "HostTable",
    "HostTableBody",
    "HostTableColGroup",
    "HostTableFoot",
    "HostTableHead",
    "HostTooltip",
    "For",
    "If",
];

/// A `tag` node. Only the leaf carries [`LEAF`]; a `Text` higher up the
/// chain says `level`, so a `Text` that prints its own content and drops
/// its children is not mistaken for one that nests.
fn node(tag: &str, children: Vec<LayoutNode>) -> LayoutNode {
    let mut props = Vec::new();
    if tag == "Text" {
        let content = if children.is_empty() { LEAF } else { "level" };
        props.push(LayoutProp {
            name: "content".to_string(),
            value: LayoutPropValue::String(content.to_string()),
        });
    }
    LayoutNode {
        tag: tag.to_string(),
        part_name: None,
        props,
        children,
    }
}

/// A chain `depth` levels deep: `tags` repeating from the root down, then
/// the `Text` leaf. `HostNavigationSplit` needs a pane and a detail, so it
/// gets a `Text` beside the chain.
fn chain_of(tags: &[&str], depth: usize) -> LayoutNode {
    let mut root = node("Text", Vec::new());
    for level in (0..depth - 1).rev() {
        let tag = tags[level % tags.len()];
        let mut children = vec![root];
        if tag == "HostNavigationSplit" {
            children.push(node("Text", vec![node("Spacer", Vec::new())]));
        }
        root = node(tag, children);
    }
    root
}

/// Emit `root` in project mode (the most work per node) on a 1 MB stack,
/// the Windows main-thread default. Returns the output, or `None` when the
/// emitter refuses the tree. A stack overflow aborts the test binary.
fn emit_on_one_megabyte(root: LayoutNode) -> Option<String> {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let layout = LayoutDef {
                component_name: "Deep".to_string(),
                root,
            };
            let interface = MosmodelComponent {
                component: "Deep".to_string(),
                slots: Vec::new(),
                emits: Vec::new(),
            };
            let style = StyleDef {
                component_name: "Deep".to_string(),
                parts: Vec::new(),
            };
            let options = EmitOptions {
                emit_project: true,
                slot_values: Default::default(),
            };
            from_pipeline_with_options(&interface, &layout, &style, &options)
                .ok()
                .map(|result| result.output)
        })
        .unwrap()
        .join()
        .expect("emitting must not panic")
}

/// Whether `tag` emits its children: a short chain of it reaches the leaf.
fn renders_children(tag: &str) -> bool {
    emit_on_one_megabyte(chain_of(&[tag], 3)).is_some_and(|out| out.contains(LEAF))
}

#[test]
fn the_tags_that_nest_are_the_pinned_ones() {
    let found: Vec<&str> = TAGS
        .iter()
        .copied()
        .filter(|t| renders_children(t))
        .collect();
    assert_eq!(
        found, CONTAINERS,
        "the tags that emit their children changed"
    );
}

#[test]
fn every_nesting_tag_emits_at_the_resolvers_default_depth_on_a_one_megabyte_stack() {
    let depth = ResolveBudget::DEFAULT.max_depth;
    assert!(CONTAINERS.len() >= 10, "too few nesting tags to mean much");
    for tag in CONTAINERS {
        let out = emit_on_one_megabyte(chain_of(&[tag], depth))
            .unwrap_or_else(|| panic!("{tag}: a chain {depth} deep was refused"));
        assert!(out.contains(LEAF), "{tag}: the leaf was not emitted");
    }
    // Every nesting tag in turn, down the same chain.
    let out = emit_on_one_megabyte(chain_of(CONTAINERS, depth)).expect("the mixed chain emits");
    assert!(out.contains(LEAF));
}

#[test]
fn a_tree_at_the_resolvers_default_depth_emits_on_a_one_megabyte_stack() {
    let depth = ResolveBudget::DEFAULT.max_depth;
    let out = emit_on_one_megabyte(chain_of(&["Column"], depth)).expect("emits");
    // The whole tree was emitted: one wrapper plus one `<div>` per Column.
    assert_eq!(out.matches("<div").count(), depth);
}
