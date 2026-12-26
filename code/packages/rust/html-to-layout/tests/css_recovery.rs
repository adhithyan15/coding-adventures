//! CSS error recovery reaching the page (issue #23270): a construct the
//! parser does not accept costs only itself, and the rules around it apply.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::indexing_slicing, clippy::string_slice, clippy::arithmetic_side_effects)]
// tests/common is shared with files that relax the numeric lints.
#![allow(clippy::as_conversions, clippy::integer_division_remainder_used, clippy::cast_possible_truncation)]

mod common;

use common::is_red;
use html_to_layout::HtmlAuthorStylesheet;

const RED: &str = "p{color:red;}";

/// Each of these used to lose the whole sheet.
#[test]
fn a_following_rule_applies_after_every_refused_construct() {
    for broken in [
        "a{b:$;}",
        "a{color:}",
        "a{*zoom:1;}",
        "% {}",
        "a{x:y}; z{}",
        "@media (width<48rem){a{b:c}}",
        "@media ^{}",
        "a{b:url(x(y)}",
        "a{b:\"open\n}",
        "@keyframes k{0%{c:d}}",
        "a{--x:;}",
        "p:not([type=date]){c:d;}",
        "a{w:calc((1px + 2px) * 2);}",
        "<!-- a{c:d} -->",
    ] {
        let css = format!("{broken}{RED}");
        assert!(is_red("<p>Target</p>", &css), "{broken:?}");
    }
}

#[test]
fn a_following_declaration_applies_after_a_refused_one() {
    for css in ["p{x:$;color:red}", "p{color:;color:red;}", "p{color:red", "p{y y;color:red;}"] {
        assert!(is_red("<p>Target</p>", css), "{css:?}");
    }
}

/// A refused declaration or selector never applies something in its place.
#[test]
fn what_was_refused_applies_nowhere() {
    for css in [
        "p{color:red $;}",
        "p$,p{color:red;}",
        "@media ^{p{color:red;}}",
        "}p{color:red;}",
        "a{ p{color:red;} $",
        "@media (width<48rem){p{color:red;}}",
    ] {
        assert!(!is_red("<p>Target</p>", css), "{css:?}");
    }
}

/// Only the size limits refuse a sheet.
#[test]
fn only_a_size_limit_refuses_the_sheet() {
    for css in ["$", "a{", "\"", "}}}}", "/*"] {
        assert!(HtmlAuthorStylesheet::parse(css).is_ok(), "{css:?}");
    }
    assert!(HtmlAuthorStylesheet::parse(&" ".repeat((1 << 20) + 1)).is_err());
}

/// `--x:;` sets the property to nothing: `var(--x, blue)` does not fall back.
#[test]
fn an_empty_custom_property_is_set_to_nothing() {
    for css in [
        ":root{--x:;}p{color:var(--x, blue) red}",
        "p{--x:}p{color:var(--x,blue) red}",
    ] {
        assert!(is_red("<p>Target</p>", css), "{css:?}");
    }
    assert!(!is_red("<p>Target</p>", "p{color:var(--unset, blue) red}"));
}

/// Keyframe, `:not()` and pseudo-element selectors are read, and never match
/// an element they should not.
#[test]
fn selectors_this_crate_cannot_match_match_nothing() {
    for css in [
        "0%{color:red}",
        "p:not([type=date]){color:red}",
        "p::part(x){color:red}",
        "p:has(> a){color:red}",
    ] {
        let sheet = HtmlAuthorStylesheet::parse(css).expect("parses");
        assert_eq!(sheet.dropped(), 0, "{css:?}");
        assert!(!is_red("<p>Target</p>", css), "{css:?}");
    }
}

/// A percentage joined to a selector is not a selector at all.
#[test]
fn a_percentage_beside_a_selector_is_dropped() {
    let sheet = HtmlAuthorStylesheet::parse("p 50%{color:red}").expect("parses");
    assert_eq!(sheet.dropped(), 1);
}

/// Parentheses in `calc()` and a range media query no longer cost the sheet;
/// a range query this crate cannot evaluate applies nothing.
#[test]
fn newly_accepted_values_and_preludes_stay_inert_when_unsupported() {
    let css = "p{width:calc((1px + 2px) * 2);color:red}@media (width<48rem){p{color:blue}}";
    assert_eq!(HtmlAuthorStylesheet::parse(css).expect("parses").dropped(), 0);
    assert!(is_red("<p>Target</p>", css));
}

#[test]
fn an_unquoted_import_url_is_reported() {
    let sheet = HtmlAuthorStylesheet::parse("@import url(a.css);").expect("parses");
    assert_eq!(sheet.imports()[0].href, "a.css");
}
