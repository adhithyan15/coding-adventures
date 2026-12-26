//! Painting a visited link allocates what painting an unvisited one does
//! (CWE-200, #23718). One test, because the allocator counts the whole binary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]
#![allow(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#![allow(clippy::let_underscore_must_use, clippy::integer_division_remainder_used)]

#[path = "support/alloc.rs"]
mod alloc;

use coding_adventures_html_parser::parse_browser_render_tree;
use html_to_layout::{
    html_render_tree_to_layout_with_style_context, mosaic_html_theme, HtmlStyleContext,
};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

#[test]
fn cwe_200_painting_history_allocates_the_same() {
    let tree = parse_browser_render_tree(
        &"<a href=https://e.test/x><span>s</span></a>".repeat(200),
    )
    .unwrap();
    // Authored colours replace the user agent's link colour, so the only
    // thing history changes is which background and border colour is used.
    let css = "a{color:red} span{color:red;background:green;border:1px solid green} \
               a:visited span{background-color:blue;border-top-color:blue;border-left-color:blue}";
    let context = HtmlStyleContext::with_author_stylesheets(mosaic_html_theme(), [css]).unwrap();
    let lay_out = |visited: bool| {
        alloc::measure(|| {
            html_render_tree_to_layout_with_style_context(&tree, &context, &|_: &str| visited)
        })
    };
    // Once for anything set up on first use.
    let _ = lay_out(false);
    let (unvisited, _, unvisited_requests) = lay_out(false);
    let (visited, _, visited_requests) = lay_out(true);
    assert_ne!(visited, unvisited, "history does paint");
    assert_eq!(visited_requests, unvisited_requests);
}
