//! Resource-exhaustion corpus: CSS a page controls that once aborted the
//! process or overflowed (CWE-190, CWE-674, CWE-770, CWE-789).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used, clippy::cast_precision_loss)]

mod common;

use layout_ir::ExtValue;
use common::{render, color_of, find_text};
use layout_block::layout_block;
use layout_ir::{constraints_width, FontSpec, MeasureResult, TextMeasurer};

struct Measurer;

impl TextMeasurer for Measurer {
    fn measure(&self, text: &str, font: &FontSpec, max_width: Option<f64>) -> MeasureResult {
        let width = text.chars().count() as f64 * font.size * 0.5;
        MeasureResult {
            width: max_width.map_or(width, |limit| width.min(limit)),
            height: font.size * font.line_height,
            baseline: font.size * 0.8,
            line_count: 1,
        }
    }
}

fn lay_out(css: &str) {
    let tree = render("<div class=g><div class=i>Target</div></div>", css);
    layout_block(&tree, constraints_width(800.0), &Measurer);
}

/// CWE-789: each of these once asked for gigabytes and aborted.
#[test]
fn cwe_789_huge_grid_lines_spans_and_repeats_stay_bounded() {
    for item in [
        "grid-column:1000000000;",
        "grid-column:span 4000000000;",
        "grid-row:9223372036854775807;",
        "grid-row:99999999999999999999999999;",
        "grid-row:1 / 1000000000;grid-column:1;",
        "grid-row:span 4000000000;grid-column:span 4000000000;",
        "grid-area:1000000000 / 1000000000 / span 1000000000 / span 1000000000;",
    ] {
        lay_out(&format!(".g{{display:grid;}} .i{{{item}}}"));
    }
    for track in [
        "repeat(1024, repeat(1024, repeat(1024, 1px)))",
        "repeat(1000000000, 1px)",
        "repeat(1024, 1px 1px 1px 1px 1px 1px 1px 1px) repeat(1024, 1px)",
    ] {
        lay_out(&format!(
            ".g{{display:grid;grid-template-columns:{track};grid-template-rows:{track};}}"
        ));
    }
}

/// CWE-190: 80,000 class selectors once overflowed a `u16` specificity.
#[test]
fn cwe_190_enormous_selectors_neither_panic_nor_win() {
    let classes = ".c".repeat(40_000);
    let css = format!("{classes} > {classes}{{color:red;}}");
    let html = "<div class=c><p class=c>Target</p></div>";
    assert_eq!(color_of(html, &css, "Target"), color_of(html, "", "Target"));
}

/// CWE-674: a render tree deeper than the native stack can recurse.
#[test]
fn cwe_674_deep_render_tree_is_flattened_not_overflowed() {
    use coding_adventures_html_parser::{parse_browser_render_tree, BrowserRenderTree};
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let mut tree = parse_browser_render_tree("<div>Target</div>").unwrap();
            let shell = {
                let mut node = tree.children[0].clone();
                node.children.clear();
                node
            };
            let mut node = tree.children.remove(0);
            for _ in 0..3_000 {
                let mut parent = shell.clone();
                parent.children.push(node);
                node = parent;
            }
            let tree = BrowserRenderTree {
                children: vec![node],
            };
            // Convert on a thread with the default test stack; the tree is
            // built and dropped out here, where recursion has room.
            std::thread::scope(|scope| {
                let layout = std::thread::Builder::new()
                    .stack_size(2 * 1024 * 1024)
                    .spawn_scoped(scope, || {
                        html_to_layout::html_render_tree_to_layout(
                            &tree,
                            &html_to_layout::mosaic_html_theme(),
                        )
                    })
                    .unwrap()
                    .join()
                    .unwrap();
                assert!(find_text(&layout, "Target").is_some());
            });
        })
        .unwrap()
        .join()
        .unwrap();
}

/// CWE-407: rules times elements is the page's choice twice over. Matching
/// stops at a fixed amount of work and the document says so.
#[test]
fn cwe_407_rules_times_elements_stops_at_the_work_budget() {
    let css = format!("{}p{{color:red;}}", "i{b:c;}".repeat(16_000));
    let html = "<p>x</p>".repeat(9_000);
    let layout = common::render(&html, &css);
    let Some(ExtValue::Map(root)) = layout.ext.get("html") else {
        panic!("no root metadata");
    };
    assert_eq!(
        root.get("styleBudgetExhausted"),
        Some(&ExtValue::Bool(true))
    );
}
