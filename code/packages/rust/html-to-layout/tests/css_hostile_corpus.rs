//! Hostile stylesheet and `style` attribute corpus (issue #23118).
//!
//! CWE-248 (uncaught exception): every input here once reached a `panic!` in
//! the CSS lexer. A page is network input, so the only acceptable outcomes are
//! "parsed" or "rejected with an error"; the page must render either way.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice
)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
#![allow(
    clippy::let_underscore_must_use,
    clippy::integer_division_remainder_used,
    clippy::cast_precision_loss
)]

use coding_adventures_html_parser::parse_browser_render_tree;
use html_to_layout::{
    html_render_tree_to_layout_with_style_context, mosaic_html_theme, HtmlAuthorStylesheet,
    HtmlStyleContext,
};
use layout_ir::{rgb, Color, Content, LayoutNode};

/// Every input from the issue and from the hex table in its comment.
const CWE_248_STYLESHEETS: &[&str] = &[
    ".a\\:b{color:red;}",
    ".é{color:red;}",
    "a{b:\"",
    "p{content:'abc}",
    "p{color:red;} `",
    "p{color:red;} $",
    "a{x:?;}",
    "@",
    "\u{feff}a{c:d;}",
    "a{c:d;}\u{c}",
    "a{c:\\9;}",
    "a{margin:0 0 0 0\\9;}",
    "a{c:#{x};}",
];

fn first_color(node: &LayoutNode, wanted: &str) -> Option<Color> {
    match &node.content {
        Some(Content::Text(text)) if text.value.contains(wanted) => Some(text.color),
        _ => node
            .children
            .iter()
            .find_map(|child| first_color(child, wanted)),
    }
}

/// Render `html` with one author stylesheet and report the colour of the text
/// "Target". A rejected sheet is left out, as the browser core does.
fn target_color(html: &str, css: &str) -> Color {
    let render = parse_browser_render_tree(html).expect("test HTML parses");
    let mut context = HtmlStyleContext::new(mosaic_html_theme());
    context
        .author_stylesheets
        .extend(HtmlAuthorStylesheet::parse(css).ok());
    let layout = html_render_tree_to_layout_with_style_context(&render, &context, &|_: &str| false);
    first_color(&layout, "Target").expect("the page still renders its text")
}

const RED: (u8, u8, u8) = (255, 0, 0);

fn red() -> Color {
    rgb(RED.0, RED.1, RED.2)
}

#[test]
fn cwe_248_stylesheets_never_panic() {
    for source in CWE_248_STYLESHEETS {
        let _ = HtmlAuthorStylesheet::parse(source);
        target_color("<p>Target</p>", source);
    }
}

#[test]
fn cwe_248_style_attributes_never_panic() {
    for source in CWE_248_STYLESHEETS {
        // Attribute quoting: the corpus uses both quote characters, so escape
        // them as character references.
        let attribute = source.replace('&', "&amp;").replace('"', "&quot;");
        let html = format!("<p style=\"{attribute}\">Target</p>");
        target_color(&html, "");
    }
}

#[test]
fn cwe_248_non_ascii_hash_colour_does_not_panic() {
    let theme_color = target_color("<p>Target</p>", "");
    assert_eq!(
        target_color("<p style=\"color:#é1\">Target</p>", ""),
        theme_color
    );
    assert_eq!(target_color("<p>Target</p>", "p{color:#é1;}"), theme_color);
}

/// A string ending in a backslash leaves the `content` scanner inside a quote,
/// so its argument slice used to end one byte early: inside `é`.
#[test]
fn cwe_248_unbalanced_generated_content_does_not_panic() {
    target_color("<p>Target</p>", "p::before{content:attr(\"a\\\\\") é;}");
}

#[test]
fn escaped_class_selector_matches_its_element() {
    let html = "<p class=\"md:flex\">Target</p>";
    assert_eq!(target_color(html, ".md\\:flex{color:red;}"), red());
    assert_eq!(target_color(html, ".md\\3A flex{color:red;}"), red());
    assert_eq!(target_color(html, ".md\\00003Aflex{color:red;}"), red());
}

#[test]
fn non_ascii_class_id_and_attribute_selectors_match() {
    assert_eq!(
        target_color("<p class=\"é\">Target</p>", ".é{color:red;}"),
        red()
    );
    assert_eq!(
        target_color("<p class=\"é\">Target</p>", ".\\e9{color:red;}"),
        red()
    );
    assert_eq!(
        target_color("<p id=\"1x\">Target</p>", "#\\31 x{color:red;}"),
        red()
    );
    assert_eq!(
        target_color(
            "<p title=\"a:b\">Target</p>",
            "[t\\69tle=a\\:b]{color:red;}"
        ),
        red()
    );
    assert_eq!(
        target_color("<p title=\"é\">Target</p>", "[title=\\e9]{color:red;}"),
        red()
    );
}

#[test]
fn escaped_type_selector_and_property_name_apply() {
    assert_eq!(
        target_color("<p>Target</p>", "\\70 {col\\6F r:red;}"),
        red()
    );
    assert_eq!(
        target_color("<p style=\"col\\6F r:red\">Target</p>", ""),
        red()
    );
}

#[test]
fn bom_and_form_feed_keep_the_sheet() {
    let html = "<p>Target</p>";
    assert_eq!(target_color(html, "\u{feff}p{color:red;}"), red());
    assert_eq!(
        target_color(html, "p\u{c}{\u{c}color:red;\u{c}}\u{c}"),
        red()
    );
}

/// The `\9` hack targets old Internet Explorer. It must lex, and the value
/// must stay invalid for us rather than turn into `red` plus a tab.
#[test]
fn backslash_nine_hack_lexes_and_stays_ignored() {
    let html = "<p>Target</p>";
    let theme_color = target_color(html, "");
    assert!(HtmlAuthorStylesheet::parse("a{margin:0 0 0 0\\9;}").is_ok());
    assert!(HtmlAuthorStylesheet::parse("a{c:\\9;}").is_ok());
    assert_eq!(target_color(html, "p{color:red\\9;}"), theme_color);
}

#[test]
fn escaped_asterisk_is_not_the_universal_selector() {
    let theme_color = target_color("<p>Target</p>", "");
    assert_eq!(
        target_color("<p>Target</p>", "\\*{color:red;}"),
        theme_color
    );
    assert_eq!(
        target_color("<p>Target</p>", "\\2a {color:red;}"),
        theme_color
    );
    assert_eq!(target_color("<p>Target</p>", "*{color:red;}"), red());
}

#[test]
fn non_ascii_custom_properties_resolve() {
    let html = "<p style=\"--é: red; color: var(--é)\">Target</p>";
    assert_eq!(target_color(html, ""), red());
}

/// Non-ASCII text and escapes now reach the value parsers, several of which
/// slice by byte index. Feed every property they read a seeded mix of pieces.
#[test]
fn property_hostile_values_never_panic_the_cascade() {
    const PROPERTIES: &str = "color background background-color background-image \
        background-position background-size width height margin padding border border-radius \
        font-size font-weight line-height display transform transform-origin filter box-shadow \
        text-shadow mix-blend-mode content counter-reset counter-increment list-style flex \
        flex-flow flex-basis order gap grid grid-template grid-template-areas \
        grid-template-columns grid-area grid-column aspect-ratio inset overflow position";
    const PIECES: &[&str] = &[
        "é",
        "#é1",
        "#aé",
        "#日",
        "\\9",
        "0\\9",
        "1é",
        "é(",
        "rgb(",
        "url(",
        "attr(",
        "counter(",
        "repeat(",
        "minmax(",
        "var(",
        "--é",
        "(",
        ")",
        ",",
        "/",
        " ",
        " ",
        "\"é\"",
        "\"a\\\\\"",
        "'",
        "1px",
        "50%",
        "0",
        "-1",
        "none",
        "linear-gradient(",
        "drop-shadow(",
        "blur(",
        "rotate(",
        "matrix(",
        "span",
        "auto",
    ];
    let properties: Vec<&str> = PROPERTIES.split_whitespace().collect();
    // A linear congruential generator with a fixed seed: same inputs each run.
    let mut state = 23_118u64;
    let mut below = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((state >> 33) as usize) % bound
    };
    for _ in 0..800 {
        let property = properties[below(properties.len())];
        let value: String = (0..1 + below(7))
            .map(|_| PIECES[below(PIECES.len())])
            .collect();
        target_color(
            "<p>Target</p>",
            &format!("p,p::before{{{property}:{value};}}"),
        );
    }
}

/// Attribute values are decoded as written. Trimming quotes and `)` first left
/// a lone backslash behind an escaped quote at either end.
#[test]
fn escaped_quotes_and_parentheses_in_attribute_values_match() {
    for (title, selector) in [
        ("say \"hi\"", "[title$=\"\\\"hi\\\"\"]"),
        ("say \"hi\"", "[title=\"say \\\"hi\\\"\"]"),
        ("'quoted", "[title^=\"'\"]"),
        ("f(x)", "[title$=\")\"]"),
        ("f(x)", "[title=\"f(x)\"]"),
        (" padded ", "[title=\" padded \"]"),
        ("a\"", "[title$=a\\\"]"),
    ] {
        let html = format!("<p title=\"{}\">Target</p>", title.replace('"', "&quot;"));
        let css = format!("{selector}{{color:red;}}");
        assert_eq!(target_color(&html, &css), red(), "{title:?} {css}");
    }
    let theme_color = target_color("<p>Target</p>", "");
    let css = "[title=\"padded\"]{color:red;}";
    assert_eq!(
        target_color("<p title=\" padded \">Target</p>", css),
        theme_color
    );
}
