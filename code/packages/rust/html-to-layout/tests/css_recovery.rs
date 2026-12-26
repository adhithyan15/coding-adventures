//! CSS error recovery reaching the page (issue #23270): a construct the
//! parser does not accept costs only itself, and the rules around it apply.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::indexing_slicing, clippy::string_slice, clippy::arithmetic_side_effects)]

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
        "@media <{}",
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
        "@media <{p{color:red;}}",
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
