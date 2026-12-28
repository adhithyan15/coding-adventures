//! How parse cost grows with hostile input, counted in tree nodes visited
//! rather than in seconds (CWE-407).

use crate::open_stack::work;
use crate::parse_html;

fn units(source: &str) -> usize {
    work::take();
    parse_html(source).expect("hostile markup still parses");
    work::take()
}

/// `large` must cost no more than `percent` hundredths of what `small` costs.
fn assert_growth(small: &str, large: &str, percent: usize) {
    let (small, large) = (units(small), units(large));
    assert!(small > 0, "the counter is not wired to the parser");
    assert!(
        large.saturating_mul(100) <= small.saturating_mul(percent),
        "{small} units grew to {large}"
    );
}

#[test]
fn cwe_407_twice_the_nesting_past_the_depth_limit_costs_about_twice_as_much() {
    assert_growth(&"<div>".repeat(2000), &"<div>".repeat(4000), 250);
}

/// Below the limit each tag looks through every open element, as the
/// specification's scope checks require: quadratic. Reaching each of those
/// elements from the root again made it cubic (issue #23705).
#[test]
fn cwe_407_nesting_below_the_depth_limit_is_not_cubic() {
    assert_growth(&"<div>".repeat(200), &"<div>".repeat(400), 450);
}

/// Every token asked whether the document had a closed frameset by walking the
/// whole document (issue #23130).
#[test]
fn cwe_407_twice_the_siblings_cost_about_twice_as_much() {
    for tag in ["<p>a</p>", "<br>", "<a>"] {
        assert_growth(&tag.repeat(1000), &tag.repeat(2000), 250);
    }
}

/// Each of these made every token search what the tokens before it had built:
/// the whole tree for a `<body>`, the document's children for `<html>`, a list
/// of comments for anything that was not one (issue #23739). Now each is
/// linear.
fn assert_linear(prefix: &str, unit: &str) {
    let page = |count: usize| prefix.to_string() + &unit.repeat(count);
    assert_growth(&page(1000), &page(2000), 250);
}

#[test]
fn cwe_407_elements_in_head_and_before_body_cost_linear_time() {
    assert_linear("<head>", "<meta>");
    assert_linear("<head>", "<meta><br>");
    assert_linear("<head></head><body>", "<br>");
    assert_linear("", "<template><b></template>");
}

#[test]
fn cwe_407_comment_runs_cost_linear_time() {
    for prefix in [
        "<p></p>",
        "<head></head>",
        "<html></html>",
        "<head></head><p></p>",
        "<frameset></frameset>",
        "<table>",
    ] {
        assert_linear(prefix, "<!---->");
    }
    assert_linear("<head></head>", " <!---->");
    // Before the first element: nothing is searched at all, so there is
    // nothing to count until a tag arrives.
    assert_linear("", "<!----><br>");
    assert_linear(&"<!---->".repeat(1000), "<!DOCTYPE html>");
}

/// A `<frameset>` behind a long `head` is found once, not once per token.
#[test]
fn cwe_407_tokens_after_a_closed_frameset_cost_linear_time() {
    let page = |count: usize| {
        "<head>".to_string()
            + &"<meta>".repeat(count)
            + "</head><frameset></frameset>"
            + &"<!---->".repeat(count)
    };
    assert_growth(&page(1000), &page(2000), 250);
}

/// Each repeated `<html>` or `<body>` tag adds the attributes its element
/// lacks, without reading all the element already has.
#[test]
fn cwe_407_repeated_shell_tags_cost_linear_time() {
    for tag in ["body", "html"] {
        let page = |count: usize| {
            (0..count)
                .map(|index| format!("<{tag} a{index}>"))
                .collect::<String>()
        };
        assert_growth(&page(1000), &page(2000), 250);
    }
}
