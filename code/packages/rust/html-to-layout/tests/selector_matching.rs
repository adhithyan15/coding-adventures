//! Which elements a selector matches: compound, descendant, child, grouped,
//! and pseudo selectors, through the public layout API.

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

use common::is_red;

const NESTED: &str = "<div class=a><p class=b>Target</p></div>";

#[test]
fn a_space_between_class_selectors_is_the_descendant_combinator() {
    assert!(is_red(NESTED, ".a .b{color:red;}"));
    assert!(!is_red("<p class='a b'>Target</p>", ".a .b{color:red;}"));
}

#[test]
fn a_space_before_any_subclass_selector_starts_a_new_compound() {
    let html = "<div title=t><p id=i class=b>Target</p></div>";
    for css in [
        "div .b{color:red;}",
        "div #i{color:red;}",
        "div [class]{color:red;}",
        "div :first-child{color:red;}",
        "[title] .b{color:red;}",
        "div/**/ .b{color:red;}",
        "div\n\t.b{color:red;}",
    ] {
        assert!(is_red(html, css), "{css}");
    }
}

#[test]
fn compound_selectors_need_every_part_on_one_element() {
    let both = "<p class='a b'>Target</p>";
    assert!(is_red(both, ".a.b{color:red;}"));
    assert!(is_red(both, "p.a/**/.b{color:red;}"));
    assert!(!is_red(NESTED, ".a.b{color:red;}"));
    assert!(!is_red(NESTED, "div.b{color:red;}"));
    assert!(!is_red(NESTED, "p#missing{color:red;}"));
}

#[test]
fn child_combinator_wants_the_parent() {
    let deep = "<div class=a><div><p class=b>Target</p></div></div>";
    assert!(is_red(NESTED, ".a > .b{color:red;}"));
    assert!(is_red(NESTED, ".a>.b{color:red;}"));
    assert!(!is_red(deep, ".a > .b{color:red;}"));
    assert!(is_red(deep, ".a .b{color:red;}"));
}

#[test]
fn any_selector_of_a_group_may_match() {
    assert!(is_red(NESTED, ".x, .a .b, .y{color:red;}"));
    assert!(!is_red(NESTED, ".x, .b .a, .y{color:red;}"));
}

/// #23129: the nearest `.b` is not a child of `.a`, a farther one is.
#[test]
fn descendant_matching_backtracks_past_a_child_step() {
    let html = "<div class=a><div class=b><div class=b><span>Target</span></div></div></div>";
    assert!(is_red(html, ".a > .b span{color:red;}"));
    assert!(is_red(html, ".a > .b > .b > span{color:red;}"));
    assert!(!is_red(html, ".a > .b > span{color:red;}"));
}

#[test]
fn whitespace_inside_a_class_selector_is_not_a_selector() {
    assert!(!is_red("<p class=b>Target</p>", ". b{color:red;}"));
    assert!(!is_red("<a>Target</a>", "a: first-child{color:red;}"));
}

/// #23120: an unknown or unsupported pseudo-class must not be ignored.
#[test]
fn unsupported_pseudo_selectors_match_nothing() {
    let html = "<div><p>Target</p><p>Other</p></div>";
    for css in [
        "p:hover{color:red;}",
        "p:focus{color:red;}",
        "p:not(.x){color:red;}",
        "p:first-of-type{color:red;}",
        "p::selection{color:red;}",
        "p::-webkit-scrollbar{color:red;}",
        "p:nth-child(2n+1){color:red;}",
        "p:nth-child(odd){color:red;}",
        "p:made-up{color:red;}",
    ] {
        assert!(!is_red(html, css), "{css}");
    }
    assert!(is_red(html, "p:nth-child( 1 ){color:red;}"));
    assert!(is_red(html, "p:hover, p:first-child{color:red;}"));
}

#[test]
fn root_matches_only_the_document() {
    assert!(is_red("<p>Target</p>", ":root{color:red;}"));
    assert!(!is_red(
        "<p style='color:black'>Target</p>",
        ":root{color:red;}"
    ));
    assert!(!is_red(
        "<div style='color:black'><p>Target</p></div>",
        ":root{color:red;}"
    ));
    assert!(is_red(
        "<p>Target</p>",
        ":root{--c:red;} p{color:var(--c);}"
    ));
}

/// #23295: only the selector's own brackets are punctuation.
#[test]
fn attribute_value_that_is_a_bracket_is_kept() {
    let html = "<p title=plain>Target</p>";
    assert!(!is_red(html, "[title=\"]\"]{color:red;}"));
    assert!(!is_red(html, "[title=\"[\"]{color:red;}"));
    assert!(is_red(
        "<p title=']'>Target</p>",
        "[title=\"]\"]{color:red;}"
    ));
}

/// #23121: an unknown media feature is false, not true.
#[test]
fn unknown_media_features_do_not_apply() {
    let html = "<p>Target</p>";
    for query in [
        "(prefers-color-scheme: dark)",
        "screen and (orientation: sideways)",
        "screen and (min-width: 10px) and (hover: hover)",
        "tv",
    ] {
        assert!(
            !is_red(html, &format!("@media {query}{{p{{color:red;}}}}")),
            "{query}"
        );
    }
    for query in [
        "screen",
        "all",
        "only screen and (min-width: 10px)",
        "(max-width: 900px) and (min-height: 10px)",
        "print, screen",
    ] {
        assert!(
            is_red(html, &format!("@media {query}{{p{{color:red;}}}}")),
            "{query}"
        );
    }
}

/// #23119: a trailing or doubled `;` in a style attribute loses nothing.
#[test]
fn style_attribute_keeps_declarations_around_semicolons_and_stray_braces() {
    for style in [
        "color:red;",
        "color:red;;",
        ";color:red",
        "color:red; } p {color:blue",
        "}; color:red",
        "width: ); color:red",
    ] {
        let html = format!("<p style=\"{style}\">Target</p>");
        assert!(is_red(&html, ""), "{style}");
    }
}

/// `*` selects elements; the text inside them only inherits.
#[test]
fn the_universal_selector_does_not_restyle_text_over_its_element() {
    let html = "<p class=a>Target</p>";
    assert!(is_red(html, ".a{color:red;} *{color:blue;}"));
    assert!(is_red(html, "*{color:blue;} .a{color:red;}"));
    assert!(is_red(
        html,
        "p{color:red !important;} *{color:blue !important;}"
    ));
}

/// Without whitespace a comment does not combine two type selectors, and two
/// types in one compound are not a selector.
#[test]
fn a_second_type_selector_is_invalid() {
    let html = "<div><p>Target</p></div>";
    assert!(!is_red(html, "div/**/p{color:red;}"));
    assert!(is_red(html, "div /**/p{color:red;}"));
}
