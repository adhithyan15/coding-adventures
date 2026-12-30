//! Seeded fuzzing of stylesheets and `style` attributes with arbitrary UTF-8
//! (CWE-20, CWE-190, CWE-248, CWE-770). Tests build with overflow checks on,
//! so an arithmetic overflow anywhere in the pipeline fails here.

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

mod common;

use common::render;
use common::rng::Rng;
use layout_block::layout_block;
use layout_ir::{
    constraints_width, ExtValue, FontSpec, LayoutNode, MeasureResult, PositionedNode, SizeValue,
    TextMeasurer,
};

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

const PAGE: &str = "<div class='g a'><h1>h</h1><ul><li>one</li></ul><table><tr><td colspan=2>c</td></tr></table><p id=i>Target</p><img src=x width=9><input value=v><dialog open>d</dialog></div>";

const PROPERTIES: &str = "color background background-image background-position background-size \
    background-repeat width height min-width max-width margin padding border border-top \
    border-width border-radius border-spacing font-size font-weight font-family line-height \
    opacity display position top inset z-index transform transform-origin filter box-shadow \
    text-shadow content counter-reset counter-increment counter-set list-style flex flex-basis \
    flex-grow order gap float clear overflow aspect-ratio grid grid-template grid-area \
    grid-template-areas grid-template-columns grid-template-rows grid-column grid-row \
    grid-auto-rows grid-auto-flow --v";

const PIECES: &[&str] = &[
    "0",
    "1",
    "-1",
    "2",
    "1000000000",
    "9223372036854775807",
    "18446744073709551616",
    "1e308",
    "-1e999",
    "inf",
    "nan",
    "px",
    "em",
    "rem",
    "%",
    "fr",
    " ",
    " ",
    " ",
    "(",
    ")",
    ",",
    "/",
    ":",
    ";",
    "{",
    "}",
    "\"",
    "'",
    "\\",
    "/*",
    "*/",
    "!important",
    "span ",
    "auto",
    "none",
    "repeat(",
    "minmax(",
    "var(",
    "--v",
    "rgb(",
    "url(",
    "attr(",
    "counter(",
    "counters(",
    "calc(",
    "scale(",
    "matrix(",
    "rotate(",
    "translate(",
    "blur(",
    "drop-shadow(",
    "linear-gradient(",
    "red",
    "#f00",
    "solid",
    "dense",
    "column",
    "flex",
    "grid",
    "list-item",
    "@media ",
    "@import ",
    "screen",
    "and",
    "min-width",
    "p",
    ".a",
    "#i",
    "*",
    ">",
    "+",
    "[",
    "]",
    "=",
    "::before",
    ":root",
    "é",
    "日",
    "\u{0}",
    "\u{feff}",
    "\u{2028}",
    "\n",
    "\r",
    "\t",
    "\u{c}",
];

fn soup(rng: &mut Rng, pieces: usize) -> String {
    (0..pieces)
        .map(|_| {
            if rng.chance(12) {
                // Any scalar value at all.
                char::from_u32(rng.below(0x11_0000) as u32)
                    .unwrap_or('\u{fffd}')
                    .to_string()
            } else {
                rng.pick(PIECES).to_string()
            }
        })
        .collect()
}

fn assert_finite_ext(value: &ExtValue, source: &str) {
    match value {
        ExtValue::Float(number) => assert!(number.is_finite(), "{number} from {source:?}"),
        ExtValue::List(list) => list.iter().for_each(|item| assert_finite_ext(item, source)),
        ExtValue::Map(map) => map
            .values()
            .for_each(|item| assert_finite_ext(item, source)),
        _ => {}
    }
}

fn assert_finite(node: &LayoutNode, source: &str) {
    for size in [node.width, node.height] {
        if let Some(SizeValue::Fixed(value) | SizeValue::Percent(value)) = size {
            assert!(value.is_finite() && value >= 0.0, "{value} from {source:?}");
        }
    }
    let edges = [node.margin, node.padding]
        .into_iter()
        .flatten()
        .flat_map(|edges| [edges.top, edges.right, edges.bottom, edges.left]);
    let limits = [
        node.min_width,
        node.max_width,
        node.min_height,
        node.max_height,
    ];
    for value in edges.chain(limits.into_iter().flatten()) {
        assert!(value.is_finite() && value >= 0.0, "{value} from {source:?}");
    }
    node.ext
        .values()
        .for_each(|value| assert_finite_ext(value, source));
    node.children
        .iter()
        .for_each(|child| assert_finite(child, source));
}

fn assert_positions_finite(node: &PositionedNode, source: &str) {
    for value in [node.x, node.y, node.width, node.height] {
        assert!(value.is_finite(), "{value} from {source:?}");
    }
    node.children
        .iter()
        .for_each(|child| assert_positions_finite(child, source));
}

fn check(html: &str, css: &str, lay_out: bool) {
    let tree = render(html, css);
    let source = format!("{html} {css}");
    assert_finite(&tree, &source);
    if lay_out {
        let positioned = layout_block(&tree, constraints_width(800.0), &Measurer);
        assert_positions_finite(&positioned, &source);
    }
}

/// Raw soup as a whole stylesheet: almost all of it is rejected, none may
/// panic.
#[test]
fn fuzz_raw_stylesheets() {
    let mut rng = Rng::new(0x5eed_0001);
    for _ in 0..500 {
        let length = rng.below(40);
        check(PAGE, &soup(&mut rng, length), false);
    }
}

/// Soup inside declaration values, which gets much further into the cascade.
#[test]
fn fuzz_declaration_values() {
    let properties = PROPERTIES.split_whitespace().collect::<Vec<_>>();
    let selectors = [
        "p",
        ".g",
        "li::before",
        "*",
        ":root",
        "td",
        "input",
        "div > p",
    ];
    let mut rng = Rng::new(0x5eed_0002);
    for round in 0..400 {
        let mut css = String::from(".g{display:grid;}");
        for _ in 0..1 + rng.below(3) {
            let selector = rng.pick(&selectors);
            let property = rng.pick(&properties);
            let length = 1 + rng.below(8);
            let value = soup(&mut rng, length);
            css.push_str(&format!("{selector}{{{property}:{value};}}"));
        }
        check(PAGE, &css, round % 4 == 0);
    }
}

/// Soup in a `style` attribute, which has its own splitter in front of the
/// grammar.
#[test]
fn fuzz_style_attributes() {
    let properties = PROPERTIES.split_whitespace().collect::<Vec<_>>();
    let mut rng = Rng::new(0x5eed_0003);
    for round in 0..250 {
        let mut style = String::new();
        for _ in 0..1 + rng.below(3) {
            if rng.chance(2) {
                style.push_str(rng.pick(&properties));
                style.push(':');
            }
            let length = rng.below(8);
            style.push_str(&soup(&mut rng, length));
            style.push(';');
        }
        let attribute = style.replace('&', "&amp;").replace('"', "&quot;");
        let html = format!("<div style=\"{attribute}\"><p style=\"{attribute}\">t</p></div>");
        check(&html, "", round % 4 == 0);
    }
}
