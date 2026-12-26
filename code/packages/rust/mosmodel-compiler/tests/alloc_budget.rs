//! # Allocation budgets for `mosmodel-compiler`
//!
//! `.mil` interface files are read by every Mosaic backend. The parser caps
//! rule depth; a refusal must not cost more than reading the input.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosmodel_compiler::compile;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small interface compiles within its budget.
#[test]
fn a_small_interface_compiles_within_budget() {
    let source = "component Card { slot title : text ; emit onTap ; }";
    let (output, bytes) = allocated(|| compile(source));
    assert!(output.is_ok());
    // Measured 1972227 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 5 * 1024 * 1024, "{bytes} bytes");
}

/// A list type nested two thousand deep is refused at the depth cap.
#[test]
fn deep_nesting_is_refused_within_budget() {
    let (open, close) = ("list < ".repeat(2000), "> ".repeat(2000));
    let source = format!("component C {{ slot s : {open}text {close}; }}");
    let (output, bytes) = allocated(|| compile(&source));
    let errors = output.expect_err("refused");
    assert!(
        format!("{errors:?}").contains("nests deeper"),
        "not the depth cap"
    );
    // Measured 4118318 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 10 * 1024 * 1024, "{bytes} bytes");
}
