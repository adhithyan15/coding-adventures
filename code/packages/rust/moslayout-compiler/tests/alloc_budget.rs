//! # Allocation budgets for `moslayout-compiler`
//!
//! `.mll` layout files are the deepest-nesting input in the pipeline; the
//! parser caps rule depth at 100.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use moslayout_compiler::compile;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small layout compiles within its budget.
#[test]
fn a_small_layout_compiles_within_budget() {
    let source = "layout Card { Column [ root ] { Text ( content : \"Hi\" ) } }";
    let (output, bytes) = allocated(|| compile(source, None));
    assert!(output.is_ok());
    // Measured 2185182 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 5 * 1024 * 1024, "{bytes} bytes");
}

/// Two thousand nested boxes are refused at the depth cap, paying for
/// tokenising them but not for a tree.
#[test]
fn deep_nesting_is_refused_within_budget() {
    let (open, close) = ("Box { ".repeat(2000), "} ".repeat(2000));
    let source = format!("layout C {{ {open}{close} }}");
    let (output, bytes) = allocated(|| compile(&source, None));
    let errors = output.expect_err("refused");
    assert!(
        format!("{errors:?}").contains("nests deeper"),
        "not the depth cap"
    );
    // Measured 4423406 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 11 * 1024 * 1024, "{bytes} bytes");
}
