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
use moslayout_compiler::{LayoutDef, LayoutNode};
use mosmodel_compiler::MosmodelComponent;
use mosstyle_compiler::StyleDef;

fn chain_of_depth(depth: usize) -> LayoutNode {
    let mut root = LayoutNode {
        tag: "Text".to_string(),
        part_name: None,
        props: Vec::new(),
        children: Vec::new(),
    };
    for _ in 1..depth {
        root = LayoutNode {
            tag: "Column".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![root],
        };
    }
    root
}

#[test]
fn a_tree_at_the_resolvers_default_depth_emits_on_a_one_megabyte_stack() {
    let depth = ResolveBudget::DEFAULT.max_depth;
    let emitted = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let layout = LayoutDef {
                component_name: "Deep".to_string(),
                root: chain_of_depth(depth),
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
                .map(|result| result.output.matches("<div").count())
        })
        .unwrap()
        .join()
        .expect("emitting must not panic");
    // The whole tree was emitted: one wrapper plus one `<div>` per Column.
    assert_eq!(emitted.unwrap(), depth);
}
