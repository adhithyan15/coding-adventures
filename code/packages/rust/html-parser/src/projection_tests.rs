//! How projection cost grows with hostile input, counted in tree nodes read
//! (CWE-407), and what a projection leaves out past its copy budget (CWE-400).

use crate::open_stack::work;
use crate::projection::{ProjectionBudget, FREE_BYTES};
use crate::{extract_browser_document, extract_browser_render_tree, parse_html};

/// Nodes read while projecting `source`, not while parsing it.
fn units(source: &str) -> usize {
    let document = parse_html(source).expect("hostile markup still parses");
    work::take();
    let _render = extract_browser_render_tree(&document);
    let _facts = extract_browser_document(&document);
    work::take()
}

/// Twice the page must cost about twice as much, not four times.
fn assert_linear(page: impl Fn(usize) -> String) {
    let (small, large) = (units(&page(200)), units(&page(400)));
    assert!(small >= 200, "the counter is not wired to the projection");
    assert!(
        large.saturating_mul(100) <= small.saturating_mul(250),
        "{small} units grew to {large}"
    );
}

/// `count` numbered copies of a pattern.
fn each(count: usize, unit: impl Fn(usize) -> String) -> String {
    (0..count).map(unit).collect()
}

#[test]
fn cwe_407_controls_sharing_a_datalist_read_it_once() {
    assert_linear(|n| {
        "<datalist id=d>".to_string()
            + &"<option value=v>".repeat(n)
            + "</datalist><form>"
            + &"<input list=d>".repeat(n)
            + "</form>"
    });
}

#[test]
fn cwe_407_labels_and_id_references_are_looked_up_not_searched_for() {
    assert_linear(|n| {
        each(n, |i| format!("<label for=a>t{i}</label>")) + &"<input id=a>".repeat(n)
    });
    assert_linear(|n| {
        "<div id=a>".to_string()
            + &"<i>w</i>".repeat(n)
            + "</div>"
            + &"<p aria-labelledby=a aria-describedby=a>x</p>".repeat(n)
    });
}

#[test]
fn cwe_407_forms_popovers_and_item_references_cost_linear_time() {
    assert_linear(|n| each(n, |i| format!("<form id=f{i}></form><input form=f{i}>")));
    assert_linear(|n| "<form id=f></form>".repeat(n) + &"<input form=f>".repeat(n));
    assert_linear(|n| {
        each(n, |i| {
            format!("<div id=p{i} popover>x</div><button popovertarget=p{i}>y</button>")
        })
    });
    assert_linear(|n| "<div id=p popover>x</div><button popovertarget=p>y</button>".repeat(n));
    assert_linear(|n| {
        each(n, |i| {
            format!("<b id=r{i}>x</b><div itemscope itemref=r{i}></div>")
        })
    });
    assert_linear(|n| {
        each(n, |i| {
            format!("<datalist id=d{i}><option></datalist><form><input list=d{i}></form>")
        })
    });
}

#[test]
fn cwe_407_anchor_targets_are_counted_once() {
    assert_linear(|n| "<p id=same>x</p>".repeat(n));
}

#[test]
fn cwe_400_a_reference_may_copy_a_little_for_nothing_and_no_more() {
    let budget = ProjectionBudget::new(0);
    assert!(budget.copy(FREE_BYTES));
    assert!(budget.diagnostics().is_empty());
    assert!(!budget.copy(FREE_BYTES + 1));
    assert!(budget.copy(FREE_BYTES), "small copies outlast the budget");
    let diagnostics = budget.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "projection-copy-limit");
}
