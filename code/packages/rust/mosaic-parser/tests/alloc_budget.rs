//! # Allocation budgets for `mosaic-parser`
//!
//! The parser is recursive, and refuses input nested past its rule-depth cap
//! by panicking (`parse` has no error return). Both the normal path and that
//! refusal must stay within a budget.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling with headroom, not an exact figure: it is there to
//! catch work that grows by an order of magnitude, and, for a refused input,
//! work that should not have started at all.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_parser::parse;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small component parses within its budget.
#[test]
fn a_small_component_parses_within_budget() {
    let source = "component Card { Column { Text { content: \"Hi\"; } } }";
    let (ast, bytes) = allocated(|| parse(source));
    assert_eq!(ast.rule_name, "file");
    assert!(bytes <= 8 * 1024 * 1024, "{bytes} bytes");
}

/// Two thousand nested nodes are refused at the depth cap. The refusal
/// may pay for tokenising the input, but not for building a tree from it.
#[test]
fn deep_nesting_is_refused_within_budget() {
    let (open, close) = ("Box { ".repeat(2000), "} ".repeat(2000));
    let source = format!("component C {{ {open}{close} }}");
    let (outcome, bytes) = allocated(|| std::panic::catch_unwind(|| parse(&source)));
    let panic = outcome.expect_err("refused");
    let message = panic.downcast_ref::<String>().expect("a formatted message");
    assert!(message.contains("nests deeper"), "not the depth cap");
    assert!(bytes <= 16 * 1024 * 1024, "{bytes} bytes");
}
