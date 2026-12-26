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
