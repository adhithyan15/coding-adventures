//! Shared helpers for the integration tests: render a fragment through the
//! public API and ask questions about the layout tree.

#![allow(dead_code)]

pub mod rng;

use coding_adventures_html_parser::parse_browser_render_tree;
use html_to_layout::{
    html_render_tree_to_layout_with_style_context, mosaic_html_theme, HtmlAuthorStylesheet,
    HtmlStyleContext,
};
use layout_ir::{rgb, Color, Content, LayoutNode, TextContent};

/// Lay out `html` under one author stylesheet. A rejected sheet is left out,
/// as the browser core does.
pub fn render(html: &str, css: &str) -> LayoutNode {
    let tree = parse_browser_render_tree(html).expect("test HTML parses");
    let mut context = HtmlStyleContext::new(mosaic_html_theme());
    context
        .author_stylesheets
        .extend(HtmlAuthorStylesheet::parse(css).ok());
    html_render_tree_to_layout_with_style_context(&tree, &context, &|_: &str| false)
}

pub fn find_text<'a>(node: &'a LayoutNode, wanted: &str) -> Option<&'a TextContent> {
    match &node.content {
        Some(Content::Text(text)) if text.value.contains(wanted) => Some(text),
        _ => node
            .children
            .iter()
            .find_map(|child| find_text(child, wanted)),
    }
}

/// The colour of the first text run containing `wanted`.
pub fn color_of(html: &str, css: &str, wanted: &str) -> Color {
    find_text(&render(html, css), wanted)
        .unwrap_or_else(|| panic!("no text {wanted:?} in {html}"))
        .color
}

/// Whether `css` turns the text `Target` red.
pub fn is_red(html: &str, css: &str) -> bool {
    color_of(html, css, "Target") == rgb(255, 0, 0)
}
