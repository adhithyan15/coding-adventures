//! Fault injection into the one injected collaborator, `is_visited`
//! (BR10 4.4, G1-G8). The callback answers a yes/no question, so its faults
//! are a panic (unwinding builds), a lie, and calling back into layout.
//!
//! Each call is recorded; the call index is the fault site. The two places
//! that ask are the default link colour and a `:visited` selector, and the
//! two scenarios below reach the first alone and then both.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used, clippy::cast_precision_loss)]

mod common;

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_html_parser::{parse_browser_render_tree, BrowserRenderTree};
use common::rng::Rng;
use html_to_layout::{
    html_render_tree_to_layout_with_style_context, mosaic_html_theme, HtmlStyleContext,
};
use layout_ir::LayoutNode;

const PAGE: &str = "<base href='https://e.test/'><p><a href=a>one</a> <a href=b>two</a></p>\
                    <ul><li><a href=c>three</a></li></ul><a>no target</a>";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Panic,
    AlwaysYes,
    AlwaysNo,
    Reenter,
}

const FAULTS: [Fault; 4] = [Fault::Panic, Fault::AlwaysYes, Fault::AlwaysNo, Fault::Reenter];

#[derive(Clone, Copy)]
enum Plan {
    Clean,
    FailAt { call: usize, fault: Fault },
    Seeded { seed: u64 },
}

struct Run {
    layout: Option<LayoutNode>,
    calls: Vec<String>,
    panicked_at: Option<usize>,
}

/// The fake history store: it says yes to `.../a`, and misbehaves by plan.
fn run(page: &BrowserRenderTree, context: &HtmlStyleContext, plan: Plan) -> Run {
    let calls = RefCell::new(Vec::new());
    let panicked_at = Cell::new(None);
    let random = RefCell::new(Rng::new(match plan {
        Plan::Seeded { seed } => seed,
        _ => 0,
    }));
    let is_visited = |url: &str| {
        let call = calls.borrow().len();
        calls.borrow_mut().push(url.to_string());
        let fault = match plan {
            Plan::Clean => None,
            Plan::FailAt { call: at, fault } => (at == call).then_some(fault),
            Plan::Seeded { .. } => {
                let mut random = random.borrow_mut();
                (random.below(8) == 0).then(|| FAULTS[random.below(FAULTS.len())])
            }
        };
        match fault {
            None => url.ends_with("/a"),
            Some(Fault::Panic) => {
                panicked_at.set(Some(call));
                panic!("history store unavailable")
            }
            Some(Fault::AlwaysYes) => true,
            Some(Fault::AlwaysNo) => false,
            Some(Fault::Reenter) => {
                let inner = html_render_tree_to_layout_with_style_context(
                    page,
                    context,
                    &|_: &str| false,
                );
                assert!(!inner.children.is_empty());
                url.ends_with("/a")
            }
        }
    };
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        html_render_tree_to_layout_with_style_context(page, context, &is_visited)
    }));
    let layout = match outcome {
        Ok(layout) => Some(layout),
        Err(payload) => {
            // The fault arrives unchanged, carrying nothing from the page.
            assert_eq!(
                payload.downcast_ref::<&str>(),
                Some(&"history store unavailable")
            );
            None
        }
    };
    Run {
        layout,
        calls: calls.into_inner(),
        panicked_at: panicked_at.get(),
    }
}

fn scenarios() -> [(BrowserRenderTree, HtmlStyleContext); 2] {
    let page = parse_browser_render_tree(PAGE).unwrap();
    let plain = HtmlStyleContext::new(mosaic_html_theme());
    let styled = HtmlStyleContext::with_author_stylesheets(
        mosaic_html_theme(),
        ["a:visited{color:red;} li a:visited{background-color:red;}"],
    )
    .unwrap();
    [(page.clone(), plain), (page, styled)]
}

/// Text of every node, which no answer about history may change.
fn texts(node: &LayoutNode, out: &mut Vec<String>) {
    if let Some(layout_ir::Content::Text(text)) = &node.content {
        out.push(text.value.clone());
    }
    for child in &node.children {
        texts(child, out);
    }
}

fn checked(page: &BrowserRenderTree, context: &HtmlStyleContext, plan: Plan) {
    let clean = run(page, context, Plan::Clean);
    let faulted = run(page, context, plan);
    // G1: the run ended, having asked no more often than a clean one.
    assert!(faulted.calls.len() <= clean.calls.len());
    // G8: the same plan gives the same calls and the same result.
    let again = run(page, context, plan);
    assert_eq!(faulted.calls, again.calls);
    assert_eq!(faulted.layout, again.layout);
    match (&faulted.layout, faulted.panicked_at) {
        // G6: nothing is asked after the panic.
        (None, Some(at)) => assert_eq!(faulted.calls.len(), at + 1),
        (Some(layout), None) => {
            // G2/G3: a lie changes colours, never the document.
            let (mut found, mut wanted) = (Vec::new(), Vec::new());
            texts(layout, &mut found);
            texts(clean.layout.as_ref().unwrap(), &mut wanted);
            assert_eq!(found, wanted);
        }
        (layout, at) => panic!("layout {} after a panic at {at:?}", layout.is_some()),
    }
    // G5: the next clean run is unaffected.
    assert_eq!(run(page, context, Plan::Clean).layout, clean.layout);
}

#[test]
fn fault_is_visited_every_call_site() {
    let mut counts = Vec::new();
    for (page, context) in scenarios() {
        let clean = run(&page, &context, Plan::Clean);
        // G7: the callback is told resolved link targets and nothing else.
        assert!(clean
            .calls
            .iter()
            .all(|url| url.starts_with("https://e.test/")));
        counts.push(clean.calls.len());
        for call in 0..clean.calls.len() {
            for fault in FAULTS {
                checked(&page, &context, Plan::FailAt { call, fault });
            }
        }
    }
    // The call sites: one default-colour question per link, then the
    // selectors' questions on top, asked only where the selector could
    // match: three for `a:visited`, one for `li a:visited`. A new site
    // changes these.
    assert_eq!(counts, [3, 7]);
}

#[test]
fn fault_is_visited_seeded_schedules() {
    for seed in 0..32 {
        for (page, context) in scenarios() {
            checked(&page, &context, Plan::Seeded { seed });
        }
    }
}
