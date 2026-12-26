//! # Allocation budgets for `mosaic-parser`
//!
//! The parser is recursive, and refuses input nested past its rule-depth cap.
//! `parse` turns that refusal into a panic, and a panic's cost depends on the
//! hook (with `RUST_BACKTRACE=1` it symbolises a backtrace, tens of MiB). So
//! the refusal is measured through `create_mosaic_parser`, whose `parse`
//! returns the error instead. Both use the same cap.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_parser::{create_mosaic_parser, parse};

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
    // Measured 2049401 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 5 * 1024 * 1024, "{bytes} bytes");
}

/// Two thousand nested nodes are refused at the depth cap. The refusal
/// may pay for tokenising the input, but not for building a tree from it.
#[test]
fn deep_nesting_is_refused_within_budget() {
    let (open, close) = ("Box { ".repeat(2000), "} ".repeat(2000));
    let source = format!("component C {{ {open}{close} }}");
    // Keep only the message: moving it out allocates nothing.
    let (outcome, bytes) = allocated(|| {
        create_mosaic_parser(&source)
            .parse()
            .map_err(|error| error.message)
    });
    let message = outcome.expect_err("refused");
    assert!(message.contains("nests deeper"), "not the depth cap");
    // Measured 4075964 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 10 * 1024 * 1024, "{bytes} bytes");
}
